use staveflow::{audio::*, engrave::*, library::*, midi_in, score::*};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc::channel},
};

const BUILTINS: usize = 5;

fn rm(f: impl Fn(&mut RawMeasure)) -> RawMeasure {
    let mut m = RawMeasure {
        len: 4 * TPQ,
        ..Default::default()
    };
    f(&mut m);
    m
}
fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("staveflow-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn simple_repeat() {
    let ms = [
        rm(|m| m.repeat_forward = true),
        rm(|m| m.repeat_backward = Some(2)),
        rm(|_| ()),
    ];
    assert_eq!(playback_order(&ms), [0, 1, 0, 1, 2]);
}

#[test]
fn first_and_second_endings_twice() {
    let sec = || {
        [
            rm(|m| m.repeat_forward = true),
            rm(|m| {
                m.endings = vec![1];
                m.repeat_backward = Some(2)
            }),
            rm(|m| m.endings = vec![2]),
        ]
    };
    let ms: Vec<_> = sec().into_iter().chain(sec()).chain([rm(|_| ())]).collect();
    assert_eq!(playback_order(&ms), [0, 1, 0, 2, 3, 4, 3, 5, 6]);
}

#[test]
fn unmarked_second_ending() {
    let ms = [
        rm(|_| ()),
        rm(|m| {
            m.endings = vec![1];
            m.repeat_backward = Some(2)
        }),
        rm(|_| ()),
        rm(|m| m.repeat_backward = Some(2)),
    ];
    assert_eq!(playback_order(&ms), [0, 1, 0, 2, 3, 2, 3]);
}

#[test]
fn da_capo_al_fine_and_coda() {
    let ms = [
        rm(|m| m.repeat_backward = Some(2)),
        rm(|m| m.fine = true),
        rm(|m| m.da_capo = true),
        rm(|_| ()),
    ];
    assert_eq!(playback_order(&ms), [0, 0, 1, 2, 0, 1]);
    let ms = [
        rm(|_| ()),
        rm(|m| m.segno = true),
        rm(|m| m.to_coda = true),
        rm(|m| m.dal_segno = true),
        rm(|m| m.coda = true),
    ];
    assert_eq!(playback_order(&ms), [0, 1, 2, 3, 1, 2, 4]);
}

#[test]
fn spelling_round_trips() {
    const SEMI: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    for key in -7..=7 {
        for m in 21..=108u8 {
            let (s, a) = spell(m, key);
            assert_eq!(
                (s.div_euclid(7) + 1) * 12 + SEMI[s.rem_euclid(7) as usize] + a,
                m as i32,
                "key {key} midi {m}"
            );
        }
        // 调内音不需要临时记号
        for i in -1..=5 {
            let m = 60 + ((key + i) * 7).rem_euclid(12) as u8;
            let (s, a) = spell(m, key);
            assert_eq!(a, key_alter(key, s), "key {key} midi {m}");
        }
    }
    assert_eq!(spell(60, 0), (28, 0));
}

#[test]
fn time_map_inverts() {
    let t = TimeMap::new(&[(0, 60.0), (TPQ * 4, 120.0), (TPQ * 8, 30.0)]);
    assert!((t.sec((TPQ * 8) as f64) - 6.0).abs() < 1e-9);
    for s in [0.0, 1.3, 4.0, 5.9, 11.0] {
        assert!((t.sec(t.tick(s)) - s).abs() < 1e-9);
    }
}

#[test]
fn builtins_are_sane() {
    let l = Library::open(Some(tmp("builtin"))).unwrap();
    assert_eq!(l.items.len(), BUILTINS);
    for it in &l.items {
        let s = &it.score;
        assert!(
            it.secs > 15.0 && it.secs < 900.0,
            "{} {}",
            it.title,
            it.secs
        );
        for w in s.measures.windows(2) {
            assert_eq!(w[0].start + w[0].len, w[1].start, "{}", it.title);
        }
        for n in &s.notes {
            let m = &s.measures[s.measure_at(n.start)];
            assert!(
                n.start + n.dur <= m.start + m.len + 2,
                "{} 小节 {} 的音超出小节",
                it.title,
                m.number
            );
        }
        assert!(
            s.play
                .iter()
                .all(|p| p.end > p.start && (21..=108).contains(&p.midi)),
            "{}",
            it.title
        );
        assert!(
            s.play.iter().any(|p| p.hand == 0) && s.play.iter().any(|p| p.hand == 1),
            "{}",
            it.title
        );
        // 横坐标必须随时间单调，否则谱面会倒着滚
        let e = Engraving::new(s);
        let mut last = f32::MIN;
        let mut t = 0;
        while t <= s.end_tick() {
            let x = e.x_at(t as f64);
            assert!(x >= last, "{} tick {t}", it.title);
            last = x;
            t += TPQ / 8;
        }
    }
}

