//! 五线谱排版与绘制。
//!
//! 整首曲子排成一条无限长的横幅，坐标单位是「线间距」(space)；绘制时按播放位置横向平移。
//! 每个小节内部匀速，小节之间的宽度按最密的音符决定，所以滚动既平稳又不会挤在一起。

use crate::dynamics_draw::BOLD;
use crate::marks_draw::{self, arpeggio_room};
use crate::score::*;
use crate::sheet::{extent, glyph_extent};
use std::collections::HashMap;
use tiny_skia::{
    Color, FillRule, Paint, Path, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke,
    Transform,
};

pub(crate) const HEAD_W: f32 = 1.18;

pub mod sym {
    pub const BLACK: char = '\u{E0A4}';
    pub const HALF: char = '\u{E0A3}';
    pub const WHOLE: char = '\u{E0A2}';
    pub const G: char = '\u{E050}';
    pub const F: char = '\u{E062}';
    pub const C: char = '\u{E05C}';
    pub const DOT: char = '\u{E1E7}';
    pub const BRACE: char = '\u{E000}';
    pub const OTTAVA: char = '\u{E510}';
    pub const REST_WHOLE: char = '\u{E4E3}';
    pub const REST_HALF: char = '\u{E4E4}';
}

fn accidental_glyph(a: i32) -> char {
    match a {
        i32::MIN..=-2 => '\u{E264}',
        -1 => '\u{E260}',
        0 => '\u{E261}',
        1 => '\u{E262}',
        _ => '\u{E263}',
    }
}

fn clef_glyph(c: Clef) -> (char, f32) {
    match c {
        Clef::G => (sym::G, 3.0),
        Clef::F => (sym::F, 1.0),
        Clef::Alto => (sym::C, 2.0),
        Clef::Tenor => (sym::C, 1.0),
    }
}

/// 某个图元属于哪次发声，用来跟随播放变色。
#[derive(Clone, Copy, Debug)]
pub struct Tint {
    pub start: i64,
    pub end: i64,
    pub hand: u8,
}

#[derive(Clone, Debug)]
pub enum Shape2 {
    /// 字符、x、y、缩放
    Glyph(char, f32, f32, f32),
    /// 直线：x0 y0 x1 y1 粗细
    Line(f32, f32, f32, f32, f32),
    /// 符杠：左上 x y、右上 x y、厚度
    Beam(f32, f32, f32, f32, f32),
    /// 延音线、连线：x0 x1 左端 y 弧高（负数向上）、右端比左端低多少
    Tie(f32, f32, f32, f32, f32),
}

/// 一个图元。x、x1 是用来裁剪的横向范围；y 坐标以上谱表最上线为 0，向下为正。
#[derive(Clone, Debug)]
pub struct Prim {
    pub x: f32,
    pub x1: f32,
    pub s: Shape2,
    pub tint: Option<Tint>,
    pub faint: bool,
}

pub struct Theme {
    pub bg: Option<[u8; 3]>,
    pub staff: [u8; 3],
    pub ink: [u8; 3],
    pub hands: [[u8; 3]; 2],
    pub done: [[u8; 3]; 2],
    pub playhead: [u8; 3],
}

pub struct Engraving {
    prims: Vec<Prim>,
    max_w: f32,
    anchors: Vec<(i64, f32)>,
    measure_x: Vec<f32>,
    /// 下谱表最上线的 y
    pub bass_y: f32,
    pub top: f32,
    pub bottom: f32,
    heads: Vec<(Clef, Clef, i32, (u32, u32))>,
    starts: Vec<i64>,
    /// 正在画第几行，以及每个图元所在的行；只有分行排版（sheet.rs）用得到
    pub(crate) row: usize,
    rows: Vec<usize>,
    /// 每行里各个时刻的横坐标，画力度时用
    pub(crate) times: Vec<Vec<(i64, f32)>>,
}

fn staff_y(staff: u8, clef: Clef, step: i32, bass_y: f32) -> f32 {
    (clef.top_step() - step) as f32 / 2.0 + if staff == 1 { bass_y } else { 0.0 }
}

/// 调号各记号在谱表上的 y。
fn key_ys(key: i32, clef: Clef) -> Vec<f32> {
    const SHARP: [i32; 7] = [38, 35, 39, 36, 33, 37, 34]; // F5 C5 G5 D5 A4 E5 B4
    const FLAT: [i32; 7] = [34, 37, 33, 36, 32, 35, 31]; // B4 E5 A4 D5 G4 C5 F4
    let shift = match clef {
        Clef::G => 0,
        Clef::F => 14,
        Clef::Alto => 7,
        Clef::Tenor => 7,
    };
    let list = if key > 0 { &SHARP } else { &FLAT };
    list.iter()
        .take(key.unsigned_abs() as usize)
        .map(|s| (clef.top_step() - (s - shift)) as f32 / 2.0)
        .collect()
}

/// 一个小节排在哪一行、那一行下谱表最上线的 y。横幅里全是第 0 行。
#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub row: usize,
    pub bass_y: f32,
}

/// 一行里的一段八度记号。
pub(crate) struct Ottava {
    /// 行、谱表
    pub at: (usize, u8),
    /// 正数在上方
    pub shift: i8,
    pub x0: f32,
    pub x1: f32,
    /// 虚线的高度
    pub y: f32,
    /// 下一行还接着，虚线画到行尾，不收口
    pub open: bool,
}

pub(crate) struct Chord {
    pub at: Spot,
    pub staff: u8,
    pub voice: u16,
    pub start: i64,
    pub grace: u8,
    pub notes: Vec<usize>,
    pub x: f32,
    up: bool,
    /// 靠近符杆根部、梢部的音头 y
    pub lo: f32,
    pub hi: f32,
    /// 符杆实际朝上；跨谱表的符杠组里可能和 up 不同
    pub stem: bool,
    /// 音头和临时记号最左边的 x
    pub left: f32,
}

/// tick 时某个谱表所用的谱号。
pub(crate) fn clef_at(sc: &Score, tick: i64, staff: u8) -> Clef {
    let ms = &sc.measures[sc.measure_at(tick)];
    sc.clef_changes
        .iter()
        .rfind(|c| c.1 == staff && c.0 >= ms.start && c.0 <= tick)
        .map_or(ms.clefs[staff as usize], |c| c.2)
}

/// 符杠把哪些和弦连在一起。lows 是各个和弦最低的音，返回的是它们的下标。
fn beam_groups(sc: &Score, lows: &[usize]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut open: HashMap<(u16, bool), usize> = HashMap::new();
    for (ci, &low) in lows.iter().enumerate() {
        let n = &sc.notes[low];
        let key = (n.voice, n.grace > 0);
        match n.beam {
            Beam::Begin => {
                open.insert(key, groups.len());
                groups.push(vec![ci]);
            }
            Beam::Continue => {
                if let Some(&g) = open.get(&key) {
                    groups[g].push(ci);
                }
            }
            Beam::End => {
                if let Some(g) = open.remove(&key) {
                    groups[g].push(ci);
                }
            }
            Beam::None => {}
        }
    }
    groups.retain(|g| g.len() >= 2);
    groups
}

/// 哪些音自己带符尾：没有写符杠，或者写了却凑不成一组。
pub(crate) fn flagged(sc: &Score) -> Vec<bool> {
    let mut map: HashMap<(i64, u8, u8, u16), usize> = HashMap::new();
    let mut lows: Vec<usize> = vec![];
    let chord: Vec<usize> = (sc.notes.iter().enumerate())
        .map(|(i, n)| {
            let c = *map
                .entry((n.start, n.grace, n.staff, n.voice))
                .or_insert_with(|| {
                    lows.push(i);
                    lows.len() - 1
                });
            if n.step < sc.notes[lows[c]].step {
                lows[c] = i;
            }
            c
        })
        .collect();
    let mut flag: Vec<bool> = lows.iter().map(|&i| sc.notes[i].shape.base >= 3).collect();
    for c in beam_groups(sc, &lows).into_iter().flatten() {
        flag[c] = false;
    }
    chord.into_iter().map(|c| flag[c]).collect()
}

/// 休止符的字形，以及单声部时它在谱表里的 y。
pub(crate) fn rest_glyph(r: &Rest) -> (char, f32) {
    let base = if r.full_measure {
        0
    } else {
        r.shape.base.min(7)
    };
    let g = char::from_u32(sym::REST_WHOLE as u32 + u32::from(base)).unwrap();
    (g, if base == 0 { 1.0 } else { 2.0 })
}

