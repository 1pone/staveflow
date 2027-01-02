//! 连线、指法、装饰音、琶音、奏法画在哪里。
//!
//! 音符排好之后，按「轮廓」往外放：先放离音头最近的断奏，再放指法、装饰音、连线，最外面是延长号。
//! 连线两端的音，指法和装饰音放在连线外面。
//! 每放一个，轮廓就往外推一点，后面的自然不会压到前面的。

use crate::dynamics_draw;
use crate::engrave::{Chord, Engraving, Ottava, Prim, Shape2, Spot};
use crate::marks::*;
use crate::score::Score;
use crate::sheet::{extent, glyph_extent};
use std::collections::{HashMap, HashSet};

pub(crate) const ARPEGGIO: char = '\u{EAA9}';
/// 琶音波浪线一节的长度
const WAVE: f32 = 1.02;
/// 琶音占的宽度
pub(crate) const ARPEGGIO_W: f32 = 1.0;
const TRILL_WAVE: char = '\u{EAA4}';

/// 每个音所在的和弦要不要给琶音留地方。
pub(crate) fn arpeggio_room(sc: &Score) -> Vec<f32> {
    let of = |n: &crate::score::Note| n.marks.as_ref().is_some_and(|m| m.arpeggio.is_some());
    let wave: HashSet<(i64, u8)> = (sc.notes.iter())
        .filter(|n| of(n))
        .map(|n| (n.start, n.staff))
        .collect();
    (sc.notes.iter())
        .map(|n| {
            if wave.contains(&(n.start, n.staff)) {
                ARPEGGIO_W
            } else {
                0.0
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(crate) struct Area {
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub bottom: f32,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Note,
    Mark,
    /// 横幅里的小节号：字形要躲开，连线可以从上面过
    Number,
}

/// 每行每个谱表已经占住的地方，按横向每 CELL 间一格存放：`[行 × 2 + 谱表][格]`。
pub(crate) struct Skyline(Vec<Vec<Vec<Area>>>);

impl Skyline {
    const CELL: f32 = 4.0;

    fn cells(x0: f32, x1: f32) -> std::ops::RangeInclusive<usize> {
        // 负数都算第 0 格
        (x0 / Skyline::CELL) as usize..=(x1 / Skyline::CELL) as usize
    }

    fn new(prims: &[Prim], rows: &[usize], from: usize, bass_y: impl Fn(usize) -> f32) -> Skyline {
        let mut sky = Skyline(Vec::new());
        for (i, (p, &row)) in prims.iter().zip(rows).enumerate() {
            // 音符之前画的东西里只管小节号
            if i < from && !p.faint {
                continue;
            }
            let (top, bottom) = extent(p);
            let staff = match (p.tint, &p.s) {
                (Some(t), _) => t.hand & 1,
                // 休止符、连音数字，看离哪行谱表近
                (None, Shape2::Glyph(..)) if p.faint => 0,
                (None, Shape2::Glyph(c, ..)) => match *c as u32 {
                    0xE4E3..=0xE4EA | 0xE880..=0xE889 => {
                        u8::from((top + bottom) / 2.0 > bass_y(row) / 2.0 + 2.0)
                    }
                    _ => continue,
                },
                _ => continue,
            };
            let mut add = |x0: f32, x1: f32, top: f32, bottom: f32| {
                sky.add(
                    (row, staff),
                    Area {
                        x0,
                        x1,
                        top,
                        bottom,
                        kind: if p.faint { Kind::Number } else { Kind::Note },
                    },
                )
            };
            match p.s {
                Shape2::Glyph(c, x, _, s) => add(x, x + glyph_extent(c).2 * s, top, bottom),
                Shape2::Line(x0, _, x1, ..) => add(x0, x1, top, bottom),
                Shape2::Beam(x0, y0, x1, y1, t) => {
                    let n = ((x1 - x0) / 1.5).ceil().max(1.0);
                    for i in 0..n as i32 {
                        let at = |i: i32| y0 + (y1 - y0) * i as f32 / n;
                        let x = |i: i32| x0 + (x1 - x0) * i as f32 / n;
                        let (a, b) = (at(i), at(i + 1));
                        add(x(i), x(i + 1), a.min(b), a.max(b) + t);
                    }
                }
                Shape2::Tie(x0, x1, ..) => {
                    let q = (x1 - x0) * 0.2;
                    add(x0 + q, x1 - q, top, bottom);
                }
            }
        }
        sky
    }

    pub fn add(&mut self, (row, staff): (usize, u8), a: Area) {
        let (i, cells) = (row * 2 + usize::from(staff), Skyline::cells(a.x0, a.x1));
        if self.0.len() <= i {
            self.0.resize_with(i + 1, Vec::new);
        }
        let line = &mut self.0[i];
        if line.len() <= *cells.end() {
            line.resize_with(cells.end() + 1, Vec::new);
        }
        for c in cells {
            line[c].push(a);
        }
    }

    pub fn within(
        &self,
        (row, staff): (usize, u8),
        x0: f32,
        x1: f32,
    ) -> impl Iterator<Item = &Area> {
        let line = self.0.get(row * 2 + usize::from(staff));
        let line = line.map_or(&[][..], |l| l);
        let cells = Skyline::cells(x0, x1);
        let end = line.len().min(cells.end() + 1);
        line[end.min(*cells.start())..end]
            .iter()
            .flatten()
            .filter(move |a| a.x0 <= x1 && a.x1 >= x0)
    }

    /// 这一段最外面的 y，小节号不算；什么都没有时是 None。
    pub fn edge(&self, at: (usize, u8), x0: f32, x1: f32, above: bool) -> Option<f32> {
        let d = if above { -1.0 } else { 1.0 };
        self.within(at, x0, x1)
            .filter(|a| a.kind != Kind::Number)
            .map(|a| if above { a.top } else { a.bottom })
            .reduce(|p, q| if (q - p) * d > 0.0 { q } else { p })
    }

    /// 每行的两行谱表至少要离多远，记号才不会碰到对面的东西。没有记号的行是 0。
    fn gaps(&self, rows: usize, bass_y: impl Fn(usize) -> f32) -> Vec<f32> {
        const NONE: f32 = 1e6;
        let none = Vec::new();
        let mut need = vec![0.0f32; rows];
        for (row, need) in need.iter_mut().enumerate() {
            let line = |staff: usize| self.0.get(row * 2 + staff).unwrap_or(&none);
            let (upper, lower) = (line(0), line(1));
            for c in 0..upper.len().max(lower.len()) {
                // 上谱表的最低处、下谱表的最高处，各有 [全部, 只算记号]
                let (mut low, mut high) = ([5.0, -NONE], [-1.0, NONE]);
                for a in upper.get(c).into_iter().flatten() {
                    low[0] = a.bottom.max(low[0]);
                    if a.kind == Kind::Mark {
                        low[1] = a.bottom.max(low[1]);
                    }
                }
                for a in lower.get(c).into_iter().flatten() {
                    let top = a.top - bass_y(row);
                    high[0] = top.min(high[0]);
                    if a.kind == Kind::Mark {
                        high[1] = top.min(high[1]);
                    }
                }
                let n = (low[1] - high[0]).max(low[0] - high[1]) + 0.4;
                *need = need.max(n);
            }
        }
        need
    }
}

/// 一行里的一段连线。没有 y 的一端接着上一行或下一行。
struct Arc {
    at: (usize, u8),
    x: [f32; 2],
    y: [Option<f32>; 2],
}

/// 控制点在四分之一、四分之三处的曲线：横向走到 u（0–1）时离开弦多高，以控制点的高度为 1。
fn bump(u: f32) -> f32 {
    let mut t = u;
    for _ in 0..4 {
        let f = t * (0.75 + t * (0.75 - 0.5 * t)) - u;
        t = (t - f / (0.75 + t * (1.5 - 1.5 * t))).clamp(0.0, 1.0);
    }
    3.0 * t * (1.0 - t)
}

pub(crate) struct Pen<'a> {
    pub e: &'a mut Engraving,
    pub sky: Skyline,
    spots: &'a [Spot],
}

impl Pen<'_> {
    fn glyph(&mut self, row: usize, c: char, x: f32, y: f32, s: f32) {
        self.e.row = row;
        self.e
            .push(x, glyph_extent(c).2 * s, Shape2::Glyph(c, x, y, s), None);
    }

    /// 在和弦外侧放一个居中的字形。inside：可以放在五线以内。
    fn put(&mut self, c: &Chord, g: char, s: f32, above: bool, gap: f32, inside: bool) -> f32 {
        let (up, down, w) = glyph_extent(g);
        let (up, down, w) = (up * s, down * s, w * s);
        let at = (c.at.row, c.staff);
        let mut x = c.x - w / 2.0;
        let y0 = if c.staff == 1 { c.at.bass_y } else { 0.0 };
        let mut edge = self.sky.edge(at, x - 0.1, x + w + 0.1, above);
        if w > 1.5 {
            // 宽的只有一角碰到旁边的符尾时，横着让一点，不往外跳
            for dx in [0.3, 0.6, -0.3, -0.6] {
                let e = self.sky.edge(at, x + dx - 0.1, x + dx + w + 0.1, above);
                let gain = |e: f32| (edge.unwrap_or(e) - e) * if above { -1.0 } else { 1.0 };
                if e.is_none_or(|e| gain(e) > 1.0) {
                    (x, edge) = (x + dx, e);
                    break;
                }
            }
        }
        let mut edge = edge.unwrap_or(y0 + 2.0);
        if !inside {
            edge = if above {
                edge.min(y0 - 0.3)
            } else {
                edge.max(y0 + 4.3)
            };
        }
        let mut y = if above {
            edge - gap - down
        } else {
            edge + gap + up
        };
        for n in self.sky.within(at, x, x + w) {
            if n.kind == Kind::Number && above && y + down > n.top && y - up < n.bottom {
                y = n.top - 0.1 - down;
            }
        }
        self.place(at, g, x, y, s);
        y
    }

    fn place(&mut self, at: (usize, u8), g: char, x: f32, y: f32, s: f32) {
        let (up, down, w) = glyph_extent(g);
        self.glyph(at.0, g, x, y, s);
        self.sky.add(
            at,
            Area {
                x0: x,
                x1: x + w * s,
                top: y - up * s,
                bottom: y + down * s,
                kind: Kind::Mark,
            },
        );
    }

    /// 断奏点和保持音线贴着音头，在五线以内时躲开谱线。
    fn close(&mut self, c: &Chord, g: char, above: bool) {
        let y0 = if c.staff == 1 { c.at.bass_y } else { 0.0 };
        let d = if above { -1.0 } else { 1.0 };
        let (_, _, w) = glyph_extent(g);
        let at = (c.at.row, c.staff);
        let edge = self
            .sky
            .edge(at, c.x - w / 2.0, c.x + w / 2.0, above)
            .unwrap_or(y0 + 2.0);
        // 中心的位置
        let mut y = edge + d * 0.5;
        let rel = y - y0;
        if (-0.3..=4.3).contains(&rel) {
            let space = if above {
                (rel + 0.5).floor() - 0.5
            } else {
                (rel - 0.5).ceil() + 0.5
            };
            y = y0 + space;
        }
        let (up, down, _) = glyph_extent(g);
        self.place(at, g, c.x - w / 2.0, y + (up - down) / 2.0, 1.0);
    }

    fn articulations(&mut self, c: &Chord, list: u8, above: bool) {
        let side = |a: u32| char::from_u32(a + u32::from(!above)).unwrap();
        for (bit, code) in [(STACCATO, 0xE4A2), (WEDGE, 0xE4A8), (TENUTO, 0xE4A4)] {
            if list & bit > 0 {
                self.close(c, side(code), above);
            }
        }
        for (bit, code) in [(ACCENT, 0xE4A0), (MARCATO, 0xE4AC)] {
            if list & bit > 0 {
                self.put(c, side(code), 1.0, above, 0.3, bit == ACCENT);
            }
        }
    }

    /// 一个音上的指法。换指写成 4-3。
    fn finger(&mut self, c: &Chord, list: &[Finger], above: bool) {
        let digit = |f: &Finger| char::from_u32(0xED10 + u32::from(f.n)).unwrap();
        let y = self.put(c, digit(&list[0]), 1.0, above, 0.25, false);
        let at = (c.at.row, c.staff);
        let mut x = c.x + 0.55;
        for f in &list[1..] {
            self.e.row = at.0;
            let line = Shape2::Line(x, y - 0.5, x + 0.4, y - 0.5, 0.14);
            self.e.push(x, 0.4, line, None);
            self.place(at, digit(f), x + 0.45, y, 1.0);
            x += 1.45;
        }
    }

    fn ornament(&mut self, c: &Chord, kind: Ornament, signs: [Option<i32>; 2], above: bool) -> f32 {
        let g = match kind {
            Ornament::Trill => '\u{E566}',
            Ornament::Turn | Ornament::LateTurn => '\u{E567}',
            Ornament::InvertedTurn => '\u{E568}',
            Ornament::Short => '\u{E56C}',
            Ornament::Mordent => '\u{E56D}',
        };
        let sign = |a: i32| {
            let code = match a {
                -2 => 0xE264,
                -1 => 0xE260,
                0 => 0xE261,
                1 => 0xE262,
                _ => 0xE263,
            };
            char::from_u32(code).unwrap()
        };
        // 离音近的先放
        let (first, last) = if above {
            (signs[1], signs[0])
        } else {
            (signs[0], signs[1])
        };
        if let Some(a) = first {
            self.put(c, sign(a), 0.6, above, 0.2, false);
        }
        let y = self.put(c, g, 0.9, above, 0.35, false);
        if let Some(a) = last {
            self.put(c, sign(a), 0.6, above, 0.2, false);
        }
        y
    }

    /// 曲线的两端和高度，绕开中间的东西。返回 (左端 y, 右端 y, 控制点高度)。
    fn bend(&self, a: &Arc, above: bool) -> (f32, f32, f32) {
        let d = if above { -1.0f32 } else { 1.0 };
        let y0 = if a.at.1 == 1 { self.bass(a.at.0) } else { 0.0 };
        let [xa, xb] = a.x;
        let len = xb - xa;
        // 以下把朝外的方向当作正
        let out = |y: f32| y * d;
        let rim = out(if above { y0 - 1.2 } else { y0 + 5.2 });
        let (mut l, mut r) = match (a.y[0], a.y[1]) {
            (Some(l), Some(r)) => (out(l), out(r)),
            (Some(l), None) => (out(l), out(l).max(rim)),
            (None, Some(r)) => (out(r).max(rim), out(r)),
            (None, None) => (rim, rim),
        };
        let steep = len * 0.45;
        l = l.max(r - steep);
        r = r.max(l - steep);
        // (横向位置, 曲线在这里有多高, 要高过的 y)
        let points: Vec<(f32, f32, f32)> = self
            .sky
            .within(a.at, xa + 0.3, xb - 0.3)
            .filter(|b| b.kind != Kind::Number)
            .flat_map(|b| {
                let y = out(if above { b.top } else { b.bottom }) + 0.35;
                [(b.x0, y), ((b.x0 + b.x1) / 2.0, y), (b.x1, y)]
            })
            .filter(|(x, _)| (xa + 0.3..=xb - 0.3).contains(x))
            .map(|(x, y)| ((x - xa) / len, bump((x - xa) / len), y))
            .collect();
        let least = (0.5 + len * 0.055).clamp(0.6, 2.2).min(len * 0.3) / 0.75;
        let most = (0.7 + len * 0.22).clamp(least, 5.0);
        let mut h = least;
        for &(u, b, y) in &points {
            if b > 0.3 {
                h = h.max((y - l - (r - l) * u) / b);
            }
        }
        h = h.min(most);
        // 还不够高就把两端往外推
        for _ in 0..8 {
            let worst = points
                .iter()
                .map(|&(u, b, y)| (y - (l + (r - l) * u + h * b), u))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((miss, u)) = worst.filter(|w| w.0 > 0.02) else {
                break;
            };
            if u < 0.65 {
                l += miss;
            }
            if u > 0.35 {
                r += miss;
            }
        }
        (l * d, r * d, h * d)
    }

    pub fn bass(&self, row: usize) -> f32 {
        let i = self.spots.partition_point(|s| s.row < row);
        self.spots[i].bass_y
    }

    fn arc(&mut self, a: &Arc, above: bool) {
        if a.x[1] - a.x[0] < 0.4 {
            return;
        }
        let (l, r, h) = self.bend(a, above);
        let [xa, xb] = a.x;
        self.e.row = a.at.0;
        self.e
            .push(xa, xb - xa, Shape2::Tie(xa, xb, l, h, r - l), None);
        let n = ((xb - xa) / 0.8).ceil().max(4.0) as i32;
        let y = |i: i32| {
            let u = i as f32 / n as f32;
            l + (r - l) * u + h * bump(u)
        };
        for i in 0..n {
            let (p, q) = (y(i), y(i + 1));
            let x = |i: i32| xa + (xb - xa) * i as f32 / n as f32;
            self.sky.add(
                a.at,
                Area {
                    x0: x(i),
                    x1: x(i + 1),
                    top: p.min(q) - 0.1,
                    bottom: p.max(q) + 0.1,
                    kind: Kind::Mark,
                },
            );
        }
    }
}

/// 画出全部记号，返回每行的两行谱表至少要离多远。八度记号只往外让，由调用的人画。
pub(crate) fn draw(
    e: &mut Engraving,
    sc: &Score,
    chords: &[Chord],
    spots: &[Spot],
    edges: &[(f32, f32)],
    from: usize,
    ottavas: &mut [Ottava],
) -> Vec<f32> {
    let rows = spots.last().map_or(0, |s| s.row) + 1;
    if sc.notes.iter().all(|n| n.marks.is_none()) && sc.dynamics.blank() {
        return vec![0.0; rows];
    }
    let bass = |row: usize| spots[spots.partition_point(|s| s.row < row)].bass_y;
    let sky = Skyline::new(e.prims(), e.rows(), from, bass);
    let mut pen = Pen { e, sky, spots };

    // 每个音属于哪个和弦
    let mut of = vec![0usize; sc.notes.len()];
    for (k, c) in chords.iter().enumerate() {
        for &i in &c.notes {
            of[i] = k;
        }
    }
    // 同一谱表里同时有别的声部时，记号都放在自己那一侧
    let end = |c: &Chord| {
        let n = &sc.notes[c.notes[0]];
        n.start + n.dur.max(1)
    };
    let measure: Vec<_> = chords.iter().map(|c| sc.measure_at(c.start)).collect();
    let shared: Vec<bool> = (0..chords.len())
        .map(|k| {
            let c = &chords[k];
            let m = measure[k];
            let hit = |o: &Chord| {
                o.staff == c.staff
                    && o.voice != c.voice
                    && o.grace == 0
                    && o.start < end(c)
                    && c.start < end(o)
            };
            let near = |o: &usize| measure[*o] == m;
            (0..k).rev().take_while(near).any(|o| hit(&chords[o]))
                || (k + 1..chords.len())
                    .take_while(near)
                    .any(|o| hit(&chords[o]))
        })
        .collect();
    let marks = |c: &Chord| {
        c.notes
            .iter()
            .filter_map(|&i| sc.notes[i].marks.as_deref().map(|m| (i, m)))
            .collect::<Vec<_>>()
    };

    // ---- 琶音 ----
    let mut waves: HashMap<(i64, u32), Vec<usize>> = HashMap::new();
    for (k, c) in chords.iter().enumerate().filter(|(_, c)| c.grace == 0) {
        if let Some(a) = marks(c).iter().find_map(|(_, m)| m.arpeggio) {
            waves.entry((c.start, a.group)).or_default().push(k);
        }
    }
    let mut waves: Vec<_> = waves.into_iter().collect();
    waves.sort();
    for (_, list) in waves {
        let c = &chords[list[0]];
        let all = || list.iter().map(|&k| &chords[k]);
        let left = all().map(|c| c.left).fold(f32::MAX, f32::min);
        let top = all().map(|c| c.hi).fold(f32::MAX, f32::min) - 0.4;
        let bottom = all().map(|c| c.lo).fold(f32::MIN, f32::max) + 0.4;
        let n = ((bottom - top) / WAVE).round().max(2.0);
        let low = (top + bottom + n * WAVE) / 2.0;
        for i in 0..n as i32 {
            let y = low - i as f32 * WAVE;
            pen.glyph(c.at.row, ARPEGGIO, left - 0.75, y, 1.0);
        }
        let down = marks(c)
            .iter()
            .any(|(_, m)| m.arpeggio.is_some_and(|a| a.down));
        if down {
            // 朝下的箭头
            pen.glyph(c.at.row, '\u{E4AD}', left - 0.98, low - 0.1, 1.0);
        }
    }

    // ---- 断奏、重音 ----
    for (k, c) in chords.iter().enumerate() {
        let list = marks(c).iter().fold(0, |a, (_, m)| a | m.articulations);
        if list > 0 {
            pen.articulations(c, list, if shared[k] { c.stem } else { !c.stem });
        }
    }

    // ---- 连线在哪一侧 ----
    let mut slurs: Vec<(&Slur, bool)> = vec![];
    for s in &sc.slurs {
        let (a, b) = (&chords[of[s.from]], &chords[of[s.to]]);
        if of[s.from] == of[s.to] || (b.start, a.grace) < (a.start, b.grace) {
            continue;
        }
        let above = s.above.unwrap_or_else(|| {
            if a.staff != b.staff {
                true
            } else if shared[of[s.from]] || shared[of[s.to]] {
                if shared[of[s.from]] { a.stem } else { b.stem }
            } else if a.grace > 0 {
                !b.stem
            } else {
                !chords[of[s.from]..=of[s.to]]
                    .iter()
                    .filter(|c| (c.staff, c.voice, c.grace) == (a.staff, a.voice, 0))
                    .all(|c| c.stem)
            }
        });
        slurs.push((s, above));
    }
    slurs.sort_by_key(|(s, _)| (sc.notes[s.to].start - sc.notes[s.from].start, s.from));
    let mut tips: HashSet<(usize, bool)> = HashSet::new();
    for (s, above) in &slurs {
        tips.insert((of[s.from], *above));
        tips.insert((of[s.to], *above));
    }

    // ---- 指法：连线两端的放在连线外面，其余在里面 ----
    let fingers = |pen: &mut Pen, outer: bool| {
        for (k, c) in chords.iter().enumerate() {
            for above in [true, false] {
                if tips.contains(&(k, above)) != outer {
                    continue;
                }
                let mut list: Vec<&[Finger]> = vec![];
                for (_, m) in marks(c) {
                    let Some(f) = m.fingers.first() else { continue };
                    let own = if shared[k] { c.stem } else { c.staff == 0 };
                    if f.above.unwrap_or(own) == above {
                        // 换指连着写，两个声部共用的音上下叠着写
                        let mut rest = &m.fingers[..];
                        while !rest.is_empty() {
                            let n = 1 + rest[1..].iter().take_while(|f| f.swap).count();
                            list.push(&rest[..n]);
                            rest = &rest[n..];
                        }
                    }
                }
                // 上下次序和音的高低一致
                if !above {
                    list.reverse();
                }
                for f in list {
                    pen.finger(c, f, above);
                }
            }
        }
    };
    fingers(&mut pen, false);

    // ---- 装饰音：和指法一样，连线两端的在外面，中间的在里面 ----
    let ornaments = |pen: &mut Pen, outer: bool| {
        let mut trills: HashMap<usize, f32> = HashMap::new();
        for (k, c) in chords.iter().enumerate() {
            let above = !shared[k] || c.stem;
            if tips.contains(&(k, above)) != outer {
                continue;
            }
            let list = marks(c);
            let wave = list.iter().any(|(_, m)| m.waves.iter().any(|w| w.start));
            let kind = list.iter().find_map(|(_, m)| m.ornament);
            if let Some(kind) = kind.or(wave.then_some(Ornament::Trill)) {
                let signs = list
                    .iter()
                    .map(|(_, m)| m.signs)
                    .find(|s| *s != [None; 2])
                    .unwrap_or_default();
                trills.insert(k, pen.ornament(c, kind, signs, above));
            }
        }
        for w in &sc.waves {
            let (a, b) = (&chords[of[w.from]], &chords[of[w.to]]);
            let Some(&y) = trills.get(&of[w.from]) else {
                continue;
            };
            for row in a.at.row..=b.at.row {
                let edge = edges.get(row).copied().unwrap_or_default();
                let mut x = if row == a.at.row { a.x + 1.3 } else { edge.0 };
                let end = if row == b.at.row { b.x + 0.4 } else { edge.1 };
                while x + 0.5 < end {
                    pen.place((row, a.staff), TRILL_WAVE, x, y, 1.0);
                    x += 0.95;
                }
            }
        }
    };
    ornaments(&mut pen, false);

    // ---- 连线，短的在里面 ----
    for (s, above) in &slurs {
        let (a, b) = (&chords[of[s.from]], &chords[of[s.to]]);
        let d = if *above { -1.0 } else { 1.0 };
        let tip = |c: &Chord, x: f32| {
            let at = (c.at.row, c.staff);
            let y = pen.sky.edge(at, x - 0.3, x + 0.3, *above);
            y.unwrap_or(if *above { c.hi } else { c.lo }) + d * 0.35
        };
        let (xa, mut xb) = (a.x + 0.15, b.x - 0.15);
        let (mut ya, mut yb) = (tip(a, xa), tip(b, xb));
        if a.grace > 0 && b.grace == 0 && !above && !b.stem && a.staff == b.staff {
            // 倚音从下面连到符干朝下的音：落在音头旁边，不去绕符干
            xb = b.x - 0.8;
            (ya, yb) = (a.lo + 0.7, b.lo + 0.7);
        }
        let arcs = if a.at.row == b.at.row {
            vec![Arc {
                at: (a.at.row, a.staff),
                x: [xa, xb],
                y: [Some(ya), Some(yb)],
            }]
        } else {
            (a.at.row..=b.at.row)
                .map(|row| {
                    let (first, last) = (row == a.at.row, row == b.at.row);
                    Arc {
                        at: (row, if last { b.staff } else { a.staff }),
                        x: [
                            if first { xa } else { edges[row].0 },
                            if last { xb } else { edges[row].1 },
                        ],
                        y: [first.then_some(ya), last.then_some(yb)],
                    }
                })
                .collect()
        };
        if a.staff != b.staff && arcs.len() == 1 {
            // 跨谱表的只连两端，中间随音符走势，不去绕
            let [xa, xb] = arcs[0].x;
            let h = d * (0.6 + (xb - xa) * 0.08).min(3.0);
            pen.e.row = a.at.row;
            pen.e
                .push(xa, xb - xa, Shape2::Tie(xa, xb, ya, h, yb - ya), None);
            continue;
        }
        for arc in &arcs {
            pen.arc(arc, *above);
        }
    }
    fingers(&mut pen, true);

    ornaments(&mut pen, true);

    // ---- 延长号 ----
    for (k, c) in chords.iter().enumerate() {
        if let Some(up) = marks(c).iter().find_map(|(_, m)| m.fermata) {
            let above = up && (!shared[k] || c.stem);
            let g = if above { '\u{E4C0}' } else { '\u{E4C1}' };
            pen.put(c, g, 1.0, above, 0.35, false);
        }
    }

    // ---- 八度记号：还在原来的高度，被别的记号顶到才往外让。夹在两行谱表中间的先定，力度再躲开它 ----
    for inner in [true, false] {
        if !inner {
            dynamics_draw::draw(&mut pen, sc, spots, edges, rows);
        }
        for o in ottavas.iter_mut() {
            let above = o.shift > 0;
            if (above == (o.at.1 == 1)) != inner {
                continue;
            }
            let (x0, x1) = (o.x0 - 0.6, o.x1 + 0.8);
            let marks = pen.sky.within(o.at, x0, x1);
            for a in marks.filter(|a| a.kind == Kind::Mark) {
                o.y = if above {
                    o.y.min(a.top - 1.0)
                } else {
                    o.y.max(a.bottom + 1.2)
                };
            }
            let area = Area {
                x0,
                x1,
                top: o.y - 0.9,
                bottom: o.y + 0.7,
                kind: Kind::Mark,
            };
            pen.sky.add(o.at, area);
        }
    }

    // 横幅的上下边界要画得下记号，太离谱的除外
    let (mut top, mut bottom) = (0.0f32, 0.0f32);
    let all = pen.sky.0.iter().flatten().flatten();
    for a in all.filter(|a| a.kind == Kind::Mark) {
        top = top.min(a.top - 0.5);
        bottom = bottom.max(a.bottom + 0.5);
    }
    let gaps = pen.sky.gaps(rows, bass);
    // 踏板和字在最低的音下面还要占一行
    let words = !sc.dynamics.says.is_empty();
    let limit = bass(0)
        + match (sc.dynamics.pedals.is_empty(), words) {
            (false, _) => 16.5,
            (_, true) => 14.0,
            _ => 12.0,
        };
    let e = pen.e;
    // 标题在最高的音上面也要占一行
    e.top = e.top.min(top.max(if words { -14.0 } else { -8.0 }));
    e.bottom = e.bottom.max(bottom.min(limit));
    gaps
}
