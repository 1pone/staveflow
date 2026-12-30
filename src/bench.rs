//! `staveflow bench`：找出画面卡在哪一段。
//!
//! 每帧发完都问一次光标位置，等到答复就说明终端处理到了那里。除了真实画面，还发同样大小、
//! 终端会直接丢弃的数据：它只经过传输，两者之差就是终端解码图片的时间。

use crate::{app::App, audio, gfx, lang::tr, library::Library, midi_in, sounds::Sounds, t};
use anyhow::{Result, bail};
use crossterm::{
    cursor,
    event::{Event, KeyCode},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;
use std::time::{Duration, Instant};

const PHASE: Duration = Duration::from_millis(2500);
/// 内置曲目里音符较密的一首
const SONG: usize = 3;

/// 先把一帧攒在内存里，才能分开计算“画”和“发”的时间。
#[derive(Clone, Default)]
struct Buf(Rc<RefCell<Vec<u8>>>);

impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Stat {
    own: f64,
    wait: f64,
    bytes: usize,
    fps: f64,
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// 发出一段数据，等终端答复，返回毫秒数。
fn send(b: &[u8]) -> Result<f64> {
    let t = Instant::now();
    let mut o = io::stdout().lock();
    o.write_all(b)?;
    o.flush()?;
    drop(o);
    if cursor::position().is_err() {
        bail!(tr(
            "The terminal does not answer cursor queries",
            "终端不回答光标位置查询"
        ));
    }
    Ok(ms(t))
}

struct Bench {
    app: App,
    term: Terminal<CrosstermBackend<Buf>>,
    buf: Buf,
}

impl Bench {
    fn frames(&mut self, mode: gfx::Mode, cell: (u16, u16)) -> Result<Stat> {
        self.app.mode = mode;
        self.term.clear()?;
        let (mut own, mut wait, mut bytes) = (vec![], vec![], vec![]);
        let t0 = Instant::now();
        while t0.elapsed() < PHASE {
            let t = Instant::now();
            self.buf.0.borrow_mut().clear();
            self.app.update();
            self.term.draw(|f| self.app.draw(f, cell))?;
            self.app.after_draw(&mut self.buf)?;
            own.push(ms(t));
            let b = self.buf.0.borrow();
            bytes.push(b.len() as f64);
            wait.push(send(&b)?);
        }
        Ok(Stat {
            fps: own.len() as f64 / t0.elapsed().as_secs_f64(),
            own: median(&mut own),
            wait: median(&mut wait),
            bytes: median(&mut bytes) as usize,
        })
    }
}

/// 同样大小的数据，装在终端不认识的 APC 序列里。
fn junk(bytes: usize) -> Result<f64> {
    let mut b = Vec::with_capacity(bytes + 1024);
    while b.len() < bytes {
        b.extend_from_slice(b"\x1b_X");
        b.resize(b.len() + 4096, b'A');
        b.extend_from_slice(b"\x1b\\");
    }
    let (mut v, t0) = (vec![], Instant::now());
    while t0.elapsed() < PHASE {
        v.push(send(&b)?);
    }
    Ok(median(&mut v))
}

fn measure(images: bool, au: audio::Audio) -> Result<Vec<String>> {
    let ws = terminal::window_size()?;
    let known = ws.width > 0 && ws.height > 0;
    let cell = if known {
        (ws.width / ws.columns, ws.height / ws.rows)
    } else {
        (10, 20)
    };
    let mut out = vec![format!(
        "staveflow {} {} | {}x{} | {}x{} px{} | {} | ssh={}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        ws.columns,
        ws.rows,
        cell.0,
        cell.1,
        if known { "" } else { "?" },
        std::env::var("TERM_PROGRAM").unwrap_or_default(),
        std::env::var_os("SSH_CONNECTION").is_some(),
    )];
    au.send(audio::Cmd::Volume(0.0));
    let rx = midi_in::spawn(au.tx.clone());
    // 不存在的目录：只用内置乐曲，不碰用户的曲库
    let lib = Library::open(Some("/nonexistent".into()))?;
    let buf = Buf::default();
    let mut b = Bench {
        app: App::new(
            lib,
            Sounds::open("/nonexistent".as_ref()),
            au,
            rx,
            gfx::Mode::Text,
            true,
        ),
        term: Terminal::with_options(
            CrosstermBackend::new(buf.clone()),
            ratatui::TerminalOptions {
                viewport: ratatui::Viewport::Fixed(ratatui::layout::Rect::new(
                    0, 0, ws.columns, ws.rows,
                )),
            },
        )?,
        buf,
    };
    b.app.open(SONG);
    b.app.event(Event::Key(KeyCode::Char(' ').into()));

    let mut echo: Vec<f64> = (0..40).map(|_| send(b"")).collect::<Result<_>>()?;
    let echo = median(&mut echo);
    out.push(t!("round trip   {echo:.1} ms", "往返延迟     {echo:.1} ms"));
    let line = |name: &str, s: &Stat, link: f64| {
        let decode = (s.wait - link).max(0.0);
        t!(
            "{name} {:.0} fps | {} KB/frame | app {:.1} ms | transfer {link:.1} ms | terminal {decode:.1} ms",
            "{name} {:.0} 帧/秒 | 每帧 {} KB | 程序 {:.1} ms | 传输 {link:.1} ms | 终端 {decode:.1} ms",
            s.fps,
            s.bytes / 1024,
            s.own
        )
    };
    let mut worst = None;
    if images {
        for (name, d) in [
            (tr("image       ", "图片        "), 1),
            (tr("image, half ", "图片（减半）"), 2),
        ] {
            let s = b.frames(gfx::Mode::Kitty, ((cell.0 / d).max(1), (cell.1 / d).max(1)))?;
            let link = junk(s.bytes)?;
            out.push(line(name, &s, link));
            worst.get_or_insert((s, link));
        }
        io::stdout().write_all(b"\x1b_Ga=d,d=A,q=2;\x1b\\")?;
    }
    let s = b.frames(gfx::Mode::Text, cell)?;
    let link = junk(s.bytes)?;
    out.push(line(tr("text        ", "字符        "), &s, link));
    let (s, link) = worst.unwrap_or((s, link));
    let parts = [
        (
            s.own,
            tr("Staveflow drawing the frame", "Staveflow 自己画图"),
        ),
        (link, tr("sending data to the terminal", "把数据传给终端")),
        (
            s.wait - link,
            tr("the terminal decoding and drawing", "终端解码和绘制"),
        ),
    ];
    let top = parts.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    out.push(t!("Slowest part: {}", "最慢的一段：{}", top.1));
    Ok(out)
}

pub fn run(images: Option<bool>) -> Result<()> {
    println!(
        "{}",
        tr("Measuring, about 15 seconds...", "正在测量，约 15 秒……")
    );
    let au = audio::Audio::start(audio::builtin)?;
    terminal::enable_raw_mode()?;
    let images = images.unwrap_or_else(|| gfx::detect() == gfx::Mode::Kitty);
    let r = execute!(io::stdout(), EnterAlternateScreen)
        .map_err(Into::into)
        .and_then(|()| measure(images, au));
    let _ = execute!(io::stdout(), LeaveAlternateScreen, cursor::Show);
    let _ = terminal::disable_raw_mode();
    for l in r? {
        println!("{l}");
    }
    Ok(())
}