#[test]
fn utf16_scores_decode() {
    let text = "<a>钢琴</a>";
    let le = text.encode_utf16().flat_map(u16::to_le_bytes);
    let be = text.encode_utf16().flat_map(u16::to_be_bytes);
    let le: Vec<u8> = [0xFF, 0xFE].into_iter().chain(le).collect();
    let be: Vec<u8> = [0xFE, 0xFF].into_iter().chain(be).collect();
    assert_eq!(staveflow::import_xml::decode(&le).unwrap(), text);
    assert_eq!(staveflow::import_xml::decode(&be).unwrap(), text);
}

#[test]
fn ties_merge_into_one_sound() {
    let xml = r#"<score-partwise><part-list/><part id="P1">
      <measure number="1"><attributes><divisions>1</divisions><key><fifths>1</fifths></key></attributes>
        <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>4</duration><tie type="start"/><type>whole</type></note></measure>
      <measure number="2"><note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>2</duration><tie type="stop"/><type>half</type></note>
        <note><pitch><step>F</step><octave>4</octave></pitch><duration>2</duration><type>half</type></note></measure></part></score-partwise>"#;
    let s = parse(xml.as_bytes()).unwrap();
    assert_eq!(s.play.len(), 2);
    assert_eq!((s.play[0].start, s.play[0].end), (0, 6 * TPQ));
    let acc: Vec<_> = s.notes.iter().map(|n| n.accidental).collect();
    assert_eq!(acc, [None, None, Some(0)]);
}

/// 两小节右手四分音符、左手全音符的 MIDI。
fn midi_file() -> Vec<u8> {
    let track = |ev: Vec<u8>| {
        let mut t = b"MTrk".to_vec();
        t.extend((ev.len() as u32 + 4).to_be_bytes());
        t.extend(ev);
        t.extend([0, 0xFF, 0x2F, 0]);
        t
    };
    let mut f = b"MThd\0\0\0\x06\0\x01\0\x03\0\x60".to_vec();
    f.extend(track(vec![
        0, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, 0, 0xFF, 0x58, 4, 4, 2, 24, 8,
    ]));
    let mut r = vec![];
    for k in [60u8, 62, 64, 65, 67, 69, 71, 72] {
        r.extend([0, 0x90, k, 90, 90, 0x80, k, 0]); // 比整拍略短
        r.extend([6, 0xB0, 1, 0]);
    }
    f.extend(track(r));
    f.extend(track(vec![
        0, 0x91, 48, 80, 0x83, 0x00, 0x81, 48, 0, 0, 0x91, 43, 80, 0x83, 0x00, 0x81, 43, 0,
    ]));
    f
}

#[test]
fn midi_becomes_notation() {
    let s = parse(&midi_file()).unwrap();
    assert_eq!(s.measures.len(), 2);
    let rh: Vec<_> = s.notes.iter().filter(|n| n.staff == 0).collect();
    assert_eq!(rh.len(), 8);
    assert!(
        rh.iter().all(|n| n.shape == Shape { base: 2, dots: 0 }),
        "{rh:?}"
    );
    let lh: Vec<_> = s.notes.iter().filter(|n| n.staff == 1).collect();
    assert!(lh.len() == 2 && lh.iter().all(|n| n.shape.base == 0));
    assert!(s.rests.is_empty());
    assert_eq!(s.measures[0].key, 0);
    // 120 BPM，两小节 4 秒
    assert!((item(s, None).secs - 4.0).abs() < 0.01);
}

#[test]
fn import_persists_and_removes_copy_only() {
    let (home, src) = (tmp("home"), tmp("src").join("我的 曲子.mid"));
    std::fs::write(&src, midi_file()).unwrap();
    let mut l = Library::open(Some(home.clone())).unwrap();
    let (i, new) = l.import(&src).unwrap();
    assert!(new);
    assert_eq!(l.import(&src).unwrap(), (i, false));
    let mut l = Library::open(Some(home.clone())).unwrap();
    assert_eq!(l.items.len(), BUILTINS + 1);
    assert_eq!(l.items[BUILTINS].title, "我的 曲子");
    assert!(l.remove(0).is_err());
    l.remove(BUILTINS).unwrap();
    assert!(src.exists());
    assert_eq!(Library::open(Some(home)).unwrap().items.len(), BUILTINS);
}

