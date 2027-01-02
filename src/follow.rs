//! 跟谱：从弹下的音猜现在弹到谱子的哪里。
//!
//! 谱子按时刻分成一个个“步”（同时按下的音）。每弹一个音，就给每一步更新一个分数：假如刚才这个音弹的是这一步，
//! 到目前为止弹的一切有多说得通。往下弹不扣分；弹错、漏音、重弹、回头、跳到别处各扣各的分，所以偶尔弹错
//! 不会跑掉，真的换了地方，弹两三个音分数就反超。双手、只弹右手、只弹左手各算一份。

use crate::reader::Reader;
use crate::score::{Score, TPQ};
use std::ops::Range;

/// 各种情形扣的分，大致是发生概率的负对数。
#[derive(Clone, Copy, Debug)]
pub struct Costs {
    pub wrong: f32,
    /// 弹到旁边的键
    pub near: f32,
    pub again: f32,
    /// 上一步的音来晚了
    pub late: f32,
    pub miss: f32,
    pub skip: f32,
    /// 回到附近的小节开头、回到附近别处
    pub back: f32,
    pub back_any: f32,
    /// 跳到远处的小节开头、远处别处
    pub far: f32,
    pub far_any: f32,
    /// 前一个音刚弹下、正连着弹时，再加多少
    pub rush: f32,
    pub flow: f32,
    /// 换成只弹一只手
    pub hand: f32,
    /// 显示的位置要跳走时，领先别处多少才跳
    pub sure: f32,
}

impl Default for Costs {
    fn default() -> Self {
        Costs {
            wrong: 4.0,
            near: 2.5,
            again: 2.5,
            late: 1.5,
            miss: 1.2,
            skip: 1.0,
            back: 5.0,
            back_any: 6.5,
            far: 10.0,
            far_any: 12.0,
            rush: 5.0,
            flow: 5.0,
            hand: 4.0,
            sure: 2.0,
        }
    }
}

/// 谱子上的一步。
#[derive(Clone, Debug)]
pub struct Step {
    pub tick: i64,
    pub measure: usize,
    /// 是不是小节里的第一步
    pub first: bool,
    /// 右手、左手各有哪些音，一位一个键
    pub hands: [u128; 2],
    /// 倚音、颤音一类，弹不弹、弹几个都行
    pub free: u128,
}

/// 一只手或两只手要弹的各步，和各步的分数。
struct Line {
    steps: Vec<usize>,
    notes: Vec<u128>,
    score: Vec<f32>,
    /// 这一步里已经弹了的音
    done: Vec<u128>,
}

pub struct Follower {
    pub costs: Costs,
    pub steps: Vec<Step>,
    lines: Vec<Line>,
    last: f64,
    /// 两步之间平常隔多久
    pace: f64,
    /// 分数最高的一步
    best: usize,
    /// 显示的一步
    shown: Option<usize>,
    doubt: u32,
    /// 用户正看着这几步，跳到这里不稀奇
    pub looked_at: Range<usize>,
    /// 最近几次是从哪里重新弹起的
    starts: [usize; 2],
}

fn around(m: u128, by: u32) -> u128 {
    (1..=by).fold(m, |a, i| a | m << i | m >> i)
}

/// 谱子分步。延音线后面的音不用再弹。
pub fn steps(sc: &Score) -> Vec<Step> {
    let mut out: Vec<Step> = vec![];
    let mut shakes: Vec<(i64, i64, u128)> = vec![];
    for n in sc.notes.iter().filter(|n| !n.tie_stop) {
        let bit = 1u128 << (n.midi & 127);
        if out.last().is_none_or(|s| s.tick != n.start) {
            let measure = sc.measure_at(n.start);
            let first = out.last().is_none_or(|s| s.measure != measure);
            out.push(Step {
                tick: n.start,
                measure,
                first,
                hands: [0; 2],
                free: 0,
            });
        }
        let s = out.last_mut().unwrap();
        if n.grace > 0 {
            s.free |= bit;
        } else {
            s.hands[(n.staff & 1) as usize] |= bit;
            if n.marks.as_ref().is_some_and(|m| m.ornament.is_some()) {
                shakes.push((n.start, n.start + n.dur, around(bit, 2)));
            }
        }
    }
    // 倚音在主音前面弹，上一步也要认
    for i in 1..out.len() {
        out[i - 1].free |= out[i].free & !out[i].hands[0] & !out[i].hands[1];
    }
    for (a, b, m) in shakes {
        let i = out.partition_point(|s| s.tick < a);
        for s in out[i..].iter_mut().take_while(|s| s.tick < b) {
            s.free |= m;
        }
    }
    out.retain(|s| s.hands != [0; 2]);
    out
}

