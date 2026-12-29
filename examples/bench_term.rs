//! 开发用：在当前终端里测真实界面的帧率。用法：bench_term <结果文件> [曲目序号]
//! 出帧节流与正式程序共用 gfx::Pacer。
use crossterm::{
    execute, queue,
    terminal::{
        self, BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{Terminal, backend::CrosstermBackend};
use staveflow::{app::App, audio, gfx, library::Library, midi_in};
use std::{
    fmt::Write as _,
    io::{BufWriter, Write, stdout},
    time::{Duration, Instant},
};

fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).unwrap();
    let song = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    std::thread::sleep(Duration::from_millis(1500)); // 等窗口调好大小
    terminal::enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen)?;
    let ws = terminal::window_size()?;
    let cell = (ws.width / ws.columns, ws.height / ws.rows);
    let mut log = format!("{}x{} 单元 {}x{}\n", ws.columns, ws.rows, cell.0, cell.1);
    let au = audio::Audio::start(&audio::load_soundfont(None)?)?;
    au.send(audio::Cmd::Volume(0.0));
    let rx = midi_in::spawn(au.tx.clone());
    let mut app = App::new(
        Library::open(Some("/nonexistent".into()))?,
        au,
        rx,
        gfx::Mode::Kitty,
        true,
    );
    let mut term = Terminal::new(CrosstermBackend::new(BufWriter::with_capacity(
        1 << 16,
        stdout(),
    )))?;
    app.open(song);
    let key = |c| crossterm::event::Event::Key(crossterm::event::KeyCode::Char(c).into());
    app.event(key(' '));
    for (mode, name) in [
        (gfx::Mode::Kitty, "图片谱面"),
        (gfx::Mode::Text, "字符谱面"),
    ] {
        app.mode = mode;
        let mut pacer = gfx::Pacer::default();
        let (mut own, mut gaps, t0) = (Duration::ZERO, vec![], Instant::now());
        while t0.elapsed() < Duration::from_secs(5) {
            let t = Instant::now();
            app.update();
            queue!(stdout(), BeginSynchronizedUpdate)?;
            term.draw(|f| app.draw(f, cell))?;
            app.after_draw(&mut stdout())?;
            execute!(stdout(), EndSynchronizedUpdate)?;
            own += t.elapsed();
            pacer.frame_done()?;
            std::thread::sleep(Duration::from_millis(16).saturating_sub(t.elapsed()));
            gaps.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        // 停下后终端还要多久才追上，就是按暂停的延迟
        let t = Instant::now();
        crossterm::cursor::position()?;
        crossterm::cursor::position()?;
        let lag = t.elapsed().as_secs_f64() * 1000.0;
        pacer.finish();
        let n = gaps.len() as f64;
        gaps.sort_by(f64::total_cmp);
        writeln!(
            log,
            "{name}: {:.0} fps，自身 {:.1} ms，中位 {:.1}，p95 {:.1}，最差 {:.1}；停下后追上用时 {lag:.0} ms",
            n / 5.0,
            own.as_secs_f64() * 1000.0 / n,
            gaps[gaps.len() / 2],
            gaps[gaps.len() * 95 / 100],
            gaps[gaps.len() - 1]
        )?;
    }
    write!(stdout(), "\x1b_Ga=d,d=A,q=2;\x1b\\")?;
    execute!(stdout(), LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    std::fs::write(out, log)?;
    Ok(())
}