#[test]
fn bad_files_are_rejected() {
    for b in [
        &b""[..],
        b"hello",
        b"MThd",
        b"PK\x03\x04junk",
        b"<html></html>",
        b"<score-partwise/>",
        b"\xFF\xFE",
    ] {
        assert!(parse(b).is_err(), "{b:?}");
    }
}

#[test]
fn dragged_paths() {
    assert_eq!(
        clean_path(r" /tmp/a\ b\(1\).mid "),
        PathBuf::from("/tmp/a b(1).mid")
    );
    assert_eq!(clean_path("'/tmp/a b.mid'"), PathBuf::from("/tmp/a b.mid"));
    assert_eq!(
        clean_path("~/x.mid"),
        dirs::home_dir().unwrap().join("x.mid")
    );
}

#[test]
fn midi_messages() {
    use midi_in::{MidiMsg::*, decode};
    assert_eq!(decode(&[0x93, 60, 90]), Some(On(60, 90)));
    assert_eq!(decode(&[0x90, 60, 0]), Some(Off(60)));
    assert_eq!(decode(&[0x80, 60, 64]), Some(Off(60)));
    assert_eq!(decode(&[0xB0, 64, 127]), Some(Pedal(true)));
    assert_eq!(decode(&[0xF8]), None);
}

struct Rig(Engine, std::sync::mpsc::Sender<Cmd>, Arc<Shared>);
impl Rig {
    fn new() -> Rig {
        let (tx, rx) = channel();
        let sh = Arc::new(Shared::default());
        Rig(
            Engine::new(&load_soundfont(None).unwrap(), 44100, rx, sh.clone()).unwrap(),
            tx,
            sh,
        )
    }
    fn run(&mut self, secs: f64) -> f32 {
        let mut b = vec![0.0; (secs * 44100.0) as usize * 2];
        self.0.render(&mut b, 2);
        assert!(b.iter().all(|x| x.abs() <= 1.0));
        b.iter().fold(0.0, |a, x| a.max(x.abs()))
    }
}

#[test]
fn engine_plays_seeks_mutes_loops_and_stops() {
    let s = parse(&midi_file()).unwrap();
    let (ev, end) = events(&s, &TimeMap::new(&s.tempos));
    let mut r = Rig::new();
    r.1.send(Cmd::Load(ev, end)).unwrap();
    assert!(r.run(0.2) < 1e-4, "未播放时应当安静");
    r.1.send(Cmd::Play(true)).unwrap();
    assert!(r.run(1.0) > 0.03);
    assert!((r.2.pos() - 1.0).abs() < 0.01);
    r.1.send(Cmd::Speed(0.5)).unwrap();
    r.run(1.0);
    assert!((r.2.pos() - 1.5).abs() < 0.01);
    r.1.send(Cmd::Loop(Some((0.0, 1.0)))).unwrap();
    r.run(1.0);
    assert!(r.2.pos() < 1.0);
    r.1.send(Cmd::Loop(None)).unwrap();
    r.1.send(Cmd::Speed(1.0)).unwrap();
    r.1.send(Cmd::Seek(3.9)).unwrap();
    r.run(0.5);
    assert!(!r.2.playing());
    // 双手静音后，余音散尽就应完全安静
    r.1.send(Cmd::Mute(0, true)).unwrap();
    r.1.send(Cmd::Mute(1, true)).unwrap();
    r.run(2.0);
    r.1.send(Cmd::Play(true)).unwrap();
    assert!(r.run(1.0) < 0.01);
}

/// 0 秒踩下踏板并弹一个和弦，键很快松开，声音只靠踏板延续。
fn pedalled() -> Rig {
    let at = |t, k| Ev { t, k };
    let mut ev = vec![at(0.0, EvKind::Pedal(true))];
    ev.extend([36, 48, 60].map(|k| at(0.0, EvKind::On(1, k, 110))));
    ev.extend([36, 48, 60].map(|k| at(0.2, EvKind::Off(1, k))));
    ev.push(at(30.0, EvKind::Pedal(false)));
    let mut r = Rig::new();
    r.1.send(Cmd::Load(ev, 31.0)).unwrap();
    r.1.send(Cmd::Play(true)).unwrap();
    assert!(r.run(1.0) > 0.03);
    r
}