impl Follower {
    pub fn new(sc: &Score) -> Follower {
        let steps = steps(sc);
        let lines = [3usize, 1, 2]
            .iter()
            .map(|h| {
                let all = |s: &Step| {
                    (if h & 1 > 0 { s.hands[0] } else { 0 })
                        | (if h & 2 > 0 { s.hands[1] } else { 0 })
                };
                let own: Vec<usize> = (0..steps.len()).filter(|&i| all(&steps[i]) != 0).collect();
                Line {
                    notes: own.iter().map(|&i| all(&steps[i])).collect(),
                    score: vec![f32::MIN; own.len()],
                    done: vec![0; own.len()],
                    steps: own,
                }
            })
            .collect();
        let mut f = Follower {
            costs: Costs::default(),
            looked_at: 0..0,
            steps,
            lines,
            last: f64::MIN,
            pace: 0.4,
            best: 0,
            shown: None,
            doubt: 0,
            starts: [usize::MAX; 2],
        };
        f.place(0);
        f
    }

    /// 从第 step 步开始弹：打开谱子时、用户点了谱面时。
    pub fn place(&mut self, step: usize) {
        for l in &mut self.lines {
            l.score.fill(f32::MIN);
            l.done.fill(0);
        }
        self.best = step;
        self.shown = Some(step);
        self.doubt = 0;
        self.last = f64::MIN;
        self.starts = [step, usize::MAX];
    }

    /// 离 tick 最近的一步。
    pub fn step_at(&self, tick: f64) -> usize {
        let i = self.steps.partition_point(|s| (s.tick as f64) < tick);
        let far = |i: usize| (self.steps[i].tick as f64 - tick).abs();
        if i == self.steps.len() || i > 0 && far(i - 1) <= far(i) {
            i.saturating_sub(1)
        } else {
            i
        }
    }

    /// 显示的位置就是最说得通的，而且 midi 正是那里该弹的音。
    fn fits(&self, midi: u8) -> bool {
        let s = &self.steps[self.best];
        self.shown == Some(self.best) && (s.hands[0] | s.hands[1]) >> (midi & 127) & 1 == 1
    }

    pub fn shown(&self) -> Option<usize> {
        self.shown
    }

    /// 弹下一个音，now 是秒。返回显示的位置。
    pub fn note(&mut self, midi: u8, now: f64) -> Option<usize> {
        if self.steps.is_empty() {
            return None;
        }
        let k = self.costs;
        let bit = 1u128 << (midi & 127);
        let fresh = self.last == f64::MIN;
        let gap = if fresh { 9.0 } else { now - self.last };
        self.last = now;
        let here = &self.steps[self.best];
        let (tick, bar) = (here.tick, here.measure);
        // 接连不断地弹时多半没有跳；停了一下才有可能
        let (pause, run) = if gap < 0.06 {
            (k.rush, k.rush)
        } else if gap > 2.5 * self.pace {
            (-1.0, 0.0)
        } else {
            (0.0, k.flow)
        };
        let (starts, shown, steps) = (self.starts, self.shown, &self.steps);
        let looked_at = self.looked_at.clone();
        let leap = |i: usize| -> f32 {
            let s = &steps[i];
            // 刚点过谱面：就从这里或者附近开始
            if fresh && Some(i) == shown {
                return 0.0;
            } else if fresh && s.measure.abs_diff(bar) <= 1 {
                return if s.first { 4.0 } else { 5.0 };
            }
            // 谱上一样的地方有好几处时，取最近的
            let away = 0.3 * (1.0 + s.measure.abs_diff(bar) as f32).ln();
            // 用户自己翻到了别处，多半要从那里弹
            if looked_at.contains(&i) {
                return pause.max(0.0) + if s.first { 2.0 } else { 3.5 };
            }
            let near = i == 0 || looked_at.is_empty() && s.tick <= tick && s.measure + 2 >= bar;
            let c = match (near, s.first) {
                (true, true) => k.back + pause,
                (true, false) => k.back_any + pause,
                (_, true) => k.far + run,
                _ => k.far_any + run,
            };
            c + away - if starts.contains(&i) { 2.0 } else { 0.0 }
        };
        let mut top = (f32::MIN, 0usize, false);
        for (li, l) in self.lines.iter_mut().enumerate() {
            let side = match li {
                0 => 0.0,
                _ if fresh => 1.0,
                _ => k.hand,
            };
            let (mut prev, mut pdone) = ([f32::MIN; 4], [0u128; 4]);
            for j in 0..l.steps.len() {
                let (old, done) = (l.score[j], l.done[j]);
                let notes = l.notes[j];
                let s = &self.steps[l.steps[j]];
                let hit = notes & bit != 0;
                let free = s.free & bit != 0;
                let close = around(notes, 2) & bit != 0;
                // 留在这一步
                let stay = old
                    - if hit && done & bit == 0 {
                        if gap > 0.25 { 0.3 } else { 0.0 }
                    } else if free {
                        0.3
                    } else if hit {
                        k.again
                    } else if j > 0 && l.notes[j - 1] & bit != 0 {
                        k.late
                    } else if close {
                        k.near
                    } else {
                        k.wrong
                    };
                let (mut v, mut d, mut jumped) = (stay, done | (bit & notes), false);
                // 从前面几步走过来
                let take = if hit {
                    0.0
                } else if free {
                    1.0
                } else if close {
                    k.near + 0.3
                } else {
                    k.wrong + 0.5
                };
                let hurry = if gap < 0.03 { 1.0 } else { 0.0 };
                let mut lost = 0.0;
                for b in 0..4 {
                    if j <= b {
                        break;
                    }
                    let left = (l.notes[j - 1 - b] & !pdone[b]).count_ones() as f32;
                    let c = prev[b] - lost - left * k.miss - take - hurry;
                    if c > v {
                        (v, d) = (c, bit & notes);
                    }
                    lost += k.skip + l.notes[j - 1 - b].count_ones() as f32 * k.miss;
                }
                if hit {
                    let c = -leap(l.steps[j]) - side;
                    if c > v {
                        (v, d, jumped) = (c, bit, true);
                    }
                }
                for b in (1..4).rev() {
                    prev[b] = prev[b - 1];
                    pdone[b] = pdone[b - 1];
                }
                prev[0] = old;
                pdone[0] = done;
                l.score[j] = v;
                l.done[j] = d;
                if v > top.0 {
                    top = (v, l.steps[j], jumped);
                }
            }
        }
        for l in &mut self.lines {
            for v in &mut l.score {
                *v = (*v - top.0).max(-60.0);
            }
        }
        if gap > 0.06 && !fresh {
            self.pace += (gap.min(2.0) - self.pace) * 0.1;
        }
        self.best = top.1;
        self.show();
        self.shown
    }

