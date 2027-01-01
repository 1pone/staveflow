//! 写在音符上的记号：连线、指法、装饰音、琶音、奏法。这里管读取和演奏，画法在 marks_draw.rs。

use crate::dynamics::{Curve, top};
use crate::score::*;
use roxmltree::Node;
use std::collections::HashMap;

/// 连线或颤音波浪线的一端。两端的 id 相同，整首曲子里不重复。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub id: u32,
    pub start: bool,
    pub above: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finger {
    pub n: u8,
    pub above: Option<bool>,
    /// 按住之后换成这根手指
    pub swap: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ornament {
    Trill,
    /// 短颤音（上波音），没有竖线
    Short,
    /// 下波音，带竖线
    Mordent,
    Turn,
    InvertedTurn,
    /// 写在两个音之间的回音
    LateTurn,
}

/// group 相同、起点相同的音是一条波浪线。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arpeggio {
    pub group: u32,
    pub down: bool,
}

pub const STACCATO: u8 = 1;
pub const WEDGE: u8 = 2;
pub const TENUTO: u8 = 4;
pub const ACCENT: u8 = 8;
pub const MARCATO: u8 = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub slurs: Vec<End>,
    pub waves: Vec<End>,
    pub fingers: Vec<Finger>,
    pub ornament: Option<Ornament>,
    /// 装饰音上方、下方写的升降号
    pub signs: [Option<i32>; 2],
    pub articulations: u8,
    /// 延长号；true 在上面
    pub fermata: Option<bool>,
    pub arpeggio: Option<Arpeggio>,
}

/// 一条连线，两端是 Score::notes 的下标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slur {
    pub from: usize,
    pub to: usize,
    pub above: Option<bool>,
}

// ---------------------------------------------------------------- 读取

/// 还没有配对的一端：编号、是哪一端、方向。
type Loose = (u32, bool, Option<bool>);

/// 读一个 <note> 的 <notations>。连线和波浪线的两端先原样记下，读完整个声部再配对。
pub(crate) fn read(note: Node, staff: u8, pi: usize) -> (Option<Box<Marks>>, [Vec<Loose>; 2]) {
    let mut m = Marks::default();
    let mut ends = [vec![], vec![]];
    let side = |n: Node| match (n.attribute("placement"), n.attribute("orientation")) {
        (Some("above"), _) | (_, Some("over")) => Some(true),
        (Some("below"), _) | (_, Some("under")) => Some(false),
        _ => None,
    };
    let loose = |n: Node| {
        let number = n.attribute("number").and_then(|v| v.parse().ok());
        let start = match n.attribute("type")? {
            "start" => true,
            "stop" => false,
            _ => return None,
        };
        Some((number.unwrap_or(1), start, side(n)))
    };
    let groups = note.children().filter(|n| n.has_tag_name("notations"));
    for n in groups.flat_map(|n| n.children()).filter(Node::is_element) {
        match n.tag_name().name() {
            "slur" => ends[0].extend(loose(n)),
            "fermata" => m.fermata = Some(n.attribute("type") != Some("inverted")),
            "arpeggiate" => {
                let number = n.attribute("number").and_then(|v| v.parse::<u32>().ok());
                m.arpeggio = Some(Arpeggio {
                    // 没写编号时两行谱表各弹各的
                    group: pi as u32 * 64 + number.map_or(u32::from(staff), |v| 2 + v.min(60)),
                    down: n.attribute("direction") == Some("down"),
                });
            }
            "technical" => {
                for f in n.children().filter(|f| f.has_tag_name("fingering")) {
                    for c in f.text().unwrap_or("").chars() {
                        if let Some(d) = c.to_digit(10).filter(|d| *d <= 5) {
                            m.fingers.push(Finger {
                                n: d as u8,
                                above: side(f),
                                swap: f.attribute("substitution") == Some("yes"),
                            });
                        }
                    }
                }
            }
            "articulations" => {
                for a in n.children() {
                    m.articulations |= match a.tag_name().name() {
                        "staccato" => STACCATO,
                        "staccatissimo" | "spiccato" => WEDGE,
                        "tenuto" => TENUTO,
                        "accent" => ACCENT,
                        "strong-accent" => MARCATO,
                        "detached-legato" => STACCATO | TENUTO,
                        _ => 0,
                    };
                }
            }
            "ornaments" => {
                for o in n.children().filter(Node::is_element) {
                    let kind = match o.tag_name().name() {
                        "trill-mark" => Ornament::Trill,
                        "inverted-mordent" => Ornament::Short,
                        "mordent" => Ornament::Mordent,
                        "turn" => Ornament::Turn,
                        "inverted-turn" => Ornament::InvertedTurn,
                        "delayed-turn" => Ornament::LateTurn,
                        "wavy-line" => {
                            ends[1].extend(loose(o));
                            continue;
                        }
                        "accidental-mark" => {
                            let v = match o.text().map(str::trim) {
                                Some("sharp") => 1,
                                Some("flat") => -1,
                                Some("natural") => 0,
                                Some("double-sharp" | "sharp-sharp") => 2,
                                Some("flat-flat") => -2,
                                _ => continue,
                            };
                            m.signs[usize::from(side(o) == Some(false))] = Some(v);
                            continue;
                        }
                        _ => continue,
                    };
                    m.ornament = m.ornament.or(Some(kind));
                }
            }
            _ => {}
        }
    }
    let any = m != Marks::default() || ends.iter().any(|e| !e.is_empty());
    (any.then(|| Box::new(m)), ends)
}