/// 每个休止符该往哪边让：-1 上、1 下，以及先让几间；没有别的声部时为 0，留在谱表中间。
/// 几个声部同时有一样的休止符时只画一个，其余为 None。
pub(crate) fn rest_sides(sc: &Score) -> Vec<Option<(f32, f32)>> {
    let mut order: Vec<usize> = (0..sc.rests.len()).collect();
    order.sort_by_key(|&i| sc.measure_at(sc.rests[i].start));
    let mut out = vec![None; sc.rests.len()];
    for group in order
        .chunk_by(|&a, &b| sc.measure_at(sc.rests[a].start) == sc.measure_at(sc.rests[b].start))
    {
        let m = &sc.measures[sc.measure_at(sc.rests[group[0]].start)];
        let a = sc.notes.partition_point(|n| n.start < m.start);
        let b = sc.notes.partition_point(|n| n.start < m.start + m.len);
        for (k, &i) in group.iter().enumerate() {
            let r = &sc.rests[i];
            let same = |j: usize| {
                let q = &sc.rests[j];
                (q.start, q.staff, q.shape.base, q.shape.dots, q.full_measure)
                    == (r.start, r.staff, r.shape.base, r.shape.dots, r.full_measure)
            };
            if group[..k].iter().any(|&j| same(j)) {
                continue;
            }
            let own: Vec<u16> = group
                .iter()
                .filter(|&&j| same(j))
                .map(|&j| sc.rests[j].voice)
                .collect();
            let meets = |start: i64, dur: i64, staff: u8, voice: u16| {
                staff == r.staff
                    && start < r.start + r.dur
                    && r.start < start + dur
                    && !own.contains(&voice)
            };
            let notes = &sc.notes[a..b];
            let mut others: Vec<u16> = notes
                .iter()
                .filter(|n| meets(n.start, n.dur, n.staff, n.voice))
                .map(|n| n.voice)
                .collect();
            let away = if others.is_empty() { 1.0 } else { 2.0 };
            if others.is_empty() {
                let rests = group.iter().map(|&j| &sc.rests[j]);
                others = rests
                    .filter(|q| meets(q.start, q.dur, q.staff, q.voice))
                    .map(|q| q.voice)
                    .collect();
            }
            if others.is_empty() {
                out[i] = Some((0.0, 0.0));
                continue;
            }
            // 比邻近的音谁高、这个小节里符杆的方向，都分不出就看声部的次序
            let lane = |voices: &[u16]| {
                let mut stems = [false; 2];
                let mut near: Option<(i64, i32)> = None;
                for n in notes {
                    if n.staff != r.staff || n.grace > 0 || !voices.contains(&n.voice) {
                        continue;
                    }
                    if let Some(up) = n.stem_up {
                        stems[usize::from(up)] = true;
                    }
                    let far = (n.start - r.start).abs();
                    if near.is_none_or(|(d, _)| far < d) {
                        near = Some((far, n.step));
                    }
                }
                let stem = i32::from(stems[1]) - i32::from(stems[0]);
                (stem, near.map(|n| n.1))
            };
            let (p, q) = (lane(&own), lane(&others));
            let up = match (p.1, q.1) {
                // 两个声部符杆一上一下时听符杆的，除非音高差得很远
                (Some(a), Some(b)) if a != b && (p.0 * q.0 >= 0 || (a - b).abs() >= 5) => a > b,
                _ if p.0 != q.0 => p.0 > q.0,
                _ => own.iter().min() < others.iter().min(),
            };
            // 全休止符往上一间就挂在最上面一条线上了
            let away = if up && rest_glyph(r).0 == sym::REST_WHOLE {
                1.0
            } else {
                away
            };
            out[i] = Some((if up { -1.0 } else { 1.0 }, away));
        }
    }
    out
}

/// 音符已经占住的地方，按横向每 CELL 间一格存放。框是左、上、右、下。
struct Ink(HashMap<(usize, i32), Vec<[f32; 4]>>);

impl Ink {
    const CELL: f32 = 4.0;

    fn new(prims: &[Prim], rows: &[usize]) -> Ink {
        let mut ink = Ink(HashMap::new());
        for (p, &row) in prims.iter().zip(rows).filter(|(p, _)| p.tint.is_some()) {
            let (top, bottom) = extent(p);
            match p.s {
                Shape2::Glyph(c, x, _, s) => {
                    ink.add(row, [x, top, x + glyph_extent(c).2 * s, bottom])
                }
                Shape2::Line(x, ..) => ink.add(row, [x, top, x, bottom]),
                // 斜的符杠一小段一小段地算
                Shape2::Beam(x0, y0, x1, y1, t) => {
                    let n = (x1 - x0).ceil().max(1.0);
                    for i in 0..n as i32 {
                        let at = |i: i32| {
                            let k = i as f32 / n;
                            (x0 + (x1 - x0) * k, y0 + (y1 - y0) * k)
                        };
                        let ((xa, ya), (xb, yb)) = (at(i), at(i + 1));
                        ink.add(row, [xa, ya.min(yb), xb, ya.max(yb) + t]);
                    }
                }
                Shape2::Tie(..) => {}
            }
        }
        ink
    }

    fn cells(b: [f32; 4]) -> std::ops::RangeInclusive<i32> {
        (b[0] / Ink::CELL).floor() as i32..=(b[2] / Ink::CELL).floor() as i32
    }

    fn add(&mut self, row: usize, b: [f32; 4]) {
        for c in Ink::cells(b) {
            self.0.entry((row, c)).or_default().push(b);
        }
    }

    /// 上下还要留一点空。
    fn clear(&self, row: usize, [x0, y0, x1, y1]: [f32; 4]) -> bool {
        let b = [x0 - 0.1, y0 - 0.15, x1 + 0.1, y1 + 0.15];
        Ink::cells(b)
            .filter_map(|c| self.0.get(&(row, c)))
            .flatten()
            .all(|o| o[0] > b[2] || b[0] > o[2] || o[1] > b[3] || b[1] > o[3])
    }
}

impl Engraving {
    /// 还没有画任何东西的一张纸。
    pub(crate) fn blank(sc: &Score, bass_y: f32, top: f32, bottom: f32) -> Engraving {
        Engraving {
            prims: vec![],
            max_w: 0.0,
            anchors: vec![],
            measure_x: vec![],
            bass_y,
            top,
            bottom,
            heads: sc
                .measures
                .iter()
                .map(|m| (m.clefs[0], m.clefs[1], m.key, m.time))
                .collect(),
            starts: sc.measures.iter().map(|m| m.start).collect(),
            row: 0,
            rows: vec![],
            times: vec![],
        }
    }

    pub fn new(sc: &Score) -> Engraving {
        let (e, gap) = Engraving::lay(sc, 0.0);
        // 两行谱表之间的记号放不下，就拉开一点重排
        if gap > e.bass_y + 0.1 {
            Engraving::lay(sc, gap.min(14.0)).0
        } else {
            e
        }
    }

