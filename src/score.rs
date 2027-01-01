//! 乐谱数据模型，以及从「原始小节」展开反复记号、生成演奏事件的逻辑。

use crate::dynamics::{Curve, Dynamics, Item};
use crate::marks::{self, Marks, Slur, Voiced};
use std::collections::HashMap;

/// 每个四分音符的 tick 数，可被 2^5、3^2、5、7 整除，常见连音都是整数。
pub const TPQ: i64 = 10080;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clef {
    G,
    F,
    Alto,
    Tenor,
}

impl Clef {
    /// 五线谱最上面一条线对应的自然音级（C4 = 28）。
    pub fn top_step(self) -> i32 {
        match self {
            Clef::G => 38,
            Clef::F => 26,
            Clef::Alto => 32,
            Clef::Tenor => 30,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Beam {
    #[default]
    None,
    Begin,
    Continue,
    End,
}

/// 时值外形：base 为 0=全音符 1=二分 2=四分 3=八分……
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub base: u8,
    pub dots: u8,
}

#[derive(Clone, Debug)]
pub struct Note {
    pub start: i64,
    pub dur: i64,
    pub midi: u8,
    /// 自然音级（七声），C4 = 28；这是记谱位置，八度记号已折算。
    pub step: i32,
    pub alter: i32,
    pub staff: u8,
    pub voice: u16,
    pub shape: Shape,
    pub stem_up: Option<bool>,
    pub beam: Beam,
    pub tie_start: bool,
    pub tie_stop: bool,
    /// 0 表示普通音；n 表示主音前倒数第 n 个倚音。
    pub grace: u8,
    pub tuplet: Option<u8>,
    /// 需要画出的临时记号。
    pub accidental: Option<i32>,
    pub vel: u8,
    pub ottava: i8,
    pub marks: Option<Box<Marks>>,
}

#[derive(Clone, Debug)]
pub struct Rest {
    pub start: i64,
    pub dur: i64,
    pub staff: u8,
    pub voice: u16,
    pub shape: Shape,
    pub full_measure: bool,
}

#[derive(Clone, Debug)]
pub struct Measure {
    pub start: i64,
    pub len: i64,
    pub number: String,
    pub time: (u32, u32),
    pub key: i32,
    pub clefs: [Clef; 2],
}

/// 实际发声的音（延音线已合并）。
#[derive(Clone, Debug, PartialEq)]
pub struct PlayNote {
    pub start: i64,
    pub end: i64,
    pub midi: u8,
    pub vel: u8,
    /// 0 = 右手（上谱表），1 = 左手（下谱表）
    pub hand: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Score {
    pub title: String,
    pub composer: String,
    pub measures: Vec<Measure>,
    pub notes: Vec<Note>,
    pub rests: Vec<Rest>,
    /// 小节中途的谱号变化。
    pub clef_changes: Vec<(i64, u8, Clef)>,
    pub tempos: Vec<(i64, f64)>,
    pub pedals: Vec<(i64, bool)>,
    pub dynamics: Dynamics,
    pub slurs: Vec<Slur>,
    /// 颤音后面的波浪线
    pub waves: Vec<Slur>,
    pub play: Vec<PlayNote>,
}

/// 未展开反复的小节，所有时间相对小节开头。
#[derive(Clone, Debug)]
pub struct RawMeasure {
    pub number: String,
    pub len: i64,
    pub time: (u32, u32),
    pub key: i32,
    pub clefs: [Clef; 2],
    pub tempo: f64,
    pub notes: Vec<Note>,
    pub rests: Vec<Rest>,
    pub clef_changes: Vec<(i64, u8, Clef)>,
    pub tempos: Vec<(i64, f64)>,
    pub pedals: Vec<(i64, bool)>,
    pub loud: Vec<Item>,
    pub repeat_forward: bool,
    /// 反向反复记号及总演奏次数。
    pub repeat_backward: Option<u32>,
    pub endings: Vec<u32>,
    pub segno: bool,
    pub coda: bool,
    pub to_coda: bool,
    pub fine: bool,
    pub da_capo: bool,
    pub dal_segno: bool,
}

impl Default for RawMeasure {
    fn default() -> Self {
        RawMeasure {
            number: String::new(),
            len: 0,
            time: (4, 4),
            key: 0,
            clefs: [Clef::G, Clef::F],
            tempo: 100.0,
            notes: vec![],
            rests: vec![],
            clef_changes: vec![],
            tempos: vec![],
            pedals: vec![],
            loud: vec![],
            repeat_forward: false,
            repeat_backward: None,
            endings: vec![],
            segno: false,
            coda: false,
            to_coda: false,
            fine: false,
            da_capo: false,
            dal_segno: false,
        }
    }
}

/// 展开反复、跳房子、D.C./D.S./Fine/Coda，返回演奏顺序的小节下标。
pub fn playback_order(ms: &[RawMeasure]) -> Vec<usize> {
    let mut out = vec![];
    let (mut i, mut pass, mut rep_start) = (0usize, 1u32, 0usize);
    let mut in_ending = false;
    let mut jumped = false;
    while i < ms.len() && out.len() < 20_000 {
        let m = &ms[i];
        if in_ending && m.endings.is_empty() {
            pass = 1;
            rep_start = i;
        }
        in_ending = !m.endings.is_empty();
        if m.repeat_forward && rep_start != i {
            rep_start = i;
            pass = 1;
        }
        if in_ending {
            let skip = if jumped {
                // D.C./D.S. 之后直接走最后一个房子
                m.endings.contains(&1) && later_ending(ms, i, 2)
            } else {
                !m.endings.contains(&pass)
            };
            if skip {
                i += 1;
                continue;
            }
        }
        out.push(i);
        if jumped {
            if m.fine {
                break;
            }
            if m.to_coda
                && let Some(c) = (i + 1..ms.len()).find(|&c| ms[c].coda)
            {
                i = c;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some(times) = m.repeat_backward {
            let again = if in_ending {
                // 只标了一房、二房没标的谱子很常见，一房末尾总要反复
                pass == 1 && m.endings.contains(&1)
                    || m.endings.contains(&(pass + 1))
                    || later_ending(ms, i, pass + 1)
            } else {
                pass < times
            };
            if again {
                pass += 1;
                i = rep_start;
                in_ending = false;
                continue;
            }
            pass = 1;
            rep_start = i + 1;
        }
        if m.da_capo || m.dal_segno {
            jumped = true;
            i = if m.dal_segno {
                ms.iter().position(|x| x.segno).unwrap_or(0)
            } else {
                0
            };
            in_ending = false;
            continue;
        }
        i += 1;
    }
    out
}

/// 从 i 往后、同一组连续房子里，是否还有编号为 n 的房子。
fn later_ending(ms: &[RawMeasure], i: usize, n: u32) -> bool {
    ms[i + 1..]
        .iter()
        .take_while(|m| !m.endings.is_empty())
        .any(|m| m.endings.contains(&n))
}

impl Score {
    pub fn from_raw(title: String, composer: String, raw: &[RawMeasure]) -> Score {
        let mut s = Score {
            title,
            composer,
            ..Default::default()
        };
        let mut t = 0i64;
        let mut tempo = 0.0;
        let mut loud = vec![];
        // 演奏跳到别处的时刻
        let (mut cuts, mut next) = (vec![], 0);
        for i in playback_order(raw) {
            if i != next {
                cuts.push(t);
            }
            next = i + 1;
            let r = &raw[i];
            if r.len <= 0 {
                continue;
            }
            if r.tempo != tempo {
                s.tempos.push((t, r.tempo));
            }
            tempo = r.tempo;
            for &(o, b) in &r.tempos {
                s.tempos.push((t + o, b));
                tempo = b;
            }
            s.measures.push(Measure {
                start: t,
                len: r.len,
                number: r.number.clone(),
                time: r.time,
                key: r.key,
                clefs: r.clefs,
            });
            s.notes.extend(r.notes.iter().cloned().map(|mut n| {
                n.start += t;
                n
            }));
            s.rests.extend(r.rests.iter().cloned().map(|mut n| {
                n.start += t;
                n
            }));
            s.clef_changes
                .extend(r.clef_changes.iter().map(|&(o, st, c)| (t + o, st, c)));
            s.pedals.extend(r.pedals.iter().map(|&(o, d)| (t + o, d)));
            loud.extend(r.loud.iter().cloned().map(|mut i| {
                i.at += t;
                i
            }));
            t += r.len;
        }
        s.tempos.sort_by_key(|x| x.0);
        s.pedals.sort_by_key(|x| x.0);
        if s.tempos.is_empty() {
            s.tempos.push((0, 100.0));
        }
        s.notes.sort_by_key(|n| {
            (
                n.start,
                std::cmp::Reverse(n.grace),
                n.staff,
                n.voice,
                n.midi,
            )
        });
        s.slurs = marks::join(&s.notes, |m| &m.slurs);
        s.waves = marks::join(&s.notes, |m| &m.waves);
        s.dynamics = Dynamics::new(loud, &cuts);
        s.compute_accidentals();
        s.build_play();
        s
    }

    pub fn end_tick(&self) -> i64 {
        self.measures.last().map_or(0, |m| m.start + m.len)
    }

    /// tick 所在小节的下标。
    pub fn measure_at(&self, tick: i64) -> usize {
        self.measures
            .partition_point(|m| m.start <= tick)
            .saturating_sub(1)
    }

    /// 按调号和小节内已有记号，决定哪些音要画临时记号。
    pub fn compute_accidentals(&mut self) {
        let mut cur = usize::MAX;
        let mut state: HashMap<(u8, i32), i32> = HashMap::new();
        for i in 0..self.notes.len() {
            let m = self.measure_at(self.notes[i].start);
            if m != cur {
                state.clear();
                cur = m;
            }
            let key = self.measures[m].key;
            let n = &mut self.notes[i];
            let k = (n.staff, n.step);
            let expect = state
                .get(&k)
                .copied()
                .unwrap_or_else(|| key_alter(key, n.step));
            // 跨小节延音的后半个音不重复标记
            n.accidental = (expect != n.alter && !n.tie_stop).then_some(n.alter);
            if !n.tie_stop {
                state.insert(k, n.alter);
            }
        }
    }

    fn build_play(&mut self) {
        // MIDI 里每个音自带力度，不去改
        let curve = (!self.dynamics.is_empty())
            .then(|| Curve::new(&self.dynamics, &self.measures, &self.notes));
        if let Some(c) = &curve {
            for n in &mut self.notes {
                n.vel = if n.grace > 0 {
                    c.at(n.staff, n.start).round() as u8
                } else {
                    c.note(n.staff, n.start)
                };
            }
        }
        let mut open: HashMap<(u8, u8), usize> = HashMap::new();
        let mut play: Vec<Voiced> = vec![];
        for (note, n) in self.notes.iter().enumerate() {
            let key = (n.staff, n.midi);
            if n.grace > 0 {
                let unit = TPQ / 8;
                let start = (n.start - n.grace as i64 * unit).max(0);
                play.push(Voiced {
                    note,
                    play: PlayNote {
                        start,
                        end: start + unit,
                        midi: n.midi,
                        vel: n.vel,
                        hand: n.staff,
                    },
                });
                continue;
            }
            if n.tie_stop
                && let Some(&p) = open.get(&key)
                && (play[p].play.end - n.start).abs() < TPQ / 16
            {
                play[p].play.end = n.start + n.dur;
                if !n.tie_start {
                    open.remove(&key);
                }
                continue;
            }
            // 两个声部同时写同一个音，只发一次声
            if let Some(d) = play
                .iter_mut()
                .rev()
                .take(24)
                .map(|v| &mut v.play)
                .find(|p| p.start == n.start && p.midi == n.midi && p.hand == n.staff)
            {
                d.end = d.end.max(n.start + n.dur);
                continue;
            }
            play.push(Voiced {
                note,
                play: PlayNote {
                    start: n.start,
                    end: n.start + n.dur,
                    midi: n.midi,
                    vel: n.vel,
                    hand: n.staff,
                },
            });
            if n.tie_start {
                open.insert(key, play.len() - 1);
            }
        }
        let mut play = marks::perform(self, play, curve.as_ref());
        play.sort_by_key(|p| (p.start, p.midi));
        self.play = play;
    }
}

/// 调号里某个音级的升降（key 为五度圈位置）。
pub fn key_alter(key: i32, step: i32) -> i32 {
    // C D E F G A B 在升号出现顺序 F C G D A E B 里的位置
    const ORDER: [i32; 7] = [1, 3, 5, 0, 2, 4, 6];
    let o = ORDER[step.rem_euclid(7) as usize];
    if key > 0 && o < key {
        1
    } else if key < 0 && 6 - o < -key {
        -1
    } else {
        0
    }
}

/// 按调性给 MIDI 音高选择合理的写法，返回（音级，升降）。
pub fn spell(midi: u8, key: i32) -> (i32, i32) {
    let pc = midi as i32 % 12;
    let f = (key - 3..=key + 8)
        .find(|f| (f * 7).rem_euclid(12) == pc)
        .unwrap();
    const LETTER: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
    let letter = LETTER[(f + 1).rem_euclid(7) as usize];
    let alter = (f + 1).div_euclid(7);
    ((midi as i32 - alter).div_euclid(12) * 7 - 7 + letter, alter)
}

/// 为没有符杠信息的乐谱按拍自动连杠。要求 notes 按时间排序。
pub fn auto_beam(m: &mut RawMeasure) {
    let compound = m.time.1 == 8 && m.time.0.is_multiple_of(3);
    let group = if compound { TPQ * 3 / 2 } else { TPQ };
    let mut voices: Vec<(u8, u16)> = m.notes.iter().map(|n| (n.staff, n.voice)).collect();
    voices.sort();
    voices.dedup();
    for v in voices {
        let mut starts: Vec<(i64, i64, bool)> = vec![];
        for n in m
            .notes
            .iter()
            .filter(|n| (n.staff, n.voice) == v && n.grace == 0)
        {
            if starts.last().is_none_or(|l| l.0 != n.start) {
                starts.push((n.start, n.dur, n.shape.base >= 3));
            }
        }
        let mut i = 0;
        while i < starts.len() {
            let mut j = i;
            while starts[i].2
                && j + 1 < starts.len()
                && starts[j + 1].2
                && starts[j + 1].0 / group == starts[i].0 / group
                && (starts[j].0 + starts[j].1 - starts[j + 1].0).abs() < TPQ / 16
            {
                j += 1;
            }
            if j > i {
                for (k, s) in starts.iter().enumerate().take(j + 1).skip(i) {
                    let b = if k == i {
                        Beam::Begin
                    } else if k == j {
                        Beam::End
                    } else {
                        Beam::Continue
                    };
                    for n in m
                        .notes
                        .iter_mut()
                        .filter(|n| (n.staff, n.voice) == v && n.grace == 0 && n.start == s.0)
                    {
                        n.beam = b;
                    }
                }
            }
            i = j + 1;
        }
    }
}

/// tick 与秒的换算表。
#[derive(Clone, Debug)]
pub struct TimeMap {
    segs: Vec<(i64, f64, f64)>, // 起始 tick、起始秒、每 tick 秒数
}

impl TimeMap {
    pub fn new(tempos: &[(i64, f64)]) -> TimeMap {
        let mut segs: Vec<(i64, f64, f64)> = vec![];
        for &(t, bpm) in tempos {
            let spt = 60.0 / bpm.clamp(5.0, 1000.0) / TPQ as f64;
            match segs.last().copied() {
                None => segs.push((0, 0.0, spt)),
                Some((t0, _, _)) if t <= t0 => segs.last_mut().unwrap().2 = spt,
                Some((t0, s0, k)) => segs.push((t, s0 + (t - t0) as f64 * k, spt)),
            }
        }
        if segs.is_empty() {
            segs.push((0, 0.0, 0.6 / TPQ as f64));
        }
        TimeMap { segs }
    }

    pub fn sec(&self, tick: f64) -> f64 {
        let i = self
            .segs
            .partition_point(|s| s.0 as f64 <= tick)
            .saturating_sub(1);
        let (t, s, k) = self.segs[i];
        s + (tick - t as f64) * k
    }

    pub fn tick(&self, sec: f64) -> f64 {
        let i = self.segs.partition_point(|s| s.1 <= sec).saturating_sub(1);
        let (t, s, k) = self.segs[i];
        t as f64 + (sec - s) / k
    }

    pub fn bpm_at(&self, tick: f64) -> f64 {
        let i = self
            .segs
            .partition_point(|s| s.0 as f64 <= tick)
            .saturating_sub(1);
        60.0 / self.segs[i].2 / TPQ as f64
    }
}
