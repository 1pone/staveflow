//! 跟谱：弹错、回弹、只弹一只手、反复练、跳到别处，以及什么时候翻页。

use staveflow::{
    follow::{Listener, Step},
    library::Library,
    reader::Reader,
    score::Score,
};

struct Desk {
    sc: Score,
    l: Listener,
    r: Reader,
    now: f64,
    /// 最近一次听到的位置和下一步
    at: (i64, i64),
}

impl Desk {
    fn new(title: &str, size: (f32, f32), paged: bool) -> Desk {
        let lib = Library::open(Some("/nonexistent".into())).unwrap();
        let item = lib.items.iter().find(|i| i.title.contains(title)).unwrap();
        let sc = Score::clone(&item.score);
        Desk {
            l: Listener::new(&sc, 0.0).unwrap(),
            r: Reader::new(&sc, size, 8.0, paged, 0.0),
            sc,
            now: 10.0,
            at: (0, 0),
        }
    }
    fn steps(&self) -> Vec<Step> {
        self.l.steps().to_vec()
    }
    /// 第 m 小节的各步
    fn bar(&self, m: usize) -> Vec<Step> {
        self.steps()
            .into_iter()
            .filter(|s| s.measure == m)
            .collect()
    }
    fn key(&mut self, midi: u8) -> usize {
        self.at = self.l.hear(midi, self.now, &mut self.r);
        self.r.lead(self.now, self.at.0 as f64, self.at.1 as f64);
        self.now += 0.005;
        self.sc.measure_at(self.at.0)
    }
    /// 弹一步；hands 的 1 是右手，2 是左手
    fn strike(&mut self, s: &Step, hands: u8) -> usize {
        let m = (0..2)
            .filter(|h| hands >> h & 1 == 1)
            .fold(0, |a, h| a | s.hands[h]);
        let keys: Vec<u8> = (0..128).filter(|k| m >> k & 1 == 1).collect();
        for &k in &keys {
            self.key(k);
        }
        self.now += if keys.is_empty() { 0.0 } else { 0.25 };
        self.sc.measure_at(self.at.0)
    }
    fn bars(&mut self, m: std::ops::Range<usize>, hands: u8) {
        for i in m {
            for s in self.bar(i) {
                self.strike(&s, hands);
            }
        }
    }
    fn measure(&self) -> usize {
        self.sc.measure_at(self.at.0)
    }
}

const PAD: (f32, f32) = (834.0, 1194.0);

#[test]
fn the_cursor_is_on_the_note_just_played() {
    let mut d = Desk::new("Minuet", PAD, true);
    for s in d.steps() {
        d.strike(&s, 3);
        assert_eq!(d.at.0, s.tick);
        assert!(d.at.1 >= s.tick);
    }
}

#[test]
fn one_hand_is_enough() {
    for hand in [1, 2] {
        let mut d = Desk::new("Minuet", PAD, true);
        for s in d
            .steps()
            .iter()
            .filter(|s| s.hands[hand as usize - 1] != 0)
            .take(40)
        {
            d.strike(s, hand);
            assert_eq!(d.at.0, s.tick, "手 {hand}");
        }
    }
}

#[test]
fn wrong_and_missing_notes_do_not_lead_it_astray() {
    let mut d = Desk::new("Nocturne", PAD, true);
    let (mut was_off, mut lost) = (false, 0);
    for (i, s) in d.steps().iter().take(300).enumerate() {
        match i % 7 {
            3 => {
                d.key(61 + (i % 5) as u8);
                d.strike(s, 3);
            }
            5 => continue,
            _ => {
                d.strike(s, 3);
            }
        }
        // 谱上别处有一模一样的和弦，偶尔会认错一步；下一步就得回来，画面也不能跟着跑
        let off = d.measure().abs_diff(s.measure) > 1;
        assert!(!(off && was_off), "第 {i} 步");
        let view = d.r.in_view();
        assert!(
            view.contains(&s.measure) || view.contains(&(s.measure + 1)),
            "第 {i} 步"
        );
        was_off = off;
        lost += u32::from(off);
    }
    assert!(lost <= 2, "认错了 {lost} 步");
}