    /// 两行谱表至少相距 least；返回记号需要的距离。
    fn lay(sc: &Score, least: f32) -> (Engraving, f32) {
        // 每个音当时所用的谱号
        let clefs: Vec<Clef> = sc
            .notes
            .iter()
            .map(|n| clef_at(sc, n.start, n.staff))
            .collect();
        // 两行谱表之间按加线多少留空
        let (mut treble_low, mut bass_high, mut top, mut bass_low) =
            (5.0f32, -1.0f32, -2.0f32, 6.0f32);
        for (n, &c) in sc.notes.iter().zip(&clefs) {
            let y = staff_y(0, c, n.step, 0.0);
            if n.staff == 0 {
                treble_low = treble_low.max(y);
                top = top.min(y - 1.0);
            } else {
                bass_high = bass_high.min(y);
                bass_low = bass_low.max(y + 1.0);
            }
        }
        let bass_y = (treble_low + 2.5 - bass_high).clamp(9.5, 13.5).max(least);
        let mut e = Engraving::blank(
            sc,
            bass_y,
            (top - 1.0).max(-7.0),
            (bass_y + bass_low + 1.0).min(bass_y + 11.0),
        );

        // ---- 横向位置 ----
        let flags = flagged(sc);
        let room = arpeggio_room(sc);
        let mut x = 0.0f32;
        let mut note_x = vec![0.0f32; sc.notes.len()];
        let mut rest_x = vec![0.0f32; sc.rests.len()];
        let mut clef_x = vec![];
        let (mut ni, mut ri) = (0, 0);
        let mut rests_sorted: Vec<usize> = (0..sc.rests.len()).collect();
        rests_sorted.sort_by_key(|&i| sc.rests[i].start);
        for (mi, m) in sc.measures.iter().enumerate() {
            let end = m.start + m.len;
            let n0 = ni;
            while ni < sc.notes.len() && sc.notes[ni].start < end {
                ni += 1;
            }
            let ns = n0..ni;
            // 小节开头的预留：小节线、临时记号、倚音、换调换拍
            let first_acc = ns
                .clone()
                .filter(|&i| sc.notes[i].start == m.start && sc.notes[i].accidental.is_some())
                .count()
                .min(3);
            let first_grace = ns
                .clone()
                .filter(|&i| sc.notes[i].start == m.start)
                .map(|i| sc.notes[i].grace)
                .max()
                .unwrap_or(0);
            let first_wave = ns
                .clone()
                .filter(|&i| sc.notes[i].start == m.start)
                .map(|i| room[i])
                .fold(0.0, f32::max);
            let mut lead = 1.5 + first_acc as f32 * 0.9 + f32::from(first_grace) * 1.1 + first_wave;
            let prev = mi.checked_sub(1).map(|p| &sc.measures[p]);
            let line_x = x;
            let mut cx = x + 0.7;
            if let Some(p) = prev {
                cx += e.change(cx, p, m, bass_y);
                e.push(
                    line_x,
                    0.1,
                    Shape2::Line(line_x, 0.0, line_x, bass_y + 4.0, 0.16),
                    None,
                );
                for (i, ch) in m.number.chars().filter(|c| c.is_ascii_digit()).enumerate() {
                    let g = char::from_u32(0xE880 + ch.to_digit(10).unwrap()).unwrap();
                    e.push(
                        line_x,
                        1.0,
                        Shape2::Glyph(g, line_x + 0.1 + i as f32 * 0.85, -1.3, 0.75),
                        None,
                    );
                    e.prims.last_mut().unwrap().faint = true;
                }
            }
            lead += cx - (line_x + 0.7);
            let x0 = x + lead;
            e.measure_x.push(x0);

            // 本小节最小的起音间隔决定密度
            let mut on: Vec<i64> = ns
                .clone()
                .filter(|&i| sc.notes[i].grace == 0)
                .map(|i| sc.notes[i].start)
                .collect();
            let mut rs = vec![];
            while ri < rests_sorted.len() && sc.rests[rests_sorted[ri]].start < end {
                rs.push(rests_sorted[ri]);
                on.push(sc.rests[rests_sorted[ri]].start);
                ri += 1;
            }
            on.push(end);
            on.sort();
            on.dedup();
            let has_acc = ns
                .clone()
                .any(|i| sc.notes[i].accidental.is_some() || room[i] > 0.0);
            let min_gap = on
                .windows(2)
                .map(|w| w[1] - w[0])
                .filter(|g| *g >= TPQ / 16)
                .min()
                .unwrap_or(TPQ) as f32
                / TPQ as f32;
            // 符尾后面跟着临时记号，要多留一点
            let has_flag = has_acc
                && ns.clone().filter(|&i| flags[i]).any(|i| {
                    let a = &sc.notes[i];
                    sc.notes[ns.clone()].iter().any(|b| {
                        b.accidental.is_some()
                            && b.staff == a.staff
                            && (1..=a.dur).contains(&(b.start - a.start))
                    })
                });
            let (gap, most) = match (has_flag, has_acc) {
                (true, _) => (3.7, 32.0),
                (_, true) => (3.2, 26.0),
                _ => (2.3, 26.0),
            };
            let ppq = (gap / min_gap).clamp(4.5, most) / TPQ as f32;
            let xt = |t: i64| x0 + (t - m.start) as f32 * ppq;
            for i in ns.clone() {
                note_x[i] = xt(sc.notes[i].start)
                    - f32::from(sc.notes[i].grace) * 1.15
                    - if sc.notes[i].grace > 0 {
                        0.5 + room[i]
                    } else {
                        0.0
                    };
            }
            for &r in &rs {
                rest_x[r] = if sc.rests[r].full_measure {
                    x0 + m.len as f32 * ppq / 2.0 - 0.5
                } else {
                    xt(sc.rests[r].start)
                };
            }
            for t in &on[..on.len() - 1] {
                e.anchors.push((*t, xt(*t)));
            }
            if on.first() != Some(&m.start) {
                e.anchors.push((m.start, x0));
            }
            for c in sc
                .clef_changes
                .iter()
                .filter(|c| c.0 >= m.start && c.0 < end)
            {
                clef_x.push((xt(c.0) - 2.6, c.1, c.2));
            }
            x = x0 + m.len as f32 * ppq + 0.3;
        }
        e.anchors.push((sc.end_tick(), x));
        e.anchors.sort_by_key(|a| a.0);
        // 终止线
        e.push(x, 1.0, Shape2::Line(x, 0.0, x, bass_y + 4.0, 0.16), None);
        e.push(
            x,
            1.0,
            Shape2::Line(x + 0.6, 0.0, x + 0.6, bass_y + 4.0, 0.5),
            None,
        );
        for (cx, st, c) in clef_x {
            e.small_clef(cx, st, c, bass_y);
        }

        let spots = vec![Spot { row: 0, bass_y }; sc.measures.len()];
        e.times = vec![e.anchors.clone()];
        let gap = e.symbols(sc, &clefs, (&note_x, &rest_x), &spots, &[])[0];
        e.finish();
        (e, gap)
    }

    /// 换调、换拍的记号，返回占用的宽度。
    pub(crate) fn change(&mut self, x: f32, p: &Measure, m: &Measure, bass_y: f32) -> f32 {
        let mut cx = x;
        if p.key != m.key {
            let (k, glyph) = if m.key == 0 {
                (p.key, accidental_glyph(0))
            } else {
                (m.key, accidental_glyph(m.key.signum()))
            };
            for st in 0..2u8 {
                for (i, y) in key_ys(k, m.clefs[st as usize]).into_iter().enumerate() {
                    self.push(
                        cx + i as f32 * 0.95,
                        1.0,
                        Shape2::Glyph(
                            glyph,
                            cx + i as f32 * 0.95,
                            y + if st == 1 { bass_y } else { 0.0 },
                            1.0,
                        ),
                        None,
                    );
                }
            }
            cx += k.unsigned_abs() as f32 * 0.95 + 0.6;
        }
        if p.time != m.time {
            for st in 0..2 {
                self.time_sig(cx, if st == 1 { bass_y } else { 0.0 }, m.time);
            }
            cx += 2.4;
        }
        cx - x
    }

    /// 小节中途或末尾换谱号的小号谱号。
    pub(crate) fn small_clef(&mut self, x: f32, staff: u8, c: Clef, bass_y: f32) {
        let (g, y) = clef_glyph(c);
        self.push(
            x,
            2.0,
            Shape2::Glyph(g, x, y + if staff == 1 { bass_y } else { 0.0 }, 0.75),
            None,
        );
    }

