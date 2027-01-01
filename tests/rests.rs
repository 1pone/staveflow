//! 休止符和符尾不压到别的符号，用字体里的真实外框检查。

use staveflow::{
    engrave::{Engraving, Prim, Shape2},
    library::{Library, load_file},
    score::*,
    sheet::Sheet,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 左、上、右、下
type Box = [f32; 4];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Rest,
    Head,
    Dot,
    Accidental,
    Stem,
    Flag,
    Bar,
}

fn boxes(prims: &[Prim]) -> Vec<(Kind, Box)> {
    let data = include_bytes!("../assets/font/Bravura.otf");
    let face = ttf_parser::Face::parse(data, 0).unwrap();
    let k = 4.0 / f32::from(face.units_per_em());
    let one = |p: &Prim| match p.s {
        Shape2::Glyph(c, x, y, s) => {
            let kind = match c as u32 {
                0xE4E3..=0xE4EA => Kind::Rest,
                0xE0A2..=0xE0A4 => Kind::Head,
                0xE1E7 => Kind::Dot,
                0xE240..=0xE249 => Kind::Flag,
                0xE260..=0xE264 if p.tint.is_some() => Kind::Accidental,
                _ => return None,
            };
            let b = face.glyph_bounding_box(face.glyph_index(c)?)?;
            let at = |v: i16| f32::from(v) * k * s;
            let b = [
                x + at(b.x_min),
                y - at(b.y_max),
                x + at(b.x_max),
                y - at(b.y_min),
            ];
            Some((kind, b))
        }
        Shape2::Line(x0, y0, x1, y1, t) if x0 == x1 => {
            let kind = if p.tint.is_some() {
                Kind::Stem
            } else {
                Kind::Bar
            };
            // 八度记号末尾的小竖线不算
            ((y1 - y0).abs() > 1.0)
                .then_some((kind, [x0 - t / 2.0, y0.min(y1), x0 + t / 2.0, y0.max(y1)]))
        }
        _ => None,
    };
    let mut v: Vec<_> = prims.iter().filter_map(one).collect();
    v.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
    v
}

/// 休止符、符尾和别的符号相碰的地方：哪两种，横坐标在哪里。
fn clashes(prims: &[Prim]) -> Vec<(Kind, Kind, f32)> {
    let v = boxes(prims);
    let mut out = vec![];
    for (i, (ka, a)) in v.iter().enumerate() {
        for (kb, b) in v[i + 1..].iter().take_while(|(_, b)| b[0] < a[2] - 0.03) {
            if a[1] > b[3] - 0.03 || b[1] > a[3] - 0.03 {
                continue;
            }
            match (ka, kb) {
                (Kind::Rest, k) | (k, Kind::Rest) => out.push((Kind::Rest, *k, a[0])),
                // 只管伸到后面的音和小节线上的符尾
                (Kind::Flag, Kind::Bar | Kind::Accidental) => out.push((*ka, *kb, a[0])),
                _ => {}
            }
        }
    }
    out
}

fn scores() -> Vec<(String, Score)> {
    let lib = Library::open(Some("/nonexistent".into())).unwrap();
    let mut v: Vec<_> = lib
        .items
        .iter()
        .map(|i| (i.score.title.clone(), (*i.score).clone()))
        .collect();
    // SCORES 指定文件夹时，把里面的乐谱也查一遍
    if let Some(d) = std::env::var_os("SCORES") {
        let mut files = vec![];
        walk(Path::new(&d), &mut files);
        files.sort();
        for f in files {
            v.push((f.display().to_string(), load_file(&f).unwrap().1));
        }
    }
    v
}

fn walk(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|e| e == "mxl") {
            out.push(p);
        }
    }
}

#[test]
fn library_rests_and_flags_are_clear() {
    let mut count: BTreeMap<(&str, Kind, Kind), usize> = BTreeMap::new();
    let mut rests = 0;
    for (name, sc) in scores() {
        let mut check = |what: &'static str, at: String, prims: &[Prim]| {
            for (a, b, x) in clashes(prims) {
                // 横幅里音的位置跟着时间走，临时记号多时仍可能碰到前面的符尾
                if what == "banner" && b == Kind::Accidental && a == Kind::Flag {
                    continue;
                }
                *count.entry((what, a, b)).or_default() += 1;
                if std::env::var_os("SCORES").is_some() {
                    println!("{what} {a:?} {b:?} {name} {at} x {x:.1}");
                }
            }
        };
        check("banner", String::new(), Engraving::new(&sc).prims());
        for w in [60.0, 110.0] {
            let sheet = Sheet::new(&sc, w);
            // 长到一行放不下的小节会整体压缩，不在此列
            for s in sheet.systems.iter().filter(|s| s.measures.len() > 1) {
                let p = &sheet.prims[s.prims.clone()];
                rests += boxes(p).iter().filter(|b| b.0 == Kind::Rest).count();
                let at = format!("w{w} m{}", sc.measures[s.measures.start].number);
                check("sheet", at, p);
            }
        }
    }
    assert!(rests > 100 && count.is_empty(), "{rests} {count:?}");
}

