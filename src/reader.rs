//! 全屏读谱的状态：看到哪里、游标在哪一行、什么时候滚动或翻页。
//!
//! 画面大小用像素，其余都以线间距为单位。各版本的界面只要把手势和按键转成这里的调用，再按
//! places() 把每一行画出来；时间由界面提供，单位是秒。

use crate::engrave::{self, Canvas, HEAD_W, MusicFont, Prim, Shape2, Theme};
use crate::score::Score;
use crate::sheet::Sheet;
use std::ops::Range;
use tiny_skia::{Color, Pixmap};

/// 谱面四周留的空。
const MARGIN: f32 = 1.2;
/// 相邻两行之间至少留的空。
const BETWEEN: f32 = 1.6;
/// 滚一行或翻一页用的时间。
const GLIDE: f64 = 0.28;
/// 字再大，一行也要放得下这么宽，否则只剩谱号了。
const NARROWEST: f32 = 34.0;

/// 画面上的一行：x、y 是这一行左端、上谱表最上线的位置。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub system: usize,
    pub x: f32,
    pub y: f32,
}

struct Page {
    systems: Range<usize>,
    ys: Vec<f32>,
}

/// 下一个要弹的音后面的荧光色，和弹错的音的颜色。
pub const NEXT: [u8; 4] = [255, 232, 60, 84];
pub const WRONG: [u8; 3] = [255, 72, 72];
/// 指出下一个音的时候，游标退到后面去，只剩这么浓。
pub const QUIET: f32 = 0.45;

/// 弹错的一个音。
#[derive(Clone, Debug)]
pub struct Slip {
    /// 本来要弹的音在哪里
    pub tick: i64,
    pub midi: u8,
    pub staff: u8,
    /// 离这行谱表最上线多远
    pub y: f32,
    pub alter: Option<i32>,
    /// 谱上的音在同一个位置，写到它右边
    pub aside: bool,
    /// 是第几个弹的音；当时认为从第几个音起没有跳过
    pub count: u32,
    pub since: u32,
    /// 确实是弹错，不是跳到别处去弹了；确定了才显示
    pub sure: bool,
}

/// 正在进行的移动。
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    since: f64,
    time: f64,
}

pub struct Reader {
    pub sheet: Sheet,
    /// 每个线间距的像素数。放不下最高的一行时比要求的小。
    pub sp: f32,
    /// 画面的宽和高
    size: (f32, f32),
    pub paged: bool,
    /// 画面跟着游标走；用户自己翻看别处时为 false
    pub following: bool,
    /// 各行在长条上的 y
    tops: Vec<f32>,
    /// 滚动时，当前行停在画面上的 y
    rest: f32,
    /// 长条滚到哪里：这个 y 对着 rest
    offset: f32,
    pages: Vec<Page>,
    page: usize,
    glide: Option<Glide>,
    now: f64,
    tick: f64,
    /// 游标停在这里时用户自己翻了页，不再替他往后翻
    stay: Option<f64>,
    /// 用户在弹时，下一个要弹的音
    next: Option<f64>,
    /// 弹错的音，在同一处重新弹过才擦掉
    pub slips: Vec<Slip>,
}

/// 默认每个线间距多少点，按屏幕宽度取：平板上接近印刷乐谱的大小。
pub fn default_space(width: f32) -> f32 {
    (width / 105.0).clamp(6.0, 9.0)
}

impl Reader {
    /// 打开时就停在播放位置 tick 那里。
    pub fn new(sc: &Score, size: (f32, f32), sp: f32, paged: bool, tick: f64) -> Reader {
        let mut r = Reader {
            sheet: Sheet {
                systems: vec![],
                prims: vec![],
            },
            sp: 1.0,
            size,
            paged,
            following: true,
            tops: vec![],
            rest: 0.0,
            offset: 0.0,
            pages: vec![],
            page: 0,
            glide: None,
            now: 0.0,
            tick,
            stay: None,
            next: None,
            slips: vec![],
        };
        r.arrange(sc, size, sp);
        r.show(r.sheet.system_at(tick));
        r
    }

