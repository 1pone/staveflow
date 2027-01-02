//! 从 C 接口这一侧测试：几何数据、走带与延迟、导入删除、手指弹奏、非法输入。
use staveflow_core::*;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

const SR: u32 = 48000;

struct T {
    app: *mut SFApp,
    render: *mut SFRender,
    midi: *mut SFMidi,
    home: PathBuf,
    /// 已经生成的声音到什么时刻
    host: f64,
}

impl T {
    fn new(name: &str) -> T {
        let home = std::env::temp_dir().join(format!("sf-ffi-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut t = T {
            app: null_mut(),
            render: null_mut(),
            midi: null_mut(),
            home,
            host: 100.0,
        };
        t.open();
        t
    }
    fn open(&mut self) {
        let h = CString::new(self.home.to_str().unwrap()).unwrap();
        self.app =
            unsafe { sf_app_new(h.as_ptr(), SR, &mut self.render, &mut self.midi, null_mut()) };
        assert!(!self.app.is_null() && !self.render.is_null() && !self.midi.is_null());
    }
    fn close(&mut self) {
        unsafe {
            sf_app_free(self.app);
            sf_render_free(self.render);
            sf_midi_free(self.midi);
        }
    }
    /// 生成 secs 秒声音，返回峰值。
    fn sound(&mut self, secs: f64) -> f32 {
        let mut peak = 0f32;
        let mut left = (secs * f64::from(SR)) as usize;
        while left > 0 {
            let n = left.min(480);
            let (mut l, mut r) = ([0f32; 480], [0f32; 480]);
            unsafe {
                sf_render(
                    self.render,
                    self.host,
                    l.as_mut_ptr(),
                    r.as_mut_ptr(),
                    n as u32,
                )
            };
            peak = l[..n]
                .iter()
                .chain(&r[..n])
                .fold(peak, |a, b| a.max(b.abs()));
            self.host += n as f64 / f64::from(SR);
            left -= n;
        }
        peak
    }
    fn state(&self) -> SFPlayState {
        let mut s = std::mem::MaybeUninit::uninit();
        unsafe {
            assert!(sf_play_state(self.app, s.as_mut_ptr()));
            s.assume_init()
        }
    }
    /// 逐帧推进到 self.host，延迟为 lat。
    fn play_for(&mut self, secs: f64, lat: f64) -> f32 {
        let mut peak = 0f32;
        for _ in 0..(secs * 60.0) as usize {
            peak = peak.max(self.sound(1.0 / 60.0));
            unsafe { sf_update(self.app, self.host, lat) };
        }
        peak
    }
    fn geometry(&self) -> SFGeometry {
        let mut g = std::mem::MaybeUninit::uninit();
        unsafe {
            assert!(sf_geometry(self.app, g.as_mut_ptr()));
            g.assume_init()
        }
    }
}

impl Drop for T {
    fn drop(&mut self) {
        self.close();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[test]
fn every_builtin_has_geometry_and_sound() {
    let mut t = T::new("builtin");
    assert_eq!(unsafe { sf_library_count(t.app) }, 5);
    for i in 0..5 {
        let mut it = std::mem::MaybeUninit::uninit();
        let it = unsafe {
            assert!(sf_library_item(t.app, i, it.as_mut_ptr()));
            it.assume_init()
        };
        assert!(!it.imported && it.level > 0 && it.seconds > 5.0);
        assert!(!unsafe { CStr::from_ptr(it.title) }.is_empty());
        assert!(unsafe { sf_open(t.app, i) });
        let g = t.geometry();
        let prims = unsafe { std::slice::from_raw_parts(g.prims, g.prim_count) };
        assert!(prims.len() > 100 && prims.is_sorted_by(|a, b| a.x0 <= b.x0));
        assert!(prims.iter().all(|p| p.x1 - p.x0 <= g.max_width));
        // 每个音头都有发声时间
        assert!(prims.iter().any(|p| p.flags & TINTED != 0));
        assert!(
            prims
                .iter()
                .filter(|p| p.flags & TINTED != 0)
                .all(|p| p.end >= p.start)
        );
        let blocks = unsafe { std::slice::from_raw_parts(g.blocks, g.block_count) };
        let (w, b) = blocks.split_at(g.white_count);
        assert!(w.iter().all(|k| k.black == 0) && b.iter().all(|k| k.black == 1));
        assert!(w.is_sorted_by(|a, b| a.start <= b.start));
        assert!(b.is_sorted_by(|a, b| a.start <= b.start));
        assert!(
            blocks
                .iter()
                .all(|k| k.end - k.start <= g.max_seconds && k.x + k.width <= 312.0)
        );
        let (mut n, mut width) = (0, 0.0);
        assert!(!unsafe { sf_header(t.app, 0, &mut n, &mut width) }.is_null());
        assert!(n >= 6 && width > 6.0);

        unsafe { sf_play(t.app, true) };
        assert!(t.play_for(1.5, 0.0) > 0.02, "第 {i} 首没有声音");
        let s = t.state();
        assert!(s.playing && (s.pos - 1.5).abs() < 0.03, "{s:?}");
    }
}

#[test]
fn picture_follows_what_is_heard() {
    let mut t = T::new("latency");
    unsafe {
        sf_open(t.app, 3);
        sf_play(t.app, true);
    }
    let lat = 0.2;
    // 声音还没到耳朵之前，画面不动
    t.play_for(0.15, lat);
    assert_eq!(t.state().pos, 0.0);
    t.play_for(1.85, lat);
    assert!((t.state().pos - 1.8).abs() < 0.02, "{}", t.state().pos);

    // 跳转立刻显示目标，不会先闪回旧位置
    unsafe { sf_seek(t.app, 20.0) };
    for _ in 0..30 {
        t.play_for(0.02, lat);
        assert!(t.state().pos >= 20.0 && t.state().pos < 20.6);
    }
    assert!(t.state().pos > 20.2);

    // 暂停后停在听到的位置，再播放从这里继续
    let p = t.state().pos;
    unsafe { sf_play(t.app, false) };
    t.play_for(0.5, lat);
    assert_eq!(t.state().pos, p);
    unsafe { sf_play(t.app, true) };
    t.play_for(1.0, lat);
    assert!((t.state().pos - (p + 1.0 - lat)).abs() < 0.03);
}

#[test]
fn frames_advance_evenly() {
    let mut t = T::new("even");
    unsafe {
        sf_open(t.app, 4);
        sf_set_speed(t.app, 0.5);
        sf_play(t.app, true);
    }
    t.play_for(1.0, 0.01);
    let mut last = t.state().pos;
    for _ in 0..200 {
        t.play_for(1.01 / 60.0, 0.01);
        let p = t.state().pos;
        assert!((p - last - 0.5 / 60.0).abs() < 0.002, "{}", p - last);
        last = p;
    }
}

#[test]
fn loop_and_end() {
    let mut t = T::new("loop");
    unsafe {
        sf_open(t.app, 0);
        sf_toggle_loop(t.app);
    }
    assert_eq!(t.state().loop_, 1);
    unsafe {
        sf_step_measure(t.app, 1);
        sf_toggle_loop(t.app);
    }
    let s = t.state();
    assert!(s.loop_ == 2 && s.loop_start == 0.0 && s.loop_end > 1.0);
    unsafe { sf_play(t.app, true) };
    for _ in 0..(s.loop_end * 90.0) as usize {
        t.play_for(1.01 / 60.0, 0.05);
        assert!(t.state().pos <= s.loop_end + 0.03);
    }
    unsafe {
        sf_toggle_loop(t.app);
        sf_seek(t.app, t.state().end - 0.5);
    }
    t.play_for(1.0, 0.05);
    let s = t.state();
    assert!(!s.playing && s.pos == s.end);
    // 结束后再按播放，从头开始
    unsafe { sf_play(t.app, true) };
    t.play_for(0.5, 0.05);
    assert!(t.state().playing && t.state().pos < 0.6);
}

#[test]
fn scrubbing_suspends_playback() {
    let mut t = T::new("scrub");
    unsafe {
        sf_open(t.app, 3);
        sf_play(t.app, true);
    }
    t.play_for(1.0, 0.0);
    unsafe {
        sf_scrub_begin(t.app);
        sf_scrub_to(t.app, 30.0);
    }
    let x = t.state().scroll_x;
    t.play_for(0.5, 0.0);
    assert_eq!(t.state().pos, 30.0);
    unsafe { sf_scrub_to_x(t.app, x + 12.0) };
    assert!((t.state().scroll_x - x - 12.0).abs() < 0.02);
    unsafe { sf_scrub_to_x(t.app, -1e9) };
    assert_eq!(t.state().pos, 0.0);
    unsafe {
        sf_scrub_to(t.app, 40.0);
        sf_scrub_end(t.app);
    }
    t.play_for(0.5, 0.0);
    assert!(t.state().playing && (t.state().pos - 40.5).abs() < 0.03);
}

/// 全屏读谱：排版、跟着播放走、翻看别处、点谱面、换大小。
#[test]
fn reading_follows_playback_and_taps_move_it() {
    let mut t = T::new("read");
    let app = t.app;
    let reading = || unsafe {
        let mut r = std::mem::MaybeUninit::<SFReading>::uninit();
        assert!(sf_reading(app, r.as_mut_ptr()));
        r.assume_init()
    };
    unsafe {
        assert_eq!(sf_read_layout(app, 800.0, 600.0, 8.0, true), 0.0);
        assert!(sf_open(app, 0));
        assert!(!sf_sheet(app, null_mut()) && !sf_reading(app, null_mut()));
        assert_eq!(sf_read_layout(app, 0.0, 600.0, 8.0, true), 0.0);
        assert_eq!(sf_read_layout(app, 500.0, 420.0, 8.0, true), 8.0);
        let mut s = std::mem::MaybeUninit::<SFSheet>::uninit();
        assert!(sf_sheet(app, s.as_mut_ptr()));
        let s = s.assume_init();
        let systems = std::slice::from_raw_parts(s.systems, s.system_count);
        let all: u32 = systems.iter().map(|s| s.count).sum();
        assert_eq!(all as usize, s.prim_count);
        assert!(
            systems
                .windows(2)
                .all(|w| w[0].first + w[0].count == w[1].first)
        );

        let r = reading();
        assert!(r.paged && r.cursor && r.following);
        assert!(r.page == 0 && r.page_count > 1, "{} 行", s.system_count);
        let places = std::slice::from_raw_parts(r.places, r.place_count);
        assert!(places.len() < s.system_count && places[0].system == 0);
        // 点第二行：播放位置跳到那一行开头，跳走再点也会跟过来
        let (x, y) = (places[1].x, places[1].y);
        assert!(sf_read_tap(app, x, y));
        let at = t.state().pos;
        assert!(at > 0.0);
        sf_update(app, 1.0, 0.0);
        let r = reading();
        assert!(r.cursor_top < y && r.cursor_bottom > y && r.cursor_x > x);
        assert!(!sf_read_tap(app, x, 1e6));

        // 翻到别处不会被拉回来，再按播放就回来
        sf_read_turn(app, 1, false);
        t.play_for(0.5, 0.0);
        let r = reading();
        assert!(!r.following && r.page == 1);
        sf_play(app, true);
        t.play_for(0.5, 0.0);
        let r = reading();
        assert!(r.following && r.page == 0 && t.state().pos > at);

        sf_read_paged(app, false);
        let scroll = reading();
        assert!(!scroll.paged && scroll.following && scroll.cursor);
        sf_read_drag(app, -40.0);
        sf_read_drag(app, f32::NAN);
        sf_read_release(app, -10.0);
        assert!(sf_busy(app) && !reading().following);
        sf_read_follow(app);
        assert!(reading().following);

        // 一直播到换行，游标的高度不变
        let height = reading().cursor_top;
        let end = t.state().pos + 12.0;
        while t.state().pos < end {
            t.play_for(0.1, 0.0);
            assert_eq!(reading().cursor_top, height);
        }
        assert!(sf_read_layout(app, 400.0, 500.0, 8.0, true) > 0.0);
        assert!(!reading().paged, "换大小不改变模式");
        sf_read_close(app);
        assert!(!sf_reading(app, null_mut()));
        sf_read_turn(app, 1, true);
        sf_read_follow(app);
    }
}

/// 跟谱：打开后游标跟着 MIDI 键盘走，翻页，点过谱面从那里听起；播放和关掉以后不听。
#[test]
fn the_cursor_follows_a_midi_keyboard() {
    let mut t = T::new("listen");
    const MINUET: [&[u8]; 4] = [
        &[74, 67, 69, 71, 72],
        &[74, 67, 67],
        &[76, 72, 74, 76, 78],
        &[79, 67, 67],
    ];
    fn press(t: &mut T, k: u8) -> u32 {
        unsafe {
            sf_midi_message(t.midi, [0x90, k, 90].as_ptr(), 3);
            sf_midi_message(t.midi, [0x80, k, 0].as_ptr(), 3);
        }
        t.play_for(0.3, 0.0);
        t.state().measure
    }
    fn reading(t: &T) -> SFReading {
        let mut r = std::mem::MaybeUninit::uninit();
        unsafe {
            assert!(sf_reading(t.app, r.as_mut_ptr()));
            r.assume_init()
        }
    }
    fn page(t: &T) -> u32 {
        reading(t).page
    }
    unsafe {
        sf_read_listen(t.app, true);
        assert!(sf_open(t.app, 2));
        // 不在全屏谱面里时，弹什么都不动
        press(&mut t, 74);
        press(&mut t, 67);
        assert_eq!(t.state().pos, 0.0);
        // 一页放不下几小节，很快就要翻
        assert!(sf_read_layout(t.app, 60.0, 30.0, 8.0, true) > 0.0);
        let mut pages = vec![];
        for (m, keys) in MINUET.iter().enumerate() {
            for &k in *keys {
                assert_eq!(press(&mut t, k) as usize, m, "{k}");
            }
            pages.push(page(&t));
        }
        // 每页最后一个音一弹就翻到下一页
        assert!(pages[0] <= 1 && pages[3] > pages[0], "{pages:?}");
        // 关掉以后不动，再打开从游标处听起
        let at = t.state().pos;
        sf_read_listen(t.app, false);
        press(&mut t, 72);
        press(&mut t, 74);
        assert_eq!(t.state().pos, at);
        sf_read_listen(t.app, true);
        // 回到开头，弹的和第一小节一样：就在那里
        sf_seek(t.app, 0.0);
        for &k in &MINUET[0][..3] {
            assert_eq!(press(&mut t, k), 0);
            assert_eq!(page(&t), 0);
        }
        // 弹错了有标记，也指出下一个音；点到别处标记还在，关掉就清掉
        let r = reading(&t);
        assert!(r.ahead && r.ahead_right > r.ahead_left && r.slip_count == 0);
        press(&mut t, 73);
        let r = reading(&t);
        let marks = std::slice::from_raw_parts(r.slips, r.slip_count);
        assert!(marks.iter().any(|p| p.flags & 16 == 0 && p.x1 > r.cursor_x));
        sf_seek(t.app, 0.0);
        t.play_for(0.1, 0.0);
        let r = reading(&t);
        assert!(!r.ahead && r.slip_count == marks.len());
        sf_read_listen(t.app, false);
        assert_eq!(reading(&t).slip_count, 0);
        sf_read_listen(t.app, true);
        // 播放时由播放说了算
        sf_play(t.app, true);
        t.play_for(0.2, 0.0);
        let at = t.state().pos;
        press(&mut t, 76);
        assert!((t.state().pos - at - 0.3).abs() < 0.1);
    }
}

#[test]
fn mute_silences_one_hand() {
    let mut t = T::new("mute");
    unsafe {
        sf_open(t.app, 3);
        sf_set_mute(t.app, false, true);
        sf_set_mute(t.app, true, true);
        sf_play(t.app, true);
    }
    assert!(t.play_for(1.0, 0.0) < 0.001);
    let mut k = [9u8; 128];
    unsafe { sf_keys(t.app, k.as_mut_ptr()) };
    assert_eq!(k, [0; 128]);
}

#[test]
fn import_is_remembered_and_removable() {
    let mut t = T::new("import");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/scores/minuet-in-g.mxl");
    let p = CString::new(src.to_str().unwrap()).unwrap();
    let (mut new, mut err) = (false, null_mut());
    unsafe {
        assert_eq!(sf_library_import(t.app, p.as_ptr(), &mut new, &mut err), 5);
        assert!(new && err.is_null());
        assert_eq!(sf_library_import(t.app, p.as_ptr(), &mut new, &mut err), 5);
        assert!(!new);
    }
    t.close();
    t.open();
    unsafe {
        assert_eq!(sf_library_count(t.app), 6);
        assert!(sf_open(t.app, 5));
        assert!(!sf_library_remove(t.app, 99, &mut err));
        assert!(!err.is_null());
        sf_string_free(err);
        assert!(sf_library_remove(t.app, 5, &mut err));
        // 正在演奏的乐谱被删掉也不受影响
        sf_play(t.app, true);
    }
    assert!(t.play_for(1.0, 0.0) > 0.02);
    let bad = CString::new("/nonexistent/a.mid").unwrap();
    unsafe {
        err = null_mut();
        assert_eq!(
            sf_library_import(t.app, bad.as_ptr(), &mut new, &mut err),
            -1
        );
        assert!(CStr::from_ptr(err).to_str().unwrap().contains("a.mid"));
        sf_string_free(err);
    }
}

#[test]
fn the_library_can_be_arranged() {
    let mut t = T::new("arrange");
    let c = |s: &str| CString::new(s).unwrap();
    let str = |p| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
    let item = |app, i| unsafe {
        let mut s: SFItem = std::mem::zeroed();
        assert!(sf_library_item(app, i, &mut s));
        s
    };
    let mut err = null_mut();
    unsafe {
        assert_eq!(sf_folder_add(t.app, c("Études").as_ptr(), &mut err), 0);
        let (title, who, folder) = (c("夜曲"), c("Chopin"), c("Chopin"));
        let (title, who, folder) = (title.as_ptr(), who.as_ptr(), folder.as_ptr());
        assert!(sf_library_edit(t.app, 4, title, who, 3, folder, &mut err));
        assert_eq!(sf_folder_count(t.app), 2);
        let i = item(t.app, 4);
        assert_eq!((str(i.title), i.level, i.folder), ("夜曲".into(), 3, 0));
        assert_eq!(item(t.app, 0).folder, -1);
        assert!(sf_library_matches(t.app, 4, c("CHOPIN 夜").as_ptr()));
        assert!(!sf_library_matches(t.app, 0, c("chopin").as_ptr()));
        assert_eq!(sf_folder_rename(t.app, 0, c("Z").as_ptr(), &mut err), 1);
        assert_eq!(str(sf_folder_name(t.app, 1)), "Z");
        assert!(sf_library_remove(t.app, 0, &mut err));
    }
    t.close();
    t.open();
    unsafe {
        assert_eq!((sf_library_count(t.app), sf_library_hidden(t.app)), (4, 1));
        assert_eq!(item(t.app, 3).folder, 1);
        assert!(sf_library_restore(t.app, &mut err) && sf_library_count(t.app) == 5);
        assert!(sf_folder_remove(t.app, 1, &mut err));
        assert_eq!((sf_folder_count(t.app), item(t.app, 4).folder), (1, -1));
        assert!(err.is_null());
        for f in [
            &(|e| sf_folder_add(t.app, c("etudes").as_ptr(), e) == -1) as &dyn Fn(_) -> bool,
            &|e| sf_folder_add(t.app, null(), e) == -1,
            &|e| sf_folder_rename(t.app, 9, c("x").as_ptr(), e) == -1,
            &|e| !sf_folder_remove(t.app, 9, e),
            &|e| !sf_library_edit(t.app, 9, null(), null(), 1, null(), e),
            &|e| !sf_library_restore(null_mut(), e),
        ] {
            err = null_mut();
            assert!(f(&mut err) && !err.is_null());
            sf_string_free(err);
        }
        assert!(sf_folder_name(t.app, 9).is_null() && sf_folder_name(null(), 0).is_null());
    }
}

#[test]
fn free_play_by_touch_and_midi() {
    let mut t = T::new("free");
    unsafe { sf_open_free_play(t.app) };
    let live = |t: &T, now| {
        let mut g = std::mem::MaybeUninit::uninit();
        unsafe {
            assert!(sf_live_geometry(t.app, now, 10.0, 4.0, g.as_mut_ptr()));
            g.assume_init()
        }
    };
    let keys = |t: &T| {
        let mut k = [0u8; 128];
        unsafe { sf_keys(t.app, k.as_mut_ptr()) };
        k
    };
    // 同一个键被两只手指按着：第二次松开才停
    unsafe {
        sf_press(t.app, 60, 90, t.host);
        sf_press(t.app, 60, 90, t.host);
        sf_release(t.app, 60, t.host);
    }
    assert_eq!(keys(&t)[60], 1);
    assert!(t.sound(0.3) > 0.02);
    unsafe { sf_release(t.app, 60, t.host) };
    assert_eq!(keys(&t)[60], 0);

    unsafe {
        sf_midi_message(t.midi, [0x90, 49, 100].as_ptr(), 3);
        sf_midi_message(t.midi, [0xB0, 64, 127].as_ptr(), 3);
        sf_midi_message(t.midi, [0xF8].as_ptr(), 1);
        sf_update(t.app, t.host, 0.0);
    }
    assert_eq!(keys(&t)[49], 2);
    let g = live(&t, t.host + 1.0);
    assert!(g.block_count >= 2 && g.prim_count >= 4);
    let b = unsafe { std::slice::from_raw_parts(g.blocks, g.block_count) };
    let held = b.last().unwrap();
    assert!(held.black == 1 && held.end == 0.0 && (held.start - 1.0).abs() < 0.01);
    unsafe { sf_midi_lost(t.app, t.host) };
    assert_eq!(keys(&t), [0; 128]);

    let g = live(&t, t.host + 30.0);
    assert_eq!((g.block_count, g.prim_count), (0, 0));
    unsafe {
        sf_free_octave(t.app, -5);
        let mut s = std::mem::MaybeUninit::uninit();
        assert!(sf_free_state(t.app, s.as_mut_ptr()));
        assert_eq!(s.assume_init().base, 24);
    }
    // 播放中从 MIDI 键盘弹的音单独标色
    unsafe {
        sf_open(t.app, 0);
        sf_midi_message(t.midi, [0x90, 100, 100].as_ptr(), 3);
        sf_update(t.app, t.host, 0.0);
    }
    assert_eq!(keys(&t)[100], 3);
}

#[test]
fn bad_input_is_harmless() {
    unsafe {
        sf_app_free(null_mut());
        sf_render_free(null_mut());
        sf_update(null_mut(), 0.0, 0.0);
        assert_eq!(sf_library_count(null()), 0);
        assert!(!sf_play_state(null(), null_mut()));
        let mut err = null_mut();
        assert!(sf_app_new(null(), SR, null_mut(), null_mut(), &mut err).is_null());
        assert!(!err.is_null());
        sf_string_free(err);
        let mut l = [1f32; 100];
        sf_render(null_mut(), 0.0, l.as_mut_ptr(), null_mut(), 100);
        assert_eq!(l, [0.0; 100]);
    }
    let mut t = T::new("bad");
    unsafe {
        assert!(!sf_open(t.app, 99));
        assert!(!sf_play_state(t.app, null_mut()));
        sf_play(t.app, true);
        sf_open(t.app, 1);
        sf_seek(t.app, f64::NAN);
        assert_eq!(t.state().pos, 0.0);
        sf_seek_measure(t.app, i64::MAX);
        sf_step_measure(t.app, i32::MIN);
        sf_set_speed(t.app, f64::INFINITY);
        sf_scrub_to_x(t.app, f32::NAN);
        assert!(t.state().pos.is_finite());
    }
    // 采样率不受支持：返回错误，而不是崩溃
    let h = CString::new(t.home.to_str().unwrap()).unwrap();
    unsafe {
        let mut err = null_mut();
        assert!(sf_app_new(h.as_ptr(), 1, null_mut(), null_mut(), &mut err).is_null());
        sf_string_free(err);
    }
    assert!(t.sound(0.1) < 0.001);
}

#[test]
fn sounds_are_listed_changed_and_remembered() {
    let mut t = T::new("sounds");
    let item = |app, i| unsafe {
        let mut s: SFSound = std::mem::zeroed();
        assert!(sf_sound_item(app, i, &mut s));
        s
    };
    let str = |p| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
    let mut err = null_mut();
    unsafe {
        assert_eq!(sf_sound_count(t.app), 3);
        let (a, b) = (item(t.app, 0), item(t.app, 1));
        assert!(a.current && a.ready && a.path.is_null() && a.url.is_null());
        assert!(!b.current && !b.ready && b.bytes > 1 << 20);
        assert!(str(b.url).starts_with("https://") && str(b.path).ends_with(".sf2"));
        assert!(sf_sound_problem(t.app).is_null());

        // 导入自己的音色：在别的线程载入，再换上
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/soundfont/UprightPianoKW-small.sf2");
        let p = CString::new(src.to_str().unwrap()).unwrap();
        let v = std::thread::spawn({
            let p = p.clone();
            move || sf_voice_load(p.as_ptr(), SR, null_mut()) as usize
        })
        .join()
        .unwrap() as *mut SFVoice;
        assert!(!v.is_null());
        let i = sf_sound_import(t.app, p.as_ptr(), &mut err) as usize;
        assert_eq!(i, 3);
        assert!(sf_sound_use(t.app, i, v, &mut err));
        assert!(item(t.app, i).current && str(item(t.app, i).name) == "UprightPianoKW-small");
    }
    assert!(t.sound(1.0) > 0.02, "换好后应当试听");
    unsafe {
        // 试听到一半打开乐曲：从头开始，且不自己播放
        assert!(sf_open(t.app, 0));
    }
    t.sound(2.0);
    assert!(t.sound(0.5) < 0.003, "试听应当停下");
    t.close();
    t.open();
    unsafe {
        assert!(item(t.app, 3).current, "记住上次选择");
        assert!(sf_sound_remove(t.app, 3, &mut err));
        assert!(sf_sound_count(t.app) == 3 && item(t.app, 0).current);
        let v = sf_voice_load(null(), SR, &mut err);
        assert!(sf_sound_use(t.app, 0, v, &mut err));

        // 各种失败都有说明，不会崩溃
        let bad = CString::new("/nonexistent/a.sf2").unwrap();
        for f in [
            &(|e| sf_voice_load(bad.as_ptr(), SR, e).is_null()) as &dyn Fn(_) -> bool,
            &|e| sf_sound_import(t.app, bad.as_ptr(), e) == -1,
            &|e| !sf_sound_install(t.app, 1, bad.as_ptr(), e),
            &|e| !sf_sound_install(t.app, 99, bad.as_ptr(), e),
            &|e| !sf_sound_remove(t.app, 0, e),
            &|e| !sf_sound_use(t.app, 99, sf_voice_load(null(), SR, null_mut()), e),
        ] {
            err = null_mut();
            assert!(f(&mut err) && !err.is_null());
            sf_string_free(err);
        }
        assert!(!sf_sound_use(t.app, 0, null_mut(), null_mut()));
        assert!(!sf_sound_item(t.app, 99, null_mut()) && sf_sound_count(null()) == 0);
        sf_voice_free(null_mut());
    }
}

#[test]
fn official_pieces_are_listed_found_and_installed() {
    let mut t = T::new("official");
    let c = |s: &str| CString::new(s).unwrap();
    let str = |p| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
    let item = |app, i| unsafe {
        let mut s: SFOfficial = std::mem::zeroed();
        assert!(sf_official_item(app, i, &mut s));
        s
    };
    let score = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/scores/minuet-in-g.mxl");
    let bytes = std::fs::read(score).unwrap();
    let index = format!(
        "path\tbytes\ttitle\tcomposer\tcollection\tlevel\tlicense\tcredit\n\
         scores/chopin/nocturnes/op-09-no-2.mxl\t{}\tNocturne, Op. 9 No. 2\tFrédéric Chopin\tNocturnes\t4\tCC BY 4.0\tSomeone\n",
        bytes.len()
    );
    std::fs::create_dir_all(&t.home).unwrap();
    let file = t.home.join("tmp");
    let give = |b: &[u8]| {
        std::fs::write(&file, b).unwrap();
        c(file.to_str().unwrap())
    };
    let mut err = null_mut();
    unsafe {
        let url = sf_official_url();
        assert!(str(url).ends_with("/index.tsv"));
        sf_string_free(url);
        assert_eq!(sf_official_count(t.app), 0);
        assert!(sf_official_receive(
            t.app,
            give(index.as_bytes()).as_ptr(),
            &mut err
        ));
    }
    t.close();
    t.open();
    unsafe {
        assert_eq!(sf_official_count(t.app), 1, "上次的列表还在");
        let i = item(t.app, 0);
        assert_eq!((i.level, i.piece, i.bytes), (4, -1, bytes.len() as u64));
        assert!(str(i.url).ends_with(&str(i.path)) && str(i.license) == "CC BY 4.0");
        assert!(sf_official_matches(t.app, 0, c("frederic 9-2").as_ptr()));
        assert!(!sf_official_matches(t.app, 0, c("2 9").as_ptr()));
        for f in [
            &(|e| sf_official_install(t.app, 0, give(&bytes[1..]).as_ptr(), e) == -1)
                as &dyn Fn(_) -> bool,
            &|e| sf_official_install(t.app, 9, give(&bytes).as_ptr(), e) == -1,
            &|e| sf_official_install(t.app, 0, null(), e) == -1,
            &|e| !sf_official_receive(t.app, give(b"<html>").as_ptr(), e),
            &|e| !sf_official_receive(null_mut(), give(b"").as_ptr(), e),
        ] {
            err = null_mut();
            assert!(f(&mut err) && !err.is_null());
            sf_string_free(err);
        }
        err = null_mut();
        let p = sf_official_install(t.app, 0, give(&bytes).as_ptr(), &mut err);
        assert!(p == 5 && err.is_null() && !file.exists());
        assert_eq!(item(t.app, 0).piece, 5);
        assert_eq!(str(sf_folder_name(t.app, 0)), "Frédéric Chopin");
        assert!(sf_open(t.app, 5));
        assert!(!sf_official_item(t.app, 9, null_mut()) && sf_official_count(null()) == 0);
    }
}