fn note(start: i64, dur: i64, base: u8, step: i32, voice: u16) -> Note {
    Note {
        start,
        dur,
        midi: 60,
        step,
        alter: 0,
        staff: 0,
        voice,
        shape: Shape { base, dots: 0 },
        stem_up: None,
        beam: Beam::None,
        tie_start: false,
        tie_stop: false,
        grace: 0,
        tuplet: None,
        accidental: None,
        vel: 80,
        ottava: 0,
        marks: None,
    }
}

fn rest(start: i64, dur: i64, base: u8, voice: u16) -> Rest {
    Rest {
        start,
        dur,
        staff: 0,
        voice,
        shape: Shape { base, dots: 0 },
        full_measure: false,
    }
}

/// 一个 4/4 小节排成一行后的图元。
fn bar(notes: Vec<Note>, rests: Vec<Rest>) -> Vec<Prim> {
    let raw = RawMeasure {
        number: "1".into(),
        len: 4 * TPQ,
        notes,
        rests,
        ..Default::default()
    };
    Sheet::new(&Score::from_raw("t".into(), String::new(), &[raw]), 60.0).prims
}

/// 各个休止符的 y。
fn rest_ys(p: &[Prim]) -> Vec<f32> {
    p.iter()
        .filter_map(|p| match p.s {
            Shape2::Glyph(c, _, y, _) if (0xE4E3..=0xE4EA).contains(&(c as u32)) => Some(y),
            _ => None,
        })
        .collect()
}

// 高音谱表五条线是 E4 到 F5，第三线 B4 的 step 是 34
const MIDDLE: i32 = 34;

#[test]
fn a_lone_voice_rests_in_the_middle() {
    let p = bar(
        vec![note(TPQ, TPQ, 2, MIDDLE + 6, 1)],
        vec![rest(0, TPQ, 2, 1), rest(2 * TPQ, 2 * TPQ, 1, 1)],
    );
    assert_eq!(rest_ys(&p), [2.0, 2.0]);
}

#[test]
fn rests_move_to_the_side_of_their_voice() {
    // 同一个音长时间响着，另一声部的休止符跟着自己后面的音走
    for (own, up) in [(MIDDLE + 4, true), (MIDDLE - 6, false)] {
        for voice in [1, 3] {
            let p = bar(
                vec![
                    note(0, 4 * TPQ, 0, MIDDLE, 2),
                    note(TPQ, 3 * TPQ, 1, own, voice),
                ],
                vec![rest(0, TPQ, 2, voice)],
            );
            let y = rest_ys(&p)[0];
            assert!(if up { y <= 0.0 } else { y >= 4.0 }, "{y}");
            assert_eq!(y.fract(), 0.0);
            assert_eq!(clashes(&p), []);
        }
    }
}

#[test]
fn equal_rests_of_two_voices_are_drawn_once() {
    let last = |v| note(TPQ, 3 * TPQ, 1, MIDDLE + 6 - 4 * i32::from(v), v);
    let p = bar(
        vec![last(1), last(2)],
        vec![rest(0, TPQ, 2, 1), rest(0, TPQ, 2, 2)],
    );
    assert_eq!(rest_ys(&p), [2.0]);
    // 长短不同就都要画，各让一边
    let p = bar(
        vec![last(1), last(2)],
        vec![rest(0, TPQ, 2, 1), rest(0, TPQ / 2, 3, 2)],
    );
    let y = rest_ys(&p);
    assert!(y.len() == 2 && y[0] < 2.0 && y[1] > 2.0, "{y:?}");
    assert_eq!(clashes(&p), []);
}

#[test]
fn a_half_rest_outside_the_staff_gets_a_line() {
    let lines = |low: i32| {
        let p = bar(
            vec![
                note(0, 4 * TPQ, 0, low, 1),
                note(2 * TPQ, 2 * TPQ, 1, low - 4, 2),
            ],
            vec![rest(0, 2 * TPQ, 1, 2)],
        );
        assert_eq!(clashes(&p), []);
        let (x, y) = p
            .iter()
            .find_map(|p| match p.s {
                Shape2::Glyph('\u{E4E4}', x, y, _) => Some((x, y)),
                _ => None,
            })
            .unwrap();
        let under = |p: &&Prim| matches!(p.s, Shape2::Line(a, b, c, d, _) if b == y && d == y && a < x && x < c && c - a < 2.0);
        (y, p.iter().filter(under).count())
    };
    assert_eq!(lines(MIDDLE + 2), (4.0, 0));
    let (y, n) = lines(MIDDLE - 5);
    assert!(y > 4.0 && n == 1, "{y} {n}");
}

#[test]
fn flags_have_room_before_the_next_sign() {
    // 一小节挤满单个的八分音符，后面都带升号，拉伸得最紧
    let notes = (0..8)
        .map(|i| Note {
            accidental: Some(1),
            ..note(i * TPQ / 2, TPQ / 2, 3, MIDDLE - 3, 1)
        })
        .collect();
    let raw = RawMeasure {
        number: "1".into(),
        len: 4 * TPQ,
        notes,
        ..Default::default()
    };
    let sc = Score::from_raw("t".into(), String::new(), &vec![raw; 12]);
    for w in [50.0, 64.0, 80.0, 110.0] {
        let sheet = Sheet::new(&sc, w);
        for s in &sheet.systems {
            assert_eq!(clashes(&sheet.prims[s.prims.clone()]), [], "{w}");
        }
    }
}
