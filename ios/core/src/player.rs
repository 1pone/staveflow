//! 读谱演奏的状态，行为与终端版 src/app.rs 一致；多了触摸拖动和输出延迟的处理。

use crate::clock::Clock;
use crate::ffi::{SFBlock, SFPrim, SFSystem};
use staveflow::{
    audio::{self, Cmd},
    engrave::Engraving,
    follow::Listener,
    keys::{self, Keyboard},
    reader::Reader,
    score::{Score, TimeMap},
};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Sender;

/// 界面到音频引擎的一端。
#[derive(Clone)]
pub struct Link {
    pub tx: Sender<Cmd>,
    pub clock: Arc<Clock>,
}

impl Link {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

/// 整个键盘按 312 列排：每个白键 6 列、黑键 4 列，与终端版的比例一致。
pub fn keyboard() -> Keyboard {
    Keyboard::fit(crate::ffi::UNITS, 21, 108)
}

/// 全屏读谱，以及交给界面的一份图元。
pub struct Reading {
    pub reader: Reader,
    pub prims: Vec<SFPrim>,
    pub systems: Vec<SFSystem>,
}

pub struct Player {
    pub score: Rc<Score>,
    pub tm: TimeMap,
    pub eng: Engraving,
    pub prims: Vec<SFPrim>,
    pub max_width: f32,
    pub blocks: Vec<SFBlock>,
    pub whites: usize,
    pub max_seconds: f32,
    secs: Vec<(f64, f64)>,
    pub bars: Vec<f64>,
    pub end: f64,
    pub range: (u8, u8),
    pub pos: f64,
    pub playing: bool,
    pub speed: f64,
    pub window: f64,
    pub mute: [bool; 2],
    pub loop_a: Option<f64>,
    pub looped: Option<(f64, f64)>,
    /// 最近一条走带命令；它出声之前画面停在 pos
    serial: u64,
    /// 拖动中；值为拖动前是否在播放
    scrub: Option<bool>,
    pub reading: Option<Reading>,
    /// 跟谱：听用户弹到哪里；弹第一个音时才建
    listener: Option<Listener>,
    /// 下一个要弹的音，用户弹过之后才有
    next: Option<f64>,
    last: f64,
    link: Link,
}

impl Player {
    pub fn new(score: Rc<Score>, link: Link, metronome: bool) -> Player {
        let tm = TimeMap::new(&score.tempos);
        let (ev, end) = audio::events(&score, &tm);
        let secs: Vec<(f64, f64)> = score
            .play
            .iter()
            .map(|n| (tm.sec(n.start as f64), tm.sec(n.end as f64)))
            .collect();
        let mut bars: Vec<f64> = score
            .measures
            .iter()
            .map(|m| tm.sec(m.start as f64))
            .collect();
        bars.push(end);
        let eng = Engraving::new(&score);
        let prims: Vec<SFPrim> = eng.prims().iter().map(SFPrim::from).collect();
        let (blocks, whites) = blocks(&score, &secs);
        link.send(Cmd::Load(ev, end));
        link.send(Cmd::Speed(1.0));
        link.send(Cmd::Metronome(metronome));
        Player {
            serial: link.clock.mark(),
            max_width: prims.iter().map(|p| p.x1 - p.x0).fold(0.0, f32::max),
            max_seconds: blocks.iter().map(|b| b.end - b.start).fold(0.0, f32::max),
            range: (
                score.play.iter().map(|n| n.midi).min().unwrap_or(48),
                score.play.iter().map(|n| n.midi).max().unwrap_or(72),
            ),
            prims,
            blocks,
            whites,
            eng,
            tm,
            secs,
            bars,
            end,
            pos: 0.0,
            playing: false,
            speed: 1.0,
            window: 3.0,
            mute: [false; 2],
            loop_a: None,
            looped: None,
            scrub: None,
            reading: None,
            listener: None,
            next: None,
            last: 0.0,
            score,
            link,
        }
    }

