//! 力度：读得对、弹出来的轻重对、画得出来又不压到别的东西。

use staveflow::{
    dynamics::{Kind, Run, Sweep},
    engrave::{Engraving, Shape2},
    import_xml::parse,
    library::Library,
    score::*,
    sheet::Sheet,
};

fn sample() -> Score {
    parse(include_str!("data/dynamics.musicxml")).unwrap()
}

/// 第 bar 小节（从 1 数）某只手每个音的轻重。
fn vels(s: &Score, bar: usize, hand: u8) -> Vec<u8> {
    let m = &s.measures[bar - 1];
    s.play
        .iter()
        .filter(|p| p.hand == hand && (m.start..m.start + m.len).contains(&p.start))
        .map(|p| p.vel)
        .collect()
}

#[test]
fn everything_is_read() {
    let d = sample().dynamics;
    let texts: Vec<String> = d
        .texts
        .iter()
        .filter_map(|t| match &t.kind {
            Kind::Text(r) => Some(r),
            _ => None,
        })
        .map(|r| {
            let of = |r: &Run| match r {
                Run::Sign(s) => format!("[{s}]"),
                Run::Words(w) => w.clone(),
            };
            r.iter().map(of).collect::<Vec<_>>().join(" ")
        })
        .collect();
    let want = [
        "[p]",
        "[f]",
        "poco a poco cresc.",
        "[ff]",
        "[sfz]",
        "più [f]",
        "[mp]",
        "[pp]",
        "dim.",
        "sempre [pp]",
        "[fp]",
    ];
    assert_eq!(texts, want);
    let spans: Vec<_> = d
        .spans
        .iter()
        .map(|s| (s.shape, s.from / TPQ, s.to / TPQ, s.staff))
        .collect();
    let want = [
        (Sweep::Cresc, 4, 8, 0),
        (Sweep::Dim, 9, 11, 0),
        (Sweep::Dashes, 12, 23, 0),
        (Sweep::Cresc, 28, 31, 1),
        (Sweep::Dim, 44, 48, 0),
    ];
    assert_eq!(spans, want);
}

#[test]
fn loudness_follows_the_signs() {
    let s = sample();
    let v = |bar, hand| vels(&s, bar, hand);
    // 写在两行谱表中间的管两只手；这份谱子两手一样疏密，不分主次
    assert_eq!(v(1, 0), [66; 4]);
    assert_eq!(v(1, 1), [66; 4]);
    // 渐强从 p 一路走到下一小节的 f
    let up = v(2, 0);
    assert!(up[0] == 66 && up.is_sorted() && up[3] > 82, "{up:?}");
    assert_eq!(v(2, 1), v(2, 0));
    assert_eq!(v(3, 0)[..2], [92, 92]);
    assert!(v(3, 0)[3] < 88, "{:?}", v(3, 0));
    // 文字和虚线跨三个小节，走到 ff
    let all = [v(4, 0), v(5, 0), v(6, 0)].concat();
    assert!(
        all.is_sorted() && all[11] == 103 && all[10] > all[0] + 12,
        "{all:?}"
    );
    // sfz 只强调一个音，不顶到头；più f 比原来更响
    let hit = v(7, 0);
    assert!((106..=115).contains(&hit[0]), "{hit:?}");
    assert!(hit[1] == 103 && hit[3] > 105, "{hit:?}");
    // 两只手各有各的力度
    assert_eq!(v(8, 0), [74; 4]);
    let left = v(8, 1);
    assert!(
        left[0] == 58 && left.is_sorted() && left[3] > 60,
        "{left:?}"
    );
    // dim. 后面没有写到哪里，也要轻下去
    let dim = v(9, 0);
    assert!(
        dim.is_sorted_by(|a, b| a >= b) && dim[3] < dim[0],
        "{dim:?}"
    );
    assert_eq!(v(10, 0)[..3], [58; 3]);
    // fp：一个响的音，后面是 p
    assert_eq!(v(11, 0), [88]);
    assert_eq!(v(12, 1).len(), 1);
}

#[test]
fn scores_without_dynamics_sound_as_before() {
    let note = "<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration></note>";
    let s = parse(&format!(
        "<score-partwise><part><measure>{note}{note}</measure></part></score-partwise>"
    ))
    .unwrap();
    assert!(s.dynamics.is_empty());
    assert!(s.play.iter().all(|p| p.vel == 80));
}

#[test]
fn a_long_trill_swells() {
    let xml = "<score-partwise><part><measure><attributes><divisions>1</divisions></attributes>\
        <direction><direction-type><dynamics><p/></dynamics></direction-type></direction>\
        <direction><direction-type><wedge type=\"crescendo\"/></direction-type></direction>\
        <note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><notations><ornaments><trill-mark/></ornaments></notations></note>\
        <direction><direction-type><wedge type=\"stop\"/></direction-type></direction></measure>\
        <measure><direction><direction-type><dynamics><ff/></dynamics></direction-type></direction>\
        <note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration></note></measure></part></score-partwise>";
    let v: Vec<u8> = parse(xml).unwrap().play.iter().map(|p| p.vel).collect();
    assert!(
        v.len() > 15 && v.is_sorted() && v[0] == 66 && v[v.len() - 2] > 95,
        "{v:?}"
    );
}

