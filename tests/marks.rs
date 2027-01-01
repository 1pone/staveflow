//! 连线、指法、装饰音、琶音、奏法：读得对、弹得对、画得出来。

use staveflow::{
    engrave::{Engraving, Shape2},
    import_xml::parse,
    score::*,
    sheet::Sheet,
};

/// 一个音：音高、时值（一个四分音符是 4）、<notations> 里的内容。时值 0 是倚音，音高前的 + 表示和弦音。
fn note(pitch: &str, dur: u32, voice: u32, staff: u32, marks: &str) -> String {
    let p = pitch.trim_start_matches('+');
    let b = p.as_bytes();
    let alter = match b.len() {
        2 => "",
        _ if b[1] == b'#' => "<alter>1</alter>",
        _ => "<alter>-1</alter>",
    };
    let ty = match dur {
        0 => "16th",
        1 => "16th",
        2 => "eighth",
        4 => "quarter",
        8 => "half",
        _ => "whole",
    };
    format!(
        "<note>{}{}<pitch><step>{}</step>{alter}<octave>{}</octave></pitch>{}<voice>{voice}</voice><type>{ty}</type><staff>{staff}</staff><notations>{marks}</notations></note>",
        if dur == 0 { "<grace/>" } else { "" },
        if pitch.starts_with('+') {
            "<chord/>"
        } else {
            ""
        },
        b[0] as char,
        b[b.len() - 1] as char,
        if dur == 0 {
            String::new()
        } else {
            format!("<duration>{dur}</duration>")
        },
    )
}

const BACK: &str = "<backup><duration>16</duration></backup>";

fn score(composer: &str, key: i32, bars: &[String]) -> Score {
    let bars: String = bars
        .iter()
        .map(|b| format!("<measure>{b}</measure>"))
        .collect();
    let head = format!(
        "<attributes><divisions>4</divisions><key><fifths>{key}</fifths></key><staves>2</staves></attributes><sound tempo=\"60\"/>"
    );
    let bars = bars.replacen("<measure>", &format!("<measure>{head}"), 1);
    parse(&format!(
        "<score-partwise><identification><creator type=\"composer\">{composer}</creator></identification><part>{bars}</part></score-partwise>"
    ))
    .unwrap()
}

/// 一个音带着记号弹出来的音高。
fn played(composer: &str, key: i32, pitch: &str, dur: u32, marks: &str) -> Vec<u8> {
    let s = score(composer, key, &[note(pitch, dur, 1, 1, marks)]);
    let mut t = 0;
    for p in &s.play {
        // 一个接一个，中间不断开
        assert_eq!(p.start, t);
        t = p.end;
    }
    assert_eq!(t, i64::from(dur) * TPQ / 4);
    s.play.iter().map(|p| p.midi).collect()
}

fn orn(x: &str) -> String {
    format!("<ornaments>{x}</ornaments>")
}

#[test]
fn ornaments_are_played() {
    let p = |key, pitch, x: &str| played("Chopin", key, pitch, 4, &orn(x));
    assert_eq!(p(0, "C5", "<inverted-mordent/>"), [72, 74, 72]);
    assert_eq!(p(0, "C5", "<mordent/>"), [72, 71, 72]);
    assert_eq!(p(0, "C5", "<turn/>"), [74, 72, 71, 72]);
    assert_eq!(p(0, "C5", "<inverted-turn/>"), [71, 72, 74, 72]);
    assert_eq!(p(0, "C5", "<delayed-turn/>"), [72, 74, 72, 71, 72]);
    // 邻音按调号走，写了升降号的照写的
    assert_eq!(p(0, "E5", "<inverted-mordent/>"), [76, 77, 76]);
    assert_eq!(p(1, "E5", "<inverted-mordent/>"), [76, 78, 76]);
    let flat = "<inverted-mordent/><accidental-mark>flat</accidental-mark>";
    assert_eq!(p(0, "C5", flat), [72, 73, 72]);
    let low = "<turn/><accidental-mark placement=\"below\">flat</accidental-mark>";
    assert_eq!(p(0, "C5", low), [74, 72, 70, 72]);
}

