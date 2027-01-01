//! 力度画在哪里：p、f 等字母，cresc. 等文字，渐强渐弱的楔形。
//!
//! 写在同一侧、挨得近的排在一条水平线上。两行谱表之间的尽量居中，上下都躲开音符和其他记号；
//! 实在放不下就贴着上面放，由排版把两行谱表拉开。

use crate::dynamics::{Item, Kind, Run, Sweep};
use crate::engrave::{Engraving, Shape2, Spot};
use crate::marks_draw::{Area, Kind as What, Pen};
use crate::score::{Score, TPQ};
use crate::sheet::glyph_extent;

/// 文字的大小：一个 em 是多少个「四倍线间距」
const TEXT: f32 = 0.6;
/// 楔形张开的高度
const OPEN: f32 = 1.2;
const LINE: f32 = 0.13;
/// 相隔不到这么远的排在一条线上
const NEAR: f32 = 7.0;
/// 离音符和其他记号至少这么远
const CLEAR: f32 = 0.35;

/// Edwin 斜体的字宽（千分之一 em）：U+0020–007E，U+00C0–00FF。
#[rustfmt::skip]
const WIDTHS: [[u16; 95]; 2] = [
    [
        278, 333, 400, 556, 556, 833, 852, 278, 333, 333, 500, 606, 278, 333, 278, 606, 556, 556, 556,
        556, 556, 556, 556, 556, 556, 556, 278, 278, 606, 606, 606, 444, 747, 704, 722, 722, 778, 722,
        667, 778, 833, 407, 611, 741, 667, 944, 815, 778, 667, 778, 741, 667, 685, 815, 704, 926, 704,
        685, 667, 333, 606, 333, 606, 500, 333, 574, 556, 444, 611, 444, 333, 537, 611, 333, 315, 556,
        333, 889, 611, 500, 574, 556, 444, 444, 352, 611, 519, 778, 500, 500, 463, 333, 606, 333, 606,
    ],
    [
        704, 704, 704, 704, 704, 704, 870, 722, 722, 722, 722, 722, 407, 407, 407, 407, 778, 815, 778,
        778, 778, 778, 778, 606, 778, 815, 815, 815, 815, 685, 667, 556, 574, 574, 574, 574, 574, 574,
        722, 444, 444, 444, 444, 444, 333, 333, 333, 333, 500, 611, 500, 500, 500, 500, 500, 606, 500,
        611, 611, 611, 611, 500, 574, 500, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
];

/// 文字的字宽，单位是线间距。画不了的字是 None。
pub(crate) fn advance(c: char) -> Option<f32> {
    let c = c as usize;
    let w = match c {
        0x20..=0x7E => WIDTHS[0][c - 0x20],
        0xC0..=0xFF => WIDTHS[1][c - 0xC0],
        _ => return None,
    };
    Some(f32::from(w) * 0.004)
}

/// 力度字母的字形；字体里没有合在一起的就一个一个排。
fn sign(s: &str) -> Vec<char> {
    let whole = match s {
        "pppp" => 0xE529,
        "ppp" => 0xE52A,
        "pp" => 0xE52B,
        "mp" => 0xE52C,
        "mf" => 0xE52D,
        "ff" => 0xE52F,
        "fff" => 0xE530,
        "ffff" => 0xE531,
        "fp" => 0xE534,
        "fz" => 0xE535,
        "sf" => 0xE536,
        "sfp" => 0xE537,
        "sfpp" => 0xE538,
        "sfz" => 0xE539,
        "sffz" => 0xE53B,
        "rf" => 0xE53C,
        "rfz" => 0xE53D,
        _ => 0,
    };
    if whole > 0 {
        return char::from_u32(whole).into_iter().collect();
    }
    s.chars()
        .filter_map(|c| {
            let code = match c {
                'p' => 0xE520,
                'm' => 0xE521,
                'f' => 0xE522,
                'r' => 0xE523,
                's' => 0xE524,
                'z' => 0xE525,
                _ => return None,
            };
            char::from_u32(code)
        })
        .collect()
}

/// 排好一串字：每个字形的 (字形, 离左端多远, 大小)，和总宽。
fn typeset(runs: &[Run]) -> (Vec<(char, f32, f32)>, f32) {
    let (mut out, mut x) = (vec![], 0.0);
    for r in runs {
        if x > 0.0 {
            x += 0.6;
        }
        match r {
            Run::Sign(s) => {
                for g in sign(s) {
                    out.push((g, x, 1.0));
                    x += glyph_extent(g).2;
                }
            }
            Run::Words(w) => {
                for c in w.chars() {
                    let Some(a) = advance(c) else { continue };
                    if c != ' ' {
                        out.push((c, x, TEXT));
                    }
                    x += a * TEXT;
                }
            }
        }
    }
    (out, x)
}

enum Ink {
    /// 起点，和每个字形
    Text(f32, Vec<(char, f32, f32)>),
    /// 左右两端张开的高度
    Wedge(f32, f32),
    Dashes,
}

/// 一行里的一样东西。
struct Piece {
    x0: f32,
    x1: f32,
    /// 从这条线的中央往上、往下占多少
    up: f32,
    down: f32,
    ink: Ink,
    /// 第几条线。叠在一起的排在不同的线上，越大离上谱表（下谱表下方则是谱表）越远
    lane: usize,
}

impl Piece {
    fn meets(&self, o: &Piece) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1
    }

    /// 只有力度字母，没有文字。
    fn sign(&self) -> bool {
        matches!(&self.ink, Ink::Text(_, g) if g.iter().all(|g| g.0 >= '\u{100}'))
    }
}

