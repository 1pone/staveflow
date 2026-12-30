//! 88 键布局，以及瀑布图、琴键的字符渲染。瀑布和琴键共用同一套列坐标，所以上下严格对齐。

use crate::engrave::LiveNote;
use crate::score::Score;
#[cfg(feature = "terminal")]
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

pub type Rgb = [u8; 3];

pub const HANDS: [Rgb; 2] = [[86, 196, 255], [255, 170, 76]];
pub const DONE: [Rgb; 2] = [[64, 122, 156], [158, 112, 62]];
pub const LIVE: Rgb = [134, 226, 122];
pub const BG: Rgb = [16, 18, 24];
const LANE: [Rgb; 2] = [[24, 27, 35], [19, 21, 28]];

pub fn is_black(m: u8) -> bool {
    matches!(m % 12, 1 | 3 | 6 | 8 | 10)
}
/// 白键序号，A0 = 0，C8 = 51。
fn white_idx(m: u8) -> i32 {
    const W: [i32; 12] = [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6];
    i32::from(m / 12) * 7 + W[m as usize % 12] - 12
}
fn white_midi(i: i32) -> u8 {
    let k = i + 12;
    (k / 7 * 12 + [0, 2, 4, 5, 7, 9, 11][(k % 7) as usize]) as u8
}

#[derive(Clone, Copy, Debug)]
pub struct Keyboard {
    first: i32,
    count: i32,
    pub w: i32,
    x0: i32,
}

impl Keyboard {
    /// 优先显示全部 88 键；放不下就保证乐曲用到的音区可见。
    pub fn fit(cols: u16, lo: u8, hi: u8) -> Keyboard {
        let cols = i32::from(cols);
        let (a, b) = (white_idx(lo.clamp(21, 108)), white_idx(hi.clamp(21, 108)));
        let need = b - a + 1;
        let w = (cols / 52).clamp(2, 6);
        let count = (cols / w).min(52);
        let first = (a - (count - need) / 2).clamp(0, 52 - count);
        Keyboard {
            first,
            count,
            w,
            x0: (cols - count * w) / 2,
        }
    }

    /// 某个键占用的列（起点，宽度）。
    pub fn span(&self, m: u8) -> Option<(i32, i32)> {
        if !(21..=108).contains(&m) {
            return None;
        }
        let i = white_idx(m) - self.first;
        let x = self.x0 + i * self.w;
        if is_black(m) {
            let bw = [1, 2, 2, 2, 4][self.w as usize - 2];
            // 黑键骑在两个白键的分界上
            (i >= 0 && i + 1 < self.count).then_some((x + self.w - (bw + 1) / 2, bw))
        } else {
            (i >= 0 && i < self.count).then_some((x, self.w))
        }
    }

    fn whites(&self) -> impl Iterator<Item = (u8, i32)> + '_ {
        (0..self.count).map(|i| (white_midi(self.first + i), self.x0 + i * self.w))
    }
}

#[cfg(feature = "terminal")]
fn rgb(c: Rgb) -> Color {
    Color::Rgb(c[0], c[1], c[2])
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (f32::from(a[i]) * (1.0 - t) + f32::from(b[i]) * t) as u8)
}

/// 瀑布里的一个音块。lo、hi 是离底边的高度，以整个瀑布高度为 1，可以超出范围。
struct Block {
    x: i32,
    w: i32,
    lo: f64,
    hi: f64,
    /// 太短的音可以加高到的上限（同一个键的下一个音）
    room: f64,
    c: Rgb,
}

/// 与显示方式无关的瀑布画面，再分别输出成字符或图片。
pub struct Fall {
    blocks: Vec<Block>,
    shades: Vec<(f64, f64)>,
}

