//! 开发用：把内置乐曲导出成单轨、带随机抖动的 MIDI，模拟真人演奏录音，用来检验量化和分手。
//! cargo run --release --example export_midi -- <序号> <输出.mid>
use staveflow::{library::Library, score::TPQ};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let lib = Library::open(Some("/nonexistent".into()))?;
    let s = &lib.items[a[1].parse::<usize>()?].score;
    let mut seed = 1u32;
    let mut jitter = |n: i64| {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        i64::from(seed >> 16) % (2 * n + 1) - n
    };
    let mut ev: Vec<(i64, [u8; 3])> = vec![];
    for p in &s.play {
        let on = (p.start * 480 / TPQ + jitter(12)).max(0);
        ev.push((on, [0x90, p.midi, p.vel]));
        ev.push((
            (p.end * 480 / TPQ - 20 + jitter(12)).max(on + 10),
            [0x80, p.midi, 0],
        ));
    }
    ev.sort();
    let mut t = vec![];
    let (n, d) = s.measures[0].time;
    t.extend([0, 0xFF, 0x58, 4, n as u8, d.trailing_zeros() as u8, 24, 8]);
    let mut last = 0;
    for (at, m) in ev {
        let v = at - last;
        last = at;
        let mut b = vec![(v & 127) as u8];
        let mut v = v >> 7;
        while v > 0 {
            b.insert(0, (v & 127) as u8 | 128);
            v >>= 7;
        }
        t.extend(b);
        t.extend(m);
    }
    t.extend([0, 0xFF, 0x2F, 0]);
    let mut f = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    f.extend((t.len() as u32).to_be_bytes());
    f.extend(t);
    Ok(std::fs::write(&a[2], f)?)
}