#[test]
fn signs_words_and_wedges_are_drawn() {
    let s = sample();
    let count = |prims: &[staveflow::engrave::Prim]| {
        let glyph = |a: u32, b: u32| {
            let hit = |c: char| (a..=b).contains(&(c as u32));
            prims
                .iter()
                .filter(|p| matches!(p.s, Shape2::Glyph(c, ..) if hit(c)))
                .count()
        };
        let wedge = |p: &&staveflow::engrave::Prim| {
            p.tint.is_none() && matches!(p.s, Shape2::Beam(_, _, _, _, t) if t < 0.2)
        };
        [
            glyph(0xE520, 0xE53D),
            glyph(0x21, 0xFF),
            prims.iter().filter(wedge).count(),
        ]
    };
    // 9 个力度记号；poco a poco cresc.、più、dim.、e dolce、sempre 的字母；4 个楔形各两条线
    let want = [9, 15 + 3 + 4 + 6 + 6, 8];
    assert_eq!(count(Engraving::new(&s).prims()), want);
    assert_eq!(count(&Sheet::new(&s, 300.0).prims), want);
    // 分行之后，跨行的楔形断成几段
    assert!(count(&Sheet::new(&s, 60.0).prims)[2] >= 8);
}

/// 力度不压到音头，也不伸出画面。
#[test]
fn dynamics_stay_clear_of_the_notes() {
    let lib = Library::open(Some("/nonexistent".into())).unwrap();
    let mut scores: Vec<Score> = lib.items.iter().map(|i| (*i.score).clone()).collect();
    scores.push(sample());
    for s in &scores {
        let e = Engraving::new(s);
        let heads: Vec<(f32, f32)> = (e.prims().iter())
            .filter_map(|p| match p.s {
                Shape2::Glyph('\u{E0A2}'..='\u{E0A4}', x, y, k) if k > 0.9 => Some((x, y)),
                _ => None,
            })
            .collect();
        for p in e.prims() {
            let Shape2::Glyph(c, x, y, _) = p.s else {
                continue;
            };
            if !(0xE520..=0xE53D).contains(&(c as u32)) {
                continue;
            }
            let hit = |h: &&(f32, f32)| {
                h.0 + 1.2 > x && h.0 < x + 1.2 && h.1 + 0.5 > y - 1.1 && h.1 - 0.5 < y
            };
            assert!(heads.iter().find(hit).is_none(), "{} {x} {y}", s.title);
            assert!(y > e.top && y < e.bottom, "{} {x} {y}", s.title);
        }
    }
}

/// 一个小节四个四分音符；at 是写在每个音前面的记号。
fn bar(at: [&str; 4]) -> String {
    let note = "<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration>\
                <type>quarter</type><staff>1</staff></note>";
    at.map(|d| format!("{d}{note}")).concat()
}

fn mark(what: &str) -> String {
    format!("<direction><direction-type>{what}</direction-type><staff>1</staff></direction>")
}

fn score(bars: &[String]) -> Score {
    let attributes = "<attributes><divisions>1</divisions><time><beats>4</beats>\
                      <beat-type>4</beat-type></time><staves>2</staves></attributes>";
    let bars: Vec<String> = bars
        .iter()
        .map(|b| format!("<measure>{b}</measure>"))
        .collect();
    let bars = bars
        .concat()
        .replacen("<measure>", &format!("<measure>{attributes}"), 1);
    parse(&format!(
        "<score-partwise><part>{bars}</part></score-partwise>"
    ))
    .unwrap()
}

/// 楔形起在第一个房子、收在第二个房子：到跳转的地方为止，不能一直拖下去。
#[test]
fn hairpins_end_where_the_music_jumps() {
    let dim = mark("<wedge type=\"diminuendo\"/>");
    let stop = mark("<wedge type=\"stop\"/>");
    let ending = |n: u8, kind: &str| format!("<ending number=\"{n}\" type=\"{kind}\"/>");
    let first = format!(
        "<barline location=\"left\">{}</barline>{}<barline location=\"right\">{}\
         <repeat direction=\"backward\"/></barline>",
        ending(1, "start"),
        bar(["", "", &dim, ""]),
        ending(1, "stop"),
    );
    let second = format!(
        "<barline location=\"left\">{}</barline>{}<barline location=\"right\">{}</barline>",
        ending(2, "start"),
        bar(["", &stop, "", ""]),
        ending(2, "stop"),
    );
    let s = score(&[bar([""; 4]), first, second, bar([""; 4])]);
    assert_eq!(s.measures.len(), 5);
    let spans: Vec<_> = s.dynamics.spans.iter().map(|s| (s.from, s.to)).collect();
    assert_eq!(spans, [(6 * TPQ, 8 * TPQ)]);
}

