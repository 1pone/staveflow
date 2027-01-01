//! 力度：p、f、sf 这些字，渐强渐弱的楔形，cresc.、dim. 这些文字。这里管读取和演奏，画在 dynamics_draw。

use crate::score::{Measure, TPQ};
use std::collections::HashMap;

/// 一段连着写的字。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// 力度字母，如 pp、sfz
    Sign(String),
    /// 文字，如 cresc.
    Words(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Text(Vec<Run>),
    /// 谱面上没有，只有数据里写了的力度
    Sound(u8),
    /// 楔形或文字后面的虚线，同一个编号的两头是一条
    Open(u32, Sweep),
    Close(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sweep {
    Cresc,
    Dim,
    Dashes,
}

/// 谱子里写的一处力度，时间先相对小节开头，展开反复之后相对全曲开头。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub at: i64,
    pub staff: u8,
    pub above: bool,
    /// 这个谱表自成一个声部（部分软件把左右手导出成两个乐器）
    pub alone: bool,
    pub kind: Kind,
}

/// 展开反复、两头配好之后的一条楔形或虚线。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: i64,
    pub to: i64,
    pub staff: u8,
    pub above: bool,
    pub alone: bool,
    pub shape: Sweep,
}

#[derive(Clone, Debug, Default)]
pub struct Dynamics {
    pub texts: Vec<Item>,
    pub spans: Vec<Span>,
}

// ---------------------------------------------------------------- 读

/// 力度字母，包括 ffz、sffz 这些少见的。
pub fn is_sign(s: &str) -> bool {
    s.len() <= 6
        && s.chars().all(|c| "pmfszr".contains(c))
        && s.contains(['p', 'f'])
        && base(s).is_some()
}

/// 说强弱的词。前一组越来越强，后一组越来越弱，最后是直接说轻的。
const GROW: [&str; 4] = ["cres", "rinf", "reinf", "augment"];
const FADE: [&str; 12] = [
    "dim",
    "decres",
    "smorz",
    "moren",
    "calando",
    "perdendo",
    "mancando",
    "diluendo",
    "estint",
    "estinguendo",
    "en diminuant",
    "verschwindend",
];
const SOFT: [&str; 4] = ["sotto voce", "mezza voce", "mezzo voce", "a mezza"];
/// 写成文字的力度，长的在前。
const SPELT: [(&str, f32); 6] = [
    ("pianissimo", 55.0),
    ("fortissimo", 110.0),
    ("mezzo piano", 74.0),
    ("mezzo forte", 84.0),
    ("piano", 64.0),
    ("forte", 97.0),
];
/// 单独写没有意思，和上面的词或力度字母写在一起才收的。
const WITH: [&str; 29] = [
    "sempre",
    "più",
    "piu",
    "piú",
    "meno",
    "poco",
    "a",
    "un",
    "molto",
    "subito",
    "sub",
    "assai",
    "ma",
    "non",
    "troppo",
    "e",
    "ed",
    "al",
    "possibile",
    "il",
    "quasi",
    "ancora",
    "forte",
    "piano",
    "fortissimo",
    "pianissimo",
    "mezzo",
    "mezza",
    "voce",
];

fn has(text: &str, list: &[&str]) -> bool {
    list.iter().any(|w| text.contains(w))
}

