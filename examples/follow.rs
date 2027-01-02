//! 量跟谱准不准。follow real LIST.tsv | follow lib FILE…
use staveflow::{follow::Listener, library::load_file, reader::Reader, score::*, sheet::Sheet};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn n(&mut self, k: usize) -> usize {
        (self.f() * k as f64) as usize % k.max(1)
    }
    fn g(&mut self) -> f64 {
        (0..6).map(|_| self.f()).sum::<f64>() / 3.0 - 1.0
    }
}
/// 弹的一个音：时刻、键、真正所在的小节、手（不知道是 2）、该弹的音在谱上的时刻、是不是弹错了
#[derive(Clone, Copy)]
struct Hit(f64, u8, usize, u8, i64, bool);
/// 用户帮忙：不帮、去别处时点一下谱面、划定练习范围
#[derive(Clone, Copy, PartialEq)]
enum Help {
    None,
    Tap,
    /// 自己翻到那一页
    Look,
}

/// 从谱子合成一遍演奏，每小节一组
fn synth(sc: &Score, r: &mut Rng) -> Vec<Vec<Hit>> {
    let map = TimeMap::new(&sc.tempos);
    let mut out = vec![vec![]; sc.measures.len()];
    let (mut drift, mut last) = (0.0, i64::MIN);
    for p in &sc.play {
        if p.start != last {
            drift = drift * 0.9 + r.g() * 0.03;
            last = p.start;
        }
        let m = sc.measure_at(p.start);
        out[m].push(Hit(
            map.sec(p.start as f64) + drift + r.g() * 0.02,
            p.midi,
            m,
            p.hand,
            p.start,
            false,
        ));
    }
    out
}

/// 练琴的方式
#[derive(Clone, Copy)]
struct Way {
    slow: f64,
    /// 每个音弹错的机会
    err: f64,
    /// 弹错之后回弹的机会
    fix: f64,
    /// 反复练一段；0 是从头弹到尾
    loops: bool,
    /// 练完一段去别处的机会
    roam: f64,
    hands: bool,
    hesitate: f64,
}