/// 读谱模式：音符落到底边的瞬间正好发声。
#[allow(clippy::too_many_arguments)]
pub fn falling(
    kb: &Keyboard,
    sc: &Score,
    secs: &[(f64, f64)],
    bars: &[f64],
    now: f64,
    window: f64,
    mute: [bool; 2],
) -> Fall {
    let at = |t: f64| (t - now) / window;
    // 相邻小节底色略有深浅，用来看拍子
    let b0 = bars.partition_point(|b| *b < now).saturating_sub(1);
    let shades = (b0..bars.len().saturating_sub(1))
        .take_while(|&i| bars[i] < now + window)
        .filter(|i| i % 2 == 1)
        .map(|i| (at(bars[i]), at(bars[i + 1])))
        .collect();
    let mut blocks = vec![];
    // 从后往前扫，顺便记下同一个键的下一个音何时开始
    let mut next = [f64::INFINITY; 128];
    for (n, &(a, b)) in sc.play.iter().zip(secs).rev() {
        let room = std::mem::replace(&mut next[n.midi as usize & 127], a);
        if b <= now || a >= now + window {
            continue;
        }
        let Some((x, w)) = kb.span(n.midi) else {
            continue;
        };
        let h = n.hand as usize & 1;
        let mut c = HANDS[h];
        if is_black(n.midi) {
            c = mix(c, BG, 0.3);
        }
        if mute[h] {
            c = mix(c, BG, 0.6);
        } else if a <= now {
            c = mix(c, [255; 3], 0.35);
        }
        blocks.push((
            is_black(n.midi),
            Block {
                x,
                w,
                lo: at(a),
                hi: at(b),
                room: at(room),
                c,
            },
        ));
    }
    Fall {
        blocks: order(blocks),
        shades,
    }
}

/// 自由演奏：弹下的音从琴键向上升起。
pub fn rising(kb: &Keyboard, notes: &[LiveNote], now: f64, window: f64) -> Fall {
    let mut blocks = vec![];
    for n in notes
        .iter()
        .filter(|n| n.off.is_none_or(|o| now - o < window))
    {
        let Some((x, w)) = kb.span(n.midi) else {
            continue;
        };
        let mut c = HANDS[(n.midi < 60) as usize];
        if is_black(n.midi) {
            c = mix(c, BG, 0.3);
        }
        if n.off.is_none() {
            c = mix(c, [255; 3], 0.35);
        }
        blocks.push((
            is_black(n.midi),
            Block {
                x,
                w,
                lo: n.off.map_or(0.0, |o| (now - o) / window),
                hi: (now - n.on) / window,
                room: f64::INFINITY,
                c,
            },
        ));
    }
    Fall {
        blocks: order(blocks),
        shades: vec![],
    }
}

/// 先白后黑，黑键的音压在上面。
fn order(mut b: Vec<(bool, Block)>) -> Vec<Block> {
    b.sort_by_key(|x| x.0);
    b.into_iter().map(|x| x.1).collect()
}

/// 背景竖条：（起始列，宽，颜色）
fn lanes(kb: &Keyboard) -> Vec<(i32, i32, Rgb)> {
    let mut v = vec![];
    for (m, x) in kb.whites() {
        v.push((x, kb.w, LANE[0]));
        if m % 12 == 0 {
            v.push((x, 1, [38, 43, 56]));
        }
    }
    v.extend(
        (21..=108)
            .filter(|m| is_black(*m))
            .filter_map(|m| kb.span(m))
            .map(|(x, w)| (x, w, LANE[1])),
    );
    v
}