    pub fn measure(&self) -> usize {
        self.score.measure_at(self.tm.tick(self.pos + 1e-6) as i64)
    }

    fn transport(&mut self, c: impl IntoIterator<Item = Cmd>) {
        c.into_iter().for_each(|c| self.link.send(c));
        self.serial = self.link.clock.mark();
    }

    pub fn play(&mut self, on: bool) {
        if on == self.playing {
            return;
        }
        self.playing = on;
        self.deafen();
        if on {
            self.follow();
            if self.pos >= self.end - 0.01 {
                self.pos = 0.0;
            }
            self.transport([Cmd::Seek(self.pos), Cmd::Play(true)]);
        } else {
            // 引擎已经超前了一个输出延迟，退回到耳朵听到的位置
            self.transport([Cmd::Play(false), Cmd::Seek(self.pos)]);
        }
    }

    pub fn seek(&mut self, t: f64) {
        self.pos = if t.is_finite() {
            t.clamp(0.0, self.end)
        } else {
            0.0
        };
        self.follow();
        self.deafen();
        if self.scrub.is_none() {
            self.transport([Cmd::Seek(self.pos)]);
        }
    }

    pub fn seek_measure(&mut self, m: i64) {
        let last = self.bars.len() as i64 - 2;
        if last >= 0 {
            self.seek(self.bars[m.clamp(0, last) as usize]);
        }
    }

    pub fn step(&mut self, d: i32) {
        let m = self.measure();
        // 刚过小节线时再按一次，退到上一小节
        if d == -1 && self.pos - self.bars[m] >= 0.35 * self.speed {
            return self.seek(self.bars[m]);
        }
        self.seek_measure(m as i64 + i64::from(d));
    }

    pub fn scrub_begin(&mut self) {
        if self.scrub.is_none() {
            let was = self.playing;
            self.play(false);
            self.scrub = Some(was);
        }
    }

    pub fn scrub_end(&mut self) {
        if let Some(was) = self.scrub.take() {
            self.seek(self.pos);
            if was && self.pos < self.end - 0.01 {
                self.play(true);
            }
        }
    }

    pub fn set_speed(&mut self, s: f64) {
        self.speed = ((s * 100.0).round() / 100.0).clamp(0.2, 2.0);
        self.link.send(Cmd::Speed(self.speed));
    }

    pub fn set_mute(&mut self, h: usize, m: bool) {
        self.mute[h] = m;
        self.link.send(Cmd::Mute(h as u8, m));
    }

    /// 第一次定起点，第二次定终点，第三次取消；都对齐到小节。
    pub fn toggle_loop(&mut self) {
        let m = self.measure();
        if self.looped.is_some() {
            self.looped = None;
            self.link.send(Cmd::Loop(None));
        } else if let Some(a) = self.loop_a.take() {
            self.looped = Some((a.min(self.bars[m]), self.bars[m + 1].max(a)));
            self.link.send(Cmd::Loop(self.looped));
        } else {
            self.loop_a = Some(self.bars[m]);
        }
    }

    /// 打开全屏读谱，或换了大小后重排。size 和 space 是像素；返回实际用的线间距。
    pub fn read(&mut self, size: (f32, f32), space: f32, paged: bool) -> f32 {
        let reader = match self.reading.take() {
            Some(mut r) => {
                r.reader.resize(&self.score, size, space);
                r.reader
            }
            None => {
                let tick = self.tm.tick(self.pos);
                Reader::new(&self.score, size, space, paged, tick)
            }
        };
        let sheet = &reader.sheet;
        let space = reader.sp;
        self.reading = Some(Reading {
            prims: sheet.prims.iter().map(SFPrim::from).collect(),
            systems: sheet
                .systems
                .iter()
                .map(|s| SFSystem {
                    first: s.prims.start as u32,
                    count: s.prims.len() as u32,
                })
                .collect(),
            reader,
        });
        space
    }

    /// 用户动了播放位置，谱面跟过去。
    fn follow(&mut self) {
        if let Some(r) = &mut self.reading {
            r.reader.follow();
        }
    }

