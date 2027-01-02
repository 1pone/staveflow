//! 像网页那样使用：两边只通过字节包和时钟报告来往。
use staveflow_core::*;
use staveflow_web::*;
use std::collections::HashSet;

const SR: u32 = 48000;

struct T {
    w: *mut Web,
    s: *mut Speaker,
    now: f64,
}

unsafe fn give(b: &[u8]) -> *mut u8 {
    let p = web_alloc(b.len());
    unsafe { p.copy_from_nonoverlapping(b.as_ptr(), b.len()) };
    p
}

fn asset(p: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../assets/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

impl T {
    fn new() -> T {
        T {
            w: web_new(),
            s: audio_new(SR),
            now: 50.0,
        }
    }
    fn app(&self) -> *mut SFApp {
        unsafe { web_app(self.w) }
    }
    fn font(&self) {
        let b = asset("soundfont/UprightPianoKW-small.sf2");
        assert!(unsafe { audio_soundfont(&mut *self.s, give(&b), b.len(), true) });
    }
    fn text(&self) -> String {
        unsafe {
            let b = std::slice::from_raw_parts(web_text(&*self.w), web_text_len(&*self.w));
            String::from_utf8(b.into()).unwrap()
        }
    }
    fn import(&self, name: &str, b: &[u8]) -> i32 {
        unsafe {
            web_import(
                &mut *self.w,
                give(name.as_bytes()),
                name.len(),
                give(b),
                b.len(),
            )
        }
    }
    fn pump(&self) {
        unsafe {
            let n = web_commands(&mut *self.w);
            if n > 0 {
                let b = std::slice::from_raw_parts(web_commands_data(&*self.w), n);
                audio_commands(&mut *self.s, give(b), n);
            }
        }
    }
    /// 放 secs 秒，返回峰值。
    fn play(&mut self, secs: f64) -> f32 {
        let mut peak = 0f32;
        for i in 0..(secs * f64::from(SR) / 128.0) as usize {
            self.pump();
            unsafe {
                let r = audio_render(&mut *self.s, self.now, 128);
                if !r.is_null() {
                    let r = std::slice::from_raw_parts(r, 6);
                    web_heard(&mut *self.w, r[0], r[1], r[2], r[3], r[4] != 0.0, r[5]);
                }
                let l = std::slice::from_raw_parts(audio_left(&*self.s), 128);
                peak = l.iter().fold(peak, |a, b| a.max(b.abs()));
                self.now += 128.0 / f64::from(SR);
                if i % 6 == 0 {
                    sf_update(self.app(), self.now, 0.02);
                }
            }
        }
        peak
    }
    fn pos(&self) -> (f64, bool) {
        let s = unsafe { std::slice::from_raw_parts(web_play_state(&mut *self.w), 16) };
        (s[0], s[12] != 0.0)
    }
}

#[test]
fn plays_through_two_instances() {
    let mut t = T::new();
    unsafe {
        sf_set_volume(t.app(), 90);
        assert!(sf_open(t.app(), 4));
        sf_set_speed(t.app(), 1.5);
        sf_play(t.app(), true);
    }
    // 音色库还没到：画面停着等，不会自己往前走
    assert_eq!(t.play(0.5), 0.0);
    assert_eq!(t.pos(), (0.0, true));
    t.font();
    assert!(t.play(2.0) > 0.02);
    let (p, on) = t.pos();
    assert!(on && (p - 1.5 * 1.98).abs() < 0.05, "{p}");
    unsafe {
        sf_seek(t.app(), 200.0);
        sf_toggle_loop(t.app());
        sf_set_metronome(t.app(), true);
        sf_set_mute(t.app(), true, true);
    }
    t.play(1.0);
    assert!((t.pos().0 - 201.47).abs() < 0.05, "{}", t.pos().0);
    unsafe { sf_play(t.app(), false) };
    let p = t.pos().0;
    t.play(0.3);
    assert_eq!(t.pos(), (p, false));
    // 播放到结尾会自己停下
    unsafe {
        sf_seek(t.app(), 1e9);
        sf_seek_measure(t.app(), 76);
        sf_play(t.app(), true);
    }
    t.play(12.0);
    assert!(!t.pos().1);
}

/// 夜曲里到处踩着踏板；在哪里暂停都要安静下来。
#[test]
fn pausing_falls_silent() {
    let mut t = T::new();
    t.font();
    unsafe { sf_open(t.app(), 4) };
    for at in [3.0, 20.0, 100.0, 160.0, 231.0, 260.0] {
        unsafe {
            sf_seek(t.app(), at);
            sf_play(t.app(), true);
        }
        assert!(t.play(2.0) > 0.02, "{at}");
        unsafe { sf_play(t.app(), false) };
        t.play(1.5);
        let left = t.play(0.2);
        assert!(left < 0.002, "{at}: {left}");
    }
}

#[test]
fn import_keep_remove_restore() {
    let t = T::new();
    assert_eq!(unsafe { sf_library_count(t.app()) }, 5);
    let b = asset("scores/minuet-in-g.mxl");
    let new = 1 << 30;
    assert_eq!(t.import("我的谱.mxl", &b), 5 + new);
    assert_eq!(t.text(), "我的谱.mxl");
    assert_eq!(t.import("我的谱.mxl", &b), 5);
    let other = asset("scores/twinkle.musicxml");
    assert_eq!(t.import("我的谱.mxl", &other), 6 + new);
    assert_eq!(t.text(), "我的谱-2.mxl");
    assert_eq!(t.import("bad.mid", b"hello"), -1);
    assert!(t.text().contains("Unknown format"));
    for junk in [&b[..500], b"MThd", b"PK\x03\x04", b"<a>", b""] {
        assert_eq!(t.import("bad.mxl", junk), -1);
    }
    unsafe {
        let i = std::slice::from_raw_parts(web_item(&mut *t.w, 5), 3);
        assert!(i[1] == 1.0 && i[2] > 30.0);
        assert!(!web_remove(&mut *t.w, 99));
        assert!(web_remove(&mut *t.w, 5));
        assert_eq!(t.text(), "我的谱.mxl");
        assert_eq!(sf_library_count(t.app()), 6);
        let n = "a.xml";
        let r = |b: &[u8]| web_restore(&mut *t.w, give(n.as_bytes()), n.len(), give(b), b.len());
        assert!(r(&other) && !r(b"junk"));
        assert_eq!(sf_library_count(t.app()), 7);
    }
}

#[test]
fn arrange_and_put_back() {
    let t = T::new();
    let arrange = |t: &T, what, i, level, s: &str| unsafe {
        web_arrange(&mut *t.w, what, i, level, give(s.as_bytes()), s.len())
    };
    let folders = |t: &T| {
        unsafe { web_folders(&mut *t.w) };
        t.text()
    };
    assert_eq!(arrange(&t, 1, 0, 0, "Bach"), 0);
    assert_eq!(arrange(&t, 0, 4, 2, "夜曲\0Chopin\0Chopin"), 0);
    assert_eq!(arrange(&t, 2, 0, 0, "Études"), 1);
    assert_eq!(folders(&t), "Chopin\0Études");
    assert_eq!(arrange(&t, 1, 0, 0, "chopin"), -1);
    assert!(t.text().contains("already"));
    let name = "a.mxl";
    let b = asset("scores/minuet-in-g.mxl");
    assert!(t.import(name, &b) > 5);
    assert_eq!(arrange(&t, 0, 5, 4, "Mine\0\0Études"), 0);
    unsafe {
        let q = "chopin";
        let f = std::slice::from_raw_parts(web_find(&mut *t.w, give(q.as_bytes()), q.len()), 6);
        assert_eq!(f, [0, 0, 0, 0, 1, 0]);
        assert!(web_remove(&mut *t.w, 0) && t.text().is_empty());
        web_notes(&mut *t.w);
    }
    let notes = t.text();

    // 下次打开：先放回整理的结果，再放回文件
    let t = T::new();
    assert_eq!(arrange(&t, 5, 0, 0, &notes), 0);
    unsafe {
        assert!(web_restore(
            &mut *t.w,
            give(name.as_bytes()),
            name.len(),
            give(&b),
            b.len()
        ));
        assert_eq!(
            (sf_library_count(t.app()), sf_library_hidden(t.app())),
            (5, 1)
        );
        assert_eq!(*web_item(&mut *t.w, 4), 4.0);
        assert_eq!(t.text(), "Mine\0\0Études");
        web_item(&mut *t.w, 3);
        assert_eq!(t.text(), "夜曲\0Chopin\0Chopin");
    }
    assert_eq!(arrange(&t, 3, 0, 0, ""), 0);
    assert_eq!(arrange(&t, 4, 0, 0, ""), 0);
    assert_eq!(folders(&t), "Études");
    assert_eq!(unsafe { sf_library_count(t.app()) }, 6);
}

/// 排版会用到的每个字形都在 build.rs 生成的表里。
#[test]
fn every_glyph_has_an_outline() {
    let b = unsafe { std::slice::from_raw_parts(web_glyphs(), web_glyphs_len()) };
    let word = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let (mut have, mut i) = (HashSet::new(), 0);
    while i < b.len() {
        have.insert(word(i));
        i += 8 + word(i + 4) as usize * 28;
    }
    assert_eq!(i, b.len());
    assert!([0xE000, 0xE050, 0xE062].iter().all(|c| have.contains(c)));
    let t = T::new();
    // 各种记号都有的一份
    let marks = include_bytes!("../../../tests/data/marks.musicxml");
    assert!(t.import("marks.musicxml", marks) > 0);
    let dynamics = include_bytes!("../../../tests/data/dynamics.musicxml");
    assert!(t.import("dynamics.musicxml", dynamics) > 0);
    let words = include_bytes!("../../../tests/data/words.musicxml");
    assert!(t.import("words.musicxml", words) > 0);
    for p in 0..8 {
        unsafe {
            assert!(sf_open(t.app(), p));
            let g = std::slice::from_raw_parts(web_geometry(&mut *t.w), 14);
            let all = std::slice::from_raw_parts(g[0] as usize as *const SFPrim, g[1] as usize);
            let used = all.iter().filter(|p| p.flags & 3 == 0).map(|p| p.glyph);
            for c in used {
                assert!(have.contains(&c), "{c:x}");
            }
        }
    }
}

#[test]
fn broken_soundfont_is_reported() {
    let mut t = T::new();
    assert!(!unsafe { audio_soundfont(&mut *t.s, give(b"RIFFxxxx"), 8, false) });
    assert!(unsafe { audio_text_len(&*t.s) } > 10);
    // 之后换成好的仍然能用
    t.font();
    unsafe {
        sf_open_free_play(t.app());
        sf_press(t.app(), 60, 90, t.now);
    }
    assert!(t.play(0.3) > 0.02);
}

#[test]
fn official_pieces_are_listed_found_and_added() {
    let t = T::new();
    let b = asset("scores/minuet-in-g.mxl");
    let index = format!(
        "path\tbytes\ttitle\tcomposer\tcollection\tlevel\tlicense\tcredit\n\
         scores/a/b/c.mxl\t{}\tNocturne, Op. 9 No. 2\tFrédéric Chopin\tNocturnes\t4\tCC BY 4.0\tSomeone\n",
        b.len()
    );
    unsafe {
        let w = t.w;
        web_official_url(&mut *w);
        assert!(t.text().ends_with("/index.tsv"));
        let receive =
            |w: *mut Web, s: &str| web_official_receive(&mut *w, give(s.as_bytes()), s.len());
        assert_eq!((receive(w, &index), receive(w, "<html>")), (1, -1));
        assert!(t.text().contains("damaged"));
        let item =
            |w: *mut Web| std::slice::from_raw_parts(web_official_item(&mut *w, 0), 3).to_vec();
        assert_eq!(item(w), [4.0, b.len() as f64, -1.0]);
        let text = t.text();
        let f: Vec<&str> = text.split('\0').collect();
        assert!(f.len() == 7 && f[1].ends_with(f[0]) && f[3] == "Frédéric Chopin");
        let find = |w: *mut Web, q: &str| *web_official_find(&mut *w, give(q.as_bytes()), q.len());
        assert_eq!((find(w, "op9 no2"), find(w, "2 9")), (1, 0));
        let add = |w: *mut Web, i, b: &[u8]| web_official_add(&mut *w, i, give(b), b.len());
        assert_eq!((add(w, 0, &b[1..]), add(w, 9, &b)), (-1, -1));
        assert_eq!(add(w, 0, &b), 5);
        assert_eq!(t.text(), "a_b_c.mxl");
        assert_eq!(item(w)[2], 5.0);
        web_folders(&mut *w);
        assert_eq!(t.text(), "Frédéric Chopin");
        assert!(web_official_item(&mut *w, 9).is_null());
    }
}