/// 只有字母的一个个词，小写。
fn split(text: &str) -> Vec<String> {
    (text.to_lowercase().split(|c: char| !c.is_alphabetic()))
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// m. v.、s. v.、sotto：mezza voce 和 sotto voce 的简写。
fn soft(text: &str) -> bool {
    has(text, &SOFT) || matches!(&split(text).join(" ")[..], "m v" | "s v" | "sotto")
}

/// 单独看说不清的半句话，如 sempre、poco a poco：旁边有别的力度才要。
fn half(runs: &[Run]) -> bool {
    runs.iter().all(|r| match r {
        Run::Sign(_) => false,
        Run::Words(w) => {
            let w = split(w);
            !w.iter().any(|w| SPELT.iter().any(|s| s.0 == w))
                && w.iter().all(|w| WITH.contains(&&w[..]))
        }
    })
}

/// 一段 <words> 拆成力度字母和文字；和强弱无关的返回 None。beside：旁边就是力度字母。
/// 半句话也会返回，由 Dynamics::new 看前后再定。
pub fn words(text: &str, beside: bool) -> Option<Vec<Run>> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // 拆成音节的 di - mi - nu - en - do
    let text = text.replace(" - ", "");
    let low = text.to_lowercase();
    let small = split(&text);
    let signs = text.split(' ').filter(|w| is_sign(w)).count();
    let spelt = small.iter().any(|w| SPELT.iter().any(|s| s.0 == w));
    // 大写的 Piano 单独写着多半是乐器名
    let spelt = spelt && (small.len() > 1 || text == low);
    let loud = has(&low, &GROW)
        || has(&low, &FADE)
        || soft(&low)
        || spelt
        || low.contains("forza")
        || small.last().is_some_and(|w| w == "cre");
    let joined = small
        .iter()
        .all(|w| WITH.contains(&&w[..]) || (beside || signs > 0) && is_sign(w));
    let joined = joined && (small.len() > 1 || !["piano", "forte"].contains(&&low[..]));
    // 整段的说明文字不是写在谱表旁边的力度
    if small.is_empty() || small.len() > 9 || !(loud || joined) {
        return None;
    }
    let mut out: Vec<Run> = vec![];
    for w in text.split(' ') {
        match out.last_mut() {
            _ if is_sign(w) => out.push(Run::Sign(w.into())),
            Some(Run::Words(s)) => {
                s.push(' ');
                s.push_str(w);
            }
            _ => out.push(Run::Words(w.into())),
        }
    }
    Some(out)
}

/// 两头按编号配成一条，给每条一个不重复的编号。raw：(小节, 小节开头, 项)。
pub(crate) fn pair(items: &mut [(i64, &mut Item)], part: u32) {
    let mut order: Vec<usize> = (0..items.len()).collect();
    // 同一刻先收后起
    order.sort_by_key(|&i| (items[i].0, matches!(items[i].1.kind, Kind::Open(..))));
    let (mut open, mut next): (Vec<(u32, u8, u32)>, u32) = (vec![], part << 24);
    for i in order {
        let it = &mut *items[i].1;
        match &mut it.kind {
            Kind::Open(n, _) => {
                next += 1;
                open.retain(|o| (o.0, o.1) != (*n, it.staff));
                open.push((*n, it.staff, next));
                *n = next;
            }
            Kind::Close(n) => {
                let k = (open.iter().rposition(|o| (o.0, o.1) == (*n, it.staff)))
                    .or_else(|| open.iter().rposition(|o| o.0 == *n));
                *n = k.map_or(u32::MAX, |k| open.remove(k).2);
            }
            _ => {}
        }
    }
}