    /// 横向位置定好之后，画音符、休止符和它们之间的连线。edges 是每行左右两端的 x，
    /// 跨行的连线在那里断开。返回每行的两行谱表至少要离多远才放得下记号。
    pub(crate) fn symbols(
        &mut self,
        sc: &Score,
        clefs: &[Clef],
        (note_x, rest_x): (&[f32], &[f32]),
        spots: &[Spot],
        edges: &[(f32, f32)],
    ) -> Vec<f32> {
        let e = self;
        let first = e.prims.len();
        let y_of = |i: usize| {
            let n = &sc.notes[i];
            staff_y(
                n.staff,
                clefs[i],
                n.step,
                spots[sc.measure_at(n.start)].bass_y,
            )
        };

        // ---- 发声区间，用于变色 ----
        let mut sounding: HashMap<(u8, u8), Vec<(i64, i64)>> = HashMap::new();
        for p in &sc.play {
            sounding
                .entry((p.hand, p.midi))
                .or_default()
                .push((p.start, p.end));
        }
        let tint = |i: usize| {
            let n = &sc.notes[i];
            // 导入的 MIDI 量化后与实际起音略有差别，取最近的
            let (start, end) = sounding
                .get(&(n.staff, n.midi))
                .and_then(|v| {
                    let k = v.partition_point(|s| s.0 <= n.start);
                    [k.checked_sub(1), Some(k)]
                        .into_iter()
                        .flatten()
                        .filter_map(|k| v.get(k))
                        .min_by_key(|s| (s.0 - n.start).abs())
                        .copied()
                })
                .filter(|s| (s.0 - n.start).abs() < TPQ / 3)
                .unwrap_or((n.start, n.start + n.dur));
            // 延音线后半的音头，变色时间跟着自己的位置
            if n.tie_stop {
                Tint {
                    start: n.start,
                    end: n.start + n.dur,
                    hand: n.staff,
                }
            } else {
                Tint {
                    start,
                    end,
                    hand: n.staff,
                }
            }
        };

        // ---- 和弦 ----
        let mut map: HashMap<(i64, u8, u8, u16), usize> = HashMap::new();
        let mut chords: Vec<Chord> = vec![];
        for (i, n) in sc.notes.iter().enumerate() {
            let k = (n.start, n.grace, n.staff, n.voice);
            let c = *map.entry(k).or_insert_with(|| {
                chords.push(Chord {
                    at: spots[sc.measure_at(n.start)],
                    staff: n.staff,
                    voice: n.voice,
                    start: n.start,
                    grace: n.grace,
                    notes: vec![],
                    x: note_x[i],
                    up: true,
                    lo: 0.0,
                    hi: 0.0,
                    stem: true,
                    left: 0.0,
                });
                chords.len() - 1
            });
            chords[c].notes.push(i);
        }
        for c in &mut chords {
            c.notes.sort_by_key(|&i| sc.notes[i].step);
            c.lo = y_of(c.notes[0]);
            c.hi = y_of(*c.notes.last().unwrap());
            let mid = if c.staff == 1 { c.at.bass_y + 2.0 } else { 2.0 };
            c.up = c.grace > 0
                || c.notes
                    .iter()
                    .find_map(|&i| sc.notes[i].stem_up)
                    .unwrap_or((c.lo + c.hi) / 2.0 > mid);
        }
        // 两声部相差二度时，把朝下的声部错开
        let ups: HashMap<(i64, u8), f32> = chords
            .iter()
            .filter(|c| c.up && c.grace == 0)
            .map(|c| ((c.start, c.staff), c.lo))
            .collect();
        let shifted: Vec<bool> = chords
            .iter()
            .map(|c| {
                !c.up
                    && ups
                        .get(&(c.start, c.staff))
                        .is_some_and(|lo| (c.hi - lo).abs() < 0.75 && (c.hi - lo).abs() > 0.1)
            })
            .collect();
        for (c, s) in chords.iter_mut().zip(shifted) {
            if s {
                c.x += HEAD_W;
            }
        }

        // ---- 音头、加线、附点、临时记号 ----
        let mut acc_cols: HashMap<(i64, u8, u8), Vec<Vec<f32>>> = HashMap::new();
        for c in &mut chords {
            e.row = c.at.row;
            let sc_ = if c.grace > 0 { 0.62 } else { 1.0 };
            let w = HEAD_W * sc_;
            let left = c.x - w / 2.0;
            c.left = left - if c.up { 0.0 } else { 0.1 };
            let staff0 = if c.staff == 1 { c.at.bass_y } else { 0.0 };
            let order: Vec<usize> = if c.up {
                c.notes.clone()
            } else {
                c.notes.iter().rev().cloned().collect()
            };
            let left_disp = !c.up
                && order
                    .windows(2)
                    .any(|p| (sc.notes[p[0]].step - sc.notes[p[1]].step).abs() == 1);
            let (mut prev, mut prev_off) = (i32::MIN / 2, false);
            for i in order {
                let n = &sc.notes[i];
                let y = y_of(i);
                let off = (n.step - prev).abs() == 1 && !prev_off;
                (prev, prev_off) = (n.step, off);
                let hx = left
                    + if off {
                        if c.up { w - 0.1 } else { 0.1 - w }
                    } else {
                        0.0
                    };
                let g = match n.shape.base {
                    0 => sym::WHOLE,
                    1 => sym::HALF,
                    _ => sym::BLACK,
                };
                let t = Some(tint(i));
                e.push(hx, w, Shape2::Glyph(g, hx, y, sc_), t);
                let rel = y - staff0;
                let ledger = |e: &mut Engraving, l: f32| {
                    e.push(
                        hx - 0.35,
                        w,
                        Shape2::Line(hx - 0.35, staff0 + l, hx + w + 0.35, staff0 + l, 0.14),
                        None,
                    )
                };
                let mut l = -1.0;
                while l >= rel - 0.1 {
                    ledger(e, l);
                    l -= 1.0;
                }
                let mut l = 5.0;
                while l <= rel + 0.1 {
                    ledger(e, l);
                    l += 1.0;
                }
                let dy = if (rel - rel.round()).abs() < 0.1 {
                    y - 0.5
                } else {
                    y
                };
                for d in 0..n.shape.dots {
                    let dx =
                        left + w + 0.35 + f32::from(d) * 0.55 + if off && c.up { w } else { 0.0 };
                    e.push(dx, 0.4, Shape2::Glyph(sym::DOT, dx, dy, sc_), t);
                }
                if let Some(a) = n.accidental {
                    let cols = acc_cols.entry((c.start, c.staff, c.grace)).or_default();
                    let k = cols
                        .iter()
                        .position(|col| col.iter().all(|p| (p - y).abs() >= 2.8))
                        .unwrap_or(cols.len());
                    if k == cols.len() {
                        cols.push(vec![]);
                    }
                    cols[k].push(y);
                    let ax = left - (1.15 + k as f32 * 1.0) * sc_ - if left_disp { w } else { 0.0 };
                    e.push(ax, 1.0, Shape2::Glyph(accidental_glyph(a), ax, y, sc_), t);
                    c.left = c.left.min(ax);
                }
            }
        }

        // ---- 符杆、符尾、符杠 ----
        let lows: Vec<usize> = chords.iter().map(|c| c.notes[0]).collect();
        let mut groups = beam_groups(sc, &lows);
        // 换行处断成两组
        if !edges.is_empty() {
            groups = groups
                .iter()
                .flat_map(|g| g.chunk_by(|&a, &b| chords[a].at.row == chords[b].at.row))
                .map(<[usize]>::to_vec)
                .collect();
        }
        groups.retain(|g| g.len() >= 2);
        for c in &mut chords {
            c.stem = c.up;
        }
        let mut beamed = vec![false; chords.len()];
        for g in &groups {
            for &c in g {
                beamed[c] = true;
            }
            e.row = chords[g[0]].at.row;
            e.beam_group(sc, &mut chords, g, &tint);
        }
        for (c, _) in chords.iter().zip(&beamed).filter(|(_, b)| !**b) {
            let base = sc.notes[c.notes[0]].shape.base;
            if base == 0 {
                continue;
            }
            e.row = c.at.row;
            let s = if c.grace > 0 { 0.62 } else { 1.0 };
            let t = Some(tint(c.notes[0]));
            let mid = if c.staff == 1 { c.at.bass_y + 2.0 } else { 2.0 };
            let extra = f32::from(base.saturating_sub(4)) * 0.75;
            let (sx, y0, mut y1) = if c.up {
                (
                    c.x + (HEAD_W / 2.0 - 0.06) * s,
                    c.lo - 0.17 * s,
                    c.hi - (3.5 + extra) * s,
                )
            } else {
                (
                    c.x - (HEAD_W / 2.0 - 0.06) * s,
                    c.hi + 0.17 * s,
                    c.lo + (3.5 + extra) * s,
                )
            };
            // 加线很多的音，符杆至少伸到中线
            if c.grace == 0 {
                y1 = if c.up { y1.min(mid) } else { y1.max(mid) };
            }
            e.push(sx, 0.2, Shape2::Line(sx, y0, sx, y1, 0.12), t);
            if base >= 3 {
                let k = u32::from(base.min(7) - 3) * 2 + !c.up as u32;
                e.push(
                    sx,
                    1.2,
                    Shape2::Glyph(char::from_u32(0xE240 + k).unwrap(), sx - 0.06, y1, s),
                    t,
                );
            }
        }

        // ---- 连音线 ----
        let mut by_pos: HashMap<(i64, u8, i32), (f32, f32, usize)> = HashMap::new();
        for c in &chords {
            for &i in &c.notes {
                if sc.notes[i].tie_stop {
                    by_pos.insert(
                        (c.start, c.staff, sc.notes[i].step),
                        (c.x, y_of(i), c.at.row),
                    );
                }
            }
        }
        for c in &chords {
            for (k, &i) in c.notes.iter().enumerate() {
                let n = &sc.notes[i];
                if !n.tie_start {
                    continue;
                }
                if let Some(&(x1, y1, row1)) = by_pos.get(&(n.start + n.dur, n.staff, n.step)) {
                    // 和弦里外侧音朝外弯
                    let up = if c.notes.len() > 1 {
                        k >= c.notes.len() / 2
                    } else {
                        !c.up
                    };
                    let d = if up { -1.0 } else { 1.0 };
                    let mut arc = |row: usize, a: f32, b: f32, y: f32| {
                        if b > a {
                            e.row = row;
                            e.push(
                                a,
                                b - a,
                                Shape2::Tie(
                                    a,
                                    b,
                                    y + d * 0.6,
                                    d * (0.5 + (b - a) * 0.05).min(1.3),
                                    0.0,
                                ),
                                Some(tint(i)),
                            );
                        }
                    };
                    if row1 == c.at.row {
                        arc(row1, c.x + 0.5, x1 - 0.5, y_of(i));
                    } else {
                        arc(c.at.row, c.x + 0.5, edges[c.at.row].1, y_of(i));
                        arc(row1, edges[row1].0, x1 - 0.5, y1);
                    }
                }
            }
        }

        // ---- 连音数字：每组写一次 ----
        for g in &groups {
            let n = &sc.notes[chords[g[0]].notes[0]];
            if let Some(t) = n.tuplet.filter(|t| *t < 100) {
                let a = &chords[g[0]];
                let b = &chords[*g.last().unwrap()];
                e.row = a.at.row;
                // 开头几小节之后省略，和印刷乐谱的习惯一致
                if sc.measure_at(n.start) < 2 || t != 3 {
                    let y = if a.up {
                        a.hi.min(b.hi) - 4.6
                    } else {
                        a.lo.max(b.lo) + 5.4
                    };
                    let s = t.to_string();
                    let cx = (a.x + b.x) / 2.0 - s.len() as f32 * 0.5;
                    for (i, ch) in s.chars().enumerate() {
                        e.push(
                            cx,
                            1.0,
                            Shape2::Glyph(
                                char::from_u32(0xE880 + ch.to_digit(10).unwrap()).unwrap(),
                                cx + i as f32,
                                y,
                                0.9,
                            ),
                            None,
                        );
                    }
                }
            }
        }

        // ---- 休止符 ----
        let mut ink = Ink::new(&e.prims, &e.rows);
        for (r, (&x, side)) in sc.rests.iter().zip(rest_x.iter().zip(rest_sides(sc))) {
            let Some((dir, away)) = side else { continue };
            let at = spots[sc.measure_at(r.start)];
            e.row = at.row;
            let y0 = if r.staff == 1 { at.bass_y } else { 0.0 };
            let (g, mid) = rest_glyph(r);
            let (up, down, right) = glyph_extent(g);
            let x = x - 0.5;
            let dots = if r.full_measure { 0 } else { r.shape.dots };
            let w = right + f32::from(dots) * 0.5;
            // 同拍另一声部离这一侧最近的音头，休止符总在它外面
            let edge = chords[chords.partition_point(|c| c.start < r.start)..]
                .iter()
                .take_while(|c| c.start == r.start)
                .filter(|c| c.staff == r.staff && c.voice != r.voice)
                .map(|c| if dir < 0.0 { c.hi } else { -c.lo })
                .fold(f32::MAX, f32::min);
            let area = |k: f32| {
                let y = y0 + mid + k;
                [x, y - up, x + w, y + down]
            };
            // 整间地挪，近的先试；往回只能退到谱表中间
            let k = (0..=16)
                .flat_map(|n| [n as f32, -n as f32])
                .filter(|n| dir == 0.0 || *n >= -away)
                .map(|n| if dir == 0.0 { n } else { dir * (away + n) })
                .find(|&k| {
                    (dir == 0.0 || -dir * (y0 + mid + k) < edge) && ink.clear(at.row, area(k))
                })
                .unwrap_or(dir * away);
            let area = area(k);
            ink.add(at.row, area);
            // 横幅的上下边界是按音符定的，让出去的休止符也要画得下
            e.top = e.top.min(area[1] - 0.5);
            e.bottom = e.bottom.max(area[3] + 0.5);
            let y = y0 + mid + k;
            e.push(x, 1.2, Shape2::Glyph(g, x, y, 1.0), None);
            // 全、二分休止符离开五线后要有一小段线，才分得清是哪一种
            if matches!(g, sym::REST_WHOLE | sym::REST_HALF) && !(-0.1..4.1).contains(&(mid + k)) {
                let (a, b) = (x - 0.35, x + right + 0.35);
                e.push(a, b - a, Shape2::Line(a, y, b, y, 0.14), None);
            }
            for d in 0..dots {
                let dx = x + right + 0.3 + f32::from(d) * 0.5;
                e.push(dx, 0.4, Shape2::Glyph(sym::DOT, dx, y - 0.5, 1.0), None);
            }
        }

        // ---- 八度记号 ----
        let mut ottavas: Vec<Ottava> = vec![];
        for st in 0..2u8 {
            let mut run: Option<Ottava> = None;
            for c in chords.iter().filter(|c| c.staff == st) {
                let o = sc.notes[c.notes[0]].ottava;
                let y0 = if st == 1 { c.at.bass_y } else { 0.0 };
                let y = if o > 0 {
                    (c.hi - 4.4).min(y0 - 2.0)
                } else {
                    (c.lo + 4.4).max(y0 + 6.0)
                };
                match &mut run {
                    Some(r) if r.shift == o && r.at.0 == c.at.row => {
                        r.x1 = c.x;
                        r.y = if o > 0 { r.y.min(y) } else { r.y.max(y) };
                    }
                    _ => {
                        if let Some(mut r) = run.take() {
                            if r.shift == o {
                                r.open = true;
                                r.x1 = edges[r.at.0].1 - 0.8;
                            }
                            ottavas.push(r);
                        }
                        run = (o != 0).then_some(Ottava {
                            at: (c.at.row, st),
                            shift: o,
                            x0: c.x,
                            x1: c.x,
                            y,
                            open: false,
                        });
                    }
                }
            }
            ottavas.extend(run);
        }
        // 八度记号在最外面，等其他记号放好再画
        let gaps = marks_draw::draw(e, sc, &chords, spots, edges, first, &mut ottavas);
        for r in &ottavas {
            e.ottava(r);
        }
        gaps
    }

