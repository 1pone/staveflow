//! 标准 MIDI 文件导入。MIDI 只有演奏信息，这里要量化节奏、分左右手、推断调号后才能记谱。

use crate::lang::tr;
use crate::score::*;
use anyhow::{Context, Result, bail};
use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
use std::collections::HashMap;

struct Raw {
    track: usize,
    ch: u8,
    midi: u8,
    vel: u8,
    on: i64,
    off: i64,
    hand: u8,
}

pub fn parse(bytes: &[u8]) -> Result<Score> {
    let smf = Smf::parse(bytes).context(tr("Could not parse the MIDI file", "MIDI 解析失败"))?;
    let Timing::Metrical(ppq) = smf.header.timing else {
        bail!(tr(
            "MIDI files with SMPTE timecode are not supported",
            "暂不支持 SMPTE 时间码的 MIDI"
        ))
    };
    let ppq = i64::from(ppq.as_int()).max(1);
    let tk = |t: i64| (t * TPQ + ppq / 2) / ppq;

    let mut notes: Vec<Raw> = vec![];
    let (mut tempos, mut times, mut keys, mut pedals) = (vec![], vec![], vec![], vec![]);
    let mut title = String::new();
    for (ti, tr) in smf.tracks.iter().enumerate() {
        let mut t = 0i64;
        let mut open: HashMap<(u8, u8), Vec<usize>> = HashMap::new();
        for ev in tr {
            t += i64::from(ev.delta.as_int());
            match ev.kind {
                TrackEventKind::Midi { channel, message } => {
                    let ch = channel.as_int();
                    if ch == 9 {
                        continue; // 打击乐通道
                    }
                    match message {
                        MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                            open.entry((ch, key.as_int()))
                                .or_default()
                                .push(notes.len());
                            notes.push(Raw {
                                track: ti,
                                ch,
                                midi: key.as_int(),
                                vel: vel.as_int(),
                                on: tk(t),
                                off: -1,
                                hand: 0,
                            });
                        }
                        MidiMessage::NoteOn { key, .. } | MidiMessage::NoteOff { key, .. } => {
                            if let Some(q) =
                                open.get_mut(&(ch, key.as_int())).filter(|q| !q.is_empty())
                            {
                                notes[q.remove(0)].off = tk(t);
                            }
                        }
                        MidiMessage::Controller { controller, value }
                            if controller.as_int() == 64 =>
                        {
                            pedals.push((tk(t), value.as_int() >= 64))
                        }
                        _ => {}
                    }
                }
                TrackEventKind::Meta(MetaMessage::Tempo(us)) if us.as_int() > 0 => {
                    tempos.push((tk(t), 60e6 / f64::from(us.as_int())))
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(n, d, _, _)) if n > 0 && d < 7 => {
                    times.push((tk(t), (u32::from(n), 1u32 << d)))
                }
                TrackEventKind::Meta(MetaMessage::KeySignature(k, _)) => {
                    keys.push((tk(t), i32::from(k).clamp(-7, 7)))
                }
                TrackEventKind::Meta(MetaMessage::TrackName(n)) if ti == 0 && title.is_empty() => {
                    title = String::from_utf8_lossy(n).trim().to_string()
                }
                _ => {}
            }
        }
        for n in notes.iter_mut().filter(|n| n.off < 0) {
            n.off = tk(t);
        }
    }
    if notes.is_empty() {
        bail!(tr("The MIDI file contains no notes", "MIDI 里没有音符"));
    }
    for n in &mut notes {
        n.off = n.off.max(n.on + TPQ / 32);
    }
    notes.sort_by_key(|n| (n.on, n.midi));
    assign_hands(&mut notes);
    tempos.sort_by_key(|x| x.0);
    times.sort_by_key(|x| x.0);
    keys.sort_by_key(|x| x.0);
    pedals.sort_by_key(|x| x.0);
    if tempos.first().is_none_or(|t| t.0 > 0) {
        tempos.insert(0, (0, 120.0));
    }
    if keys.is_empty() {
        keys.push((0, guess_key(&notes)));
    }

    // 小节网格
    let end = notes.iter().map(|n| n.off).max().unwrap();
    let mut raw: Vec<RawMeasure> = vec![];
    let mut starts: Vec<i64> = vec![];
    let mut t = 0;
    while t < end && raw.len() < 20_000 {
        let time = times
            .iter()
            .rev()
            .find(|x| x.0 <= t)
            .map_or((4, 4), |x| x.1);
        let key = keys
            .iter()
            .rev()
            .find(|x| x.0 <= t)
            .map_or(keys[0].1, |x| x.1);
        let mut len = TPQ * 4 * i64::from(time.0) / i64::from(time.1);
        if let Some(n) = times.iter().find(|x| x.0 > t && x.0 < t + len) {
            len = n.0 - t;
        }
        raw.push(RawMeasure {
            number: (raw.len() + 1).to_string(),
            len,
            time,
            key,
            ..Default::default()
        });
        starts.push(t);
        t += len;
    }
    let grid = Grid::new(&notes);
    for hand in 0..2u8 {
        notate(&notes, hand, &grid, &mut raw, &starts);
    }
    for m in &mut raw {
        m.notes.sort_by_key(|n| (n.start, n.staff, n.voice, n.midi));
        auto_beam(m);
    }
    let mut s = Score::from_raw(title, String::new(), &raw);
    // 声音保留原始演奏，不用量化后的时间
    s.tempos = tempos;
    s.pedals = pedals;
    s.play = notes
        .iter()
        .map(|n| PlayNote {
            start: n.on,
            end: n.off,
            midi: n.midi,
            vel: n.vel,
            hand: n.hand,
        })
        .collect();
    Ok(s)
}

