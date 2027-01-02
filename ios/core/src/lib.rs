//! Staveflow 引擎的 C 接口，供 iPad 应用调用。约定（线程、内存、时间）见 include/staveflow_core.h。
//!
//! 每个入口都包在 guard 里：引擎里的 panic 只会变成默认返回值，不会越过边界。
#![allow(clippy::missing_safety_doc)] // 指针约定统一写在头文件里

mod clock;
mod ffi;
mod player;

pub use clock::{Clock, Rec, SLICE};
pub use ffi::*;

use player::{Link, Player, keyboard};
use staveflow::{
    audio::{self, Cmd, Engine, Shared},
    engrave::{self, LiveNote},
    keys, lang,
    library::Library,
    midi_in::{self, MidiMsg},
    reader::{self, Reader},
};
#[cfg(feature = "native")]
use staveflow::{official::Official, sounds::Sounds};
use std::collections::HashMap;
use std::ffi::{CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
#[cfg(feature = "native")]
use {
    staveflow::t,
    std::ffi::CStr,
    std::path::{Path, PathBuf},
};

fn guard<R>(default: R, f: impl FnOnce() -> R) -> R {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(default)
}

fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

#[cfg(feature = "native")]
unsafe fn text<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(p) }.to_str().ok()
}

unsafe fn put<T>(p: *mut T, v: T) {
    if !p.is_null() {
        unsafe { p.write(v) }
    }
}

#[cfg(feature = "native")]
unsafe fn fail(error: *mut *mut c_char, why: &str) {
    unsafe { put(error, cstring(why).into_raw()) }
}

#[cfg(feature = "native")]
fn panicked() -> String {
    t!("Internal error", "内部错误")
}

#[derive(Default)]
struct Free {
    notes: Vec<LiveNote>,
    base: u8,
    bpm: f64,
    metro: bool,
    sustain: bool,
}

enum Screen {
    Library,
    Play(Box<Player>),
    Free(Free),
}

pub struct SFApp {
    lib: Library,
    /// 曲名、作曲，供 C 端借用
    names: Vec<(CString, CString)>,
    folders: Vec<CString>,
    screen: Screen,
    link: Link,
    midi: Receiver<MidiMsg>,
    /// 用户按着的键及次数
    down: HashMap<u8, u32>,
    volume: i32,
    metro: bool,
    /// 全屏读谱时跟着用户弹的走
    listen: bool,
    header: Vec<SFPrim>,
    places: Vec<SFPlace>,
    slips: Vec<SFPrim>,
    live: Vec<SFPrim>,
    rising: Vec<SFBlock>,
    #[cfg(feature = "native")]
    sound: Option<sounds::State>,
    #[cfg(feature = "native")]
    official: Browsing,
}

pub struct SFRender {
    engine: Engine,
    shared: Arc<Shared>,
    clock: Arc<Clock>,
    sr: f64,
    buf: [f32; SLICE * 2],
    /// 引擎出过错；之后一直静音
    dead: bool,
}

pub struct SFMidi {
    audio: Sender<Cmd>,
    ui: Sender<MidiMsg>,
}

/// 界面之外的几端：音频线程取命令、写时钟，MIDI 线程送音符。
pub struct Ends {
    pub commands: Receiver<Cmd>,
    pub clock: Arc<Clock>,
    pub midi: SFMidi,
}

impl SFApp {
    pub fn new(lib: Library) -> (SFApp, Ends) {
        let (tx, commands) = channel();
        let (ui, midi) = channel();
        let clock = Arc::<Clock>::default();
        let ends = Ends {
            commands,
            clock: clock.clone(),
            midi: SFMidi {
                audio: tx.clone(),
                ui,
            },
        };
        let mut a = SFApp {
            lib,
            names: vec![],
            folders: vec![],
            screen: Screen::Library,
            link: Link { tx, clock },
            midi,
            down: HashMap::new(),
            volume: 80,
            metro: false,
            listen: false,
            header: vec![],
            places: vec![],
            slips: vec![],
            live: vec![],
            rising: vec![],
            #[cfg(feature = "native")]
            sound: None,
            #[cfg(feature = "native")]
            official: Default::default(),
        };
        a.rename();
        (a, ends)
    }

    pub fn library(&self) -> &Library {
        &self.lib
    }