impl Fall {
    /// 用八分块字符画，每格竖向 8 级。
    #[cfg(feature = "terminal")]
    pub fn cells(&self, buf: &mut Buffer, area: Rect, kb: &Keyboard) {
        let (w, h) = (i32::from(area.width), i32::from(area.height) * 8);
        let mut px = vec![BG; (w * h) as usize];
        let mut fill = |x: i32, bw: i32, y0: i32, y1: i32, f: &dyn Fn(Rgb) -> Rgb| {
            for y in y0.max(0)..y1.min(h) {
                for x in x.max(0)..(x + bw).min(w) {
                    let p = &mut px[(y * w + x) as usize];
                    *p = f(*p);
                }
            }
        };
        for (x, lw, c) in lanes(kb) {
            fill(x, lw, 0, h, &|_| c);
        }
        let up = |v: f64| (v * f64::from(h)).round() as i32;
        for &(lo, hi) in &self.shades {
            fill(0, w, h - up(hi), h - up(lo), &|c| c.map(|v| v + 7));
        }
        for b in &self.blocks {
            // 高度只由时值决定，不随位置取整而变；不足一格的加高到一格，
            // 否则音块整个落在格子中间时，两种颜色表达不出来，就会一闪一闪
            let lo = up(b.lo);
            let full = up(b.hi - b.lo).max(1);
            let room = if b.room.is_finite() {
                up(b.room - b.lo).max(1)
            } else {
                i32::MAX
            };
            let mut n = full.max(8).min(room.max(full));
            // 同音连奏之间留一条缝
            if n > 8 || n == room && n > 2 {
                n -= 1;
            }
            fill(b.x, b.w, h - lo - n, h - lo, &|_| b.c);
        }
        for r in 0..h / 8 {
            for c in 0..w {
                let col: [Rgb; 8] =
                    std::array::from_fn(|k| px[((r * 8 + k as i32) * w + c) as usize]);
                let (n, low, top) = split(&col);
                let cell = &mut buf[(area.x + c as u16, area.y + r as u16)];
                if n == 0 || low == top {
                    cell.set_char(' ').set_bg(rgb(top));
                } else if n == 8 {
                    cell.set_char(' ').set_bg(rgb(low));
                } else {
                    cell.set_char(['▁', '▂', '▃', '▄', '▅', '▆', '▇'][n - 1])
                        .set_fg(rgb(low))
                        .set_bg(rgb(top));
                }
            }
        }
    }

