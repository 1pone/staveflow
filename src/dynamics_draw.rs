//! 力度画在哪里：p、f 等字母，cresc. 等文字，渐强渐弱的楔形；还有 rit. 等别的文字和踏板记号。
//!
//! 写在同一侧、挨得近的排在一条水平线上。两行谱表之间的尽量居中，上下都躲开音符和其他记号；
//! 实在放不下就贴着上面放，由排版把两行谱表拉开。

use crate::dynamics::{Foot, Item, Kind, Run, Sweep};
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
/// 踏板记号隔得远一些也排在一条线上
const FAR: f32 = 24.0;
/// 离音符和其他记号至少这么远
const CLEAR: f32 = 0.35;

/// 粗体字形的码点是字符加上这么多，不和别的字形重合
pub(crate) const BOLD: u32 = 0xF000;

/// 踏板的字形和大小
const PED: char = '\u{E650}';
const STAR: char = '\u{E655}';
const FOOT: f32 = 0.72;

/// Edwin 斜体、粗体的字宽（千分之一 em）：U+0020–007E，U+00C0–00FF。
#[rustfmt::skip]
const WIDTHS: [[u16; 95]; 4] = [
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
    [
        287, 296, 333, 574, 574, 833, 852, 241, 389, 389, 500, 606, 278, 333, 278, 278, 574, 574, 574, 574, 574, 574, 574, 574, 574, 574, 278, 278, 606, 606, 606, 500, 747, 759, 778, 778, 833, 759, 722, 833, 870, 444, 648, 815, 722, 981, 833, 833, 759, 833, 815, 667, 722, 833, 759, 981, 722, 722, 667, 389, 606, 389, 606, 500, 333, 611, 648, 556, 667, 574, 389, 611, 685, 370, 352, 667, 352, 963, 685, 611, 667, 648, 519, 500, 426, 685, 611, 889, 611, 611, 537, 389, 606, 389, 606,
    ],
    [
        759, 759, 759, 759, 759, 759, 981, 778, 759, 759, 759, 759, 444, 444, 444, 444, 833, 833, 833, 833, 833, 833, 833, 606, 833, 833, 833, 833, 833, 722, 759, 611, 611, 611, 611, 611, 611, 611, 870, 556, 574, 574, 574, 574, 370, 370, 370, 370, 611, 685, 611, 611, 611, 611, 611, 606, 611, 685, 685, 685, 685, 611, 667, 611, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
];

/// 文字的字宽，单位是线间距。画不了的字是 None。
pub(crate) fn advance(c: char, bold: bool) -> Option<f32> {
    let (c, face) = (c as usize, usize::from(bold) * 2);
    let w = match c {
        0x20..=0x7E => WIDTHS[face][c - 0x20],
        0xC0..=0xFF => WIDTHS[face + 1][c - 0xC0],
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

/// 排好的一串字：每个字形的 (字形, 离左端多远, 大小)，和总宽。
type Set = (Vec<(char, f32, f32)>, f32);

/// 一句和强弱无关的话。太长的缩小到 room 以内。
fn phrase(s: &str, bold: bool, room: f32) -> Set {
    let (mut out, mut x) = (vec![], 0.0);
    for c in s.chars() {
        let Some(a) = advance(c, bold) else { continue };
        let face = if bold { BOLD } else { 0 };
        if c != ' ' {
            out.extend(char::from_u32(c as u32 + face).map(|g| (g, x, TEXT)));
        }
        x += a * TEXT;
    }
    let k = (room / x.max(1.0)).min(1.0);
    for g in &mut out {
        g.1 *= k;
        g.2 *= k;
    }
    (out, x * k)
}

fn typeset(runs: &[Run]) -> Set {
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
                    let Some(a) = advance(c, false) else {
                        continue;
                    };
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
    /// 踏板的线，左右两端各怎么收
    Foot([Tip; 2]),
}

/// 踏板的线在一端是什么样。
#[derive(Clone, Copy, PartialEq)]
enum Tip {
    /// 竖的短线：踩下、抬起
    Hook,
    /// 斜线，和旁边的一条合成尖角：换踏板
    Peak,
    /// 接着上一行、下一行
    Open,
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
    /// 说强弱的
    loud: bool,
}

impl Piece {
    fn meets(&self, o: &Piece) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1
    }

    /// 只有力度字母，没有文字。
    fn sign(&self) -> bool {
        matches!(&self.ink, Ink::Text(_, g) if g.iter().all(|g| (0xE520..0xE540).contains(&(g.0 as u32))))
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
    if sc.dynamics.blank() {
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
    let mut all: Vec<(usize, &Item)> = (sc.dynamics.texts.iter().enumerate())
        .chain(sc.dynamics.says.iter().map(|s| (0, s)))
        .collect();
    all.sort_by_key(|t| t.1.at);
    for (i, t) in all {
        let row = row_of(t.at);
        let none = vec![];
        let (runs, say) = match &t.kind {
            Kind::Text(runs) => (runs, None),
            Kind::Say(s, bold) => {
                let (a, b) = ruler.edge(row);
                (&none, Some(phrase(s, *bold, b - a - 0.4)))
            }
            _ => continue,
        };
        let loud = say.is_none();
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
        let (glyphs, w) = say.unwrap_or_else(|| typeset(runs));
        if glyphs.is_empty() {
            continue;
        }
        let line = &mut lines[row][slot(t.staff, t.above)];
        // 单个字母对着音头的中央，长的从音头左边写起
        let x = ruler.x(row, t.at) - (w / 2.0).min(1.0);
        let x = x.min(ruler.edge(row).1 - w - 0.2);
        // 和前一个挤在一起时往后让
        let x = match line.last() {
            // 说别的事的长句子不推开后面的，另排一条线
            Some(p) if x < p.x1 + 0.5 && (loud && p.loud || p.x1 - x < 2.5) => p.x1 + 0.5,
            _ => x,
        };
        let signs = runs.iter().any(|r| matches!(r, Run::Sign(_)));
        line.push(Piece {
            // p、f 的头会伸到起点左边
            x0: x - if signs { 0.45 } else { 0.0 },
            x1: x + w,
            up: if signs { 1.3 } else { 1.25 },
            down: if signs { 1.15 } else { 0.95 },
            ink: Ink::Text(x, glyphs),
            lane: 0,
            loud,
        });
    }
    // 行末挤不下的往左收
    for (row, line) in lines.iter_mut().enumerate() {
        for list in line {
            let edge = ruler.edge(row).1 - 0.2;
            let mut end = edge;
            for p in list.iter_mut().rev() {
                let d = (p.x1 - if p.loud { end } else { edge }).max(0.0);
                p.x0 -= d;
                p.x1 -= d;
                if let Ink::Text(x, _) = &mut p.ink {
                    *x -= d;
                    if p.loud {
                        end = *x - 0.5;
                    }
                }
            }
        }
    }
    let words: Vec<[usize; 3]> = lines
        .iter()
        .map(|l| [0, 1, 2].map(|s| l[s].len()))
        .collect();

    for s in sc.dynamics.spans.iter().chain(&sc.dynamics.trails) {
        let dashed = matches!(s.shape, Sweep::Dashes | Sweep::Trail);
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
        if dashed {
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
                Sweep::Dashes | Sweep::Trail => Ink::Dashes,
            };
            let half = if dashed { 0.3 } else { OPEN / 2.0 + 0.1 };
            lines[row][at].push(Piece {
                x0,
                x1,
                up: half,
                down: half,
                ink,
                lane: 0,
                loud: s.shape != Sweep::Trail,
            });
        }
    }
    let feet = feet(&sc.dynamics.pedals, &ruler, rows, &row_of, &starts);
    drop(ruler);
    pen.e.times = times;

    for (row, line) in lines.into_iter().enumerate() {
        for (at, list) in line.into_iter().enumerate() {
            let lanes = lanes(split(list));
            for (k, list) in lanes.iter().enumerate() {
                level(pen, row, at, list, &lanes[k + 1..], k, NEAR);
            }
        }
    }
    // 踏板在所有东西下面
    for (row, list) in feet.iter().enumerate() {
        level(pen, row, 2, list, &[], 0, FAR);
    }
}

/// 每行的踏板记号，从左到右。
fn feet(
    marks: &[Item],
    ruler: &Ruler,
    rows: usize,
    row_of: &dyn Fn(i64) -> usize,
    starts: &dyn Fn(i64) -> bool,
) -> Vec<Vec<Piece>> {
    let mut out: Vec<Vec<Piece>> = (0..rows).map(|_| vec![]).collect();
    let piece = |x0: f32, x1: f32, up: f32, ink: Ink| Piece {
        x0,
        x1,
        up,
        down: 0.6,
        ink,
        lane: 0,
        loud: false,
    };
    // 抬起来的位置：正好在小节末尾的，画在小节线前面，行末的不挪到下一行
    let lift = |t: i64| {
        let row = row_of((t - 1).max(0));
        let x = if row_of(t) != row {
            ruler.edge(row).1 - 0.3
        } else if starts(t) {
            let x = ruler.x(row, t);
            ruler.bar(row, x).map_or(x - 1.0, |b| b - 0.2)
        } else {
            ruler.x(row, t)
        };
        (row, x)
    };
    let (ped, star) = (glyph_extent(PED).2 * FOOT, glyph_extent(STAR).2 * FOOT);
    // 画成线的：从哪一刻、怎么开始的
    let mut line: Option<(i64, Tip)> = None;
    for (i, m) in marks.iter().enumerate() {
        let Kind::Pedal(foot, lined) = m.kind else {
            continue;
        };
        if let Some((from, tip)) = line.take_if(|_| foot != Foot::Down || !lined) {
            let end = if foot == Foot::Again {
                Tip::Peak
            } else {
                Tip::Hook
            };
            let (last, x) = if foot == Foot::Again {
                (row_of(m.at), ruler.x(row_of(m.at), m.at))
            } else {
                lift(m.at)
            };
            let first = row_of(from);
            for (row, out) in out.iter_mut().enumerate().take(last + 1).skip(first) {
                let (a, left) = if row == first {
                    (
                        ruler.x(row, from) - if tip == Tip::Hook { 0.5 } else { 0.0 },
                        tip,
                    )
                } else {
                    (ruler.edge(row).0, Tip::Open)
                };
                let (b, right) = if row == last {
                    (x, end)
                } else {
                    (ruler.edge(row).1 - 0.3, Tip::Open)
                };
                if b - a > 0.8 {
                    out.push(piece(a, b, 1.0, Ink::Foot([left, right])));
                }
            }
        }
        if lined {
            match foot {
                Foot::Down => line = line.or(Some((m.at, Tip::Hook))),
                Foot::Again => line = Some((m.at, Tip::Peak)),
                Foot::Up => {}
            }
            continue;
        }
        if foot != Foot::Down {
            let (row, mut x) = lift(m.at);
            let next = (marks.get(i + 1)).filter(|n| matches!(n.kind, Kind::Pedal(Foot::Down, _)));
            let next = if foot == Foot::Again {
                Some(m.at)
            } else {
                next.map(|n| n.at)
            };
            // 星号在下一个 Ped. 的左边
            let next = next.filter(|t| row_of(*t) == row);
            let limit = next.map_or(ruler.edge(row).1, |t| ruler.x(row, t) - 0.8);
            x = (x - star / 2.0).min(limit - star);
            let before = out[row].last().map_or(f32::MIN, |p| p.x1 + 0.15);
            // 挤不下时省掉：紧接着又踩，已经说明抬起来过
            if x >= before || next.is_none_or(|_| before + star < limit + 0.6) {
                let x = x.max(before);
                let glyphs = vec![(STAR, 0.0, FOOT)];
                out[row].push(piece(x, x + star, 0.95, Ink::Text(x, glyphs)));
            }
        }
        if foot != Foot::Up {
            let row = row_of(m.at);
            let before = out[row].last().map_or(f32::MIN, |p| p.x1 + 0.15);
            let x = (ruler.x(row, m.at) - 0.6).max(before);
            let glyphs = vec![(PED, 0.0, FOOT)];
            out[row].push(piece(x, x + ped, 1.2, Ink::Text(x, glyphs)));
        }
    }
    out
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
/// 相隔不到 near 的尽量在一条线上。
fn level(
    pen: &mut Pen,
    row: usize,
    at: usize,
    list: &[Piece],
    later: &[Vec<Piece>],
    lane: usize,
    near: f32,
) {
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
            if !(tight || p.x0 - right < near && a <= b) {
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
        Ink::Foot(tips) => {
            let low = y + 0.4;
            let mut ends = [p.x0, p.x1];
            for (i, tip) in tips.iter().enumerate() {
                let (x, d) = (ends[i], [1.0, -1.0][i]);
                match tip {
                    Tip::Hook => {
                        e.push(x, 0.2, Shape2::Line(x, low - 1.2, x, low, LINE), None);
                    }
                    Tip::Peak => {
                        // 尖角的一半
                        let (top, foot) = ((x, low - 1.1), (x + 0.6 * d, low));
                        let (a, b) = if i == 0 { (top, foot) } else { (foot, top) };
                        let half = LINE / 2.0;
                        let s = Shape2::Beam(a.0, a.1 - half, b.0, b.1 - half, LINE);
                        e.push(a.0, b.0 - a.0, s, None);
                        ends[i] = foot.0;
                    }
                    Tip::Open => {}
                }
            }
            let [a, b] = ends;
            e.push(a, b - a, Shape2::Line(a, low, b, low, LINE), None);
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
        let fonts: [&[u8]; 2] = [
            include_bytes!("../assets/font/Edwin-Italic.otf"),
            include_bytes!("../assets/font/Edwin-Bold.otf"),
        ];
        for (data, bold) in fonts.into_iter().zip([false, true]) {
            let face = ttf_parser::Face::parse(data, 0).unwrap();
            assert_eq!(face.units_per_em(), 1000);
            for c in (0x20..=0x7E).chain(0xC0..=0xFF).filter_map(char::from_u32) {
                let id = face.glyph_index(c).unwrap();
                let w = f32::from(face.glyph_hor_advance(id).unwrap()) * 0.004;
                assert!((advance(c, bold).unwrap() - w).abs() < 1e-4, "{c} {bold}");
            }
        }
        assert_eq!(sign("pp").len(), 1);
        assert_eq!(sign("ffz").len(), 3);
        let (g, w) = typeset(&[Run::Words("più".into()), Run::Sign("f".into())]);
        assert_eq!(g.len(), 4);
        assert!((4.5..6.0).contains(&w), "{w}");
    }
}
