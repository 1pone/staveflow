//! 开发用：不开终端，直接把谱面渲染成 PNG、把声音渲染成 WAV。
//! cargo run --release --example snapshot -- <乐谱|序号> <输出前缀> [秒...]
//! W、H 是画面大小；READ=page 或 scroll 画全屏读谱，SP 是线间距的像素数。
use staveflow::{audio, engrave::*, library::*, reader::Reader, score::*};
use std::{
    io::Write,
    sync::{Arc, mpsc::channel},
};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let lib = Library::open(Some("/nonexistent".into()))?;
    let sc = match a[0].parse::<usize>() {
        Ok(i) => (*lib.items[i].score).clone(),
        Err(_) => load_file(a[0].as_ref())?.1,
    };
    let (font, tm) = (MusicFont::load(), TimeMap::new(&sc.tempos));
    let t0 = std::time::Instant::now();
    let eng = Engraving::new(&sc);
    println!(
        "排版 {:?}，{} 小节 {} 音，高 {:.1} 间",
        t0.elapsed(),
        sc.measures.len(),
        sc.notes.len(),
        eng.height()
    );
    let th = Theme {
        bg: Some([22, 25, 33]),
        staff: [92, 98, 114],
        ink: [226, 230, 238],
        hands: [[106, 216, 255], [255, 190, 96]],
        done: [[64, 122, 156], [158, 112, 62]],
        playhead: [212, 84, 96],
    };
    let size = |k: &str, d: u32| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    for s in a[2..].iter().filter_map(|s| s.parse::<f64>().ok()) {
        let (w, h) = (size("W", 1800), size("H", 380));
        let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
        let t = std::time::Instant::now();
        match std::env::var("READ").as_deref() {
            Ok(mode) => {
                let sp = size("SP", 12) as f32;
                let r = Reader::new(&sc, (w as f32, h as f32), sp, mode == "page", tm.tick(s));
                println!(
                    "分成 {} 行 {} 页，{:?}，线间距 {}",
                    r.sheet.systems.len(),
                    r.page_count(),
                    t.elapsed(),
                    r.sp
                );
                r.draw(&font, &mut pm, &th);
            }
            Err(_) => eng.draw(&font, &mut pm, tm.tick(s), 0.3, &th),
        }
        println!("{s}s 绘制 {:?}", t.elapsed());
        pm.save_png(format!("{}-{s}.png", a[1]))?;
    }
    let (ev, end) = audio::events(&sc, &tm);
    let (tx, rx) = channel();
    let mut e = audio::Engine::new(
        match std::env::var_os("SF2") {
            Some(p) => audio::load_voice(p.as_ref(), 44100)?,
            None => audio::builtin(44100)?,
        },
        44100,
        rx,
        Arc::new(audio::Shared::default()),
    );
    tx.send(audio::Cmd::Load(ev, end))?;
    tx.send(audio::Cmd::Play(true))?;
    let n = (end.min(f64::from(size("SECS", 12))) * 44100.0) as usize;
    let mut out = vec![0f32; n * 2];
    let t = std::time::Instant::now();
    e.render(&mut out, 2);
    let peak = out.iter().fold(0f32, |a, b| a.max(b.abs()));
    println!(
        "合成 {:.1}s 音频用时 {:?}，峰值 {peak:.3}",
        n as f64 / 44100.0,
        t.elapsed()
    );
    let mut f = std::fs::File::create(format!("{}.wav", a[1]))?;
    let bytes = (n * 4) as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + bytes).to_le_bytes())?;
    f.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
    f.write_all(&44100u32.to_le_bytes())?;
    f.write_all(&176400u32.to_le_bytes())?;
    f.write_all(b"\x04\0\x10\0data")?;
    f.write_all(&bytes.to_le_bytes())?;
    f.write_all(
        &out.iter()
            .flat_map(|s| ((s * 32767.0) as i16).to_le_bytes())
            .collect::<Vec<_>>(),
    )?;
    Ok(())
}