impl Dynamics {
    /// 反复展开后的全部力度，按时间排好。cuts：演奏跳到别处的时刻，楔形和虚线到这里为止。
    pub(crate) fn new(mut items: Vec<Item>, cuts: &[i64]) -> Dynamics {
        items.sort_by_key(|i| (i.at, matches!(i.kind, Kind::Open(..))));
        let mut open: HashMap<u32, Item> = HashMap::new();
        let mut d = Dynamics::default();
        let span = |a: Item, to: i64| match a.kind {
            Kind::Open(_, shape) if a.at < to => Some(Span {
                from: a.at,
                to,
                staff: a.staff,
                above: a.above,
                alone: a.alone,
                shape,
            }),
            _ => None,
        };
        let mut cuts = cuts.iter().copied().peekable();
        for it in items {
            let close = matches!(it.kind, Kind::Close(_));
            while let Some(t) = cuts.next_if(|t| *t < it.at || *t == it.at && !close) {
                d.spans.extend(open.drain().filter_map(|(_, a)| span(a, t)));
            }
            match it.kind {
                Kind::Open(id, _) => {
                    open.insert(id, it);
                }
                Kind::Close(id) => {
                    d.spans
                        .extend(open.remove(&id).and_then(|a| span(a, it.at)));
                }
                // 两个声部各写一遍的只留一个
                _ if d.texts.iter().rev().take(4).any(|o| *o == it) => {}
                _ => d.texts.push(it),
            }
        }
        for t in cuts {
            d.spans.extend(open.drain().filter_map(|(_, a)| span(a, t)));
        }
        // 从散列表里取出来的没有固定的先后
        d.spans
            .sort_by_key(|s| (s.from, s.to, s.staff, s.above, s.shape as u8));
        d.spans.dedup();
        // 半句话后面两三小节内、或同一拍上有别的力度时才留下，一句话可以拆成好几条
        let (mut next, mut keep) = (i64::MAX, vec![true; d.texts.len()]);
        for (i, t) in d.texts.iter().enumerate().rev() {
            let Kind::Text(runs) = &t.kind else { continue };
            let just = |o: &Item| o.at > t.at - TPQ && matches!(&o.kind, Kind::Text(r) if !half(r));
            if !half(runs)
                || next.saturating_sub(t.at) <= 12 * TPQ
                || d.texts[..i].iter().rev().take(4).any(just)
            {
                next = t.at;
            } else {
                keep[i] = false;
            }
        }
        let mut keep = keep.into_iter();
        d.texts.retain(|_| keep.next().unwrap());
        d
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty() && self.spans.is_empty()
    }
}

// ---------------------------------------------------------------- 演奏

/// 没写力度时的音量。
pub const USUAL: u8 = 80;
/// 渐强渐弱没写到哪一级时，变化这么多。
const STEP: f32 = 12.0;