    /// 换了画面大小或字号：重新分行，留在原来的小节。
    pub fn resize(&mut self, sc: &Score, size: (f32, f32), sp: f32) {
        let i = if self.paged {
            self.pages[self.page].systems.start
        } else {
            self.nearest(self.offset)
        };
        let m = self.sheet.systems[i].measures.start;
        self.arrange(sc, size, sp);
        self.glide = None;
        let i = if self.following {
            self.sheet.system_at(self.tick)
        } else {
            self.sheet.system_of(m)
        };
        self.show(i);
    }

    fn arrange(&mut self, sc: &Score, (w, h): (f32, f32), sp: f32) {
        // 整数像素，谱线才会均匀清晰
        let mut sp = sp.min(w / NARROWEST).round().max(2.0);
        loop {
            self.sheet = Sheet::new(sc, w / sp - 2.0 * MARGIN);
            let all = &self.sheet.systems;
            let up = all.iter().map(|s| -s.top).fold(0.0, f32::max);
            let down = all.iter().map(|s| s.bottom).fold(0.0, f32::max);
            self.rest = up + MARGIN;
            // 最高的一行也要整行放得下
            let need = up + down + 2.0 * MARGIN;
            if need * sp <= h || sp <= 2.0 {
                break;
            }
            sp = (h / need).floor().clamp(2.0, sp - 1.0);
        }
        self.sp = sp;
        self.size = (w / sp, h / sp);
        self.paginate();
    }

    fn paginate(&mut self) {
        let all = &self.sheet.systems;
        self.tops.clear();
        let mut y = 0.0;
        for (i, s) in all.iter().enumerate() {
            if i > 0 {
                y += all[i - 1].bottom + BETWEEN - s.top;
            }
            self.tops.push(y);
        }
        let room = self.size.1 - 2.0 * MARGIN;
        self.pages.clear();
        let (mut a, mut spread) = (0, 0.0);
        while a < all.len() {
            let height = |b: usize| self.tops[b] + all[b].bottom - self.tops[a] - all[a].top;
            let mut b = a;
            while b + 1 < all.len() && height(b + 1) <= room {
                b += 1;
            }
            let (left, gaps) = ((room - height(b)).max(0.0), (b - a) as f32);
            // 剩下的高度分给行与行之间；最后一页照前一页的疏密
            if b + 1 < all.len() || self.pages.is_empty() {
                spread = (left / gaps.max(1.0)).min(6.0);
            }
            let spread = spread.min(left / gaps.max(1.0));
            let mut top = MARGIN - all[a].top;
            if b + 1 < all.len() {
                top += (left - spread * gaps) / 2.0;
            }
            self.pages.push(Page {
                systems: a..b + 1,
                ys: (a..=b)
                    .map(|i| top + self.tops[i] - self.tops[a] + spread * (i - a) as f32)
                    .collect(),
            });
            a = b + 1;
        }
    }

    // ---------- 位置 ----------

    fn page_of(&self, system: usize) -> usize {
        self.pages.partition_point(|p| p.systems.end <= system)
    }