    fn ottava(&mut self, r: &Ottava) {
        let (a, b, y) = (r.x0, r.x1, r.y);
        self.row = r.at.0;
        let sign = Shape2::Glyph(sym::OTTAVA, a - 0.6, y + 0.6, 0.8);
        self.push(a, 2.0, sign, None);
        let mut x = a + 1.2;
        while x < b + 0.6 {
            let dash = Shape2::Line(x, y, (x + 0.5).min(b + 0.8), y, 0.1);
            self.push(x, 0.5, dash, None);
            x += 1.0;
        }
        if !r.open {
            let hook = y + f32::from(r.shift.signum()) * 0.7;
            self.push(b, 1.0, Shape2::Line(b + 0.8, y, b + 0.8, hook, 0.1), None);
        }
    }

    pub(crate) fn rows(&self) -> &[usize] {
        &self.rows
    }

    /// 每行的图元。
    pub(crate) fn into_rows(self, n: usize) -> Vec<Vec<Prim>> {
        let mut v = vec![vec![]; n];
        for (p, r) in self.prims.into_iter().zip(self.rows) {
            v[r].push(p);
        }
        v
    }

    fn finish(&mut self) {
        self.prims.sort_by(|a, b| a.x.total_cmp(&b.x));
        self.max_w = self.prims.iter().map(|p| p.x1 - p.x).fold(0.0, f32::max);
    }

    pub(crate) fn push(&mut self, x: f32, w: f32, s: Shape2, tint: Option<Tint>) {
        self.rows.push(self.row);
        self.prims.push(Prim {
            x: x - 0.5,
            x1: x + w + 0.5,
            s,
            tint,
            faint: false,
        });
    }

    fn time_sig(&mut self, x: f32, y0: f32, t: (u32, u32)) {
        for (v, y) in [(t.0, 1.0), (t.1, 3.0)] {
            let s = v.to_string();
            let x = x + (2 - s.len().min(2)) as f32 * 0.45;
            for (i, ch) in s.chars().enumerate() {
                let g = char::from_u32(0xE080 + ch.to_digit(10).unwrap()).unwrap();
                self.push(
                    x,
                    2.0,
                    Shape2::Glyph(g, x + i as f32 * 1.4, y0 + y, 1.0),
                    None,
                );
            }
        }
    }

