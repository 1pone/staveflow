//! rit.、dolce、Lento 这些文字和踏板记号：只画出来，不影响演奏。

use staveflow::{
    dynamics::{Foot, Kind, say},
    engrave::{Engraving, Prim, Shape2},
    import_xml::parse,
    score::*,
    sheet::Sheet,
};

fn sample() -> Score {
    parse(include_str!("data/words.musicxml")).unwrap()
}

#[test]
fn texts_are_read() {
    let d = sample().dynamics;
    let says: Vec<_> = (d.says.iter())
        .filter_map(|s| match &s.kind {
            Kind::Say(t, bold) => Some((s.at / TPQ, &t[..], *bold, s.above)),
            _ => None,
        })
        .collect();
    // 反复照演奏的顺序展开：奏完第 6 小节回到开头，到第 4 小节为止
    let want = [
        (0, "Lento", true, true),
        (0, "dolce", false, false),
        (2, "m.d.", false, true),
        (4, "rit.", false, false),
        (8, "a tempo", false, true),
        (11, "sempre", false, false),
        (16, "Più mosso", true, true),
        (16, "très \"doux\" - et lié...", false, false),
    ];
    assert_eq!(says[..8], want);
    assert_eq!(says.len(), 14);
    let trails: Vec<_> = (d.trails.iter())
        .map(|s| (s.from / TPQ, s.to / TPQ))
        .collect();
    assert_eq!(trails, [(4, 8), (28, 32)]);
    assert!(d.is_empty(), "没有一样是说强弱的");
}

#[test]
fn pedal_marks_are_read() {
    let d = sample().dynamics;
    let feet: Vec<_> = (d.pedals.iter().take(8))
        .map(|p| match p.kind {
            Kind::Pedal(f, line) => (p.at / TPQ, f, line),
            _ => unreachable!(),
        })
        .collect();
    use Foot::*;
    let want = [
        (0, Down, false),
        (2, Up, false),
        (4, Down, false),
        (6, Again, false),
        (8, Up, false),
        (8, Down, true),
        (10, Again, true),
        (14, Up, true),
    ];
    assert_eq!(feet, want);
}

/// 文字不改变演奏，踏板照旧。
#[test]
fn playing_stays_the_same() {
    let s = sample();
    let xml = include_str!("data/words.musicxml");
    let without = parse(&xml.replace("words", "other-direction")).unwrap();
    assert!(without.dynamics.says.is_empty());
    assert_eq!(format!("{:?}", s.play), format!("{:?}", without.play));
    assert_eq!(s.tempos, without.tempos);
    assert_eq!(s.pedals.iter().filter(|p| p.1).count(), 10);
}

#[test]
fn what_cannot_be_shown_is_left_out() {
    for t in [
        "Fine",
        "D.C. al Fine",
        "D. S. al Coda",
        "To Coda",
        "♩ = 96",
        "",
        "3",
        "(",
        "速度",
        "D. C.",
    ] {
        assert_eq!(say(t), None, "{t}");
    }
    for (t, want) in [
        ("rit.", "rit."),
        ("Allegro (", "Allegro"),
        ("(ben  marcato)", "(ben marcato)"),
        ("cœur’s", "coeur's"),
        ("con anima", "con anima"),
        ("Tempo 1º", "Tempo 1o"),
        ("sempre stretto sin al fine", "sempre stretto sin al fine"),
        ("fine", "fine"),
    ] {
        let want = (t != "fine").then(|| want.to_string());
        assert_eq!(say(t), want, "{t}");
    }
}

fn glyphs(prims: &[Prim]) -> Vec<(char, f32, f32, f32)> {
    let glyph = |p: &Prim| match p.s {
        Shape2::Glyph(c, x, y, k) => Some((c, x, y, k)),
        _ => None,
    };
    prims.iter().filter_map(glyph).collect()
}

#[test]
fn everything_is_drawn_and_nothing_collides() {
    let s = sample();
    let e = Engraving::new(&s);
    let all = glyphs(e.prims());
    let count = |f: &dyn Fn(u32) -> bool| all.iter().filter(|g| f(g.0 as u32)).count();
    // Lento 两遍，Più mosso 一遍
    assert_eq!(count(&|c| c > 0xF000), 5 * 2 + 8);
    // 每遍 3 个 Ped.、3 个星号；第 3、4 小节画成线
    assert_eq!(count(&|c| c == 0xE650), 6);
    assert_eq!(count(&|c| c == 0xE655), 6);
    for p in [e.prims(), &Sheet::new(&s, 200.0).prims] {
        let all = glyphs(p);
        let heads: Vec<_> = (all.iter())
            .filter(|g| ('\u{E0A2}'..='\u{E0A4}').contains(&g.0))
            .collect();
        let feet: Vec<_> = (all.iter())
            .filter(|g| ('\u{E650}'..='\u{E655}').contains(&g.0))
            .collect();
        for g in &all {
            let c = g.0 as u32;
            if !(0x21..0x100).contains(&c) && c < 0xE650 {
                continue;
            }
            if !(0x100..=0xF000).contains(&c) || c == 0xE650 || c == 0xE655 {
                let hit = heads
                    .iter()
                    .any(|h| (h.1 - g.1).abs() < 1.0 && h.2 + 0.5 > g.2 - 1.1 && h.2 - 0.5 < g.2);
                assert!(!hit, "{g:?}");
            }
        }
        // 踏板在一条线上，从左到右不相碰
        for w in feet.windows(2) {
            let width = if w[0].0 == '\u{E650}' { 4.05 } else { 1.8 } * w[0].3;
            assert!(w[1].2 != w[0].2 || w[1].1 >= w[0].1 + width, "{w:?}");
        }
    }
}

/// 标题里的 piano 不是力度，cresc. 是。
#[test]
fn a_heading_is_not_about_loudness() {
    let xml = include_str!("data/words.musicxml");
    let read = |t: &str| parse(&xml.replace(">Lento<", &format!(">{t}<"))).unwrap();
    assert!(read("Piano agitato").dynamics.is_empty());
    assert!(!read("Allegro e cresc.").dynamics.is_empty());
}

/// 很窄的时候，长标题缩小到一行里。
#[test]
fn a_long_heading_fits_a_narrow_page() {
    let long = "Si deve suonare tutto questo pezzo delicatissimamente e senza sordino";
    let xml = include_str!("data/words.musicxml").replace(">Lento<", &format!(">{long}<"));
    let sheet = Sheet::new(&parse(&xml).unwrap(), 34.0);
    for s in &sheet.systems {
        for g in glyphs(&sheet.prims[s.prims.clone()]) {
            assert!(g.1 > 0.0 && g.1 < s.right + 0.1, "{g:?} {}", s.right);
        }
    }
}