/// 以 p 或 f 开头的力度对应的音量；sf 这类只强调一个音的是 0。
fn base(s: &str) -> Option<u8> {
    Some(match s {
        "ppp" | "pppp" | "ppppp" => 46,
        "pp" => 55,
        "p" => 64,
        "mp" => 74,
        "mf" => 84,
        "f" => 97,
        "ff" => 110,
        "fff" | "ffff" | "fffff" => 122,
        _ if s.contains('z')
            || s.contains('s')
            || s.starts_with("rf")
            || s == "fp"
            || s == "fpp" =>
        {
            0
        }
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// 从这里起是这个音量
    Set(f32),
    /// 从这里起加减这么多
    Shift(f32),
    /// 到 i64 为止渐强（true）渐弱；没写到哪里的是 None
    Grow(bool, Option<i64>),
}

/// 一段文字对后面的影响，和对这一刻的音的加强。
fn effect(runs: &[Run]) -> (Option<Act>, f32) {
    let (mut act, mut hit) = (None, 0.0f32);
    let text: String = runs
        .iter()
        .filter_map(|r| match r {
            Run::Words(w) => Some(w.to_lowercase() + " "),
            _ => None,
        })
        .collect();
    for r in runs {
        let Run::Sign(s) = r else { continue };
        match base(s) {
            Some(0) => {
                hit = match s.as_str() {
                    "rf" | "rfz" => 14.0,
                    _ if s.contains("ff") => 24.0,
                    _ => 18.0,
                };
                let after = s.trim_start_matches(|c| c != 'p');
                if let Some(v) = base(after).filter(|v| *v > 0) {
                    // fp：这个音是 f，后面是 p
                    act = Some(Act::Set(f32::from(v)));
                    hit = 33.0;
                }
            }
            Some(v) => act = Some(Act::Set(f32::from(v))),
            None => {}
        }
    }
    let (more, less) = (
        has(&text, &["più", "piu", "piú", "ancora"]),
        text.contains("meno"),
    );
    if more || less {
        let soft = match act {
            Some(Act::Set(v)) => v < f32::from(USUAL),
            _ => text.contains("piano"),
        };
        if act.is_some() || has(&text, &["forte", "piano"]) {
            act = Some(Act::Shift(if soft == more { -10.0 } else { 10.0 }));
        }
    }
    if has(&text, &FADE) {
        act = act.or(Some(Act::Grow(false, None)));
    } else if has(&text, &GROW) {
        act = act.or(Some(Act::Grow(true, None)));
    } else if soft(&text) {
        act = act.or(Some(Act::Set(62.0)));
    } else if text.contains("forza") {
        act = act.or(Some(Act::Shift(10.0)));
    } else if !has(&text, &["non ", "ma "])
        && let Some(s) = SPELT.iter().find(|s| text.contains(s.0))
    {
        act = act.or(Some(Act::Set(s.1)));
    }
    (act, hit)
}

/// 每只手在每个时刻的音量。
pub(crate) struct Curve {
    /// (起点, 音量, 终点, 音量)，终点之后保持
    legs: [Vec<(i64, f32, i64, f32)>; 2],
    /// 只在这一刻加强的
    hits: [HashMap<i64, f32>; 2],
}

impl Curve {
    pub fn new(d: &Dynamics, measures: &[Measure]) -> Curve {
        let marks: Vec<(i64, i64, u8)> = (d.texts.iter().map(|t| (t.at, t.at, t.staff)))
            .chain(d.spans.iter().map(|s| (s.from, s.to, s.staff)))
            .collect();
        // 写在两行谱表中间的管两只手；写在外侧的，同时另一只手有自己的力度才只管自己
        let hands = |from: i64, to: i64, staff: u8, above: bool, alone: bool| -> [bool; 2] {
            let between = (staff == 0) != above;
            let own = if alone {
                marks.iter().any(|m| m.2 != staff)
            } else {
                !between
                    && (marks.iter()).any(|m| m.2 != staff && m.0 <= to + TPQ && m.1 >= from - TPQ)
            };
            [!own || staff == 0, !own || staff == 1]
        };
        let bar = |t: i64| {
            let i = measures.partition_point(|m| m.start <= t).max(1) - 1;
            measures.get(i).map_or(4 * TPQ, |m| m.len.max(TPQ))
        };

        // (时刻, 先后, 做什么)：同一刻先定音量再变化，管两只手的先于只管一只手的
        let mut acts: [Vec<(i64, u8, Act)>; 2] = Default::default();
        let mut hits: [HashMap<i64, f32>; 2] = Default::default();
        for t in &d.texts {
            let (act, hit) = match &t.kind {
                Kind::Sound(v) => (Some(Act::Set(f32::from(*v))), 0.0),
                Kind::Text(runs) => effect(runs),
                _ => continue,
            };
            let on = hands(t.at, t.at, t.staff, t.above, t.alone);
            let act = act.map(|a| match a {
                // 后面跟着虚线的，到虚线末尾
                Act::Grow(up, _) => Act::Grow(
                    up,
                    (d.spans.iter())
                        .find(|s| s.shape == Sweep::Dashes && (s.from, s.staff) == (t.at, t.staff))
                        .map(|s| s.to),
                ),
                a => a,
            });
            for h in (0..2).filter(|&h| on[h]) {
                if hit > 0.0 {
                    hits[h].insert(t.at, hit);
                }
                if let Some(a) = act {
                    let rank = u8::from(matches!(a, Act::Grow(..))) * 2 + u8::from(on != [true; 2]);
                    acts[h].push((t.at, rank, a));
                }
            }
        }
        for s in &d.spans {
            if s.shape == Sweep::Dashes {
                continue;
            }
            let on = hands(s.from, s.to, s.staff, s.above, s.alone);
            let a = Act::Grow(s.shape == Sweep::Cresc, Some(s.to));
            for h in (0..2).filter(|&h| on[h]) {
                acts[h].push((s.from, 2 + u8::from(on != [true; 2]), a));
            }
        }
        let legs = acts.map(|mut list| {
            list.sort_by_key(|a| (a.0, a.1));
            legs(&list, bar)
        });
        Curve { legs, hits }
    }

    fn level(legs: &[(i64, f32, i64, f32)], t: i64) -> f32 {
        let i = legs.partition_point(|l| l.0 <= t);
        let Some(&(a, u, b, v)) = i.checked_sub(1).map(|i| &legs[i]) else {
            return f32::from(USUAL);
        };
        if t >= b {
            v
        } else {
            u + (v - u) * (t - a) as f32 / (b - a) as f32
        }
    }

    /// 这一刻的音量，不含 sf。
    pub fn at(&self, hand: u8, t: i64) -> f32 {
        Curve::level(&self.legs[usize::from(hand & 1)], t)
    }

    /// 在这一刻起音的音有多响。
    pub fn note(&self, hand: u8, t: i64) -> u8 {
        let hit = self.hits[usize::from(hand & 1)].get(&t);
        (self.at(hand, t) + hit.unwrap_or(&0.0))
            .round()
            .clamp(30.0, 127.0) as u8
    }
}

fn legs(list: &[(i64, u8, Act)], bar: impl Fn(i64) -> i64) -> Vec<(i64, f32, i64, f32)> {
    let mut out: Vec<(i64, f32, i64, f32)> = vec![];
    // 最近一次写明的音量：没写到哪一级的渐强渐弱不离它太远
    let mut written = f32::from(USUAL);
    for (i, &(t, _, act)) in list.iter().enumerate() {
        let now = Curve::level(&out, t);
        match act {
            Act::Set(v) => {
                out.push((t, v, t, v));
                written = v;
            }
            Act::Shift(by) => {
                let v = (now + by).clamp(46.0, 122.0);
                out.push((t, v, t, v));
                written = v;
            }
            Act::Grow(up, end) => {
                let later = || list[i + 1..].iter().filter(|a| a.0 > t);
                let sign = |a: &&(i64, u8, Act)| matches!(a.2, Act::Set(_));
                let right = |v: f32| (v > now + 1.0) == up && (v - now).abs() > 1.0;
                // 中间或末尾写明的力度
                let goal = later().find(sign).map(|a| {
                    let Act::Set(v) = a.2 else { unreachable!() };
                    (a.0, v)
                });
                let next = later().find(|a| !sign(a)).map(|a| a.0);
                let far = t + 8 * bar(t);
                let (to, v) = match (end, goal) {
                    (Some(e), Some((g, v))) if g <= e + TPQ && right(v) => (g.min(e.max(t + 1)), v),
                    (None, Some((g, v))) if g <= far && right(v) && next.is_none_or(|n| n >= g) => {
                        (g, v)
                    }
                    _ => {
                        let e =
                            end.unwrap_or_else(|| (t + 2 * bar(t)).min(next.unwrap_or(i64::MAX)));
                        let e = goal.map_or(e, |g| e.min(g.0));
                        let v = now + if up { STEP } else { -STEP };
                        (
                            e,
                            v.clamp(written - 18.0, written + 18.0).clamp(42.0, 124.0),
                        )
                    }
                };
                let to = to.max(t + 1);
                let goes_on = goal.is_some_and(|g| g.0 <= to + TPQ)
                    || later().any(|a| a.0 <= to + TPQ / 2 && matches!(a.2, Act::Grow(..)));
                if end.is_some() && to - t <= TPQ && !goes_on {
                    // 一两个音上的小楔形只是抑扬，过后回到原来的音量；渐弱的相当于长重音
                    if up {
                        out.push((t, now, to, now + STEP * 0.7));
                        out.push((to + 1, now, to + 1, now));
                    } else {
                        out.push((t, now + STEP * 0.7, to, now));
                    }
                } else {
                    out.push((t, now, to, v));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(s: &str) -> Run {
        Run::Sign(s.into())
    }

    fn text(s: &str) -> Run {
        Run::Words(s.into())
    }

    #[test]
    fn only_words_about_loudness_are_taken() {
        assert_eq!(words("cresc.", false), Some(vec![text("cresc.")]));
        let v = vec![text("poco a poco cresc.")];
        assert_eq!(words(" poco a  poco cresc. ", false), Some(v));
        assert_eq!(
            words("sempre pp", false),
            Some(vec![text("sempre"), sign("pp")])
        );
        assert_eq!(words("sempre", true), Some(vec![text("sempre")]));
        for w in [
            "Piano", "Allegro", "dolce", "rit.", "Fine", "a tempo", "", "simile",
        ] {
            assert_eq!(words(w, false), None, "{w}");
        }
        assert_eq!(words("Allegro molto", true), None);
        // 各种简写和拼写
        for w in [
            "cres.",
            "Cres",
            "decres.",
            "rinf.",
            "m.v.",
            "s. v.",
            "sempre piano e legato",
            "piano",
            "con tutta forza",
        ] {
            assert_eq!(words(w, false), Some(vec![text(w)]), "{w}");
        }
        let v = Some(vec![text("diminuendo")]);
        assert_eq!(words("di - mi - nu - en - do", false), v);
    }

    /// sempre、poco a poco 单独成条时，后面接着力度才要。
    #[test]
    fn half_sentences_need_the_other_half() {
        let at = |at: i64, r: Run| Item {
            at,
            staff: 0,
            above: false,
            alone: false,
            kind: Kind::Text(vec![r]),
        };
        let left = |items: &[Item]| {
            let d = Dynamics::new(items.to_vec(), &[]);
            d.texts.iter().map(|t| t.at / TPQ).collect::<Vec<_>>()
        };
        let long = 40 * TPQ;
        let all = [
            at(0, text("sempre")),
            at(long, text("poco")),
            at(long + TPQ, text("a poco")),
            at(long + 3 * TPQ, text("cres.")),
            at(2 * long, sign("p")),
            at(2 * long, text("sempre")),
            at(3 * long, text("molto")),
        ];
        assert_eq!(left(&all), [40, 41, 43, 80, 80]);
    }

    #[test]
    fn what_the_signs_mean() {
        let e = |r: &[Run]| effect(r);
        assert_eq!(e(&[sign("pp")]), (Some(Act::Set(55.0)), 0.0));
        assert_eq!(e(&[sign("sf")]), (None, 18.0));
        assert_eq!(e(&[sign("fp")]), (Some(Act::Set(64.0)), 33.0));
        assert_eq!(e(&[sign("sfpp")]).0, Some(Act::Set(55.0)));
        assert_eq!(e(&[text("più"), sign("f")]).0, Some(Act::Shift(10.0)));
        assert_eq!(e(&[text("più"), sign("p")]).0, Some(Act::Shift(-10.0)));
        assert_eq!(e(&[text("meno"), sign("f")]).0, Some(Act::Shift(-10.0)));
        assert_eq!(e(&[text("decresc.")]).0, Some(Act::Grow(false, None)));
        assert_eq!(e(&[text("sempre cresc.")]).0, Some(Act::Grow(true, None)));
        assert_eq!(e(&[text("decres.")]).0, Some(Act::Grow(false, None)));
        assert_eq!(e(&[text("m. v.")]).0, Some(Act::Set(62.0)));
        assert_eq!(e(&[text("sempre piano")]).0, Some(Act::Set(64.0)));
        assert_eq!(e(&[text("sempre pianissimo")]).0, Some(Act::Set(55.0)));
        assert_eq!(e(&[text("più forte")]).0, Some(Act::Shift(10.0)));
        assert_eq!(e(&[text("sempre")]).0, None);
        assert!(is_sign("ffz") && is_sign("sffz") && !is_sign("mm") && !is_sign("rs"));
    }
}