    /// 推进到时刻 host 应该看到的位置。
    pub fn update(&mut self, host: f64, latency: f64) {
        self.advance(host, latency);
        if let Some(r) = &mut self.reading {
            let tick = self.tm.tick(self.pos);
            match self.next {
                Some(next) => r.reader.lead(host, tick, next),
                None => r.reader.update(host, tick),
            }
        }
    }

    /// 跟谱：用户在时刻 now 弹了 midi，游标移到那里。播放的时候由播放说了算。
    pub fn hear(&mut self, midi: u8, now: f64) {
        let Some(r) = self.reading.as_mut().filter(|_| !self.playing) else {
            return;
        };
        if self.listener.is_none() {
            self.listener = Listener::new(&self.score, self.tm.tick(self.pos));
        }
        if let Some(l) = &mut self.listener {
            let (at, next) = l.hear(midi, now, &mut r.reader);
            // 多一点点，换回 tick 时不会差一丝落在这个音前面
            self.pos = (self.tm.sec(at as f64) + 1e-5).min(self.end);
            self.next = Some(next as f64);
        }
    }

    /// 不再跟了；下次从那时的位置重新听起。
    pub fn deafen(&mut self) {
        self.listener = None;
        self.next = None;
    }

    fn advance(&mut self, host: f64, latency: f64) {
        let dt = (host - self.last).clamp(0.0, 0.1);
        self.last = host;
        if !self.playing {
            return;
        }
        let Some((real, playing, _)) = self
            .link
            .clock
            .at(host - latency)
            .filter(|c| c.2 >= self.serial)
        else {
            return; // 命令还没出声
        };
        if !playing && real >= self.end - 0.05 {
            self.playing = false;
            self.deafen();
            self.pos = self.end;
            return;
        }
        // 按帧匀速推进，再向音频位置缓慢对齐，避免时间戳的抖动传到画面上
        self.pos += dt * self.speed;
        let err = real - self.pos;
        self.pos = if err.abs() > 0.05 {
            real
        } else {
            self.pos + err * 0.1
        };
    }

    /// 正在发声的键：1 右手，2 左手。
    pub fn sounding(&self, out: &mut [u8; 128]) {
        if !self.playing && self.pos <= 0.0 {
            return;
        }
        for (n, s) in self.score.play.iter().zip(&self.secs) {
            let h = n.hand as usize & 1;
            if s.0 <= self.pos && self.pos < s.1 - 0.02 && !self.mute[h] {
                out[n.midi as usize & 127] = h as u8 + 1;
            }
        }
    }
}

fn blocks(sc: &Score, secs: &[(f64, f64)]) -> (Vec<SFBlock>, usize) {
    let kb = keyboard();
    let mut v = vec![];
    // 从后往前扫，顺便记下同一个键的下一个音何时开始
    let mut next = [f64::INFINITY; 128];
    for (n, &(a, b)) in sc.play.iter().zip(secs).rev() {
        let room = std::mem::replace(&mut next[n.midi as usize & 127], a);
        if let Some(mut k) = SFBlock::key(&kb, n.midi) {
            (k.start, k.end, k.room) = (a as f32, b as f32, room as f32);
            k.left_hand = u32::from(n.hand & 1);
            v.push(k);
        }
    }
    v.sort_by(|a, b| {
        a.black
            .cmp(&b.black)
            .then(a.start.total_cmp(&b.start))
            .then(a.midi.cmp(&b.midi))
    });
    let whites = v.partition_point(|b| b.black == 0);
    (v, whites)
}

impl SFBlock {
    pub fn key(kb: &Keyboard, midi: u8) -> Option<SFBlock> {
        kb.span(midi).map(|(x, w)| SFBlock {
            x: x as f32,
            width: w as f32,
            start: 0.0,
            end: 0.0,
            room: f32::INFINITY,
            left_hand: 0,
            black: u32::from(keys::is_black(midi)),
            midi: u32::from(midi),
        })
    }
}
