//! 全屏读谱用的分行排版：把整首曲子像纸质谱那样一行一行排下来。
//!
//! 单位和 engrave.rs 一样是线间距。每行的图元各有自己的坐标：x 从行的左端算起，y 以这一行
//! 上谱表最上线为 0。音符间距按时值疏密，拉伸对齐时只动间距，符号大小不变。

use crate::engrave::{
    Engraving, Prim, Shape2, Spot, clef_at, flagged, head, rest_glyph, rest_sides, sym,
};
use crate::marks_draw::arpeggio_room;
use crate::score::{Clef, Score, TPQ};
use std::collections::HashMap;
use std::ops::Range;

/// 四分音符后面的理想距离，其余时值按 GROW 次方增减。
const QUARTER: f32 = 3.8;
const GROW: f32 = 0.55;
/// 前后两个音之间至少留的空。
const GAP: f32 = 0.25;
/// 音头中心到边缘。
const HALF: f32 = 0.6;
/// 换谱号的小谱号占的宽度。
const CLEF_W: f32 = 2.2;

/// 一行大谱表。
#[derive(Debug)]
pub struct System {
    /// 小节下标
    pub measures: Range<usize>,
    /// 在 Sheet::prims 里的范围
    pub prims: Range<usize>,
    pub bass_y: f32,
    /// 这一行实际伸展到的上下边界，算上加线音、符杆和八度记号
    pub top: f32,
    pub bottom: f32,
    /// 谱线右端的 x
    pub right: f32,
    pub start: i64,
    /// 各个起音的 (tick, x)，末尾是右边的小节线
    at: Vec<(i64, f32)>,
}

#[derive(Debug)]
pub struct Sheet {
    pub systems: Vec<System>,
    pub prims: Vec<Prim>,
}

/// 一个起音时刻，以及它在两行谱表上向左右伸出多少；那行没有东西时为 None。
struct Onset {
    tick: i64,
    /// 到下一个起音（或小节末尾）的理想距离
    natural: f32,
    reach: [Option<(f32, f32)>; 2],
    /// 紧挨在前面的小谱号
    clef: [Option<Clef>; 2],
}

struct Bar {
    onsets: Vec<Onset>,
    /// 小节末尾、小节线之前的小谱号
    clef: [Option<Clef>; 2],
    /// 开头换调换拍占的宽度
    change: f32,
    /// 最后一个音和小节线之间的空
    tail: f32,
}

impl Bar {
    /// 各起音离小节线的距离，最后一个是小节末尾。s 是拉伸系数，符号之间总不会碰到。
    fn place(&self, s: f32) -> Vec<f32> {
        let mut v = Vec::with_capacity(self.onsets.len() + 1);
        // 两行谱表上已经画到哪里
        let mut used = [0.9 - GAP; 2];
        let mut x = 0.0f32;
        for o in &self.onsets {
            for (u, (l, _)) in used
                .iter()
                .zip(&o.reach)
                .filter_map(|(u, r)| r.map(|r| (u, r)))
            {
                x = x.max(u + GAP + l);
            }
            // 只有一行谱表有音时，也要离开小节线
            x = x.max(1.5);
            v.push(x);
            for (u, (_, r)) in used
                .iter_mut()
                .zip(&o.reach)
                .filter_map(|(u, r)| r.map(|r| (u, r)))
            {
                *u = x + r;
            }
            x += (o.natural * s).max(0.5);
        }
        for (u, c) in used.iter().zip(&self.clef) {
            x = x.max(u + self.tail + if c.is_some() { CLEF_W } else { 0.0 });
        }
        v.push(x);
        v
    }

    fn width(&self, s: f32) -> f32 {
        *self.place(s).last().unwrap()
    }
}