/// 同一处既有楔形又有文字时分两条线写，字母落在楔形中间时楔形断开。
#[test]
fn crowded_marks_do_not_overlap() {
    let cresc = mark("<wedge type=\"crescendo\"/>");
    let stop = mark("<wedge type=\"stop\"/>");
    let word = mark("<words>cresc.</words>");
    let p = mark("<dynamics><p/></dynamics>");
    let s = score(&[
        bar([&cresc, "", "", ""]),
        bar(["", &word, "", ""]),
        bar(["", "", &p, ""]),
        bar(["", "", "", &stop]),
    ]);
    for width in [40.0, 80.0, 160.0] {
        let sheet = Sheet::new(&s, width);
        let (mut glyphs, mut lines) = (vec![], vec![]);
        for (row, system) in sheet.systems.iter().enumerate() {
            for p in &sheet.prims[system.prims.clone()] {
                match p.s {
                    Shape2::Glyph(c, x, y, _) if c == '\u{E520}' || (c as u32) < 0x100 => {
                        glyphs.push((row, x, y - 0.6, y));
                    }
                    Shape2::Beam(x0, y0, x1, y1, t) if t < 0.2 => lines.push((row, x0, y0, x1, y1)),
                    _ => {}
                }
            }
        }
        assert_eq!(glyphs.len(), 7);
        assert!(lines.len() >= 4, "{width}");
        for &(row, x, top, bottom) in &glyphs {
            for &(r, x0, y0, x1, y1) in &lines {
                let y = y0 + (y1 - y0) * (x - x0) / (x1 - x0);
                let through = r == row && (x0..x1).contains(&x) && (top..bottom).contains(&y);
                assert!(!through, "{width}");
            }
        }
    }
}

/// 震音的每个音上都写着同一个力度时只画一个；sf 每次都要画。
#[test]
fn repeated_signs_are_drawn_once() {
    let times = |sign: &str| {
        let d = mark(&format!("<dynamics><{sign}/></dynamics>"));
        let note = "<note><pitch><step>C</step><octave>5</octave></pitch>\
                    <duration>1</duration><type>eighth</type><staff>1</staff></note>";
        let bar = format!("{d}{note}").repeat(8);
        let s = parse(&format!(
            "<score-partwise><part><measure><attributes><divisions>2</divisions></attributes>\
             {bar}</measure></part></score-partwise>"
        ))
        .unwrap();
        let signs = (Sheet::new(&s, 100.0).prims.into_iter())
            .filter(|p| matches!(p.s, Shape2::Glyph('\u{E520}'..='\u{E53D}', ..)));
        signs.count()
    };
    assert_eq!(times("pp"), 1);
    assert_eq!(times("sf"), 8);
}

/// 没写渐强却换了一两档的，提前靠过去；ff 接 pp 和写了 subito 的照旧突变。
#[test]
fn levels_change_gradually_unless_meant() {
    let sign = |s: &str| mark(&format!("<dynamics><{s}/></dynamics>"));
    let change = |from: &str, to: String| {
        let s = score(&[bar([&sign(from), "", "", ""]), bar([&to, "", "", ""])]);
        vels(&s, 1, 0)
    };
    let v = change("mp", sign("f"));
    assert!(v[..3] == [74; 3] && (77..=85).contains(&v[3]), "{v:?}");
    assert_eq!(change("ff", sign("pp")), [103; 4]);
    let sub =
        mark("<words>subito</words></direction-type><direction-type><dynamics><f/></dynamics>");
    assert_eq!(change("mp", sub), [74; 4]);
}

/// 左手弹和弦伴奏时比旋律轻一些；没写力度的谱子不受影响。
#[test]
fn the_accompaniment_is_lighter() {
    let chord = ["3", "4"].map(|o| {
        let chord = if o == "4" { "<chord/>" } else { "" };
        format!(
            "<note>{chord}<pitch><step>C</step><octave>{o}</octave></pitch>\
             <duration>1</duration><staff>2</staff></note>"
        )
    });
    let left = format!(
        "<backup><duration>4</duration></backup>{}",
        chord.concat().repeat(4)
    );
    let p = mark("<dynamics><p/></dynamics>");
    let s = score(&[bar([&p, "", "", ""]) + &left, bar([""; 4]) + &left]);
    assert_eq!(vels(&s, 1, 0), [66; 4]);
    assert_eq!(vels(&s, 1, 1), [60; 8]);
    let s = score(&[bar([""; 4]) + &left]);
    assert_eq!(vels(&s, 1, 0)[0], vels(&s, 1, 1)[0]);
}

/// 渐强里有按着不动的长音时，不把它的时间都算进去，到了 f 才不会跳一大截。
#[test]
fn a_held_note_does_not_hold_back_the_crescendo() {
    let note = |d: f32| {
        format!(
            "<note><pitch><step>C</step><octave>5</octave></pitch><duration>{d}</duration></note>"
        )
    };
    let p = mark("<dynamics><p/></dynamics>") + &mark("<wedge type=\"crescendo\"/>");
    let f = mark("<wedge type=\"stop\"/>") + &mark("<dynamics><f/></dynamics>");
    let s = score(&[p + &note(0.25).repeat(4) + &note(3.0), f + &note(4.0)]);
    let v = vels(&s, 1, 0);
    assert!(v.is_sorted() && v[0] == 66 && v[4] >= 79, "{v:?}");
}