#[test]
fn trills_fit_the_note() {
    let trill = orn("<trill-mark/>");
    // 浪漫派从主音开始、收在主音上；巴赫从上方音开始
    let v = played("Frédéric Chopin", 0, "C5", 4, &trill);
    assert!((11..=14).contains(&v.len()) && v.len() % 2 == 1, "{v:?}");
    assert!(
        v.iter()
            .enumerate()
            .all(|(i, m)| *m == if i % 2 == 0 { 72 } else { 74 })
    );
    let v = played("Johann Sebastian Bach", 0, "C5", 4, &trill);
    assert!(
        v.len().is_multiple_of(2) && v[0] == 74 && v[v.len() - 1] == 72,
        "{v:?}"
    );
    // 很短的音也至少有三个
    assert_eq!(played("Chopin", 0, "C5", 1, &trill), [72, 74, 72]);

    // 延音线连着的一起颤，后面的倚音收尾时让出来
    let s = score(
        "Chopin",
        0,
        &[
            note("C5", 16, 1, 1, &trill).replace("<voice>", "<tie type=\"start\"/><voice>"),
            note("C5", 8, 1, 1, "").replace("<voice>", "<tie type=\"stop\"/><voice>")
                + &note("B4", 0, 1, 1, "")
                + &note("C5", 0, 1, 1, "")
                + &note("D5", 8, 1, 1, ""),
        ],
    );
    let end = 6 * TPQ;
    let quick: Vec<_> = s
        .play
        .iter()
        .filter(|p| p.end - p.start < TPQ / 9)
        .collect();
    assert!(quick.len() > 60);
    let graces = end - 2 * (TPQ / 8);
    let last = s.play.iter().rposition(|p| p.end <= graces).unwrap();
    assert_eq!((s.play[last].end, s.play[last].midi), (graces, 72));
    let tail: Vec<u8> = s.play[last + 1..].iter().map(|p| p.midi).collect();
    assert_eq!(tail, [71, 72, 74]);
}

#[test]
fn a_wavy_line_trills_every_note_below_it() {
    // 肖邦 Op. 62 No. 1：一条波浪线盖住几个音，收尾写在最后一个要颤的音上
    let start = orn("<trill-mark/><wavy-line type=\"start\"/>");
    let stop = orn("<wavy-line type=\"stop\"/>");
    let bar = note("E5", 4, 1, 1, &start)
        + &note("D5", 4, 1, 1, "")
        + &note("C5", 4, 1, 1, &stop)
        + &note("B4", 4, 1, 1, "")
        + BACK
        + &note("C4", 4, 2, 1, "")
        + &note("E4", 4, 2, 1, "");
    let s = score("Chopin", 0, &[bar]);
    let count = |midi: u8, beat: i64| {
        let at = |p: &&PlayNote| p.midi == midi && p.start / TPQ == beat;
        s.play.iter().filter(at).count()
    };
    assert!(count(76, 0) > 4 && count(74, 1) > 4 && count(72, 2) > 4);
    // 后面的音和别的声部照常
    assert_eq!([count(71, 3), count(60, 0), count(64, 1)], [1, 1, 1]);
}

#[test]
fn an_ornament_belongs_to_the_top_of_the_chord() {
    let s = score(
        "Chopin",
        0,
        &[note("C5", 4, 1, 1, &orn("<mordent/>")) + &note("+E5", 4, 1, 1, "")],
    );
    let of = |m| s.play.iter().filter(|p| p.midi == m).count();
    assert_eq!((of(72), of(76), of(74)), (1, 2, 1));
}

#[test]
fn accidentals_of_the_bar_count_for_ornaments() {
    let s = score(
        "Chopin",
        0,
        &[
            note("Db5", 4, 1, 1, "") + &note("C5", 4, 1, 1, &orn("<inverted-mordent/>")),
            note("C5", 4, 1, 1, &orn("<inverted-mordent/>")),
        ],
    );
    let v: Vec<u8> = s.play.iter().map(|p| p.midi).collect();
    assert_eq!(v, [73, 72, 73, 72, 72, 74, 72]);
}

