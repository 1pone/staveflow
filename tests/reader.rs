//! 全屏读谱：分行、分页、游标和翻看。

use staveflow::{
    engrave::{Prim, Shape2},
    library::Library,
    reader::Reader,
    score::*,
    sheet::Sheet,
};

fn note(start: i64, dur: i64, midi: u8) -> Note {
    let (step, alter) = spell(midi, 0);
    Note {
        start,
        dur,
        midi,
        step,
        alter,
        staff: u8::from(midi < 60),
        voice: 1,
        shape: Shape { base: 2, dots: 0 },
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

/// n 个 4/4 小节，每小节四个四分音符。
fn plain(n: usize) -> Vec<RawMeasure> {
    (0..n)
        .map(|i| RawMeasure {
            number: (i + 1).to_string(),
            len: 4 * TPQ,
            notes: (0..4).map(|q| note(q * TPQ, TPQ, 72)).collect(),
            ..Default::default()
        })
        .collect()
}

fn score(raw: &[RawMeasure]) -> Score {
    Score::from_raw("t".into(), String::new(), raw)
}

fn prims(s: &Sheet, i: usize) -> &[Prim] {
    &s.prims[s.systems[i].prims.clone()]
}

fn ties(s: &Sheet, i: usize) -> usize {
    prims(s, i)
        .iter()
        .filter(|p| matches!(p.s, Shape2::Tie(..)))
        .count()
}

fn glyphs(s: &Sheet, i: usize, c: char) -> Vec<f32> {
    prims(s, i)
        .iter()
        .filter_map(|p| match p.s {
            Shape2::Glyph(g, x, ..) if g == c => Some(x),
            _ => None,
        })
        .collect()
}

/// 行里最左、最右两个音头。
fn heads(s: &Sheet, i: usize) -> Vec<f32> {
    let mut v = glyphs(s, i, staveflow::engrave::sym::BLACK);
    v.sort_by(f32::total_cmp);
    v
}

#[test]
fn builtins_break_into_lines_that_fit() {
    let lib = Library::open(Some("/nonexistent".into())).unwrap();
    for it in &lib.items {
        for width in [34.0, 60.0, 100.0, 180.0] {
            let s = Sheet::new(&it.score, width);
            let what = format!("{} {width}", it.title);
            let mut next = 0;
            for (i, y) in s.systems.iter().enumerate() {
                assert_eq!(y.measures.start, next, "{what}");
                assert!(!y.measures.is_empty());
                next = y.measures.end;
                // 除末行外都对齐到右边
                let last = i + 1 == s.systems.len();
                assert!(y.right <= width + 0.1, "{what}: {} > {width}", y.right);
                assert!(last || y.right > width - 0.2, "{what}: {}", y.right);
                for p in prims(&s, i) {
                    let (a, b) = match p.s {
                        Shape2::Glyph(_, x, ..) => (x, x),
                        Shape2::Line(a, _, b, _, _) | Shape2::Beam(a, _, b, _, _) => (a, b),
                        Shape2::Tie(a, b, ..) => (a, b),
                    };
                    assert!(a >= 0.0 && b <= y.right + 0.6, "{what} {:?}", p.s);
                }
                // 游标在行内只往右走
                let end = it.score.measures[y.measures.end - 1].start
                    + it.score.measures[y.measures.end - 1].len;
                let mut x = 0.0;
                for k in 0..=200 {
                    let t = y.start as f64 + (end - 1 - y.start) as f64 * f64::from(k) / 200.0;
                    assert_eq!(s.system_at(t), i);
                    let at = s.x_at(t);
                    assert!(at >= x && at <= y.right, "{what}");
                    x = at;
                }
            }
            assert_eq!(next, it.score.measures.len());
        }
    }
}

#[test]
fn stretching_moves_notes_but_not_symbols() {
    let sc = score(&plain(12));
    let (a, b) = (Sheet::new(&sc, 72.0), Sheet::new(&sc, 76.0));
    assert_eq!(a.systems[0].measures, b.systems[0].measures);
    let gap = |s: &Sheet| {
        let h = heads(s, 0);
        (h[1] - h[0], h[2] - h[1])
    };
    assert!(gap(&b).0 > gap(&a).0 + 0.05);
    assert!((gap(&a).0 - gap(&a).1).abs() < 0.01);
    assert!(a.prims.iter().chain(&b.prims).all(
        |p| !matches!(p.s, Shape2::Glyph(staveflow::engrave::sym::BLACK, _, _, k) if k != 1.0)
    ));
}

#[test]
fn last_line_is_not_stretched() {
    let s = Sheet::new(&score(&plain(5)), 80.0);
    let last = s.systems.last().unwrap();
    assert!(s.systems.len() > 1);
    let (h, w) = (heads(&s, s.systems.len() - 1), heads(&s, 0));
    assert!(h[1] - h[0] <= w[1] - w[0] + 0.01);
    if last.measures.len() < s.systems[0].measures.len() {
        assert!(last.right < 79.0);
    }
    // 只有一行时也一样
    let one = Sheet::new(&score(&plain(1)), 150.0);
    assert!(one.systems[0].right < 40.0);
}

#[test]
fn ties_beams_and_ottavas_break_at_the_line_end() {
    let mut raw = plain(12);
    for (m, bar) in raw.iter_mut().enumerate() {
        let n = &mut bar.notes;
        (n[3].tie_start, n[0].tie_stop) = (m < 11, m > 0);
        for n in n.iter_mut() {
            n.ottava = 1;
        }
        // 每条小节线两边的两个八分音符连在一起
        for (i, b) in [(3, Beam::Begin), (0, Beam::End)] {
            n[i].shape.base = 3;
            n[i].beam = b;
        }
    }
    let sc = score(&raw);
    let whole = Sheet::new(&sc, 1000.0);
    let s = Sheet::new(&sc, 60.0);
    assert_eq!((whole.systems.len(), ties(&whole, 0)), (1, 11));
    let n = s.systems.len();
    assert!(n > 2);
    for (i, y) in s.systems.iter().enumerate() {
        let inside = y.measures.len() - 1;
        let cut = usize::from(i > 0) + usize::from(i + 1 < n);
        assert_eq!(ties(&s, i), inside + cut);
        let beams = prims(&s, i)
            .iter()
            .filter(|p| matches!(p.s, Shape2::Beam(..)))
            .count();
        assert_eq!(beams, inside);
        // 断开的两边各自带符尾；首尾两个音本来就没有伴
        let flags = glyphs(&s, i, '\u{E240}').len() + glyphs(&s, i, '\u{E241}').len();
        assert_eq!(flags, 2);
        // 每行开头都重新写 8
        assert_eq!(glyphs(&s, i, staveflow::engrave::sym::OTTAVA).len(), 1);
    }
}

#[test]
fn clef_key_and_time_changes_show_at_both_ends_of_the_break() {
    let mut raw = plain(12);
    for m in &mut raw[6..] {
        m.key = -3;
        m.time = (2, 2);
        m.clefs[1] = Clef::G;
    }
    let sc = score(&raw);
    // 找一个恰好在第 6 小节前换行的宽度
    let (s, i) = (60..120)
        .map(|w| Sheet::new(&sc, w as f32))
        .map(|s| {
            let i = s.system_of(6);
            (s, i)
        })
        .find(|(s, i)| *i > 0 && s.systems[*i].measures.start == 6)
        .unwrap();
    let right = s.systems[i - 1].right;
    let flats = glyphs(&s, i - 1, '\u{E260}');
    assert_eq!(flats.len(), 6);
    assert!(flats.iter().all(|x| *x > right - 8.0 && *x < right));
    assert_eq!(glyphs(&s, i - 1, '\u{E082}').len(), 4);
    // 小谱号写在小节线前
    let g = glyphs(&s, i - 1, staveflow::engrave::sym::G);
    assert!(g.len() == 2 && g.iter().any(|x| *x > right - 12.0));
    assert_eq!(glyphs(&s, i, '\u{E082}').len(), 4);
    // 新的一行：两个高音谱号、新调号；拍号只写这一次
    let next = s.systems.len() - 1;
    assert_eq!(glyphs(&s, next, staveflow::engrave::sym::G).len(), 2);
    assert_eq!(glyphs(&s, next, '\u{E260}').len(), 6);
    assert_eq!(glyphs(&s, next, '\u{E082}').len(), 0);
}

#[test]
fn a_very_wide_bar_gets_its_own_line() {
    let mut raw = plain(5);
    raw[2].notes = (0..128).map(|i| note(i * TPQ / 32, TPQ / 32, 72)).collect();
    let s = Sheet::new(&score(&raw), 60.0);
    let i = s.system_of(2);
    assert_eq!(s.systems[i].measures, 2..3);
    assert!(s.systems[i].right <= 60.1);
    let h = heads(&s, i);
    assert_eq!(h.len(), 128);
    assert!(h.windows(2).all(|w| w[1] > w[0]) && *h.last().unwrap() < 60.0);
}

#[test]
fn pickup_bar_is_short() {
    let mut raw = plain(8);
    raw[0].len = TPQ;
    raw[0].notes.truncate(1);
    raw[0].number = "0".into();
    let s = Sheet::new(&score(&raw), 90.0);
    let lines: Vec<f32> = prims(&s, 0)
        .iter()
        .filter_map(|p| match p.s {
            Shape2::Line(a, y, b, _, _) if a == b && y == 0.0 => Some(a),
            _ => None,
        })
        .collect();
    // 开头的竖线、弱起后、第一小节后
    let mut lines = lines;
    lines.sort_by(f32::total_cmp);
    assert!(lines[1] - lines[0] < lines[2] - lines[1]);
}

// ---------- 滚动和翻页 ----------

const SIZE: (f32, f32) = (800.0, 700.0);

fn reader(paged: bool) -> (Score, Reader) {
    let sc = score(&plain(120));
    let r = Reader::new(&sc, SIZE, 8.0, paged, 0.0);
    (sc, r)
}

/// 每秒四分之一小节地播放，每帧交给 f。
fn play(r: &mut Reader, sc: &Score, from: usize, to: usize, mut f: impl FnMut(&Reader, f64)) {
    let (a, b) = (sc.measures[from].start as f64, sc.measures[to].start as f64);
    let step = TPQ as f64 / 30.0;
    let n = ((b - a) / step) as usize;
    for i in 0..n {
        let t = a + i as f64 * step;
        r.update(i as f64 / 60.0, t);
        f(r, t);
    }
}

#[test]
fn scrolling_keeps_the_cursor_on_one_line() {
    let (sc, mut r) = reader(false);
    let (mut height, mut was, mut x, mut lines) = (None, 0, 0.0, 0);
    play(&mut r, &sc, 0, 60, |r, t| {
        let (cx, y0, _) = r.cursor().unwrap();
        // 高度从头到尾不变，连滚动途中也一样
        assert_eq!(*height.get_or_insert(y0), y0);
        let i = r.sheet.system_at(t);
        if i == was {
            assert!(cx >= x, "往右扫");
        } else {
            assert_eq!(i, was + 1);
            assert!(cx < x - 40.0, "回到左边");
            assert!(r.busy(), "谱面开始滚动");
            lines += 1;
        }
        (was, x) = (i, cx);
        if !r.busy() {
            let p = r.places().into_iter().find(|p| p.system == i).unwrap();
            assert!((p.y - 1.5 - y0).abs() < 1e-4);
        }
    });
    assert!(lines > 10);
}

#[test]
fn pages_hold_whole_lines_and_turn_after_the_last_one() {
    let (sc, mut r) = reader(true);
    assert!(r.page_count() > 3);
    let (mut page, mut line, mut turns) = (0, 0, 0);
    let h = SIZE.1 / r.sp;
    play(&mut r, &sc, 0, 119, |r, t| {
        let i = r.sheet.system_at(t);
        if r.page() != page {
            assert_eq!((r.page(), i), (page + 1, line + 1));
            (page, turns) = (r.page(), turns + 1);
        }
        if r.busy() {
            return;
        }
        let places = r.places();
        for p in &places {
            let s = &r.sheet.systems[p.system];
            assert!(p.y + s.top >= 0.0 && p.y + s.bottom <= h, "整行都在画面里");
        }
        let at = places.iter().position(|p| p.system == i).unwrap();
        if i != line {
            // 同一页往下一行，或新一页的第一行
            assert_eq!(i, line + 1);
            assert!(at == 0 || places[at - 1].system == line);
        }
        line = i;
        let (_, y0, y1) = r.cursor().unwrap();
        assert!(y0 < places[at].y && y1 > places[at].y);
    });
    assert_eq!(turns, r.page_count() - 1);
}

#[test]
fn lines_never_overlap() {
    let lib = Library::open(Some("/nonexistent".into())).unwrap();
    for it in &lib.items {
        for paged in [false, true] {
            let mut r = Reader::new(&it.score, (1000.0, 1400.0), 9.0, paged, 0.0);
            for _ in 0..r.page_count() {
                r.update(0.0, 0.0);
                for w in r.places().windows(2) {
                    let (a, b) = (&r.sheet.systems[w[0].system], &r.sheet.systems[w[1].system]);
                    assert!(w[0].y + a.bottom < w[1].y + b.top, "{}", it.title);
                }
                r.turn(1, false);
                r.update(9.0, 0.0);
            }
        }
    }
}

#[test]
fn looking_elsewhere_is_not_interrupted() {
    for paged in [false, true] {
        let (sc, mut r) = reader(paged);
        let bar = |m: usize| sc.measures[m].start as f64;
        r.update(0.0, bar(0));
        r.turn(1, false);
        r.turn(1, false);
        assert!(!r.following);
        r.update(5.0, bar(1));
        let seen = r.places();
        r.update(9.0, bar(40));
        assert_eq!(r.places(), seen);
        r.follow();
        r.update(9.0, bar(40));
        r.update(12.0, bar(40));
        let i = r.sheet.system_at(bar(40));
        assert!(r.places().iter().any(|p| p.system == i));
        // 翻走再翻回来，又跟上了
        r.turn(-1, false);
        assert!(!r.following);
        r.turn(1, false);
        assert!(r.following);
    }
}

#[test]
fn dragging_scrolls_and_a_small_slip_returns() {
    let (sc, mut r) = reader(false);
    r.update(0.0, 0.0);
    r.drag(-3.0);
    r.release(0.0);
    assert!(r.following);
    r.update(3.0, 0.0);
    let start = r.places()[0];
    r.drag(-60.0);
    assert!(!r.following);
    r.release(0.0);
    r.update(4.0, 0.0);
    assert!(r.places()[0].system > start.system);
    // 甩一下会多滑一段，到头为止
    let before = r.places()[0].system;
    r.drag(-1.0);
    r.release(-100.0);
    r.update(6.0, 0.0);
    assert!(r.places()[0].system > before);
    r.drag(-1e6);
    r.release(-1e6);
    r.update(9.0, 0.0);
    assert_eq!(r.places().last().unwrap().system, r.sheet.systems.len() - 1);
    assert!(sc.measures.len() == r.sheet.systems.last().unwrap().measures.end);
}

#[test]
fn a_tap_finds_the_note() {
    for paged in [false, true] {
        let (sc, mut r) = reader(paged);
        r.update(0.0, 0.0);
        for m in [1usize, 5, 9] {
            let t = (sc.measures[m].start + 2 * TPQ) as f64;
            let i = r.sheet.system_at(t);
            let p = r.places().into_iter().find(|p| p.system == i).unwrap();
            let x = p.x + r.sheet.x_at(t);
            assert_eq!(r.tick_at(x + 0.4, p.y + 2.0), Some(t));
            // 点在谱号上从这一行开头算
            let line = sc.measures[r.sheet.systems[i].measures.start].start as f64;
            assert_eq!(r.tick_at(0.5, p.y + 2.0), Some(line));
        }
    }
}

#[test]
fn resizing_stays_at_the_same_bar() {
    for paged in [false, true] {
        let (sc, mut r) = reader(paged);
        let bar = |m: usize| sc.measures[m].start as f64;
        r.update(0.0, bar(50));
        r.update(5.0, bar(50));
        for (size, sp) in [((700.0, 800.0), 8.0), (SIZE, 14.0), (SIZE, 5.0)] {
            r.resize(&sc, size, sp);
            r.update(6.0, bar(50));
            assert!(!r.busy(), "不带动画");
            let i = r.sheet.system_at(bar(50));
            assert!(r.places().iter().any(|p| p.system == i));
        }
        // 看着别处时，留在正看着的小节
        r.resize(&sc, SIZE, 8.0);
        r.turn(-1, false);
        r.update(9.0, bar(50));
        let first = r.places()[0].system;
        let m = r.sheet.systems[first].measures.start;
        r.resize(&sc, SIZE, 12.0);
        let i = r.sheet.system_of(m);
        assert!(r.places().iter().any(|p| p.system == i));
        assert!(!r.following);
        // 换模式也留在原处
        r.set_paged(!paged);
        assert!(r.places().iter().any(|p| p.system == i));
    }
}

#[test]
fn a_tall_line_always_fits() {
    let sc = score(&plain(20));
    let r = Reader::new(&sc, (900.0, 200.0), 30.0, true, 0.0);
    assert!(r.sp < 12.0);
    let s = &r.sheet.systems[0];
    assert!((s.bottom - s.top) * r.sp <= 200.0);
}
