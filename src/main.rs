use anyhow::{Context, Result, bail};
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
        EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags as Flags,
        PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute, queue,
    terminal::{
        self, BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{Terminal, backend::CrosstermBackend};
use staveflow::lang::{self, tr};
use staveflow::{app::App, audio, gfx, jbroot, library, midi_in, sounds, t};
use std::io::{self, IsTerminal, Write};
use std::time::{Duration, Instant};

const HELP: &str = "\
Staveflow — piano scores in the terminal: scrolling staff, waterfall and keyboard

Usage:
  staveflow                    open the library
  staveflow <file>             play a score without adding it to the library
  staveflow free               go straight to free play
  staveflow import <file>...   import scores or .sf2 sounds
  staveflow list               list the library
  staveflow bench              find out what limits the frame rate in this terminal

Options:
  --graphics auto|image|text   how to draw the score (default: auto-detect)
  --soundfont <file.sf2>       use another soundfont for this run (press s in the library to switch and remember)
  --lang en|zh                 interface language for this run (press l in the library to switch and remember)
  -h, --help / -V, --version

Formats: .mid .midi .musicxml .xml .mxl; sounds: .sf2
";

const HELP_ZH: &str = "\
Staveflow — 终端里的钢琴谱：滚动五线谱 + 瀑布图 + 琴键

用法：
  staveflow                    打开曲库
  staveflow <文件>             直接演奏一个乐谱（不存入曲库）
  staveflow free               直接进入自由演奏
  staveflow import <文件>...   导入乐谱或 .sf2 音色
  staveflow list               列出曲库
  staveflow bench              检查当前终端里帧率卡在哪

选项：
  --graphics auto|image|text   谱面显示方式，默认自动检测
  --soundfont <文件.sf2>       本次使用其他音色库（曲库里按 s 切换并记住）
  --lang en|zh                 本次使用的界面语言（曲库里按 l 切换并记住）
  -h, --help / -V, --version

支持格式：.mid .midi .musicxml .xml .mxl；音色：.sf2
";

fn main() -> Result<()> {
    if let Ok(h) = library::home() {
        lang::load(&h);
    }
    let mut args = std::env::args().skip(1);
    let mut help = false;
    let (mut rest, mut graphics, mut sf2) = (vec![], "auto".to_string(), None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => help = true,
            "--lang" => {
                if !args.next().is_some_and(|l| lang::set(&l)) {
                    bail!(tr("--lang must be en or zh", "--lang 只能是 en 或 zh"));
                }
            }
            "-V" | "--version" => {
                println!("staveflow {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--graphics" => {
                graphics = args
                    .next()
                    .context(tr("--graphics needs a value", "--graphics 缺少参数"))?
            }
            "--soundfont" => {
                sf2 = Some(
                    args.next()
                        .context(tr("--soundfont needs a file", "--soundfont 缺少参数"))?,
                )
            }
            s if s.starts_with("--") => bail!(t!(
                "Unknown option {s}; see --help",
                "不认识的选项 {s}，用 --help 查看用法"
            )),
            _ => rest.push(a),
        }
    }
    if help {
        print!("{}", tr(HELP, HELP_ZH));
        return Ok(());
    }
    if !["auto", "image", "text"].contains(&graphics.as_str()) {
        bail!(tr(
            "--graphics must be auto, image or text",
            "--graphics 只能是 auto、image 或 text"
        ));
    }
    let mut lib = library::Library::open(None)?;
    match rest.first().map(String::as_str) {
        Some("list") => {
            for i in &lib.items {
                println!(
                    "{}\t{}\t{}\t{}",
                    if i.path.is_some() {
                        tr("Imported", "导入")
                    } else {
                        tr("Built-in", "内置")
                    },
                    i.title,
                    i.composer,
                    i.folder.as_deref().unwrap_or_default()
                );
            }
            return Ok(());
        }
        Some("import") => {
            if rest.len() < 2 {
                bail!(tr(
                    "Usage: staveflow import <file>...",
                    "用法：staveflow import <文件>..."
                ));
            }
            let mut failed = 0;
            for f in &rest[1..] {
                let path = jbroot::real(f.into());
                if sounds::is_soundfont(&path) {
                    let r = audio::load_voice(&path, 44100)
                        .and_then(|_| sounds::Sounds::open(&library::home()?).import(&path));
                    match r {
                        Ok(_) => println!(
                            "{}",
                            t!(
                                "Imported the sound {f}; press s in the library to choose it",
                                "已导入音色 {f}，在曲库里按 s 选用"
                            )
                        ),
                        Err(e) => {
                            failed += 1;
                            eprintln!(
                                "{}",
                                t!("Could not import {f}: {e:#}", "导入失败 {f}：{e:#}")
                            );
                        }
                    }
                    continue;
                }
                match lib.import(&path) {
                    Ok((i, new)) => {
                        let title = &lib.items[i].title;
                        println!(
                            "{}",
                            if new {
                                t!("Imported “{title}”", "已导入《{title}》")
                            } else {
                                t!("Already in the library: “{title}”", "已存在《{title}》")
                            }
                        );
                    }
                    Err(e) => {
                        failed += 1;
                        eprintln!(
                            "{}",
                            t!("Could not import {f}: {e:#}", "导入失败 {f}：{e:#}")
                        );
                    }
                }
            }
            if failed > 0 {
                std::process::exit(1);
            }
            return Ok(());
        }
        _ => {}
    }
    if rest.first().is_some_and(|r| r == "bench") {
        return staveflow::bench::run(match graphics.as_str() {
            "auto" => None,
            g => Some(g == "image"),
        });
    }
    let free = rest.first().is_some_and(|r| r == "free");
    let direct = match rest.first().filter(|_| !free) {
        Some(f) => Some(library::load_file(&jbroot::real(f.into()))?.1),
        None => None,
    };
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        bail!(tr(
            "Staveflow must be run in an interactive terminal",
            "需要在交互式终端里运行"
        ));
    }

    let mut sounds = sounds::Sounds::open(&library::home()?);
    let (other_sound, mut problem) = (sf2.is_some(), None);
    let audio = audio::Audio::start(|sr| match sf2 {
        Some(p) => audio::load_voice(&jbroot::real(p.into()), sr),
        None => {
            let (voice, why) = sounds.start(sr)?;
            problem = why;
            Ok(voice)
        }
    })?;
    let midi = midi_in::spawn(audio.tx.clone());

    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        restore();
        hook(p);
    }));
    terminal::enable_raw_mode()?;
    let r = run(&graphics, |mode, releases| {
        let mut app = App::new(lib, sounds, audio, midi, mode, releases);
        if other_sound {
            app.using_other_sound();
        }
        if let Some(p) = problem {
            app.say(p, true);
        }
        if free {
            app.open_free();
        } else if let Some(s) = direct {
            app.open_score(s);
        }
        app
    });
    restore();
    r
}