    /// 画成图片：位置精确到像素并带抗锯齿，移动平滑。
    pub fn image(&self, kb: &Keyboard, cols: u16, w: u32, h: u32) -> Option<Pixmap> {
        let mut pm = Pixmap::new(w.max(8), h.max(8))?;
        pm.fill(tiny_skia::Color::from_rgba8(BG[0], BG[1], BG[2], 255));
        let (k, h) = (w as f32 / f32::from(cols), h as f32);
        let mut paint = Paint::default();
        let mut set = |c: Rgb, a: u8, aa: bool| {
            paint.set_color_rgba8(c[0], c[1], c[2], a);
            paint.anti_alias = aa;
            paint.clone()
        };
        let id = Transform::identity();
        for (x, lw, c) in lanes(kb) {
            if let Some(r) =
                tiny_skia::Rect::from_xywh((x as f32 * k).round(), 0.0, (lw as f32 * k).round(), h)
            {
                pm.fill_rect(r, &set(c, 255, false), id, None);
            }
        }
        for &(lo, hi) in &self.shades {
            let (y0, y1) = (h - hi.min(1.0) as f32 * h, h - lo.max(0.0) as f32 * h);
            if let Some(r) = tiny_skia::Rect::from_ltrb(0.0, y0, w as f32, y1) {
                pm.fill_rect(r, &set([255; 3], 9, true), id, None);
            }
        }
        for b in &self.blocks {
            let y1 = h - (b.lo as f32) * h;
            let gap = (0.12 * k).max(1.0);
            let full = (b.hi - b.lo) as f32 * h;
            let room = (b.room - b.lo) as f32 * h;
            let bh = (full.max(0.5 * k).min(room.max(full)) - gap).max(1.0);
            let (x, bw) = (b.x as f32 * k + gap * 0.5, b.w as f32 * k - gap);
            let (top, bottom) = ((y1 - bh).max(-k), y1.min(h + k));
            if let Some(p) = rounded(x, top, bw, bottom - top, 0.25 * bw) {
                pm.fill_path(&p, &set(b.c, 255, true), FillRule::Winding, id, None);
            }
        }
        Some(pm)
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.quad_to(x + w, y, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.quad_to(x + w, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.quad_to(x, y + h, x, y + h - r);
    b.line_to(x, y + r);
    b.quad_to(x, y, x + r, y);
    b.close();
    b.finish()
}

/// 用「上下两种颜色」最接近地表示一格的 8 个子像素，返回（下半高度，下色，上色）。
#[cfg(feature = "terminal")]
fn split(col: &[Rgb; 8]) -> (usize, Rgb, Rgb) {
    let runs = col.windows(2).filter(|p| p[0] != p[1]).count();
    if runs <= 1 {
        return (
            col.iter().rev().take_while(|c| **c == col[7]).count(),
            col[7],
            col[0],
        );
    }
    // 三段以上装不下，挑总色差最小的方案；音块与背景色差大，所以优先保住音块
    let diff = |a: Rgb, b: Rgb| {
        (0..3)
            .map(|i| i32::from(a[i]).abs_diff(i32::from(b[i])))
            .sum::<u32>()
    };
    let mut best = (u32::MAX, (8, col[7], col[7]));
    for &low in col {
        for &top in col {
            for n in 0..=8 {
                let e = (0..8)
                    .map(|k| diff(col[k], if k >= 8 - n { low } else { top }))
                    .sum();
                if e < best.0 {
                    best = (e, (n, low, top));
                }
            }
        }
    }
    best.1
}

/// 琴键。down 给出按下的键的颜色，label 给出键面文字（自由演奏的键位）。
#[cfg(feature = "terminal")]
pub fn piano(
    buf: &mut Buffer,
    area: Rect,
    kb: &Keyboard,
    down: &dyn Fn(u8) -> Option<Rgb>,
    label: &dyn Fn(u8) -> Option<char>,
) {
    const WHITE: Rgb = [232, 232, 226];
    const EDGE: Rgb = [150, 150, 148];
    const BLACK: Rgb = [30, 31, 36];
    let bh = (area.height * 3 / 5).max(1);
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            buf[(x, y)].set_char(' ').set_bg(rgb(BG));
        }
    }
    for (m, x) in kb.whites() {
        let c = down(m).unwrap_or(WHITE);
        for r in 0..area.height {
            for i in 0..kb.w {
                let cell = &mut buf[(area.x + (x + i) as u16, area.y + r)];
                cell.set_bg(rgb(c))
                    .set_fg(rgb(EDGE))
                    .set_char(if i == kb.w - 1 { '▕' } else { ' ' });
            }
        }
        let bottom = area.bottom() - 1;
        if m % 12 == 0 {
            for (i, ch) in format!("C{}", m / 12 - 1).chars().enumerate() {
                buf[(area.x + x as u16 + i as u16, bottom)]
                    .set_char(ch)
                    .set_fg(rgb([90, 90, 96]));
            }
        }
        if let (Some(l), true) = (label(m), area.height > 3) {
            buf[(area.x + (x + (kb.w - 1) / 2) as u16, bottom - 1)]
                .set_char(l)
                .set_fg(rgb([40, 60, 110]));
        }
    }
    for m in (21..=108).filter(|m| is_black(*m)) {
        let Some((x, w)) = kb.span(m) else { continue };
        let c = down(m).map_or(BLACK, |c| mix(c, [0; 3], 0.15));
        for r in 0..bh {
            for i in 0..w {
                buf[(area.x + (x + i) as u16, area.y + r)]
                    .set_char(' ')
                    .set_bg(rgb(c));
            }
        }
        if let (Some(l), true) = (label(m), bh > 1) {
            buf[(area.x + x as u16, area.y + bh - 1)]
                .set_char(l)
                .set_fg(rgb([200, 208, 230]));
        }
    }
}

/// 电脑键盘 → 相对最低 C 的半音数。两排各一个八度多。
pub fn typing_offset(c: char) -> Option<u8> {
    const LOW: &str = "zsxdcvgbhnjm,l.;/";
    const HIGH: &str = "q2w3er5t6y7ui9o0p[=]";
    let c = c.to_ascii_lowercase();
    LOW.find(c)
        .or_else(|| HIGH.find(c).map(|i| i + 12))
        .map(|i| i as u8)
}

/// 半音数对应的键帽，重叠处优先显示上排。
pub fn typing_label(off: i32) -> Option<char> {
    const LOW: &[u8] = b"ZSXDCVGBHNJM";
    const HIGH: &[u8] = b"Q2W3ER5T6Y7UI9O0P[=]";
    match off {
        0..=11 => Some(LOW[off as usize] as char),
        12..=31 => Some(HIGH[off as usize - 12] as char),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_keyboard_has_no_gaps() {
        for cols in [104u16, 120, 160, 208, 300] {
            let kb = Keyboard::fit(cols, 21, 108);
            assert_eq!(kb.count, 52, "{cols}");
            let mut x = kb.x0;
            for m in (21..=108).filter(|m| !is_black(*m)) {
                assert_eq!(kb.span(m), Some((x, kb.w)));
                x += kb.w;
            }
            assert!(x <= cols as i32);
            assert!((21..=108).all(|m| kb.span(m).is_some()));
        }
    }

    #[test]
    fn narrow_terminal_keeps_piece_range() {
        let kb = Keyboard::fit(80, 36, 84);
        assert!((36..=84).all(|m| kb.span(m).is_some()));
    }

    #[test]
    fn typing_layout_is_chromatic() {
        assert_eq!(typing_offset('z'), Some(0));
        assert_eq!(typing_offset('M'), Some(11));
        assert_eq!(typing_offset('q'), Some(12));
        assert_eq!(typing_offset('i'), Some(24));
        for off in 0..32 {
            let l = typing_label(off).unwrap();
            assert_eq!(typing_offset(l), Some(off as u8), "{l}");
        }
    }

    /// 一个音匀速下落时，每帧实际可见的高度（八分之一格为单位）。
    fn visible_heights(dur: f64) -> Vec<i32> {
        let sc = Score {
            play: vec![crate::score::PlayNote {
                start: 0,
                end: 1,
                midi: 60,
                vel: 80,
                hand: 0,
            }],
            ..Default::default()
        };
        let (area, secs) = (Rect::new(0, 0, 156, 15), [(10.0, 10.0 + dur)]);
        let kb = Keyboard::fit(156, 21, 108);
        let x = kb.span(60).unwrap().0 as u16;
        (0..240)
            .map(|i| {
                // 从完全进入画面开始，到落底之前
                let now = 7.5 + f64::from(i) * 0.01;
                let mut buf = Buffer::empty(area);
                falling(&kb, &sc, &secs, &[0.0, 100.0], now, 3.0, [false; 2])
                    .cells(&mut buf, area, &kb);
                (0..15)
                    .map(|y| {
                        let c = &buf[(x, y)];
                        let note = |c: Color| matches!(c, Color::Rgb(_, g, _) if g > 120);
                        let n = " ▁▂▃▄▅▆▇█"
                            .chars()
                            .position(|k| c.symbol().starts_with(k))
                            .unwrap() as i32;
                        (if note(c.fg) { n } else { 0 }) + if note(c.bg) { 8 - n } else { 0 }
                    })
                    .sum()
            })
            .collect()
    }

    #[test]
    fn short_notes_never_flicker_while_falling() {
        for dur in [0.03, 0.08, 0.125, 0.2, 0.33, 0.5] {
            let h = visible_heights(dur);
            let (lo, hi) = (h.iter().min().unwrap(), h.iter().max().unwrap());
            assert!(
                *lo > 0 && lo == hi,
                "时值 {dur}s 的音高度在 {lo}–{hi} 之间跳动，{} / {} 帧看不见",
                h.iter().filter(|x| **x == 0).count(),
                h.len()
            );
        }
    }

    /// 图片模式：音块面积（含抗锯齿的半透明边）逐帧恒定。
    #[test]
    fn image_notes_keep_constant_size() {
        for dur in [0.03, 0.125, 0.5] {
            let sc = Score {
                play: vec![crate::score::PlayNote {
                    start: 0,
                    end: 1,
                    midi: 60,
                    vel: 80,
                    hand: 0,
                }],
                ..Default::default()
            };
            let kb = Keyboard::fit(156, 21, 108);
            let x = (kb.span(60).unwrap().0 as f32 + 1.5) * 8.0;
            let size: Vec<f32> = (0..200)
                .map(|i| {
                    let now = 7.6 + f64::from(i) * 0.01;
                    let pm = falling(
                        &kb,
                        &sc,
                        &[(10.0, 10.0 + dur)],
                        &[0.0, 100.0],
                        now,
                        3.0,
                        [false; 2],
                    )
                    .image(&kb, 156, 156 * 8, 250)
                    .unwrap();
                    (0..250)
                        .map(|y| {
                            (f32::from(pm.pixel(x as u32, y).unwrap().green()) - 27.0).max(0.0)
                                / 169.0
                        })
                        .sum()
                })
                .collect();
            let (lo, hi) = size
                .iter()
                .fold((f32::MAX, 0f32), |a, v| (a.0.min(*v), a.1.max(*v)));
            assert!(lo > 2.0 && hi - lo < 0.35, "时值 {dur}s：{lo}–{hi}");
        }
    }
}