#[test]
fn arpeggios_spread_upwards() {
    let a = |n: &str| format!("<arpeggiate {n}/>");
    let both = |left: &str, right: &str| {
        let s = score(
            "Chopin",
            0,
            &[note("E5", 16, 1, 1, right)
                + &note("+G5", 16, 1, 1, right)
                + BACK
                + &note("C3", 16, 5, 2, left)
                + &note("+G3", 16, 5, 2, left)],
        );
        assert!(s.play.iter().all(|p| p.end == 4 * TPQ));
        s.play
            .iter()
            .map(|p| (p.midi, p.start > 0))
            .collect::<Vec<_>>()
    };
    // 一条波浪线贯穿两行谱表：从最低音一路上去
    let one = both(&a("number=\"1\""), &a("number=\"1\""));
    assert_eq!(one, [(48, false), (55, true), (76, true), (79, true)]);
    // 各弹各的：两只手同时开始
    for v in [
        both(&a("number=\"1\""), &a("number=\"2\"")),
        both(&a(""), &a("")),
    ] {
        assert_eq!(v, [(48, false), (76, false), (55, true), (79, true)]);
    }
    let down = both(&a("number=\"1\" direction=\"down\""), "");
    assert_eq!(down[..3], [(55, false), (76, false), (79, false)]);
}

#[test]
fn articulations_shape_the_sound() {
    let art = |x: &str| format!("<articulations>{x}</articulations>");
    let s = score(
        "Chopin",
        0,
        &[note("C5", 4, 1, 1, &art("<staccato/>"))
            + &note("D5", 4, 1, 1, &art("<staccato/><tenuto/>"))
            + &note("E5", 4, 1, 1, &art("<accent/>"))
            + &note("F5", 4, 1, 1, &art("<staccatissimo/>"))],
    );
    let len: Vec<i64> = s
        .play
        .iter()
        .map(|p| (p.end - p.start) * 100 / TPQ)
        .collect();
    assert_eq!(len, [50, 75, 100, 35]);
    assert!(s.play[2].vel > s.play[1].vel);
}

/// 各条连线两端的音高。
fn ends(s: &Score) -> Vec<(u8, u8)> {
    s.slurs
        .iter()
        .map(|x| (s.notes[x.from].midi, s.notes[x.to].midi))
        .collect()
}

fn slur(t: &str, n: u32) -> String {
    format!("<slur type=\"{t}\" number=\"{n}\"/>")
}

#[test]
fn slurs_find_their_ends() {
    // 从下声部连到上声部：终点在文件里写在前面
    let s = score(
        "",
        0,
        &[
            note("C5", 8, 1, 1, "")
                + &note("D5", 8, 1, 1, &slur("stop", 1))
                + BACK
                + &note("E4", 16, 2, 1, &slur("start", 1)),
            note("F5", 8, 1, 1, &slur("start", 1)) + &note("G5", 8, 1, 1, &slur("stop", 1)),
        ],
    );
    assert_eq!(ends(&s), [(64, 74), (77, 79)]);
    // MuseScore 在一个小节里让两个声部先后用同一个编号
    let both = |v, a, b| note(a, 8, v, 1, &slur("start", 1)) + &note(b, 8, v, 1, &slur("stop", 1));
    let s = score("", 0, &[both(1, "C6", "D6") + BACK + &both(2, "C4", "D4")]);
    assert_eq!(ends(&s), [(84, 86), (60, 62)]);
    // 一条接一条，共用中间的音；倚音连到主音
    let s = score(
        "",
        0,
        &[
            note("C5", 8, 1, 1, &slur("start", 1))
                + &note("D5", 0, 1, 1, &slur("start", 2))
                + &note(
                    "E5",
                    8,
                    1,
                    1,
                    &(slur("stop", 2) + &slur("start", 1) + &slur("stop", 1)),
                ),
            note("F5", 16, 1, 1, &slur("stop", 1)),
        ],
    );
    assert_eq!(ends(&s), [(72, 76), (74, 76), (76, 77)]);
}

#[test]
fn repeats_keep_slurs_apart() {
    let back = "<barline location=\"right\"><repeat direction=\"backward\"/></barline>";
    let bar = note("C5", 8, 1, 1, &slur("start", 1)) + &note("D5", 8, 1, 1, &slur("stop", 1));
    let s = score("", 0, &[bar + back, note("E5", 16, 1, 1, "")]);
    assert_eq!(ends(&s), [(72, 74), (72, 74)]);
    assert!(
        s.slurs
            .iter()
            .all(|x| s.notes[x.to].start - s.notes[x.from].start == 2 * TPQ)
    );
}