/// 写在哪里：上谱表上方、两行谱表之间、下谱表下方。
fn slot(staff: u8, above: bool) -> usize {
    match (staff, above) {
        (0, true) => 0,
        (1, false) => 2,
        _ => 1,
    }
}

/// 时刻和横坐标的对应，一行一行的。
struct Ruler<'a> {
    times: &'a [Vec<(i64, f32)>],
    /// 每行的小节线
    bars: Vec<Vec<f32>>,
    edges: &'a [(f32, f32)],
}

impl Ruler<'_> {
    /// 一行里某个时刻的位置，两个音之间按时间插进去。
    fn x(&self, row: usize, t: i64) -> f32 {
        let a = &self.times[row];
        let i = a.partition_point(|p| p.0 < t);
        match (i.checked_sub(1).map(|i| a[i]), a.get(i)) {
            (_, Some(&(u, x))) if u == t => x,
            (Some((t0, x0)), Some(&(t1, x1))) => {
                x0 + (x1 - x0) * (t - t0) as f32 / (t1 - t0) as f32
            }
            (Some((_, x)), None) | (None, Some(&(_, x))) => x,
            (None, None) => 0.0,
        }
    }

    /// 小节在 x 之前收尾的那条小节线。全曲末尾的双线算前一条。
    fn bar(&self, row: usize, x: f32) -> Option<f32> {
        let b = &self.bars[row];
        let b = &b[..b.partition_point(|b| *b < x + 1.0)];
        match b {
            [.., a, z] if z - a < 1.0 => Some(*a),
            [.., z] => Some(*z),
            [] => None,
        }
    }

    fn edge(&self, row: usize) -> (f32, f32) {
        self.edges.get(row).copied().unwrap_or((0.0, f32::MAX))
    }
}