#[test]
fn pausing_and_seeking_release_pedalled_notes() {
    // 踏板踩着时，声音本来会一直延续
    let mut r = pedalled();
    r.run(1.0);
    assert!(r.run(0.2) > 0.01);
    // 网页和 iPad 暂停时会紧接着跳到听到的位置
    let mut r = pedalled();
    r.1.send(Cmd::Play(false)).unwrap();
    r.1.send(Cmd::Seek(0.95)).unwrap();
    r.run(1.0);
    assert!(r.run(0.2) < 0.002, "暂停后仍有延音");
    // 暂停中再跳转，也不能把踏板踩回去
    let mut r = pedalled();
    r.1.send(Cmd::Play(false)).unwrap();
    r.run(0.01);
    r.1.send(Cmd::Seek(5.0)).unwrap();
    r.run(1.0);
    assert!(r.run(0.2) < 0.002, "暂停中跳转后仍有延音");
    // 播放中跳到另一处踩着踏板的地方，旧的音要放开
    let mut r = pedalled();
    r.1.send(Cmd::Seek(10.0)).unwrap();
    r.run(1.0);
    assert!(r.run(0.2) < 0.002, "跳转后仍有延音");
}

#[test]
fn pedal_comes_back_when_playing_on() {
    let on = |k| Ev {
        t: 2.0,
        k: EvKind::On(1, k, 110),
    };
    let ev = vec![
        Ev {
            t: 0.0,
            k: EvKind::Pedal(true),
        },
        on(48),
        Ev {
            t: 2.1,
            k: EvKind::Off(1, 48),
        },
        Ev {
            t: 30.0,
            k: EvKind::Pedal(false),
        },
    ];
    for seek in [false, true] {
        let mut r = Rig::new();
        r.1.send(Cmd::Load(ev.clone(), 31.0)).unwrap();
        r.1.send(Cmd::Play(true)).unwrap();
        r.run(1.0);
        r.1.send(Cmd::Play(false)).unwrap();
        r.run(0.2);
        if seek {
            r.1.send(Cmd::Seek(1.0)).unwrap();
        }
        r.1.send(Cmd::Play(true)).unwrap();
        r.run(2.5);
        assert!(r.run(0.2) > 0.01, "继续播放后踏板没有恢复");
    }
}

#[test]
fn live_input_sounds_without_a_score() {
    let mut r = Rig::new();
    r.1.send(Cmd::LiveOn(60, 100)).unwrap();
    assert!(r.run(0.3) > 0.03);
    r.1.send(Cmd::LiveOff(60)).unwrap();
    r.run(2.0);
    assert!(r.run(0.2) < 0.005);
    r.1.send(Cmd::FreeMetronome(Some(120.0))).unwrap();
    assert!(r.run(0.2) > 0.1);
}

#[test]
fn dynamics_apply_by_time_not_file_order() {
    let note = |v| {
        format!(
            "<note><pitch><step>C</step><octave>{v}</octave></pitch><duration>2</duration><voice>{v}</voice></note>"
        )
    };
    let xml = format!(
        "<score-partwise><part><measure><attributes><divisions>1</divisions></attributes>{a}<direction><direction-type><dynamics><ff/></dynamics></direction-type></direction>{a}<backup><duration>4</duration></backup><direction><direction-type><dynamics><pp/></dynamics></direction-type></direction>{b}{b}</measure></part></score-partwise>",
        a = note(5),
        b = note(4)
    );
    let s = parse(xml.as_bytes()).unwrap();
    assert!(
        s.play
            .iter()
            .all(|p| p.vel == if p.start == 0 { 55 } else { 110 }),
        "{:?}",
        s.play
    );
}

#[test]
fn nocturne_48_1_is_complete() {
    let l = Library::open(Some(tmp("noct"))).unwrap();
    let s = &l
        .items
        .iter()
        .find(|i| i.title.contains("Op. 48"))
        .unwrap()
        .score;
    assert_eq!(s.measures.len(), 77);
    assert!(s.measures.iter().all(|m| m.len == 4 * TPQ));
    // 首拍左手 C2+C3，第二拍右手 G5；中段 25–48 小节转 C 大调
    let at = |t| {
        s.play
            .iter()
            .filter(|p| p.start == t)
            .map(|p| p.midi)
            .collect::<Vec<_>>()
    };
    assert_eq!(at(0), [36, 48]);
    assert_eq!(at(TPQ), [55, 63, 67, 79]);
    assert_eq!(
        (s.measures[0].key, s.measures[24].key, s.measures[48].key),
        (-3, 0, -3)
    );
    assert!(s.pedals.len() > 200);
}