    pub fn page(&self) -> usize {
        if self.paged {
            self.page
        } else {
            self.page_of(self.nearest(self.offset))
        }
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// 长条上离 y 最近的一行。
    fn nearest(&self, y: f32) -> usize {
        let i = self.tops.partition_point(|t| *t < y);
        if i == 0 || i < self.tops.len() && self.tops[i] - y < y - self.tops[i - 1] {
            i
        } else {
            i - 1
        }
    }

    /// 直接显示某一行，不带动画。
    fn show(&mut self, system: usize) {
        self.page = self.page_of(system);
        self.offset = self.tops[system];
    }

    /// 移动走完了多少，0 到 1，先快后慢。
    fn progress(&self) -> Option<(f32, f32)> {
        let g = self.glide?;
        let t = ((self.now - g.since) / g.time).clamp(0.0, 1.0) as f32;
        Some((g.from, 1.0 - (1.0 - t).powi(3)))
    }

    /// 长条此刻滚到的位置。
    fn shown(&self) -> f32 {
        match self.progress() {
            Some((from, t)) if !self.paged => from + (self.offset - from) * t,
            _ => self.offset,
        }
    }

    fn glide(&mut self, from: f32, time: f64) {
        self.glide = Some(Glide {
            from,
            since: self.now,
            time,
        });
    }

    fn scroll_to(&mut self, y: f32) {
        if y != self.offset {
            let from = self.shown();
            self.offset = y;
            self.glide(from, GLIDE);
        }
    }

    fn page_to(&mut self, page: usize) {
        if page != self.page {
            let from = self.page as f32;
            self.page = page;
            self.glide(from, GLIDE);
        }
    }

    fn go(&mut self, system: usize) {
        if self.paged {
            self.page_to(self.page_of(system));
        } else {
            self.scroll_to(self.tops[system]);
        }
    }

    // ---------- 界面调用 ----------

    /// 每帧一次：现在的时刻和播放位置。
    pub fn update(&mut self, now: f64, tick: f64) {
        self.next = None;
        self.show_from(now, tick, tick);
    }

    /// 游标在 tick，画面要看得见 view。
    fn show_from(&mut self, now: f64, tick: f64, view: f64) {
        self.now = now;
        if self.glide.is_some_and(|g| now - g.since >= g.time) {
            self.glide = None;
        }
        self.tick = tick;
        if self.following {
            self.go(self.sheet.system_at(view));
        }
    }

    /// 用户自己在弹时每帧一次：游标在刚弹的音 tick 上，下一个音在 next。一页弹完就翻，
    /// 不等下一页的第一个音：不翻过去看不到它。
    pub fn lead(&mut self, now: f64, tick: f64, next: f64) {
        let page = |t: f64| self.page_of(self.sheet.system_at(t));
        let turn = self.paged && self.stay != Some(tick) && page(next) == page(tick) + 1;
        self.next = (next > tick).then_some(next);
        self.show_from(now, tick, if turn { next } else { tick });
    }

    /// 画面停下来之后，整行看得见的各行。
    fn whole(&self) -> Range<usize> {
        if self.paged {
            return self.pages[self.page].systems.clone();
        }
        let all = &self.sheet.systems;
        let y = |i: usize| self.rest + self.tops[i] - self.offset;
        let a = (0..all.len()).find(|&i| y(i) + all[i].top >= -0.5);
        let b = (0..all.len()).rfind(|&i| y(i) + all[i].bottom <= self.size.1 + 0.5);
        match (a, b) {
            (Some(a), Some(b)) if a <= b => a..b + 1,
            _ => 0..0,
        }
    }

    /// 看得见的小节。
    pub fn in_view(&self) -> Range<usize> {
        let w = self.whole();
        if w.is_empty() {
            return 0..0;
        }
        let all = &self.sheet.systems;
        all[w.start].measures.start..all[w.end - 1].measures.end
    }

    pub fn sees(&self, tick: f64) -> bool {
        self.whole().contains(&self.sheet.system_at(tick))
    }

    /// 移动还没有停下来。
    pub fn busy(&self) -> bool {
        self.glide.is_some()
    }

    /// 回到游标，继续跟着它走。
    pub fn follow(&mut self) {
        self.following = true;
    }

    pub fn set_paged(&mut self, on: bool) {
        if on == self.paged {
            return;
        }
        let i = if self.following {
            self.sheet.system_at(self.tick)
        } else if self.paged {
            self.pages[self.page].systems.start
        } else {
            self.nearest(self.offset)
        };
        self.paged = on;
        self.glide = None;
        self.show(i);
    }

    /// 手指拖动谱面，dy 向下为正；只在滚动模式有效。
    pub fn drag(&mut self, dy: f32) {
        if self.paged {
            return;
        }
        self.following = false;
        self.offset = (self.shown() - dy).clamp(0.0, *self.tops.last().unwrap());
        self.glide = None;
    }

    /// 松手，speed 是手指当时的速度（每秒线间距）。几乎没挪开时回到游标。
    pub fn release(&mut self, speed: f32) {
        if self.paged || self.following {
            return;
        }
        // 先快后慢的三次曲线，开头正好是手指的速度
        const COAST: f64 = 0.7;
        let to = self.offset - speed * COAST as f32 / 3.0;
        let to = to.clamp(0.0, *self.tops.last().unwrap());
        let cursor = self.tops[self.sheet.system_at(self.tick)];
        if (to - cursor).abs() < 5.0 {
            self.follow();
        } else if (to - self.offset).abs() > 0.5 {
            let from = self.offset;
            self.offset = to;
            self.glide(from, COAST);
        }
    }

    /// 向后（正）或向前（负）翻一页；滚动模式下是一屏，line 时只移一行。
    pub fn turn(&mut self, d: i32, line: bool) {
        let cursor = self.sheet.system_at(self.tick);
        if self.paged {
            let last = self.pages.len() - 1;
            self.page_to(
                self.page
                    .saturating_add_signed(d.signum() as isize)
                    .min(last),
            );
            self.following = self.pages[self.page].systems.contains(&cursor);
            self.stay = Some(self.tick);
            return;
        }
        let i = self.nearest(self.offset);
        let last = self.tops.len() - 1;
        // 从第 i 行看起，这一屏最后一个完整的行
        let end = |i: usize| {
            let bottom =
                |k: usize| self.rest + self.tops[k] - self.tops[i] + self.sheet.systems[k].bottom;
            (i..=last)
                .take_while(|&k| bottom(k) <= self.size.1)
                .last()
                .unwrap_or(i)
        };
        let to = match (d > 0, line) {
            (true, true) => i + 1,
            (true, false) => end(i) + 1,
            (false, true) => i.saturating_sub(1),
            (false, false) => (0..i).find(|&k| end(k) + 1 >= i).unwrap_or(0),
        }
        .min(last);
        self.following = to == cursor;
        self.scroll_to(self.tops[to]);
    }

    /// 画面上一点对应的播放位置；点在两行之间的空白里算最近的一行。
    pub fn tick_at(&self, x: f32, y: f32) -> Option<f64> {
        let far = |p: &Place| {
            let s = &self.sheet.systems[p.system];
            (p.y + s.top - y).max(y - p.y - s.bottom).max(0.0)
        };
        self.places()
            .into_iter()
            .filter(|p| far(p) < 3.0)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .map(|p| self.sheet.tick_at(p.system, x - p.x) as f64)
    }

    /// 此刻看得见的各行。
    pub fn places(&self) -> Vec<Place> {
        let seen = |p: &Place| {
            let s = &self.sheet.systems[p.system];
            p.y + s.bottom > 0.0 && p.y + s.top < self.size.1
        };
        if !self.paged {
            let shown = self.shown();
            let first = self.nearest(shown).saturating_sub(8);
            return (first..self.tops.len())
                .map(|i| Place {
                    system: i,
                    x: MARGIN,
                    y: self.rest + self.tops[i] - shown,
                })
                .skip_while(|p| !seen(p))
                .take_while(seen)
                .collect();
        }
        let page = |i: usize, x: f32| {
            let p = &self.pages[i];
            p.systems.clone().zip(&p.ys).map(move |(system, &y)| Place {
                system,
                x: x + MARGIN,
                y,
            })
        };
        let w = self.size.0;
        match self.progress() {
            Some((from, t)) => {
                let side = if self.page as f32 > from { 1.0 } else { -1.0 };
                page(from as usize, -side * t * w)
                    .chain(page(self.page, side * (1.0 - t) * w))
                    .collect()
            }
            None => page(self.page, 0.0).collect(),
        }
    }

    /// 游标的 x、上端和下端；所在的行不在画面上时没有。
    pub fn cursor(&self) -> Option<(f32, f32, f32)> {
        let i = self.sheet.system_at(self.tick);
        let p = if self.following && !self.paged {
            // 跟着走时游标的高度不变，谱面从它下面滚过去
            Place {
                system: i,
                x: MARGIN,
                y: self.rest,
            }
        } else {
            self.places().into_iter().rfind(|p| p.system == i)?
        };
        let bass_y = self.sheet.systems[i].bass_y;
        Some((
            p.x + self.sheet.x_at(self.tick),
            p.y - 1.5,
            p.y + bass_y + 5.5,
        ))
    }

    /// 下一个要弹的音占的范围：左、上、右、下；不在画面上时没有。
    pub fn ahead(&self) -> Option<[f32; 4]> {
        let next = self.next?;
        let i = self.sheet.system_at(next);
        let p = self.places().into_iter().rfind(|p| p.system == i)?;
        let s = &self.sheet.systems[i];
        let x = self.sheet.x_at(next);
        let mut b = [x - HEAD_W / 2.0, -1.5, x + HEAD_W / 2.0, s.bass_y + 5.5];
        for q in &self.sheet.prims[s.prims.clone()] {
            if let (Shape2::Glyph(c, x, y, _), Some(t)) = (&q.s, q.tint)
                && t.start as f64 == next
                && engrave::is_head(*c)
            {
                b = [
                    b[0].min(*x),
                    b[1].min(y - 1.0),
                    b[2].max(x + HEAD_W),
                    b[3].max(y + 1.0),
                ];
            }
        }
        Some([p.x + b[0] - 0.4, p.y + b[1], p.x + b[2] + 0.4, p.y + b[3]])
    }

    /// 弹错的音，坐标从画面左上角算起；加线标为 faint。
    pub fn slip_prims(&self) -> Vec<Prim> {
        let places = self.places();
        let mut out = vec![];
        for s in self.slips.iter().filter(|s| s.sure) {
            let i = self.sheet.system_at(s.tick as f64);
            let Some(p) = places.iter().rfind(|p| p.system == i) else {
                continue;
            };
            let top = p.y
                + if s.staff == 1 {
                    self.sheet.systems[i].bass_y
                } else {
                    0.0
                };
            let mut x = p.x + self.sheet.x_at(s.tick as f64);
            if s.aside {
                x += HEAD_W + 0.1 + if s.alter.is_some() { 1.0 } else { 0.0 };
            }
            engrave::loose_head(x, top, s.y, s.alter, &mut out);
        }
        out
    }

    /// 终端版用：画出整个画面。
    pub fn draw(&self, font: &MusicFont, pm: &mut Pixmap, th: &Theme) {
        match th.bg {
            Some(b) => pm.fill(Color::from_rgba8(b[0], b[1], b[2], 255)),
            None => pm.fill(Color::TRANSPARENT),
        }
        let sp = self.sp;
        let (w, h) = (pm.width() as f32, pm.height() as f32);
        let mut c = Canvas {
            font,
            pm,
            sp,
            top: 0.0,
            dy: 0.0,
            w,
            h,
        };
        let ahead = self.ahead();
        if let Some([x0, a, x1, b]) = ahead {
            c.wash(x0 * sp, a * sp, (x1 - x0) * sp, (b - a) * sp, NEXT);
        }
        if let Some((x, a, b)) = self.cursor() {
            let t = (0.16 * sp).max(1.0);
            let [r, g, bl] = th.playhead;
            let strong = if ahead.is_some() { QUIET } else { 1.0 };
            let col = [r, g, bl, (strong * 255.0) as u8];
            c.wash(x * sp - t / 2.0, a * sp, t, (b - a) * sp, col);
        }
        for p in self.places() {
            c.dy = (p.y * sp).round();
            let s = &self.sheet.systems[p.system];
            for prim in &self.sheet.prims[s.prims.clone()] {
                let col = match prim.tint {
                    Some(t) if self.tick >= t.start as f64 && self.tick < t.end as f64 => {
                        th.hands[t.hand as usize & 1]
                    }
                    _ if prim.faint => th.staff,
                    _ => th.ink,
                };
                c.prim(prim, (p.x * sp).round(), col);
            }
        }
        c.dy = 0.0;
        for p in self.slip_prims() {
            c.prim(&p, 0.0, WRONG);
        }
    }
}