fn assign_hands(notes: &mut [Raw]) {
    // 先按音轨分，再按通道分；都只有一个时按音区分
    for by_track in [true, false] {
        let id = |n: &Raw| if by_track { n.track } else { n.ch as usize };
        let mut sum: HashMap<usize, (i64, i64)> = HashMap::new();
        for n in notes.iter() {
            let e = sum.entry(id(n)).or_default();
            e.0 += i64::from(n.midi);
            e.1 += 1;
        }
        if sum.len() >= 2 {
            let mean: HashMap<usize, f64> = sum
                .iter()
                .map(|(k, v)| (*k, v.0 as f64 / v.1 as f64))
                .collect();
            let hi = mean.values().cloned().fold(f64::MIN, f64::max);
            let lo = mean.values().cloned().fold(f64::MAX, f64::min);
            for n in notes.iter_mut() {
                let id = if by_track { n.track } else { n.ch as usize };
                n.hand = (mean[&id] < (hi + lo) / 2.0) as u8;
            }
            return;
        }
    }
    let (mut rc, mut lc) = (70.0f64, 50.0f64);
    let mut i = 0;
    while i < notes.len() {
        let mut j = i;
        while j + 1 < notes.len() && notes[j + 1].on - notes[i].on < TPQ / 16 {
            j += 1;
        }
        let mut idx: Vec<usize> = (i..=j).collect();
        idx.sort_by_key(|&k| notes[k].midi);
        let (lo, hi) = (notes[idx[0]].midi, notes[*idx.last().unwrap()].midi);
        let cut = if hi - lo > 12 {
            // 跨度超过八度，从最大的空隙处分开
            (1..idx.len())
                .max_by_key(|&k| notes[idx[k]].midi - notes[idx[k - 1]].midi)
                .unwrap()
        } else {
            let mid = (f64::from(lo) + f64::from(hi)) / 2.0;
            if mid >= (rc + lc) / 2.0 { 0 } else { idx.len() }
        };
        for (k, &x) in idx.iter().enumerate() {
            let left = k < cut;
            notes[x].hand = left as u8;
            let c = if left { &mut lc } else { &mut rc };
            *c = *c * 0.9 + f64::from(notes[x].midi) * 0.1;
        }
        rc = rc.max(60.0);
        lc = lc.min(60.0);
        i = j + 1;
    }
}

/// 选出能容纳最多音符的调号，同分时取升降号最少的。
fn guess_key(notes: &[Raw]) -> i32 {
    let mut h = [0f64; 12];
    for n in notes {
        h[n.midi as usize % 12] += (n.off - n.on) as f64;
    }
    let score = |k: i32| {
        (-1..=5)
            .map(|i| h[((k + i) * 7).rem_euclid(12) as usize])
            .sum::<f64>()
            * (1.0 - 0.002 * f64::from(k.abs()))
    };
    (-6..=6)
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap()
}

/// 逐拍决定用二分还是三连音网格。
struct Grid(HashMap<i64, i64>);

impl Grid {
    fn new(notes: &[Raw]) -> Grid {
        let mut beats: HashMap<i64, Vec<i64>> = HashMap::new();
        for n in notes {
            beats
                .entry(n.on.div_euclid(TPQ))
                .or_default()
                .push(n.on.rem_euclid(TPQ));
        }
        Grid(
            beats
                .into_iter()
                .map(|(b, on)| {
                    let cost = |g: i64| {
                        on.iter()
                            .map(|o| (o - (o + g / 2) / g * g).abs())
                            .sum::<i64>()
                            / on.len() as i64
                    };
                    // 越细的网格误差天然越小，要加惩罚
                    let best = [
                        (TPQ / 2, 0),
                        (TPQ / 4, 60),
                        (TPQ / 3, 140),
                        (TPQ / 8, 260),
                        (TPQ / 6, 330),
                    ]
                    .into_iter()
                    .min_by_key(|&(g, pen)| cost(g) + pen)
                    .unwrap();
                    (b, best.0)
                })
                .collect(),
        )
    }
    fn at(&self, t: i64) -> i64 {
        self.0.get(&t.div_euclid(TPQ)).copied().unwrap_or(TPQ / 4)
    }
    fn snap(&self, t: i64) -> i64 {
        let g = self.at(t);
        let b = t.div_euclid(TPQ) * TPQ;
        b + (t - b + g / 2) / g * g
    }
}