fn practise(bars: &[Vec<Hit>], w: Way, r: &mut Rng) -> (Vec<Hit>, Vec<(f64, usize, usize)>) {
    let n = bars.len();
    let start = |m: usize| bars[m..].iter().flatten().map(|h| h.0).next();
    let mut plan: Vec<(usize, usize, u8, bool)> = vec![];
    if w.loops {
        let mut m = 0;
        while m < n && plan.len() < 60 {
            let len = 1 + r.n(4);
            let hand = if w.hands { [0, 1, 2, 2][r.n(4)] } else { 2 };
            for _ in 0..1 + r.n(6) {
                plan.push((m, (m + len).min(n), hand, r.f() < 0.3));
            }
            m = if r.f() < w.roam {
                r.n(n)
            } else if r.f() < 0.3 {
                m
            } else {
                m + len
            };
        }
    } else {
        plan.push((0, n, if w.hands { r.n(2) as u8 } else { 2 }, false));
    }
    let mut out: Vec<Hit> = vec![];
    let mut parts = vec![];
    let mut now = 1.0;
    for (a, b, hand, cut) in plan {
        let mut hs: Vec<Hit> = bars[a..b]
            .iter()
            .flatten()
            .filter(|h| hand == 2 || h.3 == hand)
            .copied()
            .collect();
        hs.sort_by(|x, y| x.0.total_cmp(&y.0));
        if hs.is_empty() {
            continue;
        }
        if cut {
            hs.truncate(1 + r.n(hs.len()));
        }
        let _ = start;
        parts.push((now - 0.1, a, b));
        let mut base = now - hs[0].0 * w.slow;
        let (mut i, mut fixes) = (0, 0);
        while i < hs.len() {
            let h = hs[i];
            if i > 0 && h.0 - hs[i - 1].0 > 0.05 && r.f() < w.hesitate {
                base += r.f() * 2.0;
            }
            let t = base + h.0 * w.slow;
            now = now.max(t);
            i += 1;
            if r.f() < w.err {
                let x = r.f();
                let k = (h.1 as i32 + [-2, -1, 1, 2, -1, 1, -12, 12, 3, -4][r.n(10)]).clamp(21, 108)
                    as u8;
                if x < 0.5 {
                    out.push(Hit(t, k, h.2, h.3, h.4, true));
                } else if x < 0.75 {
                    out.push(h_at(h, t));
                    out.push(Hit(t + 0.03, k, h.2, h.3, h.4, true));
                } // 其余是漏掉
                if r.f() < w.fix && fixes < 200 {
                    fixes += 1;
                    // 停一下，重弹这个音、退几个音，或退到小节开头
                    let back = match r.f() {
                        x if x < 0.4 => i - 1,
                        x if x < 0.75 => i.saturating_sub(2 + r.n(8)),
                        _ => hs.iter().position(|q| q.2 == h.2).unwrap(),
                    };
                    now = t + 0.15 + r.f() * 0.8;
                    base = now - hs[back].0 * w.slow;
                    i = back;
                }
                continue;
            }
            out.push(h_at(h, t));
        }
        now += 0.3 + r.f() * 2.0;
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    (out, parts)
}
fn h_at(h: Hit, t: f64) -> Hit {
    Hit(t, h.1, h.2, h.3, h.4, false)
}

#[derive(Default, Clone)]
struct Tally {
    notes: usize,
    bar: usize,
    near: usize,
    line: usize,
    twin: usize,
    wild: usize,
    moves: usize,
    waits: Vec<usize>,
    lost: usize,
    turns: usize,
    bad: usize,
    page: usize,
    us: f64,
    /// 弹错的音；其中标出来的、当场就标的、标对地方的；弹对却标了的、后来撤掉的
    slips: [usize; 7],
}
impl Tally {
    fn add(&mut self, o: &Tally) {
        self.notes += o.notes;
        self.bar += o.bar;
        self.near += o.near;
        self.line += o.line;
        self.twin += o.twin;
        self.wild += o.wild;
        self.moves += o.moves;
        self.waits.extend(&o.waits);
        self.lost += o.lost;
        self.turns += o.turns;
        self.bad += o.bad;
        self.page += o.page;
        self.us += o.us;
        for (a, b) in self.slips.iter_mut().zip(o.slips) {
            *a += b;
        }
    }
    fn say(&mut self, name: &str) {
        self.waits.sort();
        let q = |p: f64| {
            self.waits
                .get((self.waits.len() as f64 * p) as usize)
                .copied()
                .unwrap_or(0)
        };
        let n = self.notes.max(1) as f64;
        println!(
            "{name:<22} {:>7} bar {:5.1} ±1 {:5.1} line {:5.1} twin {:4.1} leaps {:5.2} moves {:>5} found {}/{}/{} never {} {:.0}us | page {:5.1} turns {} wrong {} ({:.2}/1000)",
            self.notes,
            self.bar as f64 / n * 100.0,
            self.near as f64 / n * 100.0,
            self.line as f64 / n * 100.0,
            self.twin as f64 / n * 100.0,
            self.wild as f64 / n * 1000.0,
            self.moves,
            q(0.5),
            q(0.9),
            q(0.99),
            self.lost,
            self.us / n,
            self.page as f64 / n * 100.0,
            self.turns,
            self.bad,
            self.bad as f64 / n * 1000.0
        );
        let [all, seen, once, place, wrong, gone, lost] = self.slips.map(|x| x as f64);
        println!(
            "  slips {all}: marked {:.1}% (at once {:.1}%, right place {:.1}%) | right notes marked {:.2}/1000, for long {:.2}/1000 | marks lost {:.1}%",
            seen / all.max(1.0) * 100.0,
            once / seen.max(1.0) * 100.0,
            place / seen.max(1.0) * 100.0,
            wrong / (n - all).max(1.0) * 1000.0,
            (wrong - gone) / (n - all).max(1.0) * 1000.0,
            lost / seen.max(1.0) * 100.0,
        );
    }
}

struct Piece {
    sc: Score,
    line: Vec<usize>,
    page: Vec<usize>,
    body: [Vec<u64>; 3],
}
fn piece(sc: Score) -> Piece {
    let sheet = Sheet::new(&sc, 105.0);
    let line: Vec<usize> = (0..sc.measures.len()).map(|m| sheet.system_of(m)).collect();
    // iPad 竖屏，默认字号
    let mut rd = Reader::new(&sc, PAD, 8.0, true, 0.0);
    let page = sc
        .measures
        .iter()
        .map(|m| {
            rd.update(0.0, m.start as f64);
            rd.page()
        })
        .collect();
    let body = [0u8, 1, 2].map(|h| {
        let mut body = vec![DefaultHasher::new(); sc.measures.len()];
        for p in sc.play.iter().filter(|p| h == 2 || p.hand == h) {
            let m = sc.measure_at(p.start);
            (p.start - sc.measures[m].start, p.midi).hash(&mut body[m]);
        }
        body.iter().map(|h| h.finish()).collect()
    });
    Piece {
        line,
        page,
        body,
        sc,
    }
}

const PAD: (f32, f32) = (834.0, 1194.0);

fn run(p: &Piece, hits: &[Hit], parts: &[(f64, usize, usize)], help: Help, paged: bool) -> Tally {
    let mut r = Reader::new(&p.sc, PAD, 8.0, paged, 0.0);
    let mut f = Listener::new(&p.sc, 0.0).unwrap();
    let mut part = 0;
    let mut t = Tally::default();
    let mut begun = hits.first().map_or(0, |h| h.2);
    let (mut seeking, mut old) = (None::<usize>, Some(0));
    let mut marked = vec![0u8; hits.len()];
    for (i, h) in hits.iter().enumerate() {
        t.slips[0] += h.5 as usize;
        while part < parts.len() && parts[part].0 <= h.0 {
            let (_, a, _) = parts[part];
            let before = part.checked_sub(1).map(|q| parts[q]);
            if before.is_none_or(|o| a != o.1 && a != o.2) {
                let at = p.sc.measures[a].start as f64;
                if help == Help::Tap {
                    f.place(at);
                    r.follow();
                    r.update(h.0, at);
                }
                while paged && help == Help::Look && r.page() != p.page[a] {
                    r.turn(if p.page[a] > r.page() { 1 } else { -1 }, false);
                }
            }
            part += 1;
        }
        let c = std::time::Instant::now();
        let was_page = r.page();
        // 界面每帧取一次音
        let (tick, next) = f.hear(h.1, (h.0 * 60.0).ceil() / 60.0, &mut r);
        t.us += c.elapsed().as_secs_f64() * 1e6;
        r.lead(h.0, tick as f64, next as f64);
        for s in r.slips.iter().filter(|s| s.sure) {
            let k = s.count as usize - 1;
            if marked[k] == 0 {
                marked[k] = 1;
                if hits[k].5 {
                    t.slips[1] += 1;
                    t.slips[2] += (k == i) as usize;
                    t.slips[3] += (s.tick == hits[k].4) as usize;
                } else {
                    t.slips[4] += 1;
                }
            }
        }
        // 几个音之内撤掉的，只是闪了一下
        for k in i.saturating_sub(8)..i {
            if marked[k] == 1 && !r.slips.iter().any(|s| s.count as usize == k + 1) {
                marked[k] = 2;
                t.slips[5 + hits[k].5 as usize] += 1;
            }
        }
        let m = p.sc.measure_at(tick);
        let page = r.page();
        // 小节线附近的音算哪边都行
        let near: Vec<usize> = hits[i.saturating_sub(12)..(i + 12).min(hits.len())]
            .iter()
            .filter(|q| (q.0 - h.0).abs() < 0.12)
            .map(|q| q.2)
            .collect();
        let ok = near.contains(&m);
        let by1 = near.iter().any(|&q| q.abs_diff(m) <= 1);
        if i > 0 && (h.2 < hits[i - 1].2 || h.2 > hits[i - 1].2 + 1) {
            if seeking.is_some() {
                t.lost += 1;
            }
            seeking = Some(0);
            t.moves += 1;
            begun = h.2;
        }
        if let Some(k) = seeking {
            if by1 && (ok || k > 0) {
                t.waits.push(k);
                seeking = None;
            } else {
                seeking = Some(k + 1);
            }
        }
        t.notes += 1;
        t.bar += ok as usize;
        t.near += by1 as usize;
        t.line += near.iter().any(|&q| p.line[q] == p.line[m]) as usize;
        t.twin += (!ok && {
            let n = if h.3 != 2 && hits[i.saturating_sub(8)..=i].iter().all(|q| q.3 == h.3) {
                h.3 as usize
            } else {
                2
            };
            let b = &p.body[n];
            (0..=h.2.saturating_sub(begun).min(4))
                .all(|d| m >= d && h.2 >= d && b[m - d] == b[h.2 - d])
        }) as usize;
        let was = old;
        // 提前翻过去的，接着就弹到那一页也算对
        let on = hits[i.saturating_sub(12)..]
            .iter()
            .take_while(|q| q.0 < h.0 + 2.0)
            .any(|q| q.0 > h.0 - 0.12 && p.page[q.2] == page);
        if page != was_page {
            t.turns += 1;
            t.bad += !on as usize;
        }
        t.page += on as usize;
        if was.is_some_and(|w| m != w && m != w + 1) && !by1 {
            t.wild += 1;
            if std::env::var("V").is_ok() {
                eprintln!(
                    "  {:.1}s note {i} true {} shown {:?} -> {m} twin {}",
                    h.0,
                    h.2,
                    was,
                    p.body[2][m] == p.body[2][h.2]
                );
            }
        }
        old = Some(m);
    }
    t
}

fn real(line: &str) -> Option<(Piece, Vec<Vec<Hit>>)> {
    let c: Vec<&str> = line.split('\t').collect();
    let x = std::fs::read_to_string(c[0]).ok()?;
    if x.matches("<cue").count() * 20 > x.matches("<note").count() {
        return None;
    }
    let sc = load_file(c[0].as_ref()).ok()?.1;
    let db: Vec<f64> = c[4].split(',').map(|x| x.parse().unwrap()).collect();
    let pick: usize = c[2].parse().ok()?;
    if sc.measures.len() != db.len() + pick || c[3] != "0" {
        return None;
    }
    let data = std::fs::read(c[1]).ok()?;
    let smf = midly::Smf::parse(&data).ok()?;
    let midly::Timing::Metrical(tpb) = smf.header.timing else {
        return None;
    };
    let (mut tempo, mut ev) = (vec![(0u64, 500000.0)], vec![]);
    for tr in &smf.tracks {
        let mut t = 0u64;
        for e in tr {
            t += e.delta.as_int() as u64;
            match e.kind {
                midly::TrackEventKind::Meta(midly::MetaMessage::Tempo(x)) => {
                    tempo.push((t, x.as_int() as f64))
                }
                midly::TrackEventKind::Midi {
                    message: midly::MidiMessage::NoteOn { key, vel },
                    ..
                } if vel > 0 => ev.push((t, key.as_int())),
                _ => {}
            }
        }
    }
    tempo.sort_by_key(|x| x.0);
    ev.sort();
    let mut out = vec![vec![]; sc.measures.len()];
    let (mut i, mut at, mut sec) = (0, 0u64, 0.0);
    for (t, k) in ev {
        while i + 1 < tempo.len() && tempo[i + 1].0 <= t {
            sec += (tempo[i + 1].0 - at) as f64 * tempo[i].1 / 1e6 / tpb.as_int() as f64;
            at = tempo[i + 1].0;
            i += 1;
        }
        let s = sec + (t - at) as f64 * tempo[i].1 / 1e6 / tpb.as_int() as f64;
        let m = (db.partition_point(|d| *d <= s + 0.04) + pick).saturating_sub(1);
        out[m].push(Hit(s, k, m, 2, 0, false));
    }
    Some((piece(sc), out))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let real_data = a[0] == "real";
    let items: Vec<String> = if real_data {
        std::fs::read_to_string(&a[1])
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    } else {
        a[1..].to_vec()
    };
    let keep = |i: usize| match std::env::var("HALF").as_deref() {
        Ok("0") => i.is_multiple_of(2),
        Ok("1") => i % 2 == 1,
        _ => true,
    };
    let fluent = Way {
        slow: 1.0,
        err: 0.0,
        fix: 0.0,
        loops: false,
        roam: 0.0,
        hands: false,
        hesitate: 0.0,
    };
    let some = Way {
        err: 0.03,
        fix: 0.5,
        hesitate: 0.01,
        slow: 1.2,
        ..fluent
    };
    let learn = Way {
        slow: 2.5,
        err: 0.08,
        fix: 0.6,
        loops: true,
        roam: 0.0,
        hands: false,
        hesitate: 0.08,
    };
    let roam = Way { roam: 1.0, ..learn };
    let ways: Vec<(&str, Way, Help)> = vec![
        ("as recorded", fluent, Help::None),
        ("3% wrong, goes back", some, Help::None),
        (
            "loops, clean",
            Way {
                loops: true,
                ..fluent
            },
            Help::None,
        ),
        ("loops, slow, 8% wrong", learn, Help::None),
        ("roams, slow, 8%", roam, Help::None),
        ("  … with a tap", roam, Help::Tap),
        ("  … turns there", roam, Help::Look),
        (
            "one hand",
            Way {
                hands: true,
                ..some
            },
            Help::None,
        ),
        (
            "loops, hands, 8%",
            Way {
                hands: true,
                ..learn
            },
            Help::None,
        ),
    ];
    let ways = &ways[..if real_data { 7 } else { 9 }];
    let next = std::sync::atomic::AtomicUsize::new(0);
    let all = std::sync::Mutex::new((vec![Tally::default(); ways.len()], 0));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(x) = items.get(i) else { break };
                    if !keep(i) {
                        continue;
                    }
                    let mut r = Rng(0x9E3779B97F4A7C15 ^ ((i as u64 + 1) * 7919));
                    let got = if real_data {
                        real(x)
                    } else {
                        load_file(x.as_ref()).ok().map(|(_, sc)| {
                            let b = synth(&sc, &mut r);
                            (piece(sc), b)
                        })
                    };
                    let Some((p, bars)) = got else { continue };
                    let mut mine = vec![];
                    for (name, w, help) in ways {
                        let mut r = Rng(r.0);
                        let (hits, parts) = practise(&bars, *w, &mut r);
                        let t = run(
                            &p,
                            &hits,
                            &parts,
                            *help,
                            std::env::var_os("SCROLL").is_none(),
                        );
                        if std::env::var("EACH").is_ok() {
                            println!(
                                "{:.1}\t{:.2}\t{}\t{name}\t{x:.90}",
                                t.near as f64 / t.notes.max(1) as f64 * 100.0,
                                t.wild as f64 * 1000.0 / t.notes.max(1) as f64,
                                t.notes
                            );
                        }
                        mine.push(t);
                    }
                    let mut g = all.lock().unwrap();
                    g.1 += 1;
                    for (a, b) in g.0.iter_mut().zip(&mine) {
                        a.add(b);
                    }
                }
            });
        }
    });
    let mut g = all.into_inner().unwrap();
    println!("{} pieces", g.1);
    for (t, w) in g.0.iter_mut().zip(ways) {
        t.say(w.0);
    }
}