fn restore() {
    // 退出时清掉残留图片
    let _ = write!(io::stdout(), "\x1b_Ga=d,d=A,q=2;\x1b\\");
    let _ = execute!(
        io::stdout(),
        PopKeyboardEnhancementFlags,
        DisableMouseCapture,
        DisableFocusChange,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
    let _ = terminal::disable_raw_mode();
}

fn run(graphics: &str, start: impl FnOnce(gfx::Mode, bool) -> App) -> Result<()> {
    let mode = match graphics {
        "text" => gfx::Mode::Text,
        "image" => gfx::Mode::Kitty,
        _ => gfx::detect(),
    };
    let releases = terminal::supports_keyboard_enhancement().unwrap_or(false);
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableBracketedPaste,
        EnableFocusChange
    )?;
    if releases {
        execute!(
            io::stdout(),
            PushKeyboardEnhancementFlags(
                Flags::DISAMBIGUATE_ESCAPE_CODES
                    | Flags::REPORT_EVENT_TYPES
                    | Flags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
            )
        )?;
    }
    let mut term = Terminal::new(CrosstermBackend::new(io::BufWriter::with_capacity(
        1 << 16,
        io::stdout(),
    )))?;
    let mut app = start(mode, releases);
    let mut pacer = gfx::Pacer::default();
    let mut mouse = false;
    while !app.quit {
        let t = Instant::now();
        app.update();
        // 只在读谱时收鼠标，别处仍可以用它选字
        if app.reading() != mouse {
            mouse = !mouse;
            if mouse {
                execute!(io::stdout(), EnableMouseCapture)?;
            } else {
                execute!(io::stdout(), DisableMouseCapture)?;
            }
        }
        let cell = terminal::window_size()
            .ok()
            .filter(|w| w.width > 0 && w.height > 0 && w.columns > 0 && w.rows > 0)
            .map_or((10, 20), |w| (w.width / w.columns, w.height / w.rows));
        queue!(io::stdout(), BeginSynchronizedUpdate)?;
        term.draw(|f| app.draw(f, cell))?;
        app.after_draw(&mut io::stdout())?;
        execute!(io::stdout(), EndSynchronizedUpdate)?;
        pacer.frame_done()?;
        // 播放时上限 60 帧，实际由终端速度决定；空闲时只等事件
        let frame = Duration::from_millis(if app.busy() { 16 } else { 100 });
        if event::poll(frame.saturating_sub(t.elapsed()))? {
            // 一次取完所有积压的按键，响应不受帧率影响
            loop {
                app.event(event::read()?);
                if app.quit || !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
        // 事件提前唤醒时补足间隔，避免连按把帧率顶上去
        if app.busy() {
            std::thread::sleep(frame.saturating_sub(t.elapsed()));
        }
    }
    pacer.finish();
    Ok(())
}