#[test]
fn going_back_is_noticed_within_a_few_notes() {
    let mut d = Desk::new("Minuet", PAD, true);
    d.bars(0..3, 3);
    // 第三小节弹了一半，从第二小节重来
    let third = d.bar(3);
    d.strike(&third[0], 3);
    d.now += 0.6;
    let again = d.bar(1);
    for s in &again[..3] {
        d.strike(s, 3);
    }
    assert_eq!(d.at.0, again[2].tick);
    // 同一小节再来三遍，每遍都跟回来
    for _ in 0..3 {
        d.now += 0.6;
        d.bars(1..2, 3);
        assert_eq!(d.measure(), 1);
    }
    d.bars(2..4, 3);
    assert_eq!(d.measure(), 3);
}

#[test]
fn a_tap_says_where_to_start() {
    let mut d = Desk::new("Nocturne", PAD, true);
    let s = d.bar(30);
    d.l.place(s[0].tick as f64 + 5.0);
    d.r.update(d.now, s[0].tick as f64);
    d.strike(&s[0], 3);
    assert_eq!(d.at.0, s[0].tick);
}

#[test]
fn the_page_turns_when_its_last_note_is_played() {
    let mut d = Desk::new("Nocturne", (700.0, 600.0), true);
    let first = d.r.in_view();
    assert!(d.r.page_count() > 3);
    let steps = d.steps();
    let n = steps.iter().position(|s| s.measure == first.end).unwrap();
    for s in &steps[..n - 1] {
        d.strike(s, 3);
        assert_eq!(d.r.page(), 0);
    }
    d.strike(&steps[n - 1], 3);
    assert_eq!(d.r.page(), 1);
    // 一动不动地停在新的一页，不来回翻
    for i in 0..50 {
        d.r.lead(d.now + f64::from(i) / 60.0, d.at.0 as f64, d.at.1 as f64);
        assert_eq!(d.r.page(), 1);
    }
    // 自己翻回来看，不会马上又翻走；接着弹就跟上
    d.r.turn(-1, false);
    d.r.lead(d.now, d.at.0 as f64, d.at.1 as f64);
    assert_eq!(d.r.page(), 0);
    d.strike(&steps[n], 3);
    assert!(d.r.page() == 1 && d.r.following);
}

#[test]
fn another_page_needs_several_notes_that_fit() {
    let mut d = Desk::new("Nocturne", (700.0, 600.0), true);
    d.bars(0..2, 3);
    // 停下来碰了一个键，画面不动
    d.now += 2.0;
    d.key(61);
    assert_eq!(d.r.page(), 0);
    d.now += 2.0;
    let there = d.bar(40);
    d.strike(&there[0], 3);
    d.strike(&there[1], 3);
    assert!(d.r.in_view().contains(&40) && d.measure() == 40);
}

#[test]
fn a_page_turned_by_hand_is_where_the_playing_goes_on() {
    let mut d = Desk::new("Nocturne", (700.0, 600.0), true);
    d.bars(0..2, 3);
    d.r.turn(1, false);
    d.r.turn(1, false);
    assert!(!d.r.following);
    let m = d.r.in_view().start;
    d.now += 1.5;
    for s in d.bar(m) {
        d.strike(&s, 3);
        assert_eq!(d.r.page(), 2, "还没认准时不拉回旧的那页");
    }
    assert!(d.r.following && d.measure() == m);
}

#[test]
fn the_strip_scrolls_along() {
    let mut d = Desk::new("Nocturne", (700.0, 600.0), false);
    let n = d.r.in_view().end + 2;
    d.bars(0..n, 3);
    assert!(d.r.in_view().contains(&(n - 1)) && d.r.in_view().start > 0);
}

#[test]
fn a_score_without_notes_is_left_alone() {
    assert!(Listener::new(&Score::default(), 0.0).is_none());
}