    fn beam_group(
        &mut self,
        sc: &Score,
        chords: &mut [Chord],
        g: &[usize],
        tint: &dyn Fn(usize) -> Tint,
    ) {
        let grace = chords[g[0]].grace > 0;
        let s = if grace { 0.62 } else { 1.0 };
        let cross = g.iter().any(|&c| chords[c].staff != chords[g[0]].staff);
        // 同一谱表的符杠组统一朝向；跨谱表的由符杠位置决定
        let ups = g.iter().filter(|&&c| chords[c].up).count();
        let explicit = g
            .iter()
            .any(|&c| sc.notes[chords[c].notes[0]].stem_up.is_some());
        // 同一谱表里方向不一时，只有朝上的都在朝下的下面，符杠才放得进中间
        let edge = |up: bool| {
            let y = g.iter().map(|&c| &chords[c]).filter(move |c| c.up == up);
            y.map(move |c| if up { c.hi } else { -c.lo })
                .fold(f32::MAX, f32::min)
        };
        let mixed =
            cross || (explicit && ups != 0 && ups != g.len() && edge(true) + edge(false) > 2.0);
        if !mixed {
            let up = if explicit || grace {
                ups * 2 >= g.len()
            } else {
                let mid = if chords[g[0]].staff == 1 {
                    chords[g[0]].at.bass_y + 2.0
                } else {
                    2.0
                };
                g.iter()
                    .map(|&c| (chords[c].lo + chords[c].hi) / 2.0 - mid)
                    .sum::<f32>()
                    >= 0.0
            };
            for &c in g {
                chords[c].up = up;
                chords[c].stem = up;
            }
        }
        let (a, b) = (g[0], *g.last().unwrap());
        let sx =
            |c: &Chord, up: bool| c.x + (HEAD_W / 2.0 - 0.06) * s * if up { 1.0 } else { -1.0 };
        let (xa, xb) = (chords[a].x, chords[b].x);
        let tip = |c: &Chord| if c.up { c.hi } else { c.lo };
        let slope = if xb - xa > 0.1 {
            ((tip(&chords[b]) - tip(&chords[a])) * 0.5).clamp(-1.0, 1.0) / (xb - xa)
        } else {
            0.0
        };
        let levels: Vec<u8> = g
            .iter()
            .map(|&c| {
                sc.notes[chords[c].notes[0]]
                    .shape
                    .base
                    .saturating_sub(2)
                    .clamp(1, 5)
            })
            .collect();
        let maxl = f32::from(*levels.iter().max().unwrap());
        let len = (3.0 + (maxl - 1.0) * 0.5) * s;
        let y0 = if mixed {
            // 上下两组音之间的中点
            let lo_up = g
                .iter()
                .filter(|&&c| chords[c].up)
                .map(|&c| chords[c].hi - slope * (chords[c].x - xa))
                .fold(f32::MAX, f32::min);
            let hi_dn = g
                .iter()
                .filter(|&&c| !chords[c].up)
                .map(|&c| chords[c].lo - slope * (chords[c].x - xa))
                .fold(f32::MIN, f32::max);
            if lo_up == f32::MAX {
                hi_dn + len
            } else if hi_dn == f32::MIN {
                lo_up - len
            } else {
                (lo_up + hi_dn) / 2.0
            }
        } else if chords[a].up {
            g.iter()
                .map(|&c| chords[c].hi - len - slope * (chords[c].x - xa))
                .fold(f32::MAX, f32::min)
        } else {
            g.iter()
                .map(|&c| chords[c].lo + len - slope * (chords[c].x - xa))
                .fold(f32::MIN, f32::max)
        };
        let up0 = chords[a].up;
        let line = |x: f32| y0 + slope * (x - xa);
        for &c in g {
            let ch = &mut chords[c];
            // 跨谱表时符杆方向看音头在符杠哪一边
            let up = if mixed {
                (ch.lo + ch.hi) / 2.0 > line(ch.x)
            } else {
                ch.up
            };
            ch.stem = up;
            let x = sx(ch, up);
            let from = if up {
                ch.lo - 0.17 * s
            } else {
                ch.hi + 0.17 * s
            };
            self.push(
                x,
                0.2,
                Shape2::Line(x, from, x, line(x), 0.12),
                Some(tint(ch.notes[0])),
            );
        }
        let dir = if up0 { 1.0 } else { -1.0 };
        let th = 0.5 * s;
        for l in 0..levels.iter().copied().max().unwrap() {
            let dy = f32::from(l) * 0.75 * s * dir;
            for k in 0..g.len() {
                if levels[k] <= l {
                    continue;
                }
                let ca = &chords[g[k]];
                let x0 = sx(ca, ca.up);
                let next = k + 1 < g.len() && levels[k + 1] > l;
                let prev = k > 0 && levels[k - 1] > l;
                let x1 = if next {
                    let cb = &chords[g[k + 1]];
                    sx(cb, cb.up)
                } else if !prev {
                    // 单独的短杠朝向组内相邻音
                    if k > 0 { x0 - 1.1 * s } else { x0 + 1.1 * s }
                } else {
                    continue;
                };
                let (p, q) = if x0 < x1 { (x0, x1) } else { (x1, x0) };
                let off = if up0 { 0.0 } else { -th };
                self.push(
                    p,
                    q - p,
                    Shape2::Beam(
                        p - 0.06,
                        line(p) + dy + off,
                        q + 0.06,
                        line(q) + dy + off,
                        th,
                    ),
                    Some(tint(ca.notes[0])),
                );
            }
        }
    }

    /// 播放位置对应的横坐标。
    pub fn x_at(&self, tick: f64) -> f32 {
        let i = self.anchors.partition_point(|a| a.0 as f64 <= tick);
        if i == 0 {
            return self.anchors[0].1 + (tick - self.anchors[0].0 as f64) as f32 / TPQ as f32 * 5.0;
        }
        let (t0, x0) = self.anchors[i - 1];
        match self.anchors.get(i) {
            Some(&(t1, x1)) if t1 > t0 => {
                x0 + (x1 - x0) * ((tick - t0 as f64) / (t1 - t0) as f64) as f32
            }
            _ => x0,
        }
    }

    /// 总高度（线间距）。
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn draw(&self, font: &MusicFont, pm: &mut Pixmap, tick: f64, playhead: f32, th: &Theme) {
        let mut c = Canvas::begin(font, pm, self.top, self.height(), th);
        let (w, sp) = (c.w, c.sp);
        c.staff_lines(self.bass_y, th.staff);
        let cur = self.x_at(tick);
        let ox = w * playhead - cur * sp;
        let m = self
            .starts
            .partition_point(|s| *s as f64 <= tick)
            .saturating_sub(1);
        let (head_w, head) = self.header(m);

        let (x0, x1) = ((head_w * sp - ox) / sp - 1.0, (w - ox) / sp);
        let from = self.prims.partition_point(|p| p.x < x0 - self.max_w);
        // 播放线先画，音符压在上面
        c.rect(
            w * playhead - (0.06 * sp).max(0.5),
            0.0,
            (0.12 * sp).max(1.0),
            c.h,
            th.playhead,
        );
        for p in self.prims[from..]
            .iter()
            .take_while(|p| p.x < x1)
            .filter(|p| p.x1 > x0)
        {
            let col = match p.tint {
                Some(t) if tick >= t.start as f64 => {
                    if tick < t.end as f64 {
                        th.hands[t.hand as usize & 1]
                    } else {
                        th.done[t.hand as usize & 1]
                    }
                }
                _ if p.faint => th.staff,
                _ => th.ink,
            };
            c.prim(p, ox, col);
        }
        // 左侧固定的谱号、调号、拍号
        c.header_bg(head_w * sp, self.bass_y, th);
        for p in &head {
            c.prim(p, 0.0, th.ink);
        }
    }

    /// 排好的全部图元，按 x 排序。供其他前端自行绘制。
    pub fn prims(&self) -> &[Prim] {
        &self.prims
    }

    /// 第 m 小节时固定在左侧的谱号、调号、拍号：返回宽度和图元，x 从画面左边算起。
    /// 谱线、左侧竖线和花括号不在内，它们的粗细取决于像素。
    pub fn header(&self, m: usize) -> (f32, Vec<Prim>) {
        let (g, f, key, time) = self.heads[m];
        head([g, f], key, Some(time), self.bass_y)
    }

    /// x_at 的反函数：横坐标对应的播放位置，用于拖动谱面。
    pub fn tick_at(&self, x: f32) -> f64 {
        let i = self.anchors.partition_point(|a| a.1 <= x);
        if i == 0 {
            return self.anchors[0].0 as f64;
        }
        let (t0, x0) = self.anchors[i - 1];
        match self.anchors.get(i) {
            Some(&(t1, x1)) if x1 > x0 => {
                t0 as f64 + (t1 - t0) as f64 * f64::from((x - x0) / (x1 - x0))
            }
            _ => t0 as f64,
        }
    }
}

/// 一行开头的谱号、调号、拍号：返回宽度和图元。
pub(crate) fn head(
    clefs: [Clef; 2],
    key: i32,
    time: Option<(u32, u32)>,
    bass_y: f32,
) -> (f32, Vec<Prim>) {
    let head_w = 4.6 + key.unsigned_abs() as f32 * 0.95 + if time.is_some() { 2.6 } else { 0.0 };
    let mut v = vec![];
    let mut glyph = |ch: char, x: f32, y: f32| {
        v.push(Prim {
            x,
            x1: x + 3.0,
            s: Shape2::Glyph(ch, x, y, 1.0),
            tint: None,
            faint: false,
        })
    };
    for (st, clef) in clefs.into_iter().enumerate() {
        let y0 = if st == 1 { bass_y } else { 0.0 };
        let (gl, y) = clef_glyph(clef);
        glyph(gl, 1.4, y0 + y);
        for (i, y) in key_ys(key, clef).into_iter().enumerate() {
            glyph(
                accidental_glyph(key.signum()),
                4.5 + i as f32 * 0.95,
                y0 + y,
            );
        }
        let tx = 4.9 + key.unsigned_abs() as f32 * 0.95;
        for (v, y) in time.into_iter().flat_map(|t| [(t.0, 1.0), (t.1, 3.0)]) {
            let s = v.to_string();
            for (i, ch) in s.chars().enumerate() {
                let x = tx + i as f32 * 1.2 + if s.len() == 1 { 0.3 } else { -0.2 };
                glyph(
                    char::from_u32(0xE080 + ch.to_digit(10).unwrap()).unwrap(),
                    x,
                    y0 + y,
                );
            }
        }
    }
    (head_w, v)
}