/// 一段文字和它后面的虚线、楔形共用的一条线上，各样东西的左右位置。
pub(crate) fn draw(pen: &mut Pen, sc: &Score, spots: &[Spot], edges: &[(f32, f32)], rows: usize) {
    if sc.dynamics.is_empty() {
        return;
    }
    let times = std::mem::take(&mut pen.e.times);
    let mut bars = vec![vec![]; rows];
    for (p, &row) in pen.e.prims().iter().zip(pen.e.rows()) {
        if let Shape2::Line(x0, y0, x1, y1, _) = p.s
            && x0 == x1
            && p.tint.is_none()
            && y1 - y0 > 9.0
        {
            bars[row].push(x0);
        }
    }
    for b in &mut bars {
        b.sort_by(f32::total_cmp);
    }
    let ruler = Ruler {
        times: &times,
        bars,
        edges,
    };
    let row_of = |t: i64| spots[sc.measure_at(t)].row;
    let starts = |t: i64| t >= sc.end_tick() || sc.measures[sc.measure_at(t)].start == t;

    // [行][位置] 里的东西
    let mut lines: Vec<[Vec<Piece>; 3]> = (0..rows).map(|_| Default::default()).collect();
    for (i, t) in sc.dynamics.texts.iter().enumerate() {
        let Kind::Text(runs) = &t.kind else { continue };
        // 震音的每个音都写着同一个力度时只画一个
        let same = |o: &&Item| o.staff == t.staff && o.above == t.above && o.kind == t.kind;
        let level = matches!(&runs[..], [Run::Sign(s)] if !s.contains(['s', 'r', 'z']));
        if level
            && (sc.dynamics.texts[..i].iter().rev())
                .take_while(|o| o.at > t.at - TPQ)
                .any(|o| same(&o))
        {
            continue;
        }
        let (glyphs, w) = typeset(runs);
        if glyphs.is_empty() {
            continue;
        }
        let row = row_of(t.at);
        let line = &mut lines[row][slot(t.staff, t.above)];
        // 单个字母对着音头的中央，长的从音头左边写起
        let x = ruler.x(row, t.at) - (w / 2.0).min(1.0);
        let x = x.min(ruler.edge(row).1 - w - 0.2);
        // 和前一个挤在一起时往后让
        let x = (line.last()).map_or(x, |p| if x < p.x1 + 0.5 { p.x1 + 0.5 } else { x });
        let signs = runs.iter().any(|r| matches!(r, Run::Sign(_)));
        line.push(Piece {
            // p、f 的头会伸到起点左边
            x0: x - if signs { 0.45 } else { 0.0 },
            x1: x + w,
            up: if signs { 1.3 } else { 1.25 },
            down: if signs { 1.15 } else { 0.95 },
            ink: Ink::Text(x, glyphs),
            lane: 0,
        });
    }
    // 行末挤不下的往左收
    for (row, line) in lines.iter_mut().enumerate() {
        for list in line {
            let mut end = ruler.edge(row).1 - 0.2;
            for p in list.iter_mut().rev() {
                let d = (p.x1 - end).max(0.0);
                p.x0 -= d;
                p.x1 -= d;
                if let Ink::Text(x, _) = &mut p.ink {
                    *x -= d;
                    end = *x - 0.5;
                }
            }
        }
    }
    let words: Vec<[usize; 3]> = lines
        .iter()
        .map(|l| [0, 1, 2].map(|s| l[s].len()))
        .collect();

    for s in &sc.dynamics.spans {
        let (first, last) = (row_of(s.from), row_of((s.to - 1).max(s.from)));
        let at = slot(s.staff, s.above);
        let start = |row: usize| {
            let x = ruler.x(row, s.from) - 0.5;
            // 起点写着字时从字后面开始
            (lines[row][at][..words[row][at]].iter())
                .filter(|p| p.x0 < x + 1.6 && p.x1 > x - 0.5)
                .map(|p| p.x1 + 0.5)
                .fold(x, f32::max)
        };
        let end = |row: usize| {
            let x = if row_of(s.to) != row {
                ruler.edge(row).1 - 0.4
            } else if starts(s.to) {
                let x = ruler.x(row, s.to);
                ruler.bar(row, x).map_or(x - 1.0, |b| b - 0.4)
            } else {
                ruler.x(row, s.to) + 0.6
            };
            // 终点写着字时到字前面为止
            (lines[row][at][..words[row][at]].iter())
                .filter(|p| {
                    p.x0 > ruler.x(row, s.from.max(times[row][0].0)) + 0.5
                        && p.x0 < x + 1.5
                        && p.x1 > x - 3.0
                })
                .map(|p| p.x0 - 0.4)
                .fold(x, f32::min)
        };
        let mut list: Vec<(usize, f32, f32)> = (first..=last)
            .map(|row| {
                let a = if row == first {
                    start(row)
                } else {
                    ruler.edge(row).0
                };
                let b = if row == last {
                    end(row)
                } else {
                    ruler.edge(row).1 - 0.4
                };
                (row, a, b)
            })
            .collect();
        if s.shape == Sweep::Dashes {
            list.retain(|(_, a, b)| b - a > 1.5);
        } else if let [(_, a, b)] = &mut list[..] {
            // 两头的字之间挤不下的，照时刻画在另一条线上；只盖住一个音的也要看得出来
            if *b - *a < 1.2 {
                *a = ruler.x(first, s.from) - 0.5;
                *b = ruler.x(first, s.to) + 0.6;
            }
            *b = b.max(*a + 1.8);
        } else {
            list.retain(|(_, a, b)| b - a > 1.0);
        }
        let total: f32 = list.iter().map(|(_, a, b)| b - a).sum();
        let mut done = 0.0;
        for (row, x0, x1) in list {
            let (u, v) = (done / total, (done + x1 - x0) / total);
            done += x1 - x0;
            let high = OPEN.min(0.55 + total * 0.12);
            let ink = match s.shape {
                Sweep::Cresc => Ink::Wedge(high * u, high * v),
                Sweep::Dim => Ink::Wedge(high * (1.0 - u), high * (1.0 - v)),
                Sweep::Dashes => Ink::Dashes,
            };
            let half = if s.shape == Sweep::Dashes {
                0.3
            } else {
                OPEN / 2.0 + 0.1
            };
            lines[row][at].push(Piece {
                x0,
                x1,
                up: half,
                down: half,
                ink,
                lane: 0,
            });
        }
    }
    drop(ruler);
    pen.e.times = times;

    for (row, line) in lines.into_iter().enumerate() {
        for (at, list) in line.into_iter().enumerate() {
            let lanes = lanes(split(list));
            for (k, list) in lanes.iter().enumerate() {
                level(pen, row, at, list, &lanes[k + 1..], k);
            }
        }
    }
}

