//! 命令在两个 wasm 实例之间的传送格式。界面在主线程，音频引擎在 AudioWorklet，内存互不相通。
//!
//! 一包 = 走带序号 f64，然后逐条命令：种类 u8 加参数，全部小端。

use staveflow::audio::{Cmd, Ev, EvKind};

pub fn encode(serial: u64, cmds: impl Iterator<Item = Cmd>, out: &mut Vec<u8>) {
    out.extend((serial as f64).to_le_bytes());
    for c in cmds {
        let mut op = |k: u8, v: &[f64]| {
            out.push(k);
            v.iter().for_each(|v| out.extend(v.to_le_bytes()));
        };
        match c {
            // 音色在 AudioWorklet 里直接换，不经过这里
            Cmd::Voice(..) => {}
            Cmd::Load(ev, end) => {
                op(0, &[end, ev.len() as f64]);
                for e in &ev {
                    let (k, a, b, c) = match e.k {
                        EvKind::Off(h, m) => (0, h, m, 0),
                        EvKind::Pedal(d) => (1, d as u8, 0, 0),
                        EvKind::On(h, m, v) => (2, h, m, v),
                        EvKind::Click(s) => (3, s as u8, 0, 0),
                    };
                    out.extend(e.t.to_le_bytes());
                    out.extend([k, a, b, c]);
                }
            }
            Cmd::Play(p) => op(1, &[f64::from(p as u8)]),
            Cmd::Seek(t) => op(2, &[t]),
            Cmd::Speed(s) => op(3, &[s]),
            Cmd::Mute(h, m) => op(4, &[f64::from(h), f64::from(m as u8)]),
            Cmd::Loop(Some((a, b))) => op(5, &[a, b]),
            Cmd::Loop(None) => op(6, &[]),
            Cmd::Volume(v) => op(7, &[f64::from(v)]),
            Cmd::Metronome(m) => op(8, &[f64::from(m as u8)]),
            Cmd::FreeMetronome(Some(b)) => op(9, &[b]),
            Cmd::FreeMetronome(None) => op(10, &[]),
            Cmd::LiveOn(k, v) => op(11, &[f64::from(k), f64::from(v)]),
            Cmd::LiveOff(k) => op(12, &[f64::from(k)]),
            Cmd::LivePedal(d) => op(13, &[f64::from(d as u8)]),
            Cmd::LiveQuiet => op(14, &[]),
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (a, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*a)
    }
    fn num(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes)
    }
    fn byte(&mut self) -> Option<u8> {
        self.num().map(|v| v as u8)
    }
    fn flag(&mut self) -> Option<bool> {
        self.num().map(|v| v != 0.0)
    }
}

/// 返回序号；命令逐条交给 f。数据不完整时到此为止，返回 None。
pub fn decode(b: &[u8], mut f: impl FnMut(Cmd)) -> Option<u64> {
    let mut r = Reader(b);
    let serial = r.num()? as u64;
    while let Some([k]) = r.take() {
        f(match k {
            0 => {
                let (end, n) = (r.num()?, r.num()? as usize);
                let mut ev = Vec::with_capacity(n.min(r.0.len() / 12));
                for _ in 0..n {
                    let t = r.num()?;
                    let [k, a, b, c] = r.take()?;
                    let k = match k {
                        0 => EvKind::Off(a, b),
                        1 => EvKind::Pedal(a != 0),
                        2 => EvKind::On(a, b, c),
                        _ => EvKind::Click(a != 0),
                    };
                    ev.push(Ev { t, k });
                }
                Cmd::Load(ev, end)
            }
            1 => Cmd::Play(r.flag()?),
            2 => Cmd::Seek(r.num()?),
            3 => Cmd::Speed(r.num()?),
            4 => Cmd::Mute(r.byte()?, r.flag()?),
            5 => Cmd::Loop(Some((r.num()?, r.num()?))),
            6 => Cmd::Loop(None),
            7 => Cmd::Volume(r.num()? as f32),
            8 => Cmd::Metronome(r.flag()?),
            9 => Cmd::FreeMetronome(Some(r.num()?)),
            10 => Cmd::FreeMetronome(None),
            11 => Cmd::LiveOn(r.byte()?, r.byte()?),
            12 => Cmd::LiveOff(r.byte()?),
            13 => Cmd::LivePedal(r.flag()?),
            14 => Cmd::LiveQuiet,
            _ => return None,
        });
    }
    Some(serial)
}