impl Desk {
    /// 显示着的错音：本来该弹的时刻、弹的键
    fn slips(&self) -> Vec<(i64, u8)> {
        let seen = self.r.slips.iter().filter(|s| s.sure);
        seen.map(|s| (s.tick, s.midi)).collect()
    }
}

#[test]
fn a_wrong_note_is_marked_where_it_belongs_until_it_is_played_right() {
    let mut d = Desk::new("Minuet", PAD, true);
    d.bars(0..1, 3);
    let bar = d.bar(1);
    d.strike(&bar[0], 3);
    assert!(d.slips().is_empty());
    // 该弹 G 的时候碰了旁边的升 G，接着弹对
    d.key(68);
    d.now += 0.25;
    assert_eq!(d.slips(), [(bar[1].tick, 68)]);
    let s = &d.r.slips[0];
    assert_eq!((s.staff, s.y, s.alter, s.aside), (0, 3.0, Some(1), true));
    d.strike(&bar[1], 3);
    // 和弦里多按的音算在这个和弦上
    d.strike(&bar[2], 3);
    d.bars(2..3, 3);
    let bar = d.bar(3);
    d.strike(&bar[0], 3);
    d.now -= 0.22;
    d.key(85);
    d.now += 0.25;
    assert_eq!(d.slips()[1], (bar[0].tick, 85));
    assert!(!d.r.slip_prims().is_empty());
    // 往下弹，标记都留着
    d.strike(&bar[1], 3);
    d.strike(&bar[2], 3);
    assert_eq!(d.slips().len(), 2);
    // 停一下从第二小节重来，弹到哪里擦到哪里
    d.now += 0.8;
    d.bars(1..2, 3);
    assert_eq!(d.slips().len(), 1);
    d.bars(2..4, 3);
    assert!(d.slips().is_empty(), "{:?}", d.slips());
}

#[test]
fn right_notes_are_not_marked_also_after_a_leap() {
    for title in ["Minuet", "Nocturne", "Entertainer"] {
        let mut d = Desk::new(title, PAD, true);
        for s in d.steps() {
            d.strike(&s, 3);
            assert!(d.slips().is_empty(), "{title} {:?}", d.slips());
        }
    }
    // 跳到别处重来：认出来以后，前面没对上的那几个音不算错，最多剩下一个
    let mut d = Desk::new("Nocturne", PAD, true);
    for m in [3, 9, 6, 12, 7] {
        d.bars(m - 2..m + 2, 3);
        assert_eq!(d.measure(), m + 1);
        d.now += 1.0;
    }
    assert!(d.slips().len() <= 1, "{:?}", d.r.slips);
}

#[test]
fn the_next_note_is_shown_also_on_the_next_page_and_for_one_hand() {
    let mut d = Desk::new("Minuet", (834.0, 400.0), true);
    assert!(d.r.ahead().is_none(), "还没弹");
    let steps = d.steps();
    let mut turned = 0;
    for w in steps.windows(2).take(60) {
        let page = d.r.page();
        d.strike(&w[0], 3);
        d.r.lead(d.now + 1.0, d.at.0 as f64, d.at.1 as f64);
        assert_eq!(d.at.1, w[1].tick);
        let [left, top, right, bottom] = d.r.ahead().expect("下一个音总看得见");
        assert!(right > left && bottom > top);
        match d.r.cursor() {
            Some(c) if d.r.page() == page => assert!(left > c.0 || top > c.1),
            _ => turned += 1,
        }
    }
    assert!(turned > 0);
    // 只弹左手时，指的是左手的下一个音
    let mut d = Desk::new("Minuet", PAD, true);
    let left: Vec<Step> = d.steps().into_iter().filter(|s| s.hands[1] != 0).collect();
    for (i, w) in left.windows(2).take(12).enumerate() {
        d.strike(&w[0], 2);
        // 弹两下才知道只有左手
        assert!(i < 2 || d.at == (w[0].tick, w[1].tick), "{i}");
    }
    // 乐曲自己播放时不指
    d.r.update(d.now, 0.0);
    assert!(d.r.ahead().is_none());
}
