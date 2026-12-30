//! 界面与交互：曲库、读谱演奏、自由演奏。

use crate::audio::{self, Audio, Cmd, Voice};
use crate::engrave::{self, Engraving, LiveNote, MusicFont, Theme};
use crate::gfx::{Kitty, Mode};
use crate::keys::{self, BG, DONE, HANDS, Keyboard, LIVE};
use crate::lang::{self, tr};
use crate::library::{self, Library};
use crate::midi_in::MidiMsg;
use crate::score::{Score, TimeMap};
use crate::sounds::{self, Kind, Sounds};
use crate::t;
use anyhow::Result;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Widget},
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const DIM: Color = Color::Rgb(120, 128, 144);
const FG: Color = Color::Rgb(222, 226, 234);
const ACCENT: Color = Color::Rgb(86, 196, 255);
const PLAYHEAD: f32 = 0.3;
const LIVE_HEAD: f32 = 0.82;

pub struct Player {
    title: String,
    score: Rc<Score>,
    tm: TimeMap,
    eng: Engraving,
    secs: Vec<(f64, f64)>,
    bars: Vec<f64>,
    end: f64,
    range: (u8, u8),
    /// 平滑后的显示位置（秒）
    pos: f64,
    playing: bool,
    speed: f64,
    window: f64,
    mute: [bool; 2],
    loop_a: Option<f64>,
    looped: Option<(f64, f64)>,
}

impl Player {
    pub fn new(title: String, score: Rc<Score>) -> (Player, Vec<audio::Ev>) {
        let tm = TimeMap::new(&score.tempos);
        let (ev, end) = audio::events(&score, &tm);
        let secs = score
            .play
            .iter()
            .map(|n| (tm.sec(n.start as f64), tm.sec(n.end as f64)))
            .collect();
        let mut bars: Vec<f64> = score
            .measures
            .iter()
            .map(|m| tm.sec(m.start as f64))
            .collect();
        bars.push(end);
        let lo = score.play.iter().map(|n| n.midi).min().unwrap_or(48);
        let hi = score.play.iter().map(|n| n.midi).max().unwrap_or(72);
        let p = Player {
            title,
            eng: Engraving::new(&score),
            tm,
            secs,
            bars,
            end,
            range: (lo, hi),
            pos: 0.0,
            playing: false,
            speed: 1.0,
            window: 3.0,
            mute: [false; 2],
            loop_a: None,
            looped: None,
            score,
        };
        (p, ev)
    }

    fn measure(&self) -> usize {
        self.score.measure_at(self.tm.tick(self.pos + 1e-6) as i64)
    }
}

#[derive(Default)]
pub struct Free {
    notes: Vec<LiveNote>,
    /// 最低一排 Z 键对应的 C
    base: u8,
    bpm: f64,
    metro: bool,
    sustain: bool,
}

/// 电脑键盘上正按着的一个键。
struct Held {
    midi: u8,
    last: Instant,
    repeats: u32,
}

enum Screen {
    Library,
    Play(Box<Player>),
    Free(Free),
}

enum Modal {
    Import { text: String, hints: Vec<String> },
    Delete(usize),
    Sounds(usize),
    DeleteSound(usize),
}

/// 正在下载的音色，由系统自带的 curl 完成。
struct Fetch {
    file: String,
    child: Child,
    part: PathBuf,
}

impl Drop for Fetch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 正在另一个线程里载入的音色。
struct Loading {
    what: What,
    done: Receiver<Result<Voice>>,
}

enum What {
    /// 列表里的一套，记文件名
    Listed(String),
    /// 要导入的文件
    New(PathBuf),
}

pub struct App {
    lib: Library,
    sel: usize,
    screen: Screen,
    modal: Option<Modal>,
    audio: Audio,
    midi: Receiver<MidiMsg>,
    devices: Vec<String>,
    /// 当前由人按下的键（MIDI 或电脑键盘）
    down: HashMap<u8, u32>,
    held: HashMap<char, Held>,
    /// 终端声称支持松键上报
    claims_release: bool,
    /// 真正收到过松键事件；在那之前按自动重复来判断，避免卡音
    releases: bool,
    font: MusicFont,
    pub mode: Mode,
    pub can_image: bool,
    kitty: [Kitty; 2],
    volume: i32,
    metro: bool,
    sounds: Sounds,
    /// 这次运行用的是 --soundfont 给的文件，不在列表里
    other_sound: bool,
    fetch: Option<Fetch>,
    loading: Option<Loading>,
    msg: Option<(String, Instant, bool)>,
    t0: Instant,
    last: Instant,
    staff: Option<Pixmap>,
    /// 图片模式下的瀑布，及其画面标识（没变就不重发）
    fall: Option<(Pixmap, Rect)>,
    fall_key: Option<(u64, Rect, u64)>,
    staff_key: Option<(u64, Rect, bool)>,
    /// 上一次的字符谱面；整片重写很贵，播放时隔帧更新
    text: Vec<Vec<(char, [u8; 3])>>,
    frame: u64,
    pub quit: bool,
}

fn theme(mode: Mode) -> Theme {
    Theme {
        bg: (mode == Mode::Kitty).then_some([22, 25, 33]),
        staff: if mode == Mode::Kitty {
            [92, 98, 114]
        } else {
            [78, 84, 98]
        },
        ink: [226, 230, 238],
        hands: HANDS.map(|c| c.map(|v| v.saturating_add(20))),
        done: DONE,
        playhead: [212, 84, 96],
    }
}

fn mmss(s: f64) -> String {
    format!("{}:{:02}", s as u64 / 60, s as u64 % 60)
}

impl App {
    pub fn new(
        lib: Library,
        sounds: Sounds,
        audio: Audio,
        midi: Receiver<MidiMsg>,
        mode: Mode,
        claims_release: bool,
    ) -> App {
        let msg = audio
            .warning
            .clone()
            .map(|w| {
                (
                    t!("{w}; running without sound", "{w}，将静音运行"),
                    Instant::now(),
                    true,
                )
            })
            .or_else(|| {
                (!lib.broken.is_empty()).then(|| {
                    (
                        t!(
                            "Could not read {} score(s): {}",
                            "有 {} 个乐谱读取失败：{}",
                            lib.broken.len(),
                            lib.broken.join(tr(", ", "、"))
                        ),
                        Instant::now(),
                        true,
                    )
                })
            });
        let now = Instant::now();
        App {
            lib,
            sel: 0,
            screen: Screen::Library,
            modal: None,
            audio,
            midi,
            devices: vec![],
            down: HashMap::new(),
            held: HashMap::new(),
            claims_release,
            releases: false,
            font: MusicFont::load(),
            mode,
            can_image: mode == Mode::Kitty,
            kitty: [Kitty::new(7001), Kitty::new(7011)],
            volume: 80,
            metro: false,
            sounds,
            other_sound: false,
            fetch: None,
            loading: None,
            msg,
            t0: now,
            last: now,
            staff: None,
            fall: None,
            fall_key: None,
            staff_key: None,
            text: vec![],
            frame: 0,
            quit: false,
        }
    }