/// 把一段时值拆成能写出来的音符，返回（起点，时长，外形，连音）。
fn split(mut t: i64, end: i64, grid: &Grid) -> Vec<(i64, i64, Shape, Option<u8>)> {
    let mut out = vec![];
    while end - t >= TPQ / 8 - 1 {
        let left = end - t;
        let off = t.rem_euclid(TPQ);
        let to_beat = TPQ - off;
        let g = grid.at(t);
        let triplet = g % (TPQ / 8) != 0 && (off != 0 || left < TPQ);
        if triplet {
            let u = left.min(to_beat);
            let (v, base) = if u >= TPQ * 2 / 3 {
                (TPQ * 2 / 3, 2)
            } else if u >= TPQ / 3 {
                (TPQ / 3, 3)
            } else {
                (TPQ / 6, 4)
            };
            out.push((t, v, Shape { base, dots: 0 }, Some(3)));
            t += v;
            continue;
        }
        let lim = if off == 0 {
            left
        } else if off == TPQ / 2 {
            left.min(TPQ)
        } else {
            left.min(to_beat)
        };
        let mut pick = (TPQ / 8, Shape { base: 5, dots: 0 });
        'f: for base in 0..6u8 {
            let v = (TPQ * 4) >> base;
            for dots in [1u8, 0] {
                let d = if dots == 1 { v * 3 / 2 } else { v };
                if d <= lim && !(base == 0 && dots == 1 && lim < d) {
                    pick = (d, Shape { base, dots });
                    break 'f;
                }
            }
        }
        out.push((t, pick.0, pick.1, None));
        t += pick.0;
    }
    out
}

fn notate(notes: &[Raw], hand: u8, grid: &Grid, raw: &mut [RawMeasure], starts: &[i64]) {
    // 同一时刻的音合成和弦；每只手只写一个声部
    let mut chords: Vec<(i64, i64, Vec<&Raw>)> = vec![];
    for n in notes.iter().filter(|n| n.hand == hand) {
        let s = grid.snap(n.on);
        match chords.last_mut().filter(|c| c.0 == s) {
            Some(c) => {
                c.1 = c.1.max(n.off);
                if c.2.iter().all(|x| x.midi != n.midi) {
                    c.2.push(n);
                }
            }
            None => chords.push((s, n.off, vec![n])),
        }
    }
    let total = starts.last().unwrap() + raw.last().unwrap().len;
    let mut pos = 0i64;
    for i in 0..chords.len() {
        let (s, off, ref ns) = chords[i];
        let next = chords.get(i + 1).map_or(total, |c| c.0);
        rests(pos, s, hand, grid, raw, starts);
        let mut e = grid.snap(off).clamp(s + TPQ / 8, next.max(s + TPQ / 8));
        // 稍短于下一音的空隙是触键习惯，不是休止
        if (e - s) * 10 >= (next - s) * 6 || next - e <= TPQ / 4 {
            e = next;
        }
        let mut pieces = vec![];
        for (mi, a, b) in spans(s, e, raw, starts) {
            pieces.extend(split(a, b, grid).into_iter().map(|p| (mi, p)));
        }
        for (k, &(mi, (t, d, shape, tuplet))) in pieces.iter().enumerate() {
            for n in ns {
                let (step, alter) = spell(n.midi, raw[mi].key);
                raw[mi].notes.push(Note {
                    start: t - starts[mi],
                    dur: d,
                    midi: n.midi,
                    step,
                    alter,
                    staff: hand,
                    voice: 1 + u16::from(hand),
                    shape,
                    stem_up: None,
                    beam: Beam::None,
                    tie_start: k + 1 < pieces.len(),
                    tie_stop: k > 0,
                    grace: 0,
                    tuplet,
                    accidental: None,
                    vel: n.vel,
                    ottava: 0,
                    marks: None,
                });
            }
        }
        pos = e;
    }
    rests(pos, total, hand, grid, raw, starts);
}

/// 把 [a,b) 按小节线切开。
fn spans(a: i64, b: i64, raw: &[RawMeasure], starts: &[i64]) -> Vec<(usize, i64, i64)> {
    let mut out = vec![];
    let mut mi = starts.partition_point(|s| *s <= a).saturating_sub(1);
    while mi < raw.len() && starts[mi] < b {
        let (x, y) = (a.max(starts[mi]), b.min(starts[mi] + raw[mi].len));
        if y > x {
            out.push((mi, x, y));
        }
        mi += 1;
    }
    out
}

fn rests(a: i64, b: i64, hand: u8, grid: &Grid, raw: &mut [RawMeasure], starts: &[i64]) {
    for (mi, x, y) in spans(a, b, raw, starts) {
        let voice = 1 + u16::from(hand);
        if x == starts[mi] && y - x == raw[mi].len {
            raw[mi].rests.push(Rest {
                start: 0,
                dur: y - x,
                staff: hand,
                voice,
                shape: Shape { base: 0, dots: 0 },
                full_measure: true,
            });
            continue;
        }
        for (t, d, shape, _) in split(x, y, grid) {
            raw[mi].rests.push(Rest {
                start: t - starts[mi],
                dur: d,
                staff: hand,
                voice,
                shape,
                full_measure: false,
            });
        }
    }
}