fn bars(sc: &Score, clefs: &[Clef], room: &[f32]) -> Vec<Bar> {
    let flags = flagged(sc);
    let mut rests: Vec<_> = sc.rests.iter().filter(|r| !r.full_measure).collect();
    rests.sort_by_key(|r| r.start);
    let (mut ni, mut ri) = (0, 0);
    let mut out: Vec<Bar> = vec![];
    for (mi, m) in sc.measures.iter().enumerate() {
        let end = m.start + m.len;
        let n0 = ni;
        while ni < sc.notes.len() && sc.notes[ni].start < end {
            ni += 1;
        }
        let r0 = ri;
        while ri < rests.len() && rests[ri].start < end {
            ri += 1;
        }
        let (notes, rests) = (&sc.notes[n0..ni], &rests[r0..ri]);
        let mut ticks: Vec<i64> = notes.iter().map(|n| n.start).collect();
        ticks.extend(rests.iter().map(|r| r.start));
        ticks.push(m.start);
        ticks.sort();
        ticks.dedup();
        let mut onsets: Vec<Onset> = ticks
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                let next = ticks.get(i + 1).copied().unwrap_or(end);
                Onset {
                    tick: t,
                    natural: QUARTER * ((next - t) as f32 / TPQ as f32).powf(GROW),
                    reach: [None; 2],
                    clef: [None; 2],
                }
            })
            .collect();
        for r in rests {
            let o = &mut onsets[ticks.partition_point(|&t| t < r.start)];
            let e = o.reach[r.staff as usize & 1].get_or_insert((HALF, HALF));
            let w = glyph_extent(rest_glyph(r).0).2 - 0.5;
            e.1 = e.1.max(w + 0.1 + f32::from(r.shape.dots) * 0.5);
        }
        let mut i = 0;
        while i < notes.len() {
            let (t, st) = (notes[i].start, notes[i].staff);
            let j = i + notes[i..]
                .iter()
                .take_while(|n| (n.start, n.staff, n.grace) == (t, st, notes[i].grace))
                .count();
            let chord = &notes[i..j];
            let o = &mut onsets[ticks.partition_point(|&x| x < t)];
            let e = o.reach[st as usize & 1].get_or_insert((HALF, HALF));
            // 临时记号竖着排不下就再占一列，和 engrave.rs 的画法相同
            let mut cols: Vec<Vec<i32>> = vec![];
            for n in chord.iter().filter(|n| n.accidental.is_some()) {
                match cols
                    .iter_mut()
                    .find(|c| c.iter().all(|s| (s - n.step).abs() >= 6))
                {
                    Some(c) => c.push(n.step),
                    None => cols.push(vec![n.step]),
                }
            }
            let mut steps: Vec<i32> = chord.iter().map(|n| n.step).collect();
            steps.sort();
            let second = steps.windows(2).any(|w| w[1] - w[0] == 1);
            let wave = room[n0 + i];
            let mut left = HALF + cols.len() as f32 * 1.05 + if second { 1.0 } else { 0.0 };
            if chord[0].grace > 0 {
                left = left * 0.62 + f32::from(chord[0].grace) * 1.15 + 0.5 + wave;
            } else {
                left += wave;
                let dots = chord.iter().map(|n| n.shape.dots).max().unwrap_or(0);
                let mut right = HALF + if second { 1.0 } else { 0.0 };
                if dots > 0 {
                    right += 0.35 + f32::from(dots) * 0.55;
                }
                // 单个符尾：符杆朝上时挂在音头右边，朝下时在左边
                let flag = chord
                    .iter()
                    .zip(clefs[n0 + i..].iter().zip(&flags[n0 + i..]))
                    .filter(|(_, (_, flag))| **flag)
                    .map(|(n, (c, _))| {
                        let up = n.stem_up.unwrap_or(c.top_step() - n.step > 4);
                        if up { HALF + 1.1 } else { 1.25 - HALF }
                    })
                    .fold(0.0, f32::max);
                e.1 = e.1.max(right).max(flag + if second { 1.0 } else { 0.0 });
            }
            e.0 = e.0.max(left);
            i = j;
        }
        let mut bar = Bar {
            onsets,
            clef: [None; 2],
            change: 0.0,
            // 终止线有两条
            tail: if mi + 1 == sc.measures.len() {
                1.4
            } else {
                0.5
            },
        };
        for &(t, st, c) in sc
            .clef_changes
            .iter()
            .filter(|c| c.0 > m.start && c.0 < end)
        {
            let i = ticks.partition_point(|&x| x < t);
            let st = st as usize & 1;
            match bar.onsets.get_mut(i) {
                Some(o) => {
                    let e = o.reach[st].get_or_insert((0.0, 0.0));
                    if o.clef[st].is_none() {
                        e.0 += CLEF_W;
                    }
                    o.clef[st] = Some(c);
                }
                None => bar.clef[st] = Some(c),
            }
        }
        if let Some(p) = mi.checked_sub(1).map(|p| &sc.measures[p]) {
            if p.key != m.key {
                let k = if m.key == 0 { p.key } else { m.key };
                bar.change += k.unsigned_abs() as f32 * 0.95 + 0.6;
            }
            if p.time != m.time {
                bar.change += 2.4;
            }
            for st in 0..2 {
                if clef_at(sc, m.start - 1, st as u8) != m.clefs[st] {
                    out[mi - 1].clef[st] = Some(m.clefs[st]);
                }
            }
        }
        out.push(bar);
    }
    out
}