/// 楔形中间写着 p、f 的，在字的两边断开。
fn split(list: Vec<Piece>) -> Vec<Piece> {
    let signs: Vec<(f32, f32)> = (list.iter().filter(|p| p.sign()))
        .map(|p| (p.x0 - 0.4, p.x1 + 0.4))
        .collect();
    let mut out = vec![];
    for p in list {
        let Ink::Wedge(u, v) = p.ink else {
            out.push(p);
            continue;
        };
        let (mut x, mut parts) = (p.x0, vec![]);
        for &(a, b) in signs.iter().filter(|s| s.0 < p.x1 && s.1 > p.x0) {
            parts.push((x, a));
            x = b;
        }
        parts.push((x, p.x1));
        parts.retain(|(a, b)| b - a > 1.8);
        if parts.is_empty() {
            parts.push((p.x0, p.x1));
        }
        let open = |x: f32| u + (v - u) * (x - p.x0) / (p.x1 - p.x0);
        out.extend(parts.into_iter().map(|(x0, x1)| Piece {
            x0,
            x1,
            ink: Ink::Wedge(open(x0), open(x1)),
            ..p
        }));
    }
    out
}

/// 叠在一起的分到几条线上：字母最先，然后楔形，文字连同后面的虚线排在最后。
fn lanes(mut list: Vec<Piece>) -> Vec<Vec<Piece>> {
    list.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    // 每组是 list 里的下标
    let (mut signs, mut wedges, mut words): (Vec<_>, Vec<_>, Vec<Vec<usize>>) = Default::default();
    for (i, p) in list.iter().enumerate() {
        match p.ink {
            _ if p.sign() => signs.push(vec![i]),
            Ink::Wedge(..) => wedges.push(vec![i]),
            Ink::Dashes
                if (words.last().and_then(|w| w.last()))
                    .is_some_and(|&w| p.x0 - list[w].x1 < 1.0) =>
            {
                words.last_mut().unwrap().push(i);
            }
            _ => words.push(vec![i]),
        }
    }
    let mut out: Vec<Vec<usize>> = vec![];
    for group in signs.into_iter().chain(wedges).chain(words) {
        let free = |lane: &Vec<usize>| {
            !(lane.iter()).any(|&a| group.iter().any(|&b| list[a].meets(&list[b])))
        };
        let k = out.iter().position(free).unwrap_or(out.len());
        if k == out.len() {
            out.push(vec![]);
        }
        out[k].extend(group);
    }
    for (k, lane) in out.iter().enumerate() {
        for &i in lane {
            list[i].lane = k;
        }
    }
    let mut lanes: Vec<Vec<Piece>> = out.iter().map(|_| vec![]).collect();
    for p in list {
        lanes[p.lane].push(p);
    }
    lanes
}

/// 一样东西的中央最高、最低可以在哪里。
fn room(pen: &Pen, row: usize, at: usize, p: &Piece) -> (f32, f32) {
    let bass = pen.bass(row);
    let (a, b) = (p.x0 - 0.2, p.x1 + 0.2);
    let edge = |staff: u8, above: bool| pen.sky.edge((row, staff), a, b, above);
    // 字要躲开小节号
    let number = || {
        (pen.sky.within((row, 0), a, b))
            .filter(|n| n.kind == What::Number)
            .map(|n| n.top)
            .fold(f32::MAX, f32::min)
    };
    let under =
        |staff: u8, line: f32| edge(staff, false).unwrap_or(line).max(line + 0.4) + CLEAR + p.up;
    let over =
        |staff: u8, line: f32| edge(staff, true).unwrap_or(line).min(line - 0.4) - CLEAR - p.down;
    match at {
        0 => (f32::MIN, over(0, 0.0).min(number() - p.down)),
        1 => (under(0, 4.0), over(1, bass)),
        _ => (under(1, bass + 4.0), f32::MAX),
    }
}