    pub fn edit_library<R>(&mut self, f: impl FnOnce(&mut Library) -> R) -> R {
        let r = f(&mut self.lib);
        self.rename();
        r
    }

    fn rename(&mut self) {
        self.names = self
            .lib
            .items
            .iter()
            .map(|i| (cstring(&i.title), cstring(&i.composer)))
            .collect();
        self.folders = self.lib.folders().iter().map(|f| cstring(f)).collect();
    }

    /// 换了音色后在曲库里试听一小段；正在演奏时不打扰。
    pub fn preview(&mut self) {
        if matches!(self.screen, Screen::Library) {
            let (ev, end) = audio::preview();
            self.link.send(Cmd::Load(ev, end));
            self.link.send(Cmd::Speed(1.0));
            self.link.send(Cmd::Play(true));
        }
    }

    fn note_on(&mut self, m: u8, now: f64) {
        *self.down.entry(m).or_default() += 1;
        match &mut self.screen {
            Screen::Free(f) => {
                f.end(|n| n.midi == m, now);
                f.notes.push(LiveNote {
                    midi: m,
                    on: now,
                    off: None,
                });
            }
            Screen::Play(p) if self.listen => p.hear(m, now),
            _ => {}
        }
    }

    /// 返回这个键是否已经完全松开。
    fn note_off(&mut self, m: u8, now: f64) -> bool {
        if let Some(c) = self.down.get_mut(&m) {
            *c -= 1;
            if *c > 0 {
                return false;
            }
            self.down.remove(&m);
        }
        if let Screen::Free(f) = &mut self.screen {
            f.end(|n| n.midi == m, now);
        }
        true
    }

    fn release_all(&mut self, now: f64) {
        self.link.send(Cmd::LiveQuiet);
        self.down.clear();
        if let Screen::Free(f) = &mut self.screen {
            f.sustain = false;
            f.end(|_| true, now);
        }
    }

    fn close(&mut self) {
        self.link.send(Cmd::Play(false));
        self.link.send(Cmd::FreeMetronome(None));
        self.link.send(Cmd::LiveQuiet);
        self.down.clear();
        self.screen = Screen::Library;
    }

    fn update(&mut self, host: f64, latency: f64) {
        while let Ok(m) = self.midi.try_recv() {
            match m {
                MidiMsg::On(k, _) => self.note_on(k, host),
                MidiMsg::Off(k) => {
                    self.note_off(k, host);
                }
                MidiMsg::Pedal(d) => {
                    if let Screen::Free(f) = &mut self.screen {
                        f.sustain = d;
                    }
                }
                MidiMsg::Devices(_) => {}
            }
        }
        match &mut self.screen {
            Screen::Play(p) => p.update(host, latency),
            Screen::Free(f) => f.notes.retain(|n| n.off.is_none_or(|o| host - o < 40.0)),
            Screen::Library => {}
        }
    }
}

impl Free {
    fn end(&mut self, which: impl Fn(&LiveNote) -> bool, now: f64) {
        for n in self
            .notes
            .iter_mut()
            .filter(|n| n.off.is_none() && which(n))
        {
            n.off = Some(now.max(n.on));
        }
    }
}

// ---------- 创建与释放 ----------

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_app_new(
    home: *const c_char,
    sample_rate: u32,
    render: *mut *mut SFRender,
    midi: *mut *mut SFMidi,
    error: *mut *mut c_char,
) -> *mut SFApp {
    let r = guard(Err(panicked()), || {
        let home = unsafe { text(home) }
            .map(PathBuf::from)
            .ok_or_else(|| t!("No data folder", "没有数据目录"))?;
        let make = || -> anyhow::Result<_> {
            let sounds_home = home.clone();
            let official = Official::open(&home);
            let lib = Library::open(Some(home))?;
            let mut list = Sounds::open(&sounds_home);
            let (voice, problem) = list.start(sample_rate)?;
            let (mut a, ends) = SFApp::new(lib);
            a.sound = Some(sounds::State::new(list, problem));
            a.official = Browsing::new(official);
            let shared = Arc::<Shared>::default();
            let engine = Engine::new(voice, sample_rate, ends.commands, shared.clone());
            let r = SFRender::new(engine, shared, ends.clock, sample_rate);
            Ok((a, r, ends.midi))
        };
        make().map_err(|e| format!("{e:#}"))
    });
    match r {
        Ok((a, r, m)) => unsafe {
            put(render, Box::into_raw(Box::new(r)));
            put(midi, Box::into_raw(Box::new(m)));
            Box::into_raw(Box::new(a))
        },
        Err(e) => {
            unsafe {
                put(render, std::ptr::null_mut());
                put(midi, std::ptr::null_mut());
                fail(error, &e);
            }
            std::ptr::null_mut()
        }
    }
}