/// 每行放哪些小节：让各行的疏密尽量接近自然间距，而不是能塞就塞。
fn breaks(bars: &[Bar], width: f32, head: &dyn Fn(usize) -> f32) -> Vec<Range<usize>> {
    let n = bars.len();
    let natural: Vec<f32> = bars.iter().map(|b| b.width(1.0)).collect();
    let least: Vec<f32> = bars.iter().map(|b| b.width(0.0)).collect();
    // best[j]：前 j 个小节排完的最小代价，以及最后一行从哪里开始
    let mut best = vec![(f32::INFINITY, 0usize); n + 1];
    best[0].0 = 0.0;
    for i in 0..n {
        let room = width - head(i);
        let (mut a, mut b) = (0.0, 0.0);
        for j in i + 1..=n {
            let change = if j - 1 > i { bars[j - 1].change } else { 0.0 };
            a += natural[j - 1] + change;
            b += least[j - 1] + change;
            // 下一行开头要换调换拍的，记号先在这一行末尾提示
            let room = room - bars.get(j).map_or(0.0, |b| b.change);
            if b > room && j > i + 1 {
                break;
            }
            let r = room.max(1.0) / a;
            let cost = if r < 1.0 {
                (2.5 * (1.0 - r)).powi(2)
            } else if j == n {
                0.0
            } else {
                (r - 1.0).powi(2)
            };
            if best[i].0 + cost < best[j].0 {
                best[j] = (best[i].0 + cost, i);
            }
        }
    }
    let mut v = vec![];
    let mut j = n;
    while j > 0 {
        v.push(best[j].1..j);
        j = best[j].1;
    }
    v.reverse();
    v
}

/// 图元的上下边界。字形取的是 Bravura 的外框，略放宽。
pub(crate) fn extent(p: &Prim) -> (f32, f32) {
    match p.s {
        Shape2::Glyph(c, _, y, s) => {
            let (up, down, _) = glyph_extent(c);
            (y - up * s, y + down * s)
        }
        Shape2::Line(_, a, _, b, _) => (a.min(b), a.max(b)),
        Shape2::Beam(_, a, _, b, t) => (a.min(b), a.max(b) + t),
        // 曲线只到控制点的四分之三
        Shape2::Tie(_, _, y, h, fall) => (
            y.min(y + fall) + h.min(0.0) * 0.75,
            y.max(y + fall) + h.max(0.0) * 0.75,
        ),
    }
}