/// 一端在文件里的位置：(小节, 音) 和时间先后（同一时刻倚音在前）。
#[derive(Clone, Copy)]
pub(crate) struct At {
    pub note: (usize, usize),
    pub time: (i64, i16),
    pub end: Loose,
}

/// 把编号相同的两端配成对，返回起点、终点的下标。
pub(crate) fn pair(ends: &[At]) -> Vec<(usize, usize)> {
    let mut numbers: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, e) in ends.iter().enumerate() {
        numbers.entry(e.end.0).or_default().push(i);
    }
    let mut out = vec![];
    for list in numbers.into_values() {
        // 各声部在文件里前后穿插，所以先按时间看；同一时刻先收尾再开头
        let mut timed = list.clone();
        timed.sort_by_key(|&i| (ends[i].time, ends[i].end.1));
        if timed.len() % 2 == 0
            && (timed.iter().enumerate()).all(|(k, &i)| ends[i].end.1 == (k % 2 == 0))
        {
            out.extend(timed.chunks(2).map(|c| (c[0], c[1])));
            continue;
        }
        // 有的软件在一个小节里让两个声部先后用同一个编号，这时只能按文件里的次序
        let mut open = None;
        for i in list {
            if ends[i].end.1 {
                open = Some(i);
            } else if let Some(s) = open.take_if(|s| ends[*s].time <= ends[i].time) {
                out.push((s, i));
            }
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------- 展开之后

/// 反复展开后，给每条连线找到它的两端。反复处断掉的不要。
pub(crate) fn join(notes: &[Note], ends: impl Fn(&Marks) -> &[End]) -> Vec<Slur> {
    let mut open: HashMap<u32, (usize, Option<bool>)> = HashMap::new();
    let mut out = vec![];
    for (i, n) in notes.iter().enumerate() {
        let Some(m) = &n.marks else { continue };
        for e in ends(m) {
            if e.start {
                open.insert(e.id, (i, e.above));
            } else if let Some((from, above)) = open.remove(&e.id) {
                out.push(Slur { from, to: i, above });
            }
        }
    }
    out.sort_by_key(|s| (s.from, s.to));
    out
}

// ---------------------------------------------------------------- 演奏

/// 还没有加装饰的一次发声，和它对应的音。
pub(crate) struct Voiced {
    pub play: PlayNote,
    pub note: usize,
}

/// 巴洛克和古典时期的颤音从上方音开始。
fn from_above(composer: &str) -> bool {
    const EARLY: [&str; 9] = [
        "bach",
        "handel",
        "händel",
        "scarlatti",
        "couperin",
        "rameau",
        "purcell",
        "haydn",
        "mozart",
    ];
    let c = composer.to_lowercase();
    EARLY.iter().any(|e| c.contains(e))
}

/// 装饰音用到的邻音。
fn neighbour(sc: &Score, i: usize, up: bool) -> u8 {
    let n = &sc.notes[i];
    // 八度记号下的音，谱面位置和实际音高差几个八度
    let step = n.step + 7 * i32::from(n.ottava) + if up { 1 } else { -1 };
    let m = &sc.measures[sc.measure_at(n.start)];
    let semitones = |alter: i32| {
        let natural =
            |s: i32| 12 * s.div_euclid(7) + [0, 2, 4, 5, 7, 9, 11][s.rem_euclid(7) as usize];
        natural(step) + alter - natural(step + if up { -1 } else { 1 }) - n.alter
    };
    let sign = n
        .marks
        .as_ref()
        .and_then(|k| k.signs[usize::from(!up)].or(k.signs[0].filter(|_| k.signs[1].is_none())));
    // 本小节前面写过的升降号对它也有效
    let seen = || {
        let from = sc.notes.partition_point(|q| q.start < m.start);
        sc.notes[from..i]
            .iter()
            .rev()
            .find(|q| q.staff == n.staff && q.step + 7 * i32::from(q.ottava) == step)
            .map(|q| q.alter)
    };
    let fits = |a: &i32| (1..=2).contains(&semitones(*a).abs());
    let d = match sign {
        Some(a) => semitones(a),
        None => seen()
            .filter(fits)
            .or(Some(key_alter(m.key, step)).filter(fits))
            .map_or(if up { 2 } else { -1 }, semitones),
    };
    (i32::from(n.midi) + d).clamp(0, 127) as u8
}

/// 一个装饰音弹成哪些音：音高和起点（秒，从这个音的开头算起）。最后一个音按到底。
fn figure(kind: Ornament, early: bool, secs: f64, main: u8, up: u8, low: u8) -> Vec<(u8, f64)> {
    let quick = |tail: f64, seq: &[u8]| {
        let q = (secs / (seq.len() as f64 + tail)).min(0.085);
        seq.iter()
            .enumerate()
            .map(|(i, &m)| (m, i as f64 * q))
            .collect::<Vec<_>>()
    };
    match kind {
        Ornament::Trill => {
            // 每秒 13 个左右；从主音开始的要奇数个，从上方音开始的要偶数个，才收在主音上
            let (least, first) = if early { (4, up) } else { (3, main) };
            let mut n = ((secs / 0.077) as usize).max(least);
            if n % 2 != least % 2 {
                n -= 1;
            }
            let other = if early { main } else { up };
            (0..n)
                .map(|i| {
                    let m = if i % 2 == 0 { first } else { other };
                    (m, secs * i as f64 / n as f64)
                })
                .collect()
        }
        Ornament::Short if early => quick(1.0, &[up, main, up, main]),
        Ornament::Short => quick(1.0, &[main, up, main]),
        Ornament::Mordent => quick(1.0, &[main, low, main]),
        Ornament::Turn => quick(1.0, &[up, main, low, main]),
        Ornament::InvertedTurn => quick(1.0, &[low, main, up, main]),
        Ornament::LateTurn => {
            let q = (secs / 8.0).min(0.11);
            let mut v = vec![(main, 0.0)];
            for (i, m) in [up, main, low, main].into_iter().enumerate() {
                v.push((m, secs - (4 - i) as f64 * q));
            }
            v
        }
    }
}

/// 按谱面上的记号改写演奏：琶音错开，断奏缩短，重音加强，装饰音展开。
pub(crate) fn perform(sc: &Score, notes: Vec<Voiced>, curve: Option<&Curve>) -> Vec<PlayNote> {
    if sc.notes.iter().all(|n| n.marks.is_none()) {
        return notes.into_iter().map(|v| v.play).collect();
    }
    let tm = TimeMap::new(&sc.tempos);
    let later = |t: i64, s: f64| tm.tick(tm.sec(t as f64) + s).round() as i64;
    let length = |a: i64, b: i64| tm.sec(b as f64) - tm.sec(a as f64);
    let early = from_above(&sc.composer);

    // 记号写在和弦的某一个音上，对整个和弦有效
    type Key = (i64, u8, u8, u16);
    #[derive(Default)]
    struct Chord {
        top: usize,
        articulations: u8,
        ornament: Option<Ornament>,
        arpeggio: Option<Arpeggio>,
    }
    let key = |n: &Note| -> Key { (n.start, n.grace, n.staff, n.voice) };
    let mut chords: HashMap<Key, Chord> = HashMap::new();
    for (i, n) in sc.notes.iter().enumerate() {
        let c = chords.entry(key(n)).or_insert(Chord {
            top: i,
            ..Default::default()
        });
        if n.midi > sc.notes[c.top].midi {
            c.top = i;
        }
        if let Some(m) = &n.marks {
            c.articulations |= m.articulations;
            c.arpeggio = c.arpeggio.or(m.arpeggio);
            let wave = m.waves.iter().any(|w| w.start).then_some(Ornament::Trill);
            c.ornament = c.ornament.or(m.ornament).or(wave);
        }
    }
    // 波浪线盖住的音都颤，直到写着收尾的那个
    for w in &sc.waves {
        let (a, b) = (&sc.notes[w.from], &sc.notes[w.to]);
        let from = sc.notes.partition_point(|n| n.start <= a.start);
        for n in sc.notes[from..].iter().take_while(|n| n.start <= b.start) {
            if n.grace == 0 && (n.staff, n.voice) == (a.staff, a.voice) {
                let c = chords.get_mut(&key(n)).unwrap();
                c.ornament = c.ornament.or(Some(Ornament::Trill));
            }
        }
    }
    // 连线盖住的断奏（非连非断）只缩短一点
    let mut under: HashMap<(u8, u16), Vec<(i64, i64)>> = HashMap::new();
    for s in &sc.slurs {
        let (a, b) = (&sc.notes[s.from], &sc.notes[s.to]);
        under
            .entry((a.staff, a.voice))
            .or_default()
            .push((a.start, b.start));
    }

    // ---- 琶音：从拍点上开始，一个接一个 ----
    let mut waves: HashMap<(i64, u32), Vec<usize>> = HashMap::new();
    for (i, v) in notes.iter().enumerate() {
        let n = &sc.notes[v.note];
        if let Some(a) = chords[&key(n)].arpeggio.filter(|_| n.grace == 0) {
            waves.entry((n.start, a.group)).or_default().push(i);
        }
    }
    let mut delay = vec![0.0f64; notes.len()];
    for list in waves.values_mut() {
        list.sort_by_key(|&i| notes[i].play.midi);
        let first = &sc.notes[notes[list[0]].note];
        if chords[&key(first)].arpeggio.is_some_and(|a| a.down) {
            list.reverse();
        }
        let shortest = list
            .iter()
            .map(|&i| length(notes[i].play.start, notes[i].play.end))
            .fold(f64::MAX, f64::min);
        let step = (shortest * 0.5 / list.len() as f64).min(0.05);
        for (k, &i) in list.iter().enumerate() {
            delay[i] = k as f64 * step;
        }
    }

    // 倚音在后面的音之前弹，颤音要给它让出来
    let mut graces: HashMap<(i64, u8, u16), i64> = HashMap::new();
    for v in &notes {
        let n = &sc.notes[v.note];
        if n.grace > 0 {
            let e = graces
                .entry((n.start, n.staff, n.voice))
                .or_insert(v.play.start);
            *e = (*e).min(v.play.start);
        }
    }

    let mut out = Vec::with_capacity(notes.len());
    for (v, delay) in notes.into_iter().zip(delay) {
        let (mut p, n) = (v.play, &sc.notes[v.note]);
        let c = &chords[&key(n)];
        let boost = match c.articulations {
            a if a & MARCATO > 0 => 18,
            a if a & ACCENT > 0 => 12,
            _ => 0,
        };
        p.vel = match curve {
            Some(_) if boost > 0 => top(f32::from(p.vel) + f32::from(boost)),
            _ => (p.vel + boost).min(127),
        };
        if delay > 0.0 {
            p.start = later(p.start, delay);
        }
        let tied = n.tie_start || n.tie_stop;
        if c.articulations & (STACCATO | WEDGE) > 0 && !tied && n.grace == 0 {
            let soft = c.articulations & TENUTO > 0
                || under
                    .get(&(n.staff, n.voice))
                    .is_some_and(|v| v.iter().any(|s| s.0 <= n.start && n.start <= s.1));
            let keep = match (c.articulations & WEDGE > 0, soft) {
                (true, _) => 0.35,
                (_, true) => 0.75,
                _ => 0.5,
            };
            p.end = (n.start + (n.dur as f64 * keep) as i64).max(p.start + TPQ / 32);
        }
        // 装饰音写给和弦最高的音
        let Some(kind) = c.ornament.filter(|_| c.top == v.note) else {
            out.push(p);
            continue;
        };
        let end = graces
            .get(&(p.end, n.staff, n.voice))
            .map_or(p.end, |g| (*g).max((p.start + p.end) / 2));
        let (up, low) = (neighbour(sc, v.note, true), neighbour(sc, v.note, false));
        let seq = figure(kind, early, length(p.start, end), p.midi, up, low);
        // 长颤音跟着渐强渐弱走
        let level = |t: i64| curve.map_or(0.0, |c| c.at(n.staff, t));
        for (i, &(midi, at)) in seq.iter().enumerate() {
            let start = later(p.start, at);
            let vel = f32::from(p.vel) + level(start) - level(p.start);
            out.push(PlayNote {
                start,
                vel: vel.round().clamp(30.0, 127.0) as u8,
                end: seq.get(i + 1).map_or(end, |q| later(p.start, q.1)),
                midi,
                ..p
            });
        }
    }
    out
}