#[test]
fn everything_is_drawn() {
    let fingers = "<technical><fingering>4</fingering><fingering substitution=\"yes\">3</fingering></technical>";
    let bar = note("C5", 4, 1, 1, &(slur("start", 1) + fingers))
        + &note(
            "G5",
            4,
            1,
            1,
            &orn("<trill-mark/><wavy-line type=\"start\"/>"),
        )
        + &note("A5", 4, 1, 1, &orn("<wavy-line type=\"stop\"/>"))
        + &note(
            "B5",
            4,
            1,
            1,
            "<fermata/><articulations><staccato/><accent/></articulations>",
        )
        + BACK
        + &note("C3", 16, 5, 2, "<arpeggiate/>")
        + &note("+G3", 16, 5, 2, "<arpeggiate/>");
    let last = note("C5", 16, 1, 1, &slur("stop", 1));
    let plain = note("D5", 16, 1, 1, "");
    let mut bars = vec![bar];
    bars.extend(vec![plain; 30]);
    bars.push(last);
    let s = score("", 0, &bars);
    let strip = Engraving::new(&s);
    let count = |prims: &[staveflow::engrave::Prim], c: u32| {
        let is =
            |p: &&staveflow::engrave::Prim| matches!(p.s, Shape2::Glyph(g, ..) if g as u32 == c);
        prims.iter().filter(is).count()
    };
    let sheet = Sheet::new(&s, 60.0);
    assert!(sheet.systems.len() > 2);
    for prims in [strip.prims(), &sheet.prims] {
        for c in [0xED14, 0xED13, 0xE566, 0xE4C0, 0xE4A2, 0xE4A0] {
            assert_eq!(count(prims, c), 1, "{c:X}");
        }
        assert!(count(prims, 0xEAA4) > 2 && count(prims, 0xEAA9) > 1);
    }
    // 连线跨几行就画几段，每段都在自己那一行里
    for y in &sheet.systems {
        let arcs: Vec<_> = sheet.prims[y.prims.clone()]
            .iter()
            .filter_map(|p| match p.s {
                Shape2::Tie(a, b, ..) => Some((a, b)),
                _ => None,
            })
            .collect();
        assert_eq!(arcs.len(), 1);
        assert!(arcs[0].0 > 0.0 && arcs[0].1 <= y.right + 0.1);
    }
}

/// 记号不压在音头上。
#[test]
fn marks_stay_clear_of_the_notes() {
    let bar = |up: bool| {
        let run = if up {
            ["C5", "E5", "G5", "C6", "E6", "C6", "G5", "E5"]
        } else {
            ["C6", "A5", "F5", "D5", "B4", "D5", "F5", "A5"]
        };
        let f = |i: usize| {
            format!(
                "<technical><fingering>{}</fingering></technical>",
                i % 5 + 1
            )
        };
        let v: String = (0..8)
            .map(|i| {
                let mut m = f(i);
                if i == 0 {
                    m += &slur("start", 1);
                } else if i == 7 {
                    m += &slur("stop", 1);
                }
                note(run[i], 2, 1, 1, &m)
            })
            .collect();
        let low: String = ["C3", "C4", "E4", "G4"]
            .iter()
            .enumerate()
            .map(|(i, p)| {
                note(
                    p,
                    4,
                    5,
                    2,
                    &f(i).replace("<fingering>", "<fingering placement=\"above\">"),
                )
            })
            .collect();
        v + BACK + &low
    };
    let bars: Vec<_> = (0..8).map(|i| bar(i % 2 == 0)).collect();
    let s = score("", 0, &bars);
    let e = Engraving::new(&s);
    let boxes = |from: u32, to: u32, w: f32, up: f32, down: f32| {
        e.prims()
            .iter()
            .filter_map(move |p| match p.s {
                Shape2::Glyph(c, x, y, _) if (from..=to).contains(&(c as u32)) => {
                    Some([x, y - up, x + w, y + down])
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let heads = boxes(0xE0A2, 0xE0A4, 1.1, 0.45, 0.45);
    let digits = boxes(0xED10, 0xED15, 0.8, 1.0, 0.0);
    assert_eq!(digits.len(), 96);
    for d in &digits {
        for h in &heads {
            let apart = d[0] >= h[2] || h[0] >= d[2] || d[1] >= h[3] || h[1] >= d[3];
            assert!(apart, "{d:?} {h:?}");
        }
    }
}