/// 字形从原点往上、往下、往右伸出多少。
pub(crate) fn glyph_extent(c: char) -> (f32, f32, f32) {
    match c as u32 {
        0xE050 => (4.4, 2.7, 2.7),
        0xE05C => (2.1, 2.1, 2.8),
        0xE062 => (1.1, 2.6, 2.8),
        0xE0A2 => (0.5, 0.5, 1.7),
        0xE0A3 | 0xE0A4 => (0.5, 0.5, 1.2),
        0xE1E7 => (0.25, 0.25, 0.4),
        // 符尾挂在符杆梢上：朝上的往下垂，朝下的往上翘；三十二分以上还要多出头
        0xE240 | 0xE242 | 0xE244 => (0.7, 3.3, 1.15),
        0xE241 | 0xE243 | 0xE245 => (3.3, 0.7, 1.25),
        0xE246 | 0xE248 => (2.2, 3.3, 1.15),
        0xE247 | 0xE249 => (3.3, 2.4, 1.15),
        0xE260 => (1.8, 0.75, 0.95),
        0xE261 | 0xE262 => (1.45, 1.45, 1.0),
        0xE263 => (0.55, 0.55, 1.0),
        0xE264 => (1.8, 0.75, 1.65),
        0xE4A0 => (1.0, 0.0, 1.37),
        0xE4A1 => (0.0, 1.0, 1.37),
        0xE4A2 => (0.35, 0.0, 0.35),
        0xE4A3 => (0.0, 0.35, 0.35),
        0xE4A4 => (0.2, 0.0, 1.36),
        0xE4A5 => (0.0, 0.2, 1.36),
        0xE4A8 => (1.17, 0.0, 0.37),
        0xE4A9 => (0.0, 1.17, 0.37),
        0xE4AC => (1.03, 0.01, 0.95),
        0xE4AD => (0.01, 1.03, 0.95),
        0xE4C0 => (1.33, 0.02, 2.43),
        0xE4C1 => (0.01, 1.35, 2.43),
        0xE4E3 => (0.05, 0.55, 1.15),
        0xE4E4 => (0.6, 0.05, 1.15),
        0xE4E5 => (1.5, 1.5, 1.1),
        0xE4E6 => (0.75, 1.0, 1.0),
        0xE4E7 => (0.75, 2.0, 1.3),
        0xE4E8 => (1.75, 2.0, 1.5),
        0xE4E9 => (1.75, 3.05, 1.7),
        0xE4EA => (2.8, 3.05, 1.95),
        0xE510 => (1.9, 0.2, 5.0),
        0xE520 => (1.11, 0.58, 1.47),
        0xE521 => (1.11, 0.05, 1.79),
        0xE522 => (1.79, 0.62, 1.47),
        0xE523 => (1.11, 0.01, 1.12),
        0xE524 => (1.1, 0.05, 0.93),
        0xE525 => (1.08, 0.05, 0.99),
        0xE526 => (1.11, 0.05, 1.24),
        0xE527 => (1.11, 0.58, 8.52),
        0xE528 => (1.11, 0.58, 7.1),
        0xE529 => (1.11, 0.58, 5.68),
        0xE52A => (1.11, 0.58, 4.3),
        0xE52B => (1.11, 0.58, 2.92),
        0xE52C => (1.11, 0.58, 3.31),
        0xE52D => (1.73, 0.67, 3.28),
        0xE52E => (1.79, 0.62, 3.09),
        0xE52F => (1.79, 0.62, 2.45),
        0xE530 => (1.79, 0.62, 3.33),
        0xE531 => (1.79, 0.62, 4.29),
        0xE532 => (1.79, 0.62, 5.25),
        0xE533 => (1.79, 0.62, 6.21),
        0xE534 => (1.79, 0.62, 2.49),
        0xE535 => (1.79, 0.62, 2.0),
        0xE536 => (1.79, 0.62, 2.43),
        0xE537 => (1.79, 0.62, 3.39),
        0xE538 => (1.79, 0.62, 4.81),
        0xE539 => (1.79, 0.62, 2.94),
        0xE53A => (1.79, 0.62, 4.31),
        0xE53B => (1.79, 0.62, 3.87),
        0xE53C => (1.79, 0.62, 2.51),
        0xE53D => (1.79, 0.62, 2.99),
        0xE566 => (1.57, 0.05, 2.1),
        0xE567 | 0xE568 => (0.88, 0.01, 1.85),
        0xE56C => (0.99, 0.01, 2.92),
        0xE56D => (1.29, 0.3, 2.94),
        0xE650 => (2.23, 0.04, 4.09),
        0xE655 => (1.81, 0.01, 1.81),
        0xE880..=0xE889 => (1.6, 0.2, 1.5),
        0xEAA4 => (0.85, 0.0, 1.1),
        // 竖过来用的，见 MusicFont
        0xEAA9 => (1.18, 0.15, 0.5),
        0xED10..=0xED15 => (1.04, 0.02, 0.95),
        // 文字，包括粗体
        0x21..=0xFF | 0xF021..=0xF0FF => (3.0, 0.85, 2.5),
        _ => (1.1, 1.1, 2.0),
    }
}