/// 给一行里同一侧的东西定高度，能在一条线上的就在一条线上，然后画出来。
/// 这是第 lane 条线，later 是还没画的几条。
fn level(pen: &mut Pen, row: usize, at: usize, list: &[Piece], later: &[Vec<Piece>], lane: usize) {
    let bass = pen.bass(row);
    // 后面有几条线和它叠着
    let below = |p: &Piece| {
        let met = |l: &&Vec<Piece>| l.iter().any(|q| p.meets(q));
        later.iter().filter(met).count() as f32
    };
    let own = |pen: &Pen, p: &Piece| {
        let (lo, hi) = room(pen, row, at, p);
        // 两行谱表之间还要给后面的线留地方
        (lo, if at == 1 { hi - 2.4 * below(p) } else { hi })
    };
    let mut i = 0;
    while i < list.len() {
        let (mut lo, mut hi) = own(pen, &list[i]);
        let (mut j, mut right) = (i + 1, list[i].x1);
        while let Some(p) = list.get(j) {
            let own = own(pen, p);
            let (a, b) = (lo.max(own.0), hi.min(own.1));
            // 紧挨着的（p 后面接着楔形）一定在一条线上
            let tight = p.x0 - right < 1.2;
            if !(tight || p.x0 - right < NEAR && a <= b) {
                break;
            }
            (lo, hi, right) = (a, b, right.max(p.x1));
            j += 1;
        }
        let y = match at {
            0 => hi,
            2 => lo,
            // 两边都放得下时居中，放不下时贴着上面
            _ => {
                let below = list[i..j].iter().map(below).fold(0.0, f32::max);
                let mid = (4.0 + bass) / 2.0 + 1.2 * (lane as f32 - below);
                mid.min(hi).max(lo)
            }
        };
        for p in &list[i..j] {
            ink(pen, row, at, p, y);
        }
        i = j;
    }
}

fn ink(pen: &mut Pen, row: usize, at: usize, p: &Piece, y: f32) {
    let e: &mut Engraving = pen.e;
    e.row = row;
    match &p.ink {
        Ink::Text(x0, glyphs) => {
            for &(g, dx, s) in glyphs {
                let x = x0 + dx;
                e.push(x, 1.0, Shape2::Glyph(g, x, y + 0.5, s), None);
            }
        }
        &Ink::Wedge(a, b) => {
            for d in [-0.5, 0.5] {
                let (ya, yb) = (y + a * d - LINE / 2.0, y + b * d - LINE / 2.0);
                let line = Shape2::Beam(p.x0, ya, p.x1, yb, LINE);
                e.push(p.x0, p.x1 - p.x0, line, None);
            }
        }
        Ink::Dashes => {
            let n = ((p.x1 - p.x0 + 1.2) / 2.2).floor().max(1.0);
            let step = (p.x1 - p.x0 + 1.2) / n;
            for i in 0..n as i32 {
                let x = p.x0 + i as f32 * step;
                let dash = Shape2::Line(x, y + 0.1, x + 1.0, y + 0.1, LINE);
                e.push(x, 1.0, dash, None);
            }
        }
    }
    let area = Area {
        x0: p.x0,
        x1: p.x1,
        top: y - p.up,
        bottom: y + p.down,
        kind: What::Mark,
    };
    pen.sky.add((row, u8::from(at == 2)), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 字宽表和字体一致，用到的字形字体里都有。
    #[test]
    fn widths_match_the_fonts() {
        let data = include_bytes!("../assets/font/Edwin-Italic.otf");
        let face = ttf_parser::Face::parse(data, 0).unwrap();
        assert_eq!(face.units_per_em(), 1000);
        for c in (0x20..=0x7E).chain(0xC0..=0xFF).filter_map(char::from_u32) {
            let w = face
                .glyph_hor_advance(face.glyph_index(c).unwrap())
                .unwrap();
            assert!(
                (advance(c).unwrap() - f32::from(w) * 0.004).abs() < 1e-4,
                "{c}"
            );
        }
        assert_eq!(sign("pp").len(), 1);
        assert_eq!(sign("ffz").len(), 3);
        let (g, w) = typeset(&[Run::Words("più".into()), Run::Sign("f".into())]);
        assert_eq!(g.len(), 4);
        assert!((4.5..6.0).contains(&w), "{w}");
    }
}