    pub fn using_other_sound(&mut self) {
        self.other_sound = true;
    }

    pub fn say(&mut self, s: impl Into<String>, bad: bool) {
        self.msg = Some((s.into(), Instant::now(), bad));
    }

    pub fn open(&mut self, i: usize) {
        let it = &self.lib.items[i];
        let (p, ev) = Player::new(it.title.clone(), it.score.clone());
        self.audio.send(Cmd::Load(ev, p.end));
        self.audio.send(Cmd::Speed(1.0));
        self.audio.send(Cmd::Metronome(self.metro));
        self.sel = i;
        self.screen = Screen::Play(Box::new(p));
        self.staff_key = None;
    }

    pub fn open_score(&mut self, s: Score) {
        let title = s.title.clone();
        let (p, ev) = Player::new(title, Rc::new(s));
        self.audio.send(Cmd::Load(ev, p.end));
        self.screen = Screen::Play(Box::new(p));
    }

    pub fn open_free(&mut self) {
        // 可能还在试听
        self.audio.send(Cmd::Play(false));
        self.screen = Screen::Free(Free {
            base: 48,
            bpm: 90.0,
            ..Default::default()
        });
        self.staff_key = None;
    }

    fn close(&mut self) {
        self.audio.send(Cmd::Play(false));
        self.audio.send(Cmd::FreeMetronome(None));
        self.audio.send(Cmd::LiveQuiet);
        self.down.clear();
        self.held.clear();
        self.screen = Screen::Library;
    }

    fn import(&mut self, text: &str) {
        let p = library::clean_path(text);
        if sounds::is_soundfont(&p) {
            self.modal = None;
            return self.load_sound(What::New(p));
        }
        match self.lib.import(&p) {
            Ok((i, new)) => {
                self.sel = i;
                self.modal = None;
                let t = self.lib.items[i].title.clone();
                self.say(
                    if new {
                        t!(
                            "Imported “{t}”. Press Enter to play",
                            "已导入《{t}》，回车开始演奏"
                        )
                    } else {
                        t!("“{t}” is already in the library", "《{t}》已在曲库中")
                    },
                    false,
                );
            }
            Err(e) => self.say(t!("Import failed: {e:#}", "导入失败：{e:#}"), true),
        }
    }

    // ---------- 音色 ----------

    fn use_sound(&mut self, i: usize) {
        let s = &self.sounds.list[i];
        if self.fetch.as_ref().is_some_and(|f| f.file == s.file) {
            self.fetch = None;
            self.say(tr("Download stopped", "已停止下载"), false);
        } else if s.ready {
            self.load_sound(What::Listed(s.file.clone()));
        } else if self.fetch.is_some() {
            self.say(
                tr(
                    "Another sound is still downloading",
                    "另一套音色还在下载，请稍候",
                ),
                true,
            );
        } else if let Err(e) = self.fetch_sound(i) {
            self.say(t!("Download failed: {e:#}", "下载失败：{e:#}"), true);
        }
    }