impl Sheet {
    /// 排成 width 宽的若干行。
    pub fn new(sc: &Score, width: f32) -> Sheet {
        let (mut s, mut gaps) = Sheet::lay(sc, width, &[]);
        // 两行谱表之间的记号放不下的行，拉开一点重排。跨谱表的连线会跟着变，偶尔要再来一两次
        for _ in 0..4 {
            let tight = |(s, g): (&System, &f32)| *g > s.bass_y + 0.1;
            if !s.systems.iter().zip(&gaps).any(tight) {
                break;
            }
            for (s, g) in s.systems.iter().zip(&mut gaps) {
                *g = g.max(s.bass_y);
            }
            (s, gaps) = Sheet::lay(sc, width, &gaps);
        }
        s
    }

    /// gaps 是每行两行谱表至少相距多少；返回记号需要的距离。
    fn lay(sc: &Score, width: f32, gaps: &[f32]) -> (Sheet, Vec<f32>) {
        let width = width.max(24.0);
        let clefs: Vec<Clef> = sc
            .notes
            .iter()
            .map(|n| clef_at(sc, n.start, n.staff))
            .collect();
        let room = arpeggio_room(sc);
        let bars = bars(sc, &clefs, &room);
        let sides = rest_sides(sc);
        // 换拍的那一行才写拍号
        let time = |m: usize| {
            let t = sc.measures[m].time;
            (m == 0 || sc.measures[m - 1].time != t).then_some(t)
        };
        let head_w = |m: usize| {
            let key = sc.measures[m].key.unsigned_abs() as f32;
            // 比 head() 略宽，从上一行延过来的连音线才有地方起头
            5.2 + key * 0.95 + if time(m).is_some() { 2.6 } else { 0.0 }
        };
        let rows = breaks(&bars, width, &head_w);

        // ---- 每行的拉伸系数 ----
        let total = |r: &Range<usize>, s: f32| -> f32 {
            let change: f32 = bars[r.start + 1..r.end].iter().map(|b| b.change).sum();
            change + bars[r.clone()].iter().map(|b| b.width(s)).sum::<f32>()
        };
        let tail = |r: &Range<usize>| bars.get(r.end).map_or(0.0, |b| b.change);
        let fit = |r: &Range<usize>| {
            let room = width - head_w(r.start) - tail(r);
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            while total(r, hi) < room && hi < 1000.0 {
                hi *= 2.0;
            }
            for _ in 0..24 {
                let s = (lo + hi) / 2.0;
                if total(r, s) < room { lo = s } else { hi = s }
            }
            lo
        };
        let mut stretch: Vec<f32> = rows.iter().map(&fit).collect();
        // 末行不拉满，疏密和前面差不多就行
        if let Some((last, rest)) = stretch.split_last_mut() {
            let mean = rest.iter().sum::<f32>() / rest.len().max(1) as f32;
            *last = last.min(if rest.is_empty() { 1.4 } else { mean });
        }

        // ---- 横向位置 ----
        let mut e = Engraving::blank(sc, 0.0, 0.0, 0.0);
        let mut spots = vec![
            Spot {
                row: 0,
                bass_y: 0.0
            };
            sc.measures.len()
        ];
        let mut edges = vec![];
        let mut at: Vec<Vec<(i64, f32)>> = vec![];
        let mut note_x = vec![0.0; sc.notes.len()];
        let mut rest_x = vec![0.0; sc.rests.len()];
        for (ri, r) in rows.iter().enumerate() {
            let least = gaps.get(ri).map_or(0.0, |g| g.min(20.0));
            let bass_y = bass_gap(sc, &clefs, &sides, r).max(least);
            for s in &mut spots[r.clone()] {
                *s = Spot { row: ri, bass_y };
            }
            e.row = ri;
            let left = head_w(r.start);
            let room = width - left - tail(r);
            // 一个小节就放不下时整体压缩
            let squeeze = (room / total(r, stretch[ri])).min(1.0);
            let mut x = left;
            let mut a: Vec<(i64, f32)> = vec![];
            for mi in r.clone() {
                let (m, bar) = (&sc.measures[mi], &bars[mi]);
                if mi > r.start {
                    let p = &sc.measures[mi - 1];
                    x += e.change(x + 0.7, p, m, bass_y);
                }
                let xs: Vec<f32> = bar
                    .place(stretch[ri])
                    .iter()
                    .map(|d| x + d * squeeze)
                    .collect();
                let end = *xs.last().unwrap();
                for (o, &ox) in bar.onsets.iter().zip(&xs) {
                    a.push((o.tick, ox));
                    for (st, c) in o.clef.iter().enumerate() {
                        if let (Some(c), Some((l, _))) = (c, o.reach[st]) {
                            e.small_clef(ox - l, st as u8, *c, bass_y);
                        }
                    }
                }
                for (st, c) in bar.clef.iter().enumerate() {
                    if let Some(c) = c {
                        e.small_clef(end - CLEF_W, st as u8, *c, bass_y);
                    }
                }
                let bar_line = |e: &mut Engraving, x: f32, t: f32| {
                    e.push(x, 0.1, Shape2::Line(x, 0.0, x, bass_y + 4.0, t), None)
                };
                if mi + 1 == sc.measures.len() {
                    bar_line(&mut e, end - 0.85, 0.16);
                    bar_line(&mut e, end - 0.25, 0.5);
                } else {
                    bar_line(&mut e, end - 0.08, 0.16);
                }
                x = end;
            }
            let end = sc.measures[r.end - 1].start + sc.measures[r.end - 1].len;
            a.push((end, x));
            if let Some(next) = sc.measures.get(r.end) {
                x += e.change(x + 0.7, &sc.measures[r.end - 1], next, bass_y);
            }
            edges.push((left - 0.1, x));
            at.push(a);
        }
        let x_of = |t: i64| {
            let a = &at[spots[sc.measure_at(t)].row];
            a[a.partition_point(|p| p.0 < t).min(a.len() - 1)].1
        };
        for (i, (x, n)) in note_x.iter_mut().zip(&sc.notes).enumerate() {
            let g = f32::from(n.grace);
            *x = x_of(n.start) - g * 1.15 - if n.grace > 0 { 0.5 + room[i] } else { 0.0 };
        }
        for (x, r) in rest_x.iter_mut().zip(&sc.rests) {
            *x = x_of(r.start);
            if r.full_measure {
                // 整小节休止写在两条小节线正中
                let a = &at[spots[sc.measure_at(r.start)].row];
                let m = &sc.measures[sc.measure_at(r.start)];
                let i = a.partition_point(|p| p.0 < m.start);
                let end = a.partition_point(|p| p.0 < m.start + m.len);
                *x = (a[i].1 - 1.5 + a[end.min(a.len() - 1)].1) / 2.0;
            }
        }
        e.times = at;
        let gaps = e.symbols(sc, &clefs, (&note_x, &rest_x), &spots, &edges);
        let mut at = std::mem::take(&mut e.times);

        // ---- 归到各行 ----
        let mut sheet = Sheet {
            systems: vec![],
            prims: vec![],
        };
        for (ri, body) in e.into_rows(rows.len()).into_iter().enumerate() {
            let r = rows[ri].clone();
            let m = &sc.measures[r.start];
            let (bass_y, right) = (spots[r.start].bass_y, edges[ri].1);
            let first = sheet.prims.len();
            let mut add = |x: f32, x1: f32, s: Shape2, faint: bool| {
                sheet.prims.push(Prim {
                    x,
                    x1,
                    s,
                    tint: None,
                    faint,
                })
            };
            for y in [0.0, bass_y] {
                for l in 0..5 {
                    let y = y + l as f32;
                    add(1.0, right, Shape2::Line(1.0, y, right, y, 0.11), true);
                }
            }
            add(
                1.0,
                1.2,
                Shape2::Line(1.08, 0.0, 1.08, bass_y + 4.0, 0.16),
                false,
            );
            // 花括号的 y 就是它的高度，由绘制的一方拉伸
            let brace = Shape2::Glyph(sym::BRACE, 0.1, bass_y + 4.0, 1.0);
            add(0.0, 1.0, brace, false);
            if ri > 0 {
                for (i, d) in m.number.chars().filter_map(|c| c.to_digit(10)).enumerate() {
                    let g = char::from_u32(0xE880 + d).unwrap();
                    let x = 1.0 + i as f32 * 0.95;
                    add(x, x + 1.0, Shape2::Glyph(g, x, -1.7, 0.85), true);
                }
            }
            sheet
                .prims
                .extend(head(m.clefs, m.key, time(r.start), bass_y).1);
            sheet.prims.extend(body);
            let (mut top, mut bottom) = (-3.0f32, bass_y + 5.0);
            for p in &sheet.prims[first..] {
                let (a, b) = match p.s {
                    Shape2::Glyph(sym::BRACE, ..) => continue,
                    _ => extent(p),
                };
                top = top.min(a);
                bottom = bottom.max(b);
            }
            sheet.systems.push(System {
                measures: r,
                prims: first..sheet.prims.len(),
                bass_y,
                top,
                bottom,
                right,
                start: m.start,
                at: std::mem::take(&mut at[ri]),
            });
        }
        (sheet, gaps)
    }