/// 自由演奏时谱面上的一个音，时间单位为秒。
#[derive(Clone, Copy, Debug)]
pub struct LiveNote {
    pub midi: u8,
    pub on: f64,
    pub off: Option<f64>,
}

/// 自由演奏谱面里下谱表最上线的 y。
pub const LIVE_BASS_Y: f32 = 9.0;
/// 自由演奏谱面每秒移动的距离（线间距）。
pub const LIVE_RATE: f32 = 8.0;

/// 自由演奏的一个音写在哪里：谱表、y、临时记号。
fn live_pos(m: u8) -> (u8, f32, i32) {
    let (step, alter) = spell(m, 0);
    let staff = (m < 60) as u8;
    let clef = if staff == 1 { Clef::F } else { Clef::G };
    (staff, staff_y(staff, clef, step, LIVE_BASS_Y), alter)
}

/// 自由演奏谱面的上下边界，随弹过的音伸展。
pub fn live_bounds(notes: &[LiveNote]) -> (f32, f32) {
    let (mut top, mut bottom) = (-4.0f32, LIVE_BASS_Y + 8.0);
    for n in notes {
        let y = live_pos(n.midi).1;
        top = top.min(y - 1.5).max(-9.0);
        bottom = bottom.max(y + 1.5).min(LIVE_BASS_Y + 14.0);
    }
    (top, bottom)
}

/// 自由演奏的谱面图元，x 以播放线为 0。正按着的音 tint 为 (0, 1)，已松开的为 (-1, 0)，
/// 按 tick = 0 上色即可；加线标为 faint。
pub fn live_prims(notes: &[LiveNote], now: f64) -> Vec<Prim> {
    let mut v = vec![];
    for n in notes {
        let x = -((now - n.on) as f32) * LIVE_RATE;
        let end = -(n.off.map_or(0.0, |o| now - o) as f32) * LIVE_RATE;
        let (staff, y, alter) = live_pos(n.midi);
        let mut push = |s, t: Option<(i64, i64)>| {
            v.push(Prim {
                x: x - 2.0,
                x1: end + 2.0,
                s,
                tint: t.map(|(start, end)| Tint {
                    start,
                    end,
                    hand: staff,
                }),
                faint: t.is_none(),
            })
        };
        let done = Some((-1, 0));
        let own = if n.off.is_none() { Some((0, 1)) } else { done };
        if end > x + 0.4 {
            push(Shape2::Line(x + 0.4, y, end, y, 0.24), done);
        }
        let y0 = if staff == 1 { LIVE_BASS_Y } else { 0.0 };
        let mut ledger =
            |l: f32| push(Shape2::Line(x - 0.95, y0 + l, x + 0.95, y0 + l, 0.14), None);
        let mut l = -1.0;
        while l >= y - y0 - 0.1 {
            ledger(l);
            l -= 1.0;
        }
        let mut l = 5.0;
        while l <= y - y0 + 0.1 {
            ledger(l);
            l += 1.0;
        }
        push(Shape2::Glyph(sym::BLACK, x - HEAD_W / 2.0, y, 1.0), own);
        if alter != 0 {
            push(Shape2::Glyph(accidental_glyph(alter), x - 1.8, y, 1.0), own);
        }
    }
    v
}

/// 谱面以外加写的一个音头，中心在 x；top 是谱表最上线，y 从那里算起。
pub(crate) fn loose_head(x: f32, top: f32, y: f32, alter: Option<i32>, out: &mut Vec<Prim>) {
    let mut push = |s, faint| {
        out.push(Prim {
            x: x - 2.0,
            x1: x + 2.0,
            s,
            tint: None,
            faint,
        })
    };
    let above = (1..).map(|l| -l as f32).take_while(|l| *l >= y - 0.1);
    let below = (5..).map(|l| l as f32).take_while(|l| *l <= y + 0.1);
    for l in above.chain(below) {
        let l = top + l;
        push(Shape2::Line(x - 0.95, l, x + 0.95, l, 0.14), true);
    }
    push(
        Shape2::Glyph(sym::BLACK, x - HEAD_W / 2.0, top + y, 1.0),
        false,
    );
    if let Some(a) = alter {
        push(
            Shape2::Glyph(accidental_glyph(a), x - 1.8, top + y, 1.0),
            false,
        );
    }
}

pub(crate) fn is_head(c: char) -> bool {
    matches!(c, sym::BLACK | sym::HALF | sym::WHOLE)
}

/// 自由演奏：不猜节奏，只按时间先后把弹过的音写到大谱表上。
pub fn draw_live(
    font: &MusicFont,
    pm: &mut Pixmap,
    notes: &[LiveNote],
    now: f64,
    playhead: f32,
    th: &Theme,
) {
    let bass_y = LIVE_BASS_Y;
    let (top, bottom) = live_bounds(notes);
    let mut c = Canvas::begin(font, pm, top, bottom - top, th);
    let (w, sp) = (c.w, c.sp);
    c.staff_lines(bass_y, th.staff);
    let px = w * playhead;
    c.rect(
        px - (0.06 * sp).max(0.5),
        0.0,
        (0.12 * sp).max(1.0),
        c.h,
        th.playhead,
    );
    for n in notes {
        let x = px - ((now - n.on) as f32) * 8.0 * sp;
        let (staff, y, alter) = live_pos(n.midi);
        let end = px - (n.off.map_or(0.0, |o| now - o) as f32) * 8.0 * sp;
        if end < 3.0 * sp {
            continue;
        }
        let col = if n.off.is_none() {
            th.hands[staff as usize]
        } else {
            th.done[staff as usize]
        };
        // 按住多久，尾巴就有多长
        c.rect(
            x + 0.4 * sp,
            (y - 0.12 - top) * sp + c.dy,
            (end - x - 0.4 * sp).max(0.0),
            (0.24 * sp).max(1.0),
            th.done[staff as usize],
        );
        let y0 = if staff == 1 { bass_y } else { 0.0 };
        let (lx, lw) = (x - 0.95 * sp, 1.9 * sp);
        let mut l = -1.0;
        while l >= y - y0 - 0.1 {
            c.rect(
                lx,
                (y0 + l - top) * sp + c.dy - 0.5,
                lw,
                (0.14 * sp).max(1.0),
                th.staff,
            );
            l -= 1.0;
        }
        let mut l = 5.0;
        while l <= y - y0 + 0.1 {
            c.rect(
                lx,
                (y0 + l - top) * sp + c.dy - 0.5,
                lw,
                (0.14 * sp).max(1.0),
                th.staff,
            );
            l += 1.0;
        }
        c.glyph(sym::BLACK, x - HEAD_W / 2.0 * sp, y, 1.0, col);
        if alter != 0 {
            c.glyph(accidental_glyph(alter), x - 1.8 * sp, y, 1.0, col);
        }
    }
    c.header_bg(4.4 * sp, bass_y, th);
    c.glyph(sym::G, 1.4 * sp, 3.0, 1.0, th.ink);
    c.glyph(sym::F, 1.4 * sp, bass_y + 1.0, 1.0, th.ink);
}

/// Bravura 字形，按需转成路径并缓存。
pub struct MusicFont {
    glyphs: HashMap<char, Path>,
    upem: f32,
}

impl MusicFont {
    pub fn load() -> MusicFont {
        let face = ttf_parser::Face::parse(include_bytes!("../assets/font/Bravura.otf"), 0)
            .expect("built-in font is corrupt");
        let mut glyphs = HashMap::new();
        let ranges = [
            (0xE000, 0xE000),
            (0xE050, 0xE062),
            (0xE080, 0xE089),
            (0xE0A2, 0xE0A4),
            (0xE1E7, 0xE1E7),
            (0xE240, 0xE249),
            (0xE260, 0xE264),
            (0xE4A0, 0xE4A5),
            (0xE4A8, 0xE4A9),
            (0xE4AC, 0xE4AD),
            (0xE4C0, 0xE4C1),
            (0xE4E3, 0xE4EA),
            (0xE510, 0xE510),
            (0xE520, 0xE53D),
            (0xE566, 0xE568),
            (0xE56C, 0xE56D),
            (0xE650, 0xE650),
            (0xE655, 0xE655),
            (0xE880, 0xE889),
            (0xEAA4, 0xEAA4),
            (0xEAA9, 0xEAA9),
            (0xED10, 0xED15),
        ];
        for ch in ranges
            .into_iter()
            .flat_map(|(a, b)| a..=b)
            .filter_map(char::from_u32)
        {
            if let Some(id) = face.glyph_index(ch) {
                let mut b = Outline(PathBuilder::new());
                face.outline_glyph(id, &mut b);
                // 琶音的波浪线在字体里是横的，竖过来用
                let p = b.0.finish().and_then(|p| {
                    if ch == marks_draw::ARPEGGIO {
                        let w = 0.12 * f32::from(face.units_per_em());
                        p.transform(Transform::from_row(0.0, -1.0, 1.0, 0.0, w, 0.0))
                    } else {
                        Some(p)
                    }
                });
                if let Some(p) = p {
                    glyphs.insert(ch, p);
                }
            }
        }
        // cresc. 一类的文字用另外的字体，一个 em 也是 1000
        let fonts: [(&[u8], u32); 2] = [
            (include_bytes!("../assets/font/Edwin-Italic.otf"), 0),
            (include_bytes!("../assets/font/Edwin-Bold.otf"), BOLD),
        ];
        for (data, face) in fonts {
            let text = ttf_parser::Face::parse(data, 0).expect("built-in font is corrupt");
            for c in (0x21..=0x7E).chain(0xC0..=0xFF) {
                let id = char::from_u32(c).and_then(|c| text.glyph_index(c));
                if let (Some(id), Some(ch)) = (id, char::from_u32(c + face)) {
                    let mut b = Outline(PathBuilder::new());
                    text.outline_glyph(id, &mut b);
                    glyphs.extend(b.0.finish().map(|p| (ch, p)));
                }
            }
        }
        MusicFont {
            glyphs,
            upem: f32::from(face.units_per_em()),
        }
    }
}