unsafe fn free<T>(p: *mut T) {
    if !p.is_null() {
        guard((), || drop(unsafe { Box::from_raw(p) }));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_app_free(app: *mut SFApp) {
    unsafe { free(app) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_render_free(render: *mut SFRender) {
    unsafe { free(render) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_midi_free(midi: *mut SFMidi) {
    unsafe { free(midi) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

// ---------- 语言与静态数据 ----------

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_language_load(home: *const c_char) -> i32 {
    guard(-1, || {
        let Some(h) = (unsafe { text(home) }) else {
            return -1;
        };
        if !Path::new(h).join("language").is_file() {
            return -1;
        }
        lang::load(Path::new(h));
        i32::from(lang::is_zh())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn sf_language_set(chinese: bool) {
    lang::set(if chinese { "zh" } else { "en" });
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_language_save(home: *const c_char) -> bool {
    guard(false, || {
        unsafe { text(home) }.is_some_and(|h| lang::save(Path::new(h)).is_ok())
    })
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_font_data(length: *mut usize) -> *const u8 {
    static FONT: &[u8] = include_bytes!("../../../assets/font/Bravura.otf");
    unsafe { put(length, FONT.len()) };
    FONT.as_ptr()
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_text_font_data(length: *mut usize) -> *const u8 {
    static FONT: &[u8] = include_bytes!("../../../assets/font/Edwin-Italic.otf");
    unsafe { put(length, FONT.len()) };
    FONT.as_ptr()
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_bold_font_data(length: *mut usize) -> *const u8 {
    static FONT: &[u8] = include_bytes!("../../../assets/font/Edwin-Bold.otf");
    unsafe { put(length, FONT.len()) };
    FONT.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_key_span(
    midi: u8,
    x: *mut f32,
    width: *mut f32,
    black: *mut bool,
) -> bool {
    guard(false, || {
        let Some((a, w)) = keyboard().span(midi) else {
            return false;
        };
        unsafe {
            put(x, a as f32);
            put(width, w as f32);
            put(black, keys::is_black(midi));
        }
        true
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn sf_typing_offset(character: u32) -> i32 {
    char::from_u32(character)
        .and_then(keys::typing_offset)
        .map_or(-1, i32::from)
}

#[unsafe(no_mangle)]
pub extern "C" fn sf_typing_label(offset: i32) -> u32 {
    keys::typing_label(offset).map_or(0, u32::from)
}

// ---------- 曲库 ----------

/// 取出句柄并执行；空指针或 panic 时返回 default。
macro_rules! with {
    ($app:ident, $body:expr) => {
        guard((), || {
            if let Some($app) = unsafe { $app.as_mut() } {
                $body
            }
        })
    };
    ($app:ident, $default:expr, $body:expr) => {
        guard($default, || {
            let Some($app) = (unsafe { $app.as_mut() }) else {
                return $default;
            };
            $body
        })
    };
}
macro_rules! view {
    ($app:ident, $body:expr) => {
        guard((), || {
            if let Some($app) = unsafe { $app.as_ref() } {
                $body
            }
        })
    };
    ($app:ident, $default:expr, $body:expr) => {
        guard($default, || {
            let Some($app) = (unsafe { $app.as_ref() }) else {
                return $default;
            };
            $body
        })
    };
}

#[cfg(feature = "native")]
mod official;
#[cfg(feature = "native")]
mod sounds;
#[cfg(feature = "native")]
pub use official::*;
#[cfg(feature = "native")]
pub use sounds::*;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_count(app: *const SFApp) -> usize {
    view!(app, 0, app.lib.items.len())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_item(app: *mut SFApp, index: usize, out: *mut SFItem) -> bool {
    with!(app, false, {
        let (Some(it), Some(n)) = (app.lib.items.get(index), app.names.get(index)) else {
            return false;
        };
        let folder = app
            .lib
            .folders()
            .iter()
            .position(|f| Some(f) == it.folder.as_ref());
        unsafe {
            put(
                out,
                SFItem {
                    title: n.0.as_ptr(),
                    composer: n.1.as_ptr(),
                    level: it.level.unwrap_or(0),
                    imported: it.path.is_some(),
                    seconds: it.secs,
                    folder: folder.map_or(-1, |i| i as i32),
                },
            )
        };
        true
    })
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_import(
    app: *mut SFApp,
    path: *const c_char,
    is_new: *mut bool,
    error: *mut *mut c_char,
) -> i64 {
    let r = guard(Err(panicked()), || {
        let (Some(app), Some(p)) = (unsafe { app.as_mut() }, unsafe { text(path) }) else {
            return Err(t!("No file", "没有文件"));
        };
        let r = app.lib.import(Path::new(p)).map_err(|e| format!("{e:#}"))?;
        app.rename();
        Ok(r)
    });
    match r {
        Ok((i, new)) => {
            unsafe { put(is_new, new) };
            i as i64
        }
        Err(e) => {
            unsafe { fail(error, &e) };
            -1
        }
    }
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_remove(
    app: *mut SFApp,
    index: usize,
    error: *mut *mut c_char,
) -> bool {
    unsafe { edit(app, error, |l| l.remove(index)) }.is_some()
}

/// 改动曲库；失败时写好原因，返回 None。
#[cfg(feature = "native")]
unsafe fn edit<R>(
    app: *mut SFApp,
    error: *mut *mut c_char,
    f: impl FnOnce(&mut Library) -> anyhow::Result<R>,
) -> Option<R> {
    let r = guard(Err(panicked()), || match unsafe { app.as_mut() } {
        Some(app) => app.edit_library(f).map_err(|e| format!("{e:#}")),
        None => Err(String::new()),
    });
    r.map_err(|e| unsafe { fail(error, &e) }).ok()
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_edit(
    app: *mut SFApp,
    index: usize,
    title: *const c_char,
    composer: *const c_char,
    level: u8,
    folder: *const c_char,
    error: *mut *mut c_char,
) -> bool {
    let [title, composer, folder] = [title, composer, folder].map(|p| unsafe { text(p) });
    let (title, composer) = (title.unwrap_or(""), composer.unwrap_or(""));
    unsafe {
        edit(app, error, |l| {
            l.edit(index, title, composer, level, folder)
        })
    }
    .is_some()
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_matches(
    app: *const SFApp,
    index: usize,
    query: *const c_char,
) -> bool {
    let query = unsafe { text(query) }.unwrap_or("");
    view!(app, false, app.lib.matches(index, query))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_hidden(app: *const SFApp) -> usize {
    view!(app, 0, app.lib.hidden())
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_restore(app: *mut SFApp, error: *mut *mut c_char) -> bool {
    unsafe { edit(app, error, |l| l.restore_builtins()) }.is_some()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_folder_count(app: *const SFApp) -> usize {
    view!(app, 0, app.folders.len())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_folder_name(app: *const SFApp, index: usize) -> *const c_char {
    view!(app, std::ptr::null(), {
        app.folders
            .get(index)
            .map_or(std::ptr::null(), |f| f.as_ptr())
    })
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_folder_add(
    app: *mut SFApp,
    name: *const c_char,
    error: *mut *mut c_char,
) -> i64 {
    let name = unsafe { text(name) }.unwrap_or("");
    unsafe { edit(app, error, |l| l.add_folder(name)) }.map_or(-1, |i| i as i64)
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_folder_rename(
    app: *mut SFApp,
    index: usize,
    name: *const c_char,
    error: *mut *mut c_char,
) -> i64 {
    let name = unsafe { text(name) }.unwrap_or("");
    unsafe { edit(app, error, |l| l.rename_folder(index, name)) }.map_or(-1, |i| i as i64)
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_folder_remove(
    app: *mut SFApp,
    index: usize,
    error: *mut *mut c_char,
) -> bool {
    unsafe { edit(app, error, |l| l.remove_folder(index)) }.is_some()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_library_broken(app: *const SFApp) -> *mut c_char {
    view!(app, std::ptr::null_mut(), {
        if app.lib.broken.is_empty() {
            return std::ptr::null_mut();
        }
        cstring(&app.lib.broken.join(lang::tr(", ", "、"))).into_raw()
    })
}

// ---------- 画面切换与每帧推进 ----------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_open(app: *mut SFApp, index: usize) -> bool {
    with!(app, false, {
        let Some(score) = app.lib.items.get(index).map(|i| i.score.clone()) else {
            return false;
        };
        if score.measures.is_empty() {
            return false;
        }
        app.close();
        app.screen = Screen::Play(Box::new(Player::new(score, app.link.clone(), app.metro)));
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_open_free_play(app: *mut SFApp) {
    with!(app, {
        app.close();
        app.screen = Screen::Free(Free {
            base: 48,
            bpm: 90.0,
            ..Default::default()
        });
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_close(app: *mut SFApp) {
    with!(app, app.close())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_update(app: *mut SFApp, host: f64, latency: f64) {
    with!(app, app.update(host, latency))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_keys(app: *const SFApp, out: *mut u8) {
    let v = view!(app, [0u8; 128], {
        let mut v = [0u8; 128];
        if let Screen::Play(p) = &app.screen {
            p.sounding(&mut v);
        }
        let free = matches!(app.screen, Screen::Free(_));
        for &m in app.down.keys() {
            v[m as usize & 127] = if free { 1 + u8::from(m < 60) } else { 3 };
        }
        v
    });
    if !out.is_null() {
        unsafe { out.copy_from_nonoverlapping(v.as_ptr(), 128) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_busy(app: *const SFApp) -> bool {
    view!(
        app,
        false,
        match &app.screen {
            Screen::Library => false,
            Screen::Play(p) => {
                p.playing
                    || !app.down.is_empty()
                    || p.reading.as_ref().is_some_and(|r| r.reader.busy())
            }
            Screen::Free(f) => !f.notes.is_empty(),
        }
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_set_volume(app: *mut SFApp, percent: i32) {
    with!(app, {
        app.volume = percent.clamp(0, 150);
        app.link.send(Cmd::Volume(app.volume as f32 / 100.0));
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_volume(app: *const SFApp) -> i32 {
    view!(app, 0, app.volume)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_press(app: *mut SFApp, midi: u8, velocity: u8, host: f64) {
    with!(app, {
        let m = midi.min(127);
        app.link.send(Cmd::LiveOn(m, velocity.clamp(1, 127)));
        app.note_on(m, host);
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_release(app: *mut SFApp, midi: u8, host: f64) {
    with!(app, {
        let m = midi.min(127);
        // 同一个音可能还被另一只手指或键盘按着
        if app.note_off(m, host) {
            app.link.send(Cmd::LiveOff(m));
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_release_all(app: *mut SFApp, host: f64) {
    with!(app, app.release_all(host))
}

// ---------- 读谱演奏 ----------

macro_rules! player {
    ($app:ident, $p:ident, $body:expr) => {
        with!($app, {
            if let Screen::Play($p) = &mut $app.screen {
                $body
            }
        })
    };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_play_state(app: *const SFApp, out: *mut SFPlayState) -> bool {
    view!(app, false, {
        let Screen::Play(p) = &app.screen else {
            return false;
        };
        let tick = p.tm.tick(p.pos);
        let (a, b) = p.looped.unwrap_or((p.loop_a.unwrap_or(0.0), 0.0));
        let s = SFPlayState {
            pos: p.pos,
            end: p.end,
            tick,
            scroll_x: p.eng.x_at(tick),
            measure: p.measure() as u32,
            measure_count: p.score.measures.len() as u32,
            bpm: p.tm.bpm_at(tick) * p.speed,
            speed: p.speed,
            window: p.window,
            loop_start: a,
            loop_end: b,
            playing: p.playing,
            metronome: app.metro,
            mute_right: p.mute[0],
            mute_left: p.mute[1],
            loop_: if p.looped.is_some() {
                2
            } else {
                u8::from(p.loop_a.is_some())
            },
        };
        unsafe { put(out, s) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_geometry(app: *const SFApp, out: *mut SFGeometry) -> bool {
    view!(app, false, {
        let Screen::Play(p) = &app.screen else {
            return false;
        };
        let g = SFGeometry {
            prims: p.prims.as_ptr(),
            prim_count: p.prims.len(),
            max_width: p.max_width,
            bass_y: p.eng.bass_y,
            top: p.eng.top,
            bottom: p.eng.bottom,
            blocks: p.blocks.as_ptr(),
            block_count: p.blocks.len(),
            white_count: p.whites,
            max_seconds: p.max_seconds,
            bars: p.bars.as_ptr(),
            bar_count: p.bars.len(),
            low_key: p.range.0,
            high_key: p.range.1,
        };
        unsafe { put(out, g) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_header(
    app: *mut SFApp,
    measure: u32,
    count: *mut usize,
    width: *mut f32,
) -> *const SFPrim {
    with!(app, std::ptr::null(), {
        let Screen::Play(p) = &app.screen else {
            return std::ptr::null();
        };
        let m = (measure as usize).min(p.score.measures.len() - 1);
        let (w, v) = p.eng.header(m);
        app.header = v.iter().map(SFPrim::from).collect();
        unsafe {
            put(count, app.header.len());
            put(width, w);
        }
        app.header.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_play(app: *mut SFApp, playing: bool) {
    player!(app, p, p.play(playing))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_seek(app: *mut SFApp, seconds: f64) {
    player!(app, p, p.seek(seconds))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_seek_measure(app: *mut SFApp, measure: i64) {
    player!(app, p, p.seek_measure(measure))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_step_measure(app: *mut SFApp, delta: i32) {
    player!(app, p, p.step(delta))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_scrub_begin(app: *mut SFApp) {
    player!(app, p, p.scrub_begin())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_scrub_to(app: *mut SFApp, seconds: f64) {
    player!(app, p, p.seek(seconds))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_scrub_to_x(app: *mut SFApp, scroll_x: f32) {
    player!(app, p, {
        let t = p.tm.sec(p.eng.tick_at(scroll_x));
        p.seek(t);
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_scrub_end(app: *mut SFApp) {
    player!(app, p, p.scrub_end())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_set_speed(app: *mut SFApp, speed: f64) {
    player!(app, p, {
        if speed.is_finite() {
            p.set_speed(speed);
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_set_window(app: *mut SFApp, seconds: f64) {
    player!(app, p, {
        if seconds.is_finite() {
            p.window = seconds.clamp(1.0, 12.0);
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_set_mute(app: *mut SFApp, left_hand: bool, mute: bool) {
    player!(app, p, p.set_mute(left_hand as usize, mute))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_toggle_loop(app: *mut SFApp) {
    player!(app, p, p.toggle_loop())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_set_metronome(app: *mut SFApp, on: bool) {
    with!(app, {
        app.metro = on;
        app.link.send(Cmd::Metronome(on));
    })
}

// ---------- 全屏读谱 ----------

macro_rules! reading {
    ($app:ident, $r:ident, $body:expr) => {
        player!($app, p, {
            if let Some($r) = p.reading.as_mut().map(|r| &mut r.reader) {
                $body
            }
        })
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn sf_read_space(width: f32) -> f32 {
    reader::default_space(width)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_layout(
    app: *mut SFApp,
    width: f32,
    height: f32,
    space: f32,
    paged: bool,
) -> f32 {
    with!(app, 0.0, {
        let Screen::Play(p) = &mut app.screen else {
            return 0.0;
        };
        if !(width >= 1.0 && height >= 1.0 && space > 0.0) {
            return 0.0;
        }
        p.read((width, height), space, paged)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_close(app: *mut SFApp) {
    player!(app, p, {
        p.reading = None;
        p.deafen();
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_listen(app: *mut SFApp, on: bool) {
    with!(app, {
        app.listen = on;
        if let (false, Screen::Play(p)) = (on, &mut app.screen) {
            p.deafen();
            if let Some(r) = &mut p.reading {
                r.reader.slips.clear();
            }
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sheet(app: *const SFApp, out: *mut SFSheet) -> bool {
    view!(app, false, {
        let Screen::Play(p) = &app.screen else {
            return false;
        };
        let Some(r) = &p.reading else {
            return false;
        };
        let s = SFSheet {
            prims: r.prims.as_ptr(),
            prim_count: r.prims.len(),
            systems: r.systems.as_ptr(),
            system_count: r.systems.len(),
        };
        unsafe { put(out, s) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_reading(app: *mut SFApp, out: *mut SFReading) -> bool {
    with!(app, false, {
        let Screen::Play(p) = &app.screen else {
            return false;
        };
        let Some(r) = p.reading.as_ref().map(|r| &r.reader) else {
            return false;
        };
        app.places = r
            .places()
            .iter()
            .map(|p| SFPlace {
                system: p.system as u32,
                x: p.x,
                y: p.y,
            })
            .collect();
        app.slips = r.slip_prims().iter().map(SFPrim::from).collect();
        let ahead = r.ahead();
        let [left, above, right, below] = ahead.unwrap_or_default();
        let cursor = r.cursor();
        let (x, top, bottom) = cursor.unwrap_or_default();
        let s = SFReading {
            places: app.places.as_ptr(),
            place_count: app.places.len(),
            cursor_x: x,
            cursor_top: top,
            cursor_bottom: bottom,
            page: r.page() as u32,
            page_count: r.page_count() as u32,
            cursor: cursor.is_some(),
            following: r.following,
            paged: r.paged,
            ahead: ahead.is_some(),
            ahead_left: left,
            ahead_top: above,
            ahead_right: right,
            ahead_bottom: below,
            slips: app.slips.as_ptr(),
            slip_count: app.slips.len(),
        };
        unsafe { put(out, s) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_paged(app: *mut SFApp, paged: bool) {
    reading!(app, r, r.set_paged(paged))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_turn(app: *mut SFApp, delta: i32, line: bool) {
    reading!(app, r, r.turn(delta, line))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_drag(app: *mut SFApp, dy: f32) {
    reading!(app, r, r.drag(finite(dy)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_release(app: *mut SFApp, speed: f32) {
    reading!(app, r, r.release(finite(speed)))
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_follow(app: *mut SFApp) {
    reading!(app, r, Reader::follow(r))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_read_tap(app: *mut SFApp, x: f32, y: f32) -> bool {
    with!(app, false, {
        let Screen::Play(p) = &mut app.screen else {
            return false;
        };
        let at = p.reading.as_ref().and_then(|r| r.reader.tick_at(x, y));
        let Some(tick) = at else {
            return false;
        };
        let t = p.tm.sec(tick);
        p.seek(t);
        true
    })
}

// ---------- 自由演奏 ----------

macro_rules! free_play {
    ($app:ident, $f:ident, $body:expr) => {
        with!($app, {
            if let Screen::Free($f) = &mut $app.screen {
                $body
            }
        })
    };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_free_state(app: *const SFApp, out: *mut SFFreeState) -> bool {
    view!(app, false, {
        let Screen::Free(f) = &app.screen else {
            return false;
        };
        let s = SFFreeState {
            base: f.base,
            bpm: f.bpm,
            metronome: f.metro,
            sustain: f.sustain,
            note_count: f.notes.len(),
        };
        unsafe { put(out, s) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_live_geometry(
    app: *mut SFApp,
    host: f64,
    staff_seconds: f64,
    fall_seconds: f64,
    out: *mut SFLiveGeometry,
) -> bool {
    with!(app, false, {
        let Screen::Free(f) = &app.screen else {
            return false;
        };
        let within = |s: f64| {
            f.notes
                .iter()
                .filter(move |n| n.off.is_none_or(|o| host - o < s))
                .copied()
        };
        let (top, bottom) = engrave::live_bounds(&f.notes);
        let staff: Vec<LiveNote> = within(staff_seconds).collect();
        app.live.clear();
        app.live
            .extend(engrave::live_prims(&staff, host).iter().map(SFPrim::from));
        let kb = keyboard();
        app.rising.clear();
        app.rising.extend(within(fall_seconds).filter_map(|n| {
            let mut b = SFBlock::key(&kb, n.midi)?;
            b.start = (host - n.on).max(0.0) as f32;
            b.end = n.off.map_or(0.0, |o| (host - o).max(0.0)) as f32;
            b.left_hand = u32::from(n.midi < 60);
            Some(b)
        }));
        app.rising.sort_by_key(|b| b.black);
        let g = SFLiveGeometry {
            prims: app.live.as_ptr(),
            prim_count: app.live.len(),
            blocks: app.rising.as_ptr(),
            block_count: app.rising.len(),
            bass_y: engrave::LIVE_BASS_Y,
            top,
            bottom,
        };
        unsafe { put(out, g) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_free_octave(app: *mut SFApp, delta: i32) {
    free_play!(app, f, {
        f.base = (i32::from(f.base) + delta.clamp(-8, 8) * 12).clamp(24, 84) as u8;
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_free_sustain(app: *mut SFApp, on: bool) {
    with!(app, {
        if let Screen::Free(f) = &mut app.screen {
            f.sustain = on;
            app.link.send(Cmd::LivePedal(on));
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_free_metronome(app: *mut SFApp, on: bool, bpm: f64) {
    with!(app, {
        if let Screen::Free(f) = &mut app.screen {
            f.metro = on;
            if bpm.is_finite() {
                f.bpm = bpm.clamp(30.0, 240.0);
            }
            app.link.send(Cmd::FreeMetronome(on.then_some(f.bpm)));
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_free_clear(app: *mut SFApp) {
    free_play!(app, f, f.notes.retain(|n| n.off.is_none()))
}

// ---------- 音频线程 ----------

impl SFRender {
    /// shared 必须是建立 engine 时给的那一个。
    pub fn new(engine: Engine, shared: Arc<Shared>, clock: Arc<Clock>, sr: u32) -> SFRender {
        SFRender {
            engine,
            shared,
            clock,
            sr: f64::from(sr),
            buf: [0.0; SLICE * 2],
            dead: false,
        }
    }

    fn fill(&mut self, host: f64, left: &mut [f32], mut right: Option<&mut [f32]>) {
        let mut host = host;
        for start in (0..left.len()).step_by(SLICE) {
            let n = SLICE.min(left.len() - start);
            // 先读序号再取命令：序号之前的命令此时一定已在队列里
            let serial = self.clock.sent();
            self.engine.render(&mut [], 2); // 长度为 0：只执行命令
            let from = self.shared.pos();
            let was = self.shared.playing();
            let b = &mut self.buf[..n * 2];
            self.engine.render(b, 2);
            for (i, s) in b.as_chunks::<2>().0.iter().enumerate() {
                match &mut right {
                    Some(r) => (left[start + i], r[start + i]) = (s[0], s[1]),
                    None => left[start + i] = (s[0] + s[1]) / 2.0,
                }
            }
            let dur = n as f64 / self.sr;
            let playing = self.shared.playing();
            let to = self.shared.pos();
            self.clock.push(Rec {
                host,
                dur,
                from: if was { from } else { to },
                to,
                playing,
                serial,
            });
            host += dur;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_render(
    render: *mut SFRender,
    host: f64,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
) {
    if left.is_null() || frames == 0 {
        return;
    }
    let n = frames as usize;
    let l = unsafe { std::slice::from_raw_parts_mut(left, n) };
    let mut r = (!right.is_null()).then(|| unsafe { std::slice::from_raw_parts_mut(right, n) });
    let ok = guard(false, || {
        let Some(e) = (unsafe { render.as_mut() }).filter(|e| !e.dead) else {
            return false;
        };
        // 中途 panic 时保持为真，之后不再碰状态不明的引擎
        e.dead = true;
        e.fill(host, l, r.as_deref_mut());
        e.dead = false;
        true
    });
    if !ok {
        l.fill(0.0);
        if let Some(r) = r {
            r.fill(0.0);
        }
    }
}

// ---------- MIDI ----------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_midi_message(midi: *const SFMidi, bytes: *const u8, length: usize) {
    if bytes.is_null() || length == 0 {
        return;
    }
    view!(midi, {
        let b = unsafe { std::slice::from_raw_parts(bytes, length) };
        if let Some(m) = midi_in::decode(b) {
            let _ = midi.audio.send(match m {
                MidiMsg::On(k, v) => Cmd::LiveOn(k, v),
                MidiMsg::Off(k) => Cmd::LiveOff(k),
                MidiMsg::Pedal(d) => Cmd::LivePedal(d),
                MidiMsg::Devices(_) => return,
            });
            let _ = midi.ui.send(m);
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_midi_lost(app: *mut SFApp, host: f64) {
    unsafe { sf_release_all(app, host) }
}