    pub fn system_at(&self, tick: f64) -> usize {
        self.systems
            .partition_point(|s| s.start as f64 <= tick)
            .saturating_sub(1)
    }

    pub fn system_of(&self, measure: usize) -> usize {
        self.systems
            .partition_point(|s| s.measures.end <= measure)
            .min(self.systems.len() - 1)
    }

    /// 播放位置在所在那一行里的横坐标。
    pub fn x_at(&self, tick: f64) -> f32 {
        let a = &self.systems[self.system_at(tick)].at;
        let i = a.partition_point(|a| a.0 as f64 <= tick).max(1);
        let (t0, x0) = a[i - 1];
        match a.get(i) {
            Some(&(t1, x1)) => {
                let k = (tick - t0 as f64) / (t1 - t0).max(1) as f64;
                x0 + (x1 - x0) * k.clamp(0.0, 1.0) as f32
            }
            None => x0,
        }
    }

    /// 离 x 最近的起音。
    pub fn tick_at(&self, system: usize, x: f32) -> i64 {
        let a = &self.systems[system].at;
        a[..a.len() - 1]
            .iter()
            .min_by(|p, q| (p.1 - x).abs().total_cmp(&(q.1 - x).abs()))
            .map_or(self.systems[system].start, |p| p.0)
    }
}