    fn fetch_sound(&mut self, i: usize) -> Result<()> {
        let part = self.sounds.part(i)?;
        let s = &self.sounds.list[i];
        // 接着上次的下载；已经下完的只差收下
        let n = std::fs::metadata(&part).map_or(0, |m| m.len());
        if n >= s.bytes {
            return self.receive_sound(i, &part);
        }
        let child = Command::new("curl")
            .args(["-fsSL", "-C", "-", "--connect-timeout", "20", "-o"])
            .arg(&part)
            .arg(self.sounds.url(i).unwrap_or_default())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| anyhow::anyhow!(t!("curl: {e}", "无法运行 curl：{e}")))?;
        self.fetch = Some(Fetch {
            file: s.file.clone(),
            child,
            part,
        });
        Ok(())
    }

    fn receive_sound(&mut self, i: usize, part: &std::path::Path) -> Result<()> {
        self.sounds.install(i, part)?;
        self.use_sound(i);
        Ok(())
    }

    fn load_sound(&mut self, what: What) {
        if self.loading.is_some() {
            return;
        }
        let path = match &what {
            What::Listed(f) => {
                let Some(i) = self.sounds.list.iter().position(|s| s.file == *f) else {
                    return;
                };
                self.sounds.path(i)
            }
            What::New(p) => Some(p.clone()),
        };
        let (tx, done) = channel();
        let sr = self.audio.sr;
        std::thread::spawn(move || {
            let _ = tx.send(match path {
                Some(p) => audio::load_voice(&p, sr),
                None => audio::builtin(sr),
            });
        });
        self.loading = Some(Loading { what, done });
    }

    /// 载入完成：换上、记住，在曲库里还会试听一小段。
    fn sound_loaded(&mut self, what: What, voice: Voice) -> Result<()> {
        let i = match what {
            What::Listed(f) => self.sounds.list.iter().position(|s| s.file == f),
            What::New(p) => Some(self.sounds.import(&p)?.0),
        };
        let Some(i) = i else { return Ok(()) };
        self.audio.send(audio::swap(voice));
        self.other_sound = false;
        if matches!(self.screen, Screen::Library) {
            if let Some(Modal::Sounds(sel)) = &mut self.modal {
                *sel = i;
            }
            let (ev, end) = audio::preview();
            self.audio.send(Cmd::Load(ev, end));
            self.audio.send(Cmd::Speed(1.0));
            self.audio.send(Cmd::Play(true));
        }
        self.sounds.choose(i)?;
        let name = self.sounds.list[i].name();
        self.say(t!("Sound: {name}", "音色：{name}"), false);
        Ok(())
    }

    fn update_sounds(&mut self) {
        if let Some(f) = &mut self.fetch
            && let Ok(Some(status)) = f.child.try_wait()
        {
            let mut why = String::new();
            if let Some(e) = &mut f.child.stderr {
                let _ = std::io::Read::read_to_string(e, &mut why);
            }
            // 对方不支持续传，只能从头来
            if status.code() == Some(33) {
                let _ = std::fs::remove_file(&f.part);
            }
            let f = self.fetch.take().unwrap();
            let i = self.sounds.list.iter().position(|s| s.file == f.file);
            let r = match i {
                Some(i) if status.success() => self.receive_sound(i, &f.part),
                _ => Err(anyhow::anyhow!(why.trim().replace('\n', " "))),
            };
            if let Err(e) = r {
                self.say(t!("Download failed: {e:#}", "下载失败：{e:#}"), true);
            }
        }
        if let Some(l) = &self.loading
            && let Ok(r) = l.done.try_recv()
        {
            let l = self.loading.take().unwrap();
            if let Err(e) = r.and_then(|v| self.sound_loaded(l.what, v)) {
                self.say(
                    t!("Cannot use this sound: {e:#}", "这套音色用不了：{e:#}"),
                    true,
                );
            }
        }
    }

    /// 已下载的百分比。
    fn fetched(&self) -> Option<(&str, u64)> {
        let f = self.fetch.as_ref()?;
        let s = self.sounds.list.iter().find(|s| s.file == f.file)?;
        let n = std::fs::metadata(&f.part).map_or(0, |m| m.len());
        Some((s.name(), n * 100 / s.bytes.max(1)))
    }

    fn sounds_key(&mut self, i: usize, k: KeyEvent) {
        let n = self.sounds.list.len();
        self.modal = Some(Modal::Sounds(match k.code {
            KeyCode::Up | KeyCode::Char('k') => (i + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') => (i + 1) % n,
            KeyCode::Enter => {
                self.use_sound(i);
                i
            }
            KeyCode::Char('i') => {
                self.modal = Some(Modal::Import {
                    text: String::new(),
                    hints: vec![],
                });
                return;
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                let s = &self.sounds.list[i];
                if s.kind != Kind::Builtin && s.ready {
                    self.modal = Some(Modal::DeleteSound(i));
                    return;
                }
                i
            }
            KeyCode::Esc | KeyCode::Char('q' | 's') => {
                self.modal = None;
                return;
            }
            _ => i,
        }));
    }

    fn delete_sound(&mut self, i: usize) {
        let used = i == self.sounds.current && !self.other_sound;
        match self.sounds.remove(i) {
            Ok(()) => {
                self.say(tr("Sound deleted", "已删除音色"), false);
                if used {
                    self.load_sound(What::Listed(String::new()));
                }
            }
            Err(e) => self.say(t!("Could not delete: {e:#}", "删除失败：{e:#}"), true),
        }
    }

    // ---------- 输入 ----------

    pub fn event(&mut self, ev: Event) {
        match ev {
            Event::Key(k) => self.key(k),
            // 把文件拖进终端窗口就会触发粘贴
            Event::Paste(s) => match &mut self.modal {
                Some(Modal::Import { text, .. }) => text.push_str(s.trim()),
                None | Some(Modal::Sounds(_)) if matches!(self.screen, Screen::Library) => {
                    self.import(&s)
                }
                _ => {}
            },
            Event::Resize(..) => {
                self.staff_key = None;
                self.fall_key = None;
            }
            // 窗口失焦后收不到松键，先全部放开
            Event::FocusLost => {
                for c in self.held.keys().copied().collect::<Vec<_>>() {
                    self.release(c);
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, k: KeyEvent) {
        if k.kind == KeyEventKind::Release {
            self.releases = true;
            if let KeyCode::Char(c) = k.code {
                self.release(c.to_ascii_lowercase());
            }
            return;
        }
        if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit = true;
            return;
        }
        if self.modal.is_some() {
            return self.modal_key(k);
        }
        match self.screen {
            Screen::Library => self.library_key(k),
            Screen::Play(_) => self.play_key(k),
            Screen::Free(_) => self.free_key(k),
        }
    }

    fn modal_key(&mut self, k: KeyEvent) {
        match self.modal.as_mut().unwrap() {
            Modal::Import { text, hints } => match k.code {
                KeyCode::Esc => self.modal = None,
                KeyCode::Enter => {
                    let t = text.clone();
                    if !t.trim().is_empty() {
                        self.import(&t);
                    }
                }
                KeyCode::Tab => {
                    let (t, h) = library::complete(text);
                    *text = t;
                    *hints = if h.len() > 1 { h } else { vec![] };
                }
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => text.clear(),
                KeyCode::Char(c) => text.push(c),
                _ => {}
            },
            Modal::Sounds(i) => {
                let i = *i;
                self.sounds_key(i, k);
            }
            Modal::DeleteSound(i) => {
                let i = *i;
                if k.code == KeyCode::Char('y') {
                    self.delete_sound(i);
                }
                self.modal = Some(Modal::Sounds(i.min(self.sounds.list.len() - 1)));
            }
            Modal::Delete(i) => {
                let i = *i;
                if k.code == KeyCode::Char('y') {
                    match self.lib.remove(i) {
                        Ok(()) => self.say(tr("Removed from the library", "已从曲库删除"), false),
                        Err(e) => self.say(t!("Could not delete: {e:#}", "删除失败：{e:#}"), true),
                    }
                    self.sel = self.sel.min(self.lib.items.len() - 1);
                }
                self.modal = None;
            }
        }
    }

    fn library_key(&mut self, k: KeyEvent) {
        let n = self.lib.items.len();
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.sel = (self.sel + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') => self.sel = (self.sel + 1) % n,
            KeyCode::PageUp => self.sel = self.sel.saturating_sub(10),
            KeyCode::PageDown => self.sel = (self.sel + 10).min(n - 1),
            KeyCode::Home => self.sel = 0,
            KeyCode::End => self.sel = n - 1,
            KeyCode::Enter => self.open(self.sel),
            KeyCode::Char('f') => self.open_free(),
            KeyCode::Char('i') => {
                self.modal = Some(Modal::Import {
                    text: String::new(),
                    hints: vec![],
                })
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                if self.lib.items[self.sel].path.is_some() {
                    self.modal = Some(Modal::Delete(self.sel));
                } else {
                    self.say(
                        tr("Built-in pieces cannot be deleted", "内置乐曲不能删除"),
                        true,
                    );
                }
            }
            KeyCode::Char('s') => self.modal = Some(Modal::Sounds(self.sounds.current)),
            KeyCode::Char('l') => self.toggle_lang(),
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            _ => {}
        }
    }

    fn toggle_lang(&mut self) {
        lang::set(tr("zh", "en"));
        match library::home().and_then(|h| Ok(lang::save(&h)?)) {
            Ok(()) => self.say(tr("Language: English", "界面语言：中文"), false),
            Err(e) => self.say(
                t!(
                    "Could not save the language setting: {e:#}",
                    "语言设置保存失败：{e:#}"
                ),
                true,
            ),
        }
    }

    fn set_volume(&mut self, d: i32) {
        self.volume = (self.volume + d).clamp(0, 150);
        self.audio.send(Cmd::Volume(self.volume as f32 / 100.0));
    }

    fn toggle_mode(&mut self) {
        if !self.can_image {
            return self.say(
                tr(
                    "This terminal cannot show images; using text",
                    "当前终端不支持图片显示，使用字符谱面",
                ),
                true,
            );
        }
        self.mode = if self.mode == Mode::Kitty {
            Mode::Text
        } else {
            Mode::Kitty
        };
        self.staff_key = None;
        self.fall_key = None;
    }

    fn play_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => return self.close(),
            KeyCode::Char('-') => return self.set_volume(-10),
            KeyCode::Char('=' | '+') => return self.set_volume(10),
            KeyCode::Char('g') => return self.toggle_mode(),
            KeyCode::Char('m') => {
                self.metro = !self.metro;
                return self.audio.send(Cmd::Metronome(self.metro));
            }
            _ => {}
        }
        let Screen::Play(p) = &mut self.screen else {
            return;
        };
        let mut seek = None;
        match k.code {
            KeyCode::Char(' ') if k.kind == KeyEventKind::Press => {
                if !p.playing && p.pos >= p.end - 0.01 {
                    p.pos = 0.0;
                }
                p.playing = !p.playing;
                self.audio.send(Cmd::Play(p.playing));
            }
            KeyCode::Left => {
                let m = p.measure();
                // 刚过小节线时再按一次，退到上一小节
                let back = p.pos - p.bars[m] < 0.35 * p.speed;
                seek = Some(p.bars[if back { m.saturating_sub(1) } else { m }]);
            }
            KeyCode::Right => seek = Some(p.bars[(p.measure() + 1).min(p.bars.len() - 2)]),
            KeyCode::PageUp => seek = Some(p.bars[p.measure().saturating_sub(8)]),
            KeyCode::PageDown => seek = Some(p.bars[(p.measure() + 8).min(p.bars.len() - 2)]),
            KeyCode::Home => seek = Some(0.0),
            KeyCode::Up | KeyCode::Down => {
                let d = if k.code == KeyCode::Up { 5.0 } else { -5.0 };
                p.speed = ((p.speed * 100.0 + d).round() / 100.0).clamp(0.2, 2.0);
                self.audio.send(Cmd::Speed(p.speed));
            }
            KeyCode::Char(c @ ('1' | '2')) => {
                let h = (c == '2') as usize;
                p.mute[h] = !p.mute[h];
                self.audio.send(Cmd::Mute(h as u8, p.mute[h]));
            }
            KeyCode::Char('[') => p.window = (p.window * 1.25).min(12.0),
            KeyCode::Char(']') => p.window = (p.window / 1.25).max(1.0),
            KeyCode::Char('l') => {
                // 第一次定起点，第二次定终点，第三次取消；都对齐到小节
                let m = p.measure();
                if p.looped.is_some() {
                    p.looped = None;
                    self.audio.send(Cmd::Loop(None));
                } else if let Some(a) = p.loop_a.take() {
                    let (a, b) = (a.min(p.bars[m]), p.bars[m + 1].max(a));
                    p.looped = Some((a, b));
                    self.audio.send(Cmd::Loop(p.looped));
                } else {
                    p.loop_a = Some(p.bars[m]);
                }
            }
            _ => {}
        }
        if let Some(t) = seek {
            p.pos = t;
            self.audio.send(Cmd::Seek(t));
        }
    }

    fn free_key(&mut self, k: KeyEvent) {
        let rep = k.kind == KeyEventKind::Repeat;
        if k.code == KeyCode::Esc {
            return self.close();
        }
        if let KeyCode::Char(c) = k.code {
            let c = c.to_ascii_lowercase();
            if keys::typing_offset(c).is_some()
                && !k
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            {
                return self.press(c, rep);
            }
        }
        let Screen::Free(f) = &mut self.screen else {
            return;
        };
        match k.code {
            KeyCode::Left => f.base = f.base.saturating_sub(12).max(24),
            KeyCode::Right => f.base = (f.base + 12).min(84),
            KeyCode::Char(' ') if !rep => {
                f.sustain = !f.sustain;
                self.audio.send(Cmd::LivePedal(f.sustain));
            }
            KeyCode::Tab => {
                f.metro = !f.metro;
                self.audio
                    .send(Cmd::FreeMetronome(f.metro.then_some(f.bpm)));
            }
            KeyCode::PageUp | KeyCode::PageDown => {
                f.bpm =
                    (f.bpm + if k.code == KeyCode::PageUp { 5.0 } else { -5.0 }).clamp(30.0, 240.0);
                if f.metro {
                    self.audio.send(Cmd::FreeMetronome(Some(f.bpm)));
                }
            }
            KeyCode::Backspace => f.notes.retain(|n| n.off.is_none()),
            KeyCode::Up => self.set_volume(10),
            KeyCode::Down => self.set_volume(-10),
            KeyCode::F(2) => self.toggle_mode(),
            _ => {}
        }
    }

    /// 电脑键盘弹琴。终端不上报松键时，用自动重复来判断是否还按着。
    fn press(&mut self, c: char, repeat: bool) {
        let Screen::Free(f) = &self.screen else {
            return;
        };
        let midi = (f.base + keys::typing_offset(c).unwrap()).min(108);
        let now = Instant::now();
        if let Some(h) = self.held.get_mut(&c) {
            let gap = h.last.elapsed();
            let holding = repeat
                || self.releases
                || gap < Duration::from_millis(120)
                || (h.repeats == 0 && gap > Duration::from_millis(220));
            if holding {
                h.last = now;
                h.repeats += 1;
                return;
            }
            self.release(c);
        }
        self.held.insert(
            c,
            Held {
                midi,
                last: now,
                repeats: 0,
            },
        );
        self.audio.send(Cmd::LiveOn(midi, 88));
        self.note_on(midi);
    }

    fn release(&mut self, c: char) {
        if let Some(h) = self.held.remove(&c) {
            // 同一个音可能还被另一个键按着
            self.note_off(h.midi);
            if !self.down.contains_key(&h.midi) {
                self.audio.send(Cmd::LiveOff(h.midi));
            }
        }
    }

    fn note_on(&mut self, m: u8) {
        *self.down.entry(m).or_default() += 1;
        let now = self.t0.elapsed().as_secs_f64();
        if let Screen::Free(f) = &mut self.screen {
            for n in f
                .notes
                .iter_mut()
                .filter(|n| n.midi == m && n.off.is_none())
            {
                n.off = Some(now);
            }
            f.notes.push(LiveNote {
                midi: m,
                on: now,
                off: None,
            });
        }
    }

    fn note_off(&mut self, m: u8) {
        if let Some(c) = self.down.get_mut(&m) {
            *c -= 1;
            if *c > 0 {
                return;
            }
            self.down.remove(&m);
        }
        let now = self.t0.elapsed().as_secs_f64();
        if let Screen::Free(f) = &mut self.screen {
            for n in f
                .notes
                .iter_mut()
                .filter(|n| n.midi == m && n.off.is_none())
            {
                n.off = Some(now);
            }
        }
    }

    // ---------- 每帧推进 ----------

    pub fn update(&mut self) {
        let dt = self.last.elapsed().as_secs_f64();
        self.last = Instant::now();
        self.update_sounds();
        while let Ok(m) = self.midi.try_recv() {
            match m {
                MidiMsg::On(k, _) => self.note_on(k),
                MidiMsg::Off(k) => self.note_off(k),
                MidiMsg::Pedal(d) => {
                    if let Screen::Free(f) = &mut self.screen {
                        f.sustain = d;
                    }
                }
                MidiMsg::Devices(d) => {
                    if d.len() < self.devices.len() {
                        self.down.clear();
                        let now = self.t0.elapsed().as_secs_f64();
                        if let Screen::Free(f) = &mut self.screen {
                            f.notes
                                .iter_mut()
                                .filter(|n| n.off.is_none())
                                .for_each(|n| n.off = Some(now));
                        }
                    }
                    let s = if d.is_empty() {
                        tr("MIDI device disconnected", "MIDI 设备已断开").into()
                    } else {
                        t!(
                            "MIDI connected: {}",
                            "已连接 MIDI：{}",
                            d.join(tr(", ", "、"))
                        )
                    };
                    self.devices = d;
                    self.say(s, false);
                }
            }
        }
        if !self.releases {
            let gone: Vec<char> = self
                .held
                .iter()
                .filter(|(_, h)| {
                    h.last.elapsed() > Duration::from_millis(if h.repeats > 0 { 140 } else { 520 })
                })
                .map(|x| *x.0)
                .collect();
            for c in gone {
                self.release(c);
            }
        }
        if self
            .msg
            .as_ref()
            .is_some_and(|m| m.1.elapsed() > Duration::from_secs(if m.2 { 8 } else { 4 }))
        {
            self.msg = None;
        }
        let now = self.t0.elapsed().as_secs_f64();
        match &mut self.screen {
            Screen::Play(p) if p.playing => {
                // 音频按缓冲块推进，画面按帧推进：本地外推，再向音频位置缓慢对齐
                let real = self.audio.shared.pos();
                p.pos += dt * p.speed;
                let err = real - p.pos;
                p.pos = if err.abs() > 0.15 {
                    real
                } else {
                    p.pos + err * 0.08
                };
                if !self.audio.shared.playing() && real >= p.end - 0.05 {
                    p.playing = false;
                    p.pos = p.end;
                }
            }
            Screen::Free(f) => f.notes.retain(|n| n.off.is_none_or(|o| now - o < 40.0)),
            _ => {}
        }
    }

    // ---------- 绘制 ----------

    pub fn draw(&mut self, f: &mut Frame, cell_px: (u16, u16)) {
        let area = f.area();
        f.buffer_mut().set_style(
            area,
            Style::new().bg(Color::Rgb(BG[0], BG[1], BG[2])).fg(FG),
        );
        self.staff = None;
        self.fall = None;
        if area.width < 60 || area.height < 20 {
            Paragraph::new(tr(
                "Window too small: at least 60×20 needed",
                "窗口太小，请放大到至少 60×20",
            ))
            .render(area, f.buffer_mut());
            self.staff_key = None;
            self.fall_key = None;
            return;
        }
        let v = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(2),
        ])
        .split(area);
        let (head, body, foot) = (v[0], v[1], v[2]);
        if matches!(self.screen, Screen::Library) {
            self.draw_library(f, head, body, foot);
        } else {
            let r = Layout::vertical([Constraint::Ratio(1, 3); 3]).split(body);
            self.draw_stage(f, head, [r[0], r[1], r[2]], foot, cell_px);
        }
        if let Some((m, _, bad)) = &self.msg {
            let w = (unicode_width::UnicodeWidthStr::width(m.as_str()) as u16 + 2).min(area.width);
            let r = Rect::new(area.right() - w, area.bottom() - 1, w, 1);
            Clear.render(r, f.buffer_mut());
            let c = if *bad {
                Color::Rgb(255, 130, 120)
            } else {
                Color::Rgb(140, 226, 130)
            };
            Paragraph::new(format!(" {m}"))
                .style(Style::new().fg(c).bg(Color::Rgb(34, 38, 48)))
                .render(r, f.buffer_mut());
        }
    }

    fn draw_library(&mut self, f: &mut Frame, head: Rect, body: Rect, foot: Rect) {
        self.staff_key = None;
        self.fall_key = None;
        let buf = f.buffer_mut();
        Line::from(vec![
            Span::styled(
                " 𝄞 Staveflow ",
                Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                t!("Library · {} pieces", "曲库 {} 首", self.lib.items.len()),
                Style::new().fg(DIM),
            ),
        ])
        .render(head, buf);
        if let Some((name, percent)) = self.fetched() {
            Line::styled(
                t!(
                    "Downloading {name} {percent}% ",
                    "正在下载{name} {percent}% "
                ),
                Style::new().fg(ACCENT),
            )
            .right_aligned()
            .render(head, buf);
        }
        let rows = body.height.saturating_sub(2) as usize;
        let top = self
            .sel
            .saturating_sub(rows.saturating_sub(1))
            .max(self.sel.saturating_sub(rows / 2))
            .min(self.lib.items.len().saturating_sub(rows));
        let cols = Layout::horizontal([
            Constraint::Length(3),
            Constraint::Min(24),
            Constraint::Length(22),
            Constraint::Length(8),
            Constraint::Length(8),
            Constraint::Length(9),
        ]);
        let line = |buf: &mut Buffer, y: u16, t: [String; 6], st: Style| {
            let r = Rect::new(body.x + 1, y, body.width.saturating_sub(2), 1);
            buf.set_style(r, st);
            for (c, s) in cols.split(r).iter().zip(t) {
                Paragraph::new(s).style(st).render(
                    Rect {
                        width: c.width.saturating_sub(1),
                        ..*c
                    },
                    buf,
                );
            }
        };
        line(
            buf,
            body.y + 1,
            [
                "",
                tr("Title", "曲名"),
                tr("Composer", "作曲"),
                tr("Level", "难度"),
                tr("Length", "时长"),
                tr("Source", "来源"),
            ]
            .map(String::from),
            Style::new().fg(DIM),
        );
        for (i, it) in self.lib.items.iter().enumerate().skip(top).take(rows) {
            let on = i == self.sel;
            let st = if on {
                Style::new()
                    .bg(Color::Rgb(38, 52, 72))
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(FG)
            };
            let lv = it.level.map_or("—".into(), |l| {
                "●".repeat(l as usize) + &"○".repeat(5 - l as usize)
            });
            line(
                buf,
                body.y + 2 + (i - top) as u16,
                [
                    if on { " ▶".into() } else { String::new() },
                    it.title.clone(),
                    it.composer.clone(),
                    lv,
                    mmss(it.secs),
                    if it.path.is_some() {
                        tr("Imported", "导入")
                    } else {
                        tr("Built-in", "内置")
                    }
                    .into(),
                ],
                st,
            );
        }
        hint(
            buf,
            foot,
            &[
                ("↑↓", tr("Select", "选择")),
                ("Enter", tr("Play", "演奏")),
                ("f", tr("Free play", "自由演奏")),
                ("i", tr("Import", "导入乐谱")),
                ("d", tr("Delete", "删除")),
                ("s", tr("Sound", "音色")),
                ("l", tr("中文", "English")),
                ("q", tr("Quit", "退出")),
            ],
        );
        Paragraph::new(tr(
            " You can also drag .mid / .musicxml / .mxl files into this window",
            " 也可以把 .mid / .musicxml / .mxl 文件直接拖进窗口导入",
        ))
        .style(Style::new().fg(DIM))
        .render(
            Rect {
                y: foot.y + 1,
                height: 1,
                ..foot
            },
            buf,
        );

        let boxed = |buf: &mut Buffer, title: &str, lines: Vec<Line>| {
            let w = (body.width - 4).min(84);
            let h = lines.len() as u16 + 2;
            let r = Rect::new(
                body.x + (body.width - w) / 2,
                body.y + (body.height.saturating_sub(h)) / 3,
                w,
                h.min(body.height),
            );
            Clear.render(r, buf);
            let b = Block::bordered()
                .title(format!(" {title} "))
                .border_style(Style::new().fg(ACCENT))
                .style(Style::new().bg(Color::Rgb(26, 30, 40)).fg(FG));
            Paragraph::new(lines).block(b).render(r, buf);
        };
        match &self.modal {
            Some(Modal::Import { text, hints }) => {
                // 路径太长时只显示末尾
                let room = (body.width - 4).min(84) as usize - 5;
                let mut shown = text.as_str();
                while unicode_width::UnicodeWidthStr::width(shown) > room {
                    shown = &shown[shown.chars().next().unwrap().len_utf8()..];
                }
                let mut l = vec![
                    Line::raw(tr(
                        "Type the path of a score or an .sf2 sound, or drag a file here:",
                        "输入乐谱或 .sf2 音色的路径，或把文件拖进来：",
                    )),
                    Line::raw(""),
                    Line::styled(format!("{shown}█"), Style::new().fg(Color::White)),
                ];
                for h in hints.iter().take(8) {
                    l.push(Line::styled(format!("  {h}"), Style::new().fg(DIM)));
                }
                l.push(Line::raw(""));
                l.push(Line::styled(
                    tr(
                        "Tab complete · Enter import · Esc cancel   .mid .musicxml .xml .mxl .sf2",
                        "Tab 补全 · Enter 导入 · Esc 取消   支持 .mid .musicxml .xml .mxl .sf2",
                    ),
                    Style::new().fg(DIM),
                ));
                boxed(buf, tr("Import", "导入"), l);
            }
            Some(Modal::Delete(i)) => {
                let l = vec![
                    Line::raw(t!(
                        "Remove “{}” from the library? Your original file is kept.",
                        "从曲库删除《{}》？原始文件不受影响。",
                        self.lib.items[*i].title
                    )),
                    Line::raw(""),
                    Line::styled(
                        tr("y delete · any other key cancels", "y 删除 · 其他键取消"),
                        Style::new().fg(DIM),
                    ),
                ];
                boxed(buf, tr("Delete", "删除"), l);
            }
            Some(Modal::Sounds(sel)) => {
                let rows = (body.height as usize).saturating_sub(7).max(1);
                let top = (sel + 1).saturating_sub(rows);
                let mut l = vec![];
                for (i, s) in self.sounds.list.iter().enumerate().skip(top).take(rows) {
                    let used = i == self.sounds.current && !self.other_sound;
                    let state = if self.fetch.as_ref().is_some_and(|f| f.file == s.file) {
                        t!(
                            "downloading {}%",
                            "正在下载 {}%",
                            self.fetched().map_or(0, |f| f.1)
                        )
                    } else if matches!(&self.loading, Some(Loading { what: What::Listed(f), .. }) if *f == s.file)
                    {
                        tr("loading…", "正在载入…").into()
                    } else if used {
                        tr("in use", "正在使用").into()
                    } else if !s.ready {
                        t!("{} to download", "需下载 {}", sounds::megabytes(s.bytes))
                    } else if s.kind == Kind::Builtin {
                        String::new()
                    } else {
                        sounds::megabytes(s.bytes)
                    };
                    let st = if i == *sel {
                        Style::new().bg(Color::Rgb(38, 52, 72)).fg(Color::White)
                    } else {
                        Style::new()
                    };
                    let name = s.name();
                    let pad = 34usize.saturating_sub(unicode_width::UnicodeWidthStr::width(name));
                    l.push(Line::from(vec![
                        Span::styled(
                            format!(
                                " {} {name}{} ",
                                if used { "●" } else { "○" },
                                " ".repeat(pad)
                            ),
                            st,
                        ),
                        Span::styled(format!("  {state}"), Style::new().fg(DIM)),
                    ]));
                }
                l.push(Line::raw(""));
                l.push(Line::raw(format!(" {}", self.sounds.list[*sel].about())));
                l.push(Line::raw(""));
                l.push(Line::styled(
                    tr(
                        " Enter use/download · i import .sf2 · d delete · Esc close",
                        " Enter 使用/下载 · i 导入 .sf2 · d 删除 · Esc 关闭",
                    ),
                    Style::new().fg(DIM),
                ));
                boxed(buf, tr("Piano sound", "钢琴音色"), l);
            }
            Some(Modal::DeleteSound(i)) => {
                let s = &self.sounds.list[*i];
                let l = vec![
                    Line::raw(if s.kind == Kind::Download {
                        t!(
                            "Delete “{}” from this device? It can be downloaded again.",
                            "从这台设备删除“{}”？以后可以重新下载。",
                            s.name()
                        )
                    } else {
                        t!(
                            "Delete “{}”? Your original file is kept.",
                            "删除“{}”？原始文件不受影响。",
                            s.name()
                        )
                    }),
                    Line::raw(""),
                    Line::styled(
                        tr("y delete · any other key cancels", "y 删除 · 其他键取消"),
                        Style::new().fg(DIM),
                    ),
                ];
                boxed(buf, tr("Delete", "删除"), l);
            }
            None => {}
        }
    }

    fn draw_stage(
        &mut self,
        f: &mut Frame,
        head: Rect,
        [staff, fall, piano]: [Rect; 3],
        foot: Rect,
        cell_px: (u16, u16),
    ) {
        let now = self.t0.elapsed().as_secs_f64();
        // 谱面：图片模式按终端实际像素画，字符模式按盲文点阵画
        let (pw, ph) = if self.mode == Mode::Kitty {
            let (mut w, mut h) = (
                u32::from(staff.width) * u32::from(cell_px.0),
                u32::from(staff.height) * u32::from(cell_px.1),
            );
            if w > 2000 {
                h = h * 2000 / w;
                w = 2000;
            }
            (w, h)
        } else {
            (u32::from(staff.width) * 2, u32::from(staff.height) * 4)
        };
        let still = match &self.screen {
            Screen::Play(p) => p.pos.to_bits(),
            Screen::Free(x) if x.notes.is_empty() => 0,
            _ => now.to_bits(),
        };
        let key = (still, staff, self.mode == Mode::Kitty);
        let fresh = self.staff_key != Some(key);
        self.frame += 1;
        let same_shape = self.staff_key.is_some_and(|k| (k.1, k.2) == (key.1, key.2));
        let skip = self.mode == Mode::Text && same_shape && self.busy() && self.frame % 2 == 1;
        if fresh && !skip {
            if let Some(mut pm) = Pixmap::new(pw.max(8), ph.max(8)) {
                let th = theme(self.mode);
                match &self.screen {
                    Screen::Play(p) => {
                        p.eng
                            .draw(&self.font, &mut pm, p.tm.tick(p.pos), PLAYHEAD, &th)
                    }
                    Screen::Free(x) => {
                        engrave::draw_live(&self.font, &mut pm, &x.notes, now, LIVE_HEAD, &th)
                    }
                    Screen::Library => {}
                }
                if self.mode == Mode::Text {
                    self.text = engrave::braille(&pm);
                } else {
                    self.staff = Some(pm);
                }
            }
            self.staff_key = Some(key);
        }
        if self.mode == Mode::Text {
            for (y, row) in self.text.iter().enumerate().take(staff.height as usize) {
                for (x, &(ch, c)) in row.iter().enumerate().take(staff.width as usize) {
                    f.buffer_mut()[(staff.x + x as u16, staff.y + y as u16)]
                        .set_char(ch)
                        .set_fg(Color::Rgb(c[0], c[1], c[2]));
                }
            }
        }
        if self.mode == Mode::Kitty {
            // 图片在文字层下面，这一片必须用默认背景才能透出来
            f.buffer_mut().set_style(staff, Style::reset());
            f.buffer_mut().set_style(fall, Style::reset());
        }

        let (kb, scene, extra) = match &self.screen {
            Screen::Play(p) => {
                let kb = Keyboard::fit(fall.width, p.range.0, p.range.1);
                let extra = p.window.to_bits() ^ u64::from(p.mute[0]) ^ u64::from(p.mute[1]) << 1;
                let scene = keys::falling(&kb, &p.score, &p.secs, &p.bars, p.pos, p.window, p.mute);
                (kb, scene, extra)
            }
            Screen::Free(x) => {
                let kb = Keyboard::fit(fall.width, x.base, (x.base + 31).min(108));
                let scene = keys::rising(&kb, &x.notes, now, 4.0);
                (kb, scene, u64::from(x.base))
            }
            Screen::Library => return,
        };
        if self.mode == Mode::Kitty {
            let key = (still, fall, extra);
            if self.fall_key != Some(key) {
                // 半分辨率配抗锯齿已经足够平滑，传输量只有四分之一
                let (w, h) = (
                    u32::from(fall.width) * u32::from(cell_px.0) / 2,
                    u32::from(fall.height) * u32::from(cell_px.1) / 2,
                );
                self.fall = scene.image(&kb, fall.width, w, h).map(|p| (p, fall));
                self.fall_key = Some(key);
            }
        } else {
            scene.cells(f.buffer_mut(), fall, &kb);
        }

        let buf = f.buffer_mut();
        let live = |m: u8| self.down.contains_key(&m).then_some(LIVE);
        match &self.screen {
            Screen::Play(p) => {
                let mut on: HashMap<u8, keys::Rgb> = HashMap::new();
                for (n, s) in p.score.play.iter().zip(&p.secs) {
                    if s.0 <= p.pos
                        && p.pos < s.1 - 0.02
                        && !p.mute[n.hand as usize & 1]
                        && (p.playing || p.pos > 0.0)
                    {
                        on.insert(n.midi, HANDS[n.hand as usize & 1]);
                    }
                }
                keys::piano(
                    buf,
                    piano,
                    &kb,
                    &|m| live(m).or_else(|| on.get(&m).copied()),
                    &|_| None,
                );

                let m = p.measure();
                let tick = p.tm.tick(p.pos);
                let mut t = vec![
                    Span::styled(
                        format!(" {} ", p.title),
                        Style::new().fg(Color::White).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        t!(
                            " Measure {}/{}  ♩={:.0}  Speed {:.0}%  Volume {}%",
                            " 小节 {}/{}  ♩={:.0}  速度 {:.0}%  音量 {}%",
                            m + 1,
                            p.score.measures.len(),
                            p.tm.bpm_at(tick) * p.speed,
                            p.speed * 100.0,
                            self.volume
                        ),
                        Style::new().fg(DIM),
                    ),
                ];
                for (h, name) in [tr("Right", "右手"), tr("Left", "左手")].iter().enumerate() {
                    let c = HANDS[h];
                    t.push(if p.mute[h] {
                        Span::styled(
                            t!("  {name} muted", "  {name}静音"),
                            Style::new().fg(DIM).add_modifier(Modifier::CROSSED_OUT),
                        )
                    } else {
                        Span::styled(
                            format!("  {name}"),
                            Style::new().fg(Color::Rgb(c[0], c[1], c[2])),
                        )
                    });
                }
                if self.metro {
                    t.push(Span::styled(
                        tr("  Metronome", "  节拍器"),
                        Style::new().fg(ACCENT),
                    ));
                }
                if let Some((a, b)) = p.looped {
                    t.push(Span::styled(
                        t!("  Loop {}–{}", "  循环 {}–{}", mmss(a), mmss(b)),
                        Style::new().fg(ACCENT),
                    ));
                } else if p.loop_a.is_some() {
                    t.push(Span::styled(
                        tr(
                            "  Loop start set; press l again to set the end",
                            "  循环起点已定，再按 l 定终点",
                        ),
                        Style::new().fg(ACCENT),
                    ));
                }
                Line::from(t).render(head, buf);

                // 进度条
                let label = format!(
                    " {} {} / {} ",
                    if p.playing { "▶" } else { "⏸" },
                    mmss(p.pos),
                    mmss(p.end)
                );
                let lw = unicode_width::UnicodeWidthStr::width(label.as_str()) as u16;
                buf.set_string(foot.x, foot.y, &label, Style::new().fg(FG));
                let bw = foot.width.saturating_sub(lw + 1);
                let done = (p.pos / p.end.max(0.001) * f64::from(bw)) as u16;
                for i in 0..bw {
                    let t = f64::from(i) / f64::from(bw) * p.end;
                    let inside = p.looped.is_some_and(|(a, b)| t >= a && t < b);
                    let c = if i < done {
                        ACCENT
                    } else if inside {
                        Color::Rgb(90, 110, 140)
                    } else {
                        Color::Rgb(52, 58, 72)
                    };
                    buf[(foot.x + lw + i, foot.y)].set_char('━').set_fg(c);
                }
                hint(
                    buf,
                    Rect {
                        y: foot.y + 1,
                        height: 1,
                        ..foot
                    },
                    &[
                        (tr("Space", "空格"), tr("Play", "播放")),
                        ("←→", tr("Measure", "小节")),
                        ("↑↓", tr("Speed", "速度")),
                        ("1/2", tr("Mute R/L", "右/左手静音")),
                        ("l", tr("Loop", "循环")),
                        ("m", tr("Metronome", "节拍器")),
                        ("[ ]", tr("Zoom", "瀑布缩放")),
                        ("-=", tr("Volume", "音量")),
                        ("g", tr("Image", "画质")),
                        ("Esc", tr("Back", "返回")),
                    ],
                );
            }
            Screen::Free(x) => {
                let base = i32::from(x.base);
                keys::piano(
                    buf,
                    piano,
                    &kb,
                    &|m| live(m).map(|_| HANDS[(m < 60) as usize]),
                    &|m| keys::typing_label(i32::from(m) - base),
                );
                let mut t = vec![
                    Span::styled(
                        tr(" Free play ", " 自由演奏 "),
                        Style::new().fg(Color::White).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        t!(
                            " Octave C{}  Volume {}%",
                            " 键盘八度 C{}  音量 {}%",
                            x.base / 12 - 1,
                            self.volume
                        ),
                        Style::new().fg(DIM),
                    ),
                ];
                if x.sustain {
                    t.push(Span::styled(
                        tr("  Sustain", "  延音踏板"),
                        Style::new().fg(ACCENT),
                    ));
                }
                t.push(Span::styled(
                    t!(
                        "  Metronome {} {:.0}",
                        "  节拍器 {} {:.0}",
                        if x.metro {
                            tr("on", "开")
                        } else {
                            tr("off", "关")
                        },
                        x.bpm
                    ),
                    Style::new().fg(if x.metro { ACCENT } else { DIM }),
                ));
                let dev = if self.devices.is_empty() {
                    tr("No MIDI keyboard", "未连接 MIDI 键盘").into()
                } else {
                    self.devices.join(tr(", ", "、"))
                };
                t.push(Span::styled(
                    format!("  {dev}"),
                    Style::new().fg(if self.devices.is_empty() {
                        DIM
                    } else {
                        Color::Rgb(140, 226, 130)
                    }),
                ));
                Line::from(t).render(head, buf);
                hint(
                    buf,
                    Rect { height: 1, ..foot },
                    &[
                        (tr("Z–/ Q–]", "Z–/ 与 Q–]"), tr("Play", "弹奏")),
                        ("←→", tr("Octave", "换八度")),
                        (tr("Space", "空格"), tr("Sustain", "延音")),
                        ("Tab", tr("Metronome", "节拍器")),
                        ("PgUp/PgDn", tr("Tempo", "拍速")),
                        ("↑↓", tr("Volume", "音量")),
                        (tr("Bksp", "退格"), tr("Clear", "清空")),
                        ("Esc", tr("Back", "返回")),
                    ],
                );
                let tip = if self.claims_release || self.releases {
                    tr(
                        " Use an English input method while playing",
                        " 弹奏前请切换到英文输入法",
                    )
                } else {
                    tr(
                        " Use an English input method while playing. This terminal does not report key releases, so held notes rely on key repeat",
                        " 弹奏前请切换到英文输入法；此终端不上报松键，长音以自动重复判断",
                    )
                };
                buf.set_string(foot.x, foot.y + 1, tip, Style::new().fg(DIM));
            }
            Screen::Library => {}
        }
    }

    /// 在 ratatui 刷新文字之后，补上谱面图片。
    pub fn after_draw(&mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        if let (Some(pm), Some((_, area, true))) = (&self.staff, self.staff_key) {
            self.kitty[0].show(out, pm, area)?;
        } else if self.staff_key.is_none_or(|k| !k.2) {
            self.kitty[0].clear(out)?;
        }
        if let Some((pm, area)) = &self.fall {
            self.kitty[1].show(out, pm, *area)?;
        } else if self.fall_key.is_none() {
            self.kitty[1].clear(out)?;
        }
        Ok(())
    }

    /// 是否需要高帧率刷新。
    pub fn busy(&self) -> bool {
        match &self.screen {
            Screen::Library => false,
            Screen::Play(p) => p.playing || !self.down.is_empty(),
            Screen::Free(_) => true,
        }
    }
}

fn hint(buf: &mut Buffer, r: Rect, items: &[(&str, &str)]) {
    let mut v = vec![Span::raw(" ")];
    for (k, d) in items {
        v.push(Span::styled(*k, Style::new().fg(ACCENT)));
        v.push(Span::styled(format!(" {d}  "), Style::new().fg(DIM)));
    }
    Line::from(v).render(Rect { height: 1, ..r }, buf);
}