    fn show(&mut self) {
        let b = &self.steps[self.best];
        let Some(old) = self.shown else {
            self.shown = Some(self.best);
            return;
        };
        let o = &self.steps[old];
        // 顺着往下走，直接跟
        if b.tick >= o.tick - TPQ && b.measure <= o.measure + 1 {
            self.shown = Some(self.best);
            self.doubt = 0;
            return;
        }
        // 要跳到别处：领先其余各处足够多，或者一直领先原处
        let (mut rest, mut stay) = (f32::MIN, f32::MIN);
        for l in &self.lines {
            for (v, &i) in l.score.iter().zip(&l.steps) {
                let s = &self.steps[i];
                if (s.tick - b.tick).abs() > 2 * TPQ {
                    rest = rest.max(*v);
                }
                if (s.tick - o.tick).abs() <= 2 * TPQ || s.measure == o.measure {
                    stay = stay.max(*v);
                }
            }
        }
        self.doubt += 1;
        if -rest >= self.costs.sure || self.doubt >= 6 && -stay >= self.costs.sure {
            self.shown = Some(self.best);
            self.doubt = 0;
            let s = &self.steps[self.best];
            let (m, mut i) = (s.measure, self.best);
            while i > 0 && self.steps[i - 1].measure == m {
                i -= 1;
            }
            if self.starts[0] != i {
                self.starts = [i, self.starts[0]];
            }
        }
    }
}

/// 谱面跟着用户的演奏走：游标停在刚弹的音上，画面由它带着翻页、滚动。
pub struct Listener {
    follower: Follower,
    /// 游标在第几步
    at: usize,
    /// 连着几个音都弹在画面以外
    away: u32,
}

impl Listener {
    /// 弹在画面以外时，连着这么多个音都对得上，画面才过去：乱翻页比慢一点翻更碍事。
    const SURE: u32 = 4;

    /// 从 tick 附近开始听。没有音的谱子没有可跟的。
    pub fn new(sc: &Score, tick: f64) -> Option<Listener> {
        let mut l = Listener {
            follower: Follower::new(sc),
            at: 0,
            away: 0,
        };
        if l.follower.steps.is_empty() {
            return None;
        }
        l.place(tick);
        Some(l)
    }

    /// 用户说从这里开始。
    pub fn place(&mut self, tick: f64) {
        self.at = self.follower.step_at(tick);
        self.away = 0;
        self.follower.place(self.at);
    }

    pub fn steps(&self) -> &[Step] {
        &self.follower.steps
    }

    /// 用户弹了一个音，now 是秒。返回游标的位置和下一步的位置。
    pub fn hear(&mut self, midi: u8, now: f64, r: &mut Reader) -> (i64, i64) {
        let steps = &self.follower.steps;
        self.follower.looked_at = if r.following {
            0..0
        } else {
            let m = r.in_view();
            steps.partition_point(|s| s.measure < m.start)
                ..steps.partition_point(|s| s.measure < m.end)
        };
        let to = self.follower.note(midi, now).unwrap_or(self.at);
        let steps = &self.follower.steps;
        let (old, new) = (&steps[self.at], &steps[to]);
        let along = new.tick >= old.tick - TPQ && new.measure <= old.measure + 1;
        self.away += u32::from(self.follower.fits(midi));
        if r.sees(new.tick as f64) || along && r.following || self.away >= Self::SURE {
            self.at = to;
            self.away = 0;
            r.follow();
        } else if along {
            self.at = to;
        }
        let next = steps.get(self.at + 1).unwrap_or(&steps[self.at]);
        (steps[self.at].tick, next.tick)
    }
}