/// 一行里两行谱表的距离：同一拍前后，上谱表垂下来的音和符杆不碰到下谱表伸上去的。
fn bass_gap(sc: &Score, clefs: &[Clef], sides: &[Option<(f32, f32)>], r: &Range<usize>) -> f32 {
    let (from, last) = (sc.measures[r.start].start, &sc.measures[r.end - 1]);
    let end = last.start + last.len;
    let a = sc.notes.partition_point(|n| n.start < from);
    let b = sc.notes.partition_point(|n| n.start < end);
    // 每拍里上谱表的最低处、下谱表的最高处
    let mut beats = vec![(5.0f32, -1.0f32); ((end - from) / TPQ) as usize + 1];
    // 在两行谱表之间来回的声部，符杠就在中间，符杆不必算足
    let mut voices: HashMap<(usize, u16), u8> = HashMap::new();
    for n in &sc.notes[a..b] {
        *voices.entry((sc.measure_at(n.start), n.voice)).or_default() |= 1 << (n.staff & 1);
    }
    for (n, c) in sc.notes[a..b].iter().zip(&clefs[a..b]) {
        let y = (c.top_step() - n.step) as f32 / 2.0;
        let stem = match n.shape.base {
            0 => 0.0,
            _ if voices[&(sc.measure_at(n.start), n.voice)] == 3 => 1.5,
            _ => 3.9,
        };
        let up = n.grace > 0 || n.stem_up.unwrap_or(y > 2.0);
        let e = &mut beats[((n.start - from) / TPQ) as usize];
        if n.staff == 0 {
            e.0 = e.0.max(y + if up { 0.5 } else { stem });
        } else {
            e.1 = e.1.min(y - if up { stem } else { 0.5 });
        }
    }
    // 让到两行谱表中间来的休止符，在同拍别的声部外面
    for (q, side) in sc.rests.iter().zip(sides) {
        let Some((dir, away)) = *side else { continue };
        let inner = if q.staff == 0 { 1.0 } else { -1.0 };
        if dir != inner || !(from..end).contains(&q.start) {
            continue;
        }
        let (g, mid) = rest_glyph(q);
        let (up, down, _) = glyph_extent(g);
        let i = sc.notes.partition_point(|n| n.start < q.start);
        let j = sc.notes.partition_point(|n| n.start <= q.start);
        let y = sc.notes[i..j]
            .iter()
            .zip(&clefs[i..j])
            .filter(|(n, _)| n.staff == q.staff && n.voice != q.voice)
            .map(|(n, c)| {
                let y = (c.top_step() - n.step) as f32 / 2.0;
                // 符杆也朝中间时，还要越过它和符杠
                let stem = n.shape.base > 0 && n.stem_up == Some(q.staff == 1);
                y + inner * if stem { 3.9 } else { 0.65 }
            });
        let e = &mut beats[((q.start - from) / TPQ) as usize];
        if q.staff == 0 {
            let y = y.fold(mid + away, |a, y| a.max((y + up).ceil()));
            e.0 = e.0.max(y + down);
        } else {
            let y = y.fold(mid - away, |a, y| a.min((y - down).floor()));
            e.1 = e.1.min(y - up);
        }
    }
    beats
        .windows(2)
        .map(|w| w[0].0.max(w[1].0) - w[0].1.min(w[1].1) + 0.8)
        .fold(9.5, f32::max)
        .min(20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 行距按 glyph_extent 算，它必须盖得住真正的字形。
    #[test]
    fn extents_cover_the_font() {
        let data = include_bytes!("../assets/font/Bravura.otf");
        let face = ttf_parser::Face::parse(data, 0).unwrap();
        let k = 4.0 / f32::from(face.units_per_em());
        let used = [
            0xE050..=0xE050,
            0xE05C..=0xE05C,
            0xE062..=0xE062,
            0xE080..=0xE089,
            0xE0A2..=0xE0A4,
            0xE1E7..=0xE1E7,
            0xE240..=0xE249,
            0xE260..=0xE264,
            0xE4A0..=0xE4A5,
            0xE4A8..=0xE4A9,
            0xE4AC..=0xE4AD,
            0xE4C0..=0xE4C1,
            0xE4E3..=0xE4EA,
            0xE510..=0xE510,
            0xE520..=0xE53D,
            0xE566..=0xE568,
            0xE56C..=0xE56D,
            0xE650..=0xE650,
            0xE655..=0xE655,
            0xE880..=0xE889,
            0xEAA4..=0xEAA4,
            0xED10..=0xED15,
        ];
        for c in used.into_iter().flatten().filter_map(char::from_u32) {
            let b = face.glyph_index(c).and_then(|g| face.glyph_bounding_box(g));
            let b = b.unwrap();
            let (up, down) = (f32::from(b.y_max) * k, -f32::from(b.y_min) * k);
            let (u, d, r) = glyph_extent(c);
            let right = f32::from(b.x_max) * k;
            assert!(r > right - 0.01, "{c:?} {right}");
            assert!(u > up - 0.01 && d > down - 0.01, "{c:?} {up} {down}");
            assert!(u < up + 1.2 && d < down + 1.2, "{c:?} {up} {down}");
        }
    }
}