struct Outline(PathBuilder);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, -b, x, -y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, -b, c, -d, x, -y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

pub(crate) struct Canvas<'a> {
    pub font: &'a MusicFont,
    pub pm: &'a mut Pixmap,
    pub sp: f32,
    pub top: f32,
    pub dy: f32,
    pub w: f32,
    pub h: f32,
}

fn paint(c: [u8; 3]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], 255);
    p.anti_alias = true;
    p
}

impl<'a> Canvas<'a> {
    fn begin(
        font: &'a MusicFont,
        pm: &'a mut Pixmap,
        top: f32,
        height: f32,
        th: &Theme,
    ) -> Canvas<'a> {
        match th.bg {
            Some(b) => pm.fill(Color::from_rgba8(b[0], b[1], b[2], 255)),
            None => pm.fill(Color::TRANSPARENT),
        }
        let (w, h) = (pm.width() as f32, pm.height() as f32);
        // 线间距取整，谱线才会均匀清晰
        let sp = (h / height).floor().max(3.0);
        let dy = ((h - height * sp) / 2.0).round();
        Canvas {
            font,
            pm,
            sp,
            top,
            dy,
            w,
            h,
        }
    }

    fn y(&self, y: f32) -> f32 {
        (y - self.top) * self.sp + self.dy
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: [u8; 3]) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            self.pm.fill_rect(r, &paint(c), Transform::identity(), None);
        }
    }

    /// 半透明的矩形。
    pub fn wash(&mut self, x: f32, y: f32, w: f32, h: f32, c: [u8; 4]) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            let mut p = paint([c[0], c[1], c[2]]);
            p.set_color_rgba8(c[0], c[1], c[2], c[3]);
            self.pm.fill_rect(r, &p, Transform::identity(), None);
        }
    }

    fn staff_lines(&mut self, bass_y: f32, col: [u8; 3]) {
        let t = (0.11 * self.sp).round().max(1.0);
        for y0 in [0.0, bass_y] {
            for l in 0..5 {
                let y = (self.y(y0 + l as f32) - t / 2.0).round();
                self.rect(0.0, y, self.w, t, col);
            }
        }
    }

    fn header_bg(&mut self, w: f32, bass_y: f32, th: &Theme) {
        match th.bg {
            Some(b) => self.rect(0.0, 0.0, w, self.h, b),
            None => {
                let mut p = paint([0, 0, 0]);
                p.blend_mode = tiny_skia::BlendMode::Clear;
                if let Some(r) = Rect::from_xywh(0.0, 0.0, w, self.h) {
                    self.pm.fill_rect(r, &p, Transform::identity(), None);
                }
            }
        }
        let t = (0.11 * self.sp).round().max(1.0);
        for y0 in [0.0, bass_y] {
            for l in 0..5 {
                let y = (self.y(y0 + l as f32) - t / 2.0).round();
                self.rect(self.sp, y, w, t, th.staff);
            }
        }
        let (y0, y1) = (self.y(0.0), self.y(bass_y + 4.0));
        self.rect(self.sp, y0, (0.16 * self.sp).max(1.0), y1 - y0, th.ink);
        self.brace(self.sp * 0.1, bass_y + 4.0, bass_y + 4.0, th.ink);
    }

    /// 花括号字形高 4 个线间距，拉伸到 height；y 是它的下端。
    fn brace(&mut self, x: f32, y: f32, height: f32, c: [u8; 3]) {
        if let Some(p) = self.font.glyphs.get(&sym::BRACE) {
            let k = 4.0 * self.sp / self.font.upem;
            let tr = Transform::from_scale(k * 2.0, k * height / 4.0).post_translate(x, self.y(y));
            self.pm.fill_path(p, &paint(c), FillRule::Winding, tr, None);
        }
    }

    fn glyph(&mut self, ch: char, x: f32, y: f32, scale: f32, c: [u8; 3]) {
        if let Some(p) = self.font.glyphs.get(&ch) {
            let k = 4.0 * self.sp / self.font.upem * scale;
            let tr = Transform::from_scale(k, k).post_translate(x, self.y(y));
            self.pm.fill_path(p, &paint(c), FillRule::Winding, tr, None);
        }
    }

    pub fn prim(&mut self, p: &Prim, ox: f32, c: [u8; 3]) {
        let sp = self.sp;
        match p.s {
            Shape2::Glyph(sym::BRACE, x, y, _) => self.brace(x * sp + ox, y, y, c),
            Shape2::Glyph(ch, x, y, s) => self.glyph(ch, x * sp + ox, y, s, c),
            Shape2::Line(x0, y0, x1, y1, t) => {
                let t = (t * sp).max(1.0);
                let (a, b) = (self.y(y0.min(y1)), self.y(y0.max(y1)));
                if x0 == x1 {
                    self.rect(x0 * sp + ox - t / 2.0, a, t, b - a, c);
                } else {
                    self.rect(
                        x0 * sp + ox,
                        (a - t / 2.0).round(),
                        (x1 - x0) * sp,
                        t.round(),
                        c,
                    );
                }
            }
            Shape2::Beam(x0, y0, x1, y1, t) => {
                let mut b = PathBuilder::new();
                let t = (t * sp).max(1.5);
                b.move_to(x0 * sp + ox, self.y(y0));
                b.line_to(x1 * sp + ox, self.y(y1));
                b.line_to(x1 * sp + ox, self.y(y1) + t);
                b.line_to(x0 * sp + ox, self.y(y0) + t);
                b.close();
                if let Some(p) = b.finish() {
                    self.pm.fill_path(
                        &p,
                        &paint(c),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
            // 两头细中间粗
            Shape2::Tie(x0, x1, y, h, fall) => {
                let (a, z, y, h) = (x0 * sp + ox, x1 * sp + ox, self.y(y), h * sp);
                let (q, fall) = ((z - a) * 0.25, fall * sp);
                let (thin, more) = ((0.1 * sp).max(0.8), 0.08 * sp);
                let mut b = PathBuilder::new();
                b.move_to(a, y);
                let (p, r) = (y + fall * 0.25 + h, y + fall * 0.75 + h);
                b.cubic_to(a + q, p + more, z - q, r + more, z, y + fall);
                b.cubic_to(z - q, r - more, a + q, p - more, a, y);
                b.close();
                if let Some(p) = b.finish() {
                    let (c, tr) = (paint(c), Transform::identity());
                    let s = Stroke {
                        width: thin,
                        ..Default::default()
                    };
                    self.pm.fill_path(&p, &c, FillRule::Winding, tr, None);
                    self.pm.stroke_path(&p, &c, &s, tr, None);
                }
            }
        }
    }
}

/// 把像素图压成盲文字符，供不支持图片协议的终端使用。画布应为 cols*2 × rows*4。
pub fn braille(pm: &Pixmap) -> Vec<Vec<(char, [u8; 3])>> {
    const BITS: [[u32; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let px: &[PremultipliedColorU8] = pm.pixels();
    (0..h / 4)
        .map(|r| {
            (0..w / 2)
                .map(|c| {
                    let (mut bits, mut best, mut score) = (0u32, [0u8; 3], -1i32);
                    for (y, row) in BITS.iter().enumerate() {
                        for (x, bit) in row.iter().enumerate() {
                            let p = px[(r * 4 + y) * w + c * 2 + x];
                            if p.alpha() < 110 {
                                continue;
                            }
                            bits |= bit;
                            let d = p.demultiply();
                            // 一格只能有一种颜色，取最亮的，音符优先于谱线
                            let s = i32::from(d.red())
                                .max(d.green().into())
                                .max(d.blue().into());
                            if s > score {
                                score = s;
                                best = [d.red(), d.green(), d.blue()];
                            }
                        }
                    }
                    (char::from_u32(0x2800 + bits).unwrap(), best)
                })
                .collect()
        })
        .collect()
}
