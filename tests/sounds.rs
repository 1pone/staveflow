use staveflow::{audio::*, lang, sounds::*};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::channel,
};

fn home(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("staveflow-sounds-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// 最小的音色库：一个循环的正弦波，铺满整个键盘。
fn sf2(amplitude: f64) -> Vec<u8> {
    let chunk = |id: &[u8], data: &[u8]| {
        let mut v = [id, &(data.len() as u32).to_le_bytes(), data].concat();
        v.resize(v.len() + v.len() % 2, 0);
        v
    };
    let words = |w: &[u16]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let name = |s: &str| {
        let mut v = s.as_bytes().to_vec();
        v.resize(20, 0);
        v
    };
    let n = 4800;
    let pcm: Vec<u8> = (0..n + 46)
        .map(|i| {
            let x = (f64::from(i) / 100.0 * std::f64::consts::TAU).sin() * amplitude;
            if i < n { (x * 32767.0) as i16 } else { 0 }
        })
        .flat_map(i16::to_le_bytes)
        .collect();
    let mut sample = name("sine");
    for v in [0u32, n as u32, 100, 4700, 48000] {
        sample.extend(v.to_le_bytes());
    }
    sample.extend([69, 0, 0, 0, 1, 0]);
    let info = [&b"INFO"[..], &chunk(b"ifil", &words(&[2, 1]))].concat();
    let data = [&b"sdta"[..], &chunk(b"smpl", &pcm)].concat();
    let end = |s: &str, tail: usize| [name(s), vec![0; tail]].concat();
    let pdta = [
        &b"pdta"[..],
        &chunk(
            b"phdr",
            &[
                end("p", 18),
                name("EOP"),
                words(&[0, 0, 1, 0, 0, 0, 0, 0, 0]),
            ]
            .concat(),
        ),
        &chunk(b"pbag", &words(&[0, 0, 1, 0])),
        &chunk(b"pmod", &[0; 10]),
        &chunk(b"pgen", &words(&[41, 0, 0, 0])),
        &chunk(b"inst", &[end("i", 2), name("EOI"), words(&[1])].concat()),
        &chunk(b"ibag", &words(&[0, 0, 2, 0])),
        &chunk(b"imod", &[0; 10]),
        &chunk(b"igen", &words(&[54, 1, 53, 0, 0, 0])),
        &chunk(b"shdr", &[sample, vec![0; 46]].concat()),
    ]
    .concat();
    let body = [
        &b"sfbk"[..],
        &chunk(b"LIST", &info),
        &chunk(b"LIST", &data),
        &chunk(b"LIST", &pdta),
    ]
    .concat();
    chunk(b"RIFF", &body)
}

fn rms(v: Voice) -> f32 {
    let (tx, rx) = channel();
    let mut e = Engine::new(v, 44100, rx, Default::default());
    let mut out = vec![0.0; 22050];
    let mut sum = 0.0;
    for k in [36, 48, 55, 60, 64, 67, 72, 84] {
        tx.send(Cmd::LiveOn(k, 80)).unwrap();
        e.render(&mut out, 2);
        tx.send(Cmd::LiveOff(k)).unwrap();
        sum += out.iter().map(|x| x * x).sum::<f32>();
    }
    sum.sqrt()
}

#[test]
fn every_sound_is_as_loud_as_the_built_in_one() {
    let d = home("loud");
    let want = rms(builtin(44100).unwrap());
    for a in [0.05, 0.9] {
        let p = d.join("a.sf2");
        fs::write(&p, sf2(a)).unwrap();
        let got = 20.0 * (rms(load_voice(&p, 44100).unwrap()) / want).log10();
        assert!(got.abs() < 1.5, "差了 {got} dB");
    }
    // 内置音色当作外来文件载入，也应得到同样的增益
    let same =
        rms(load_voice("assets/soundfont/UprightPianoKW-small.sf2".as_ref(), 44100).unwrap());
    assert!((same / want - 1.0).abs() < 0.02, "{same} {want}");
    fs::write(d.join("a.sf2"), sf2(0.0)).unwrap();
    let e = load_voice(&d.join("a.sf2"), 44100).err().unwrap();
    assert!(e.to_string().contains("no sound"), "{e}");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn changing_the_sound_keeps_the_place_and_the_volume() {
    let d = home("swap");
    fs::write(d.join("a.sf2"), sf2(0.5)).unwrap();
    let (tx, rx) = channel();
    let mut e = Engine::new(builtin(44100).unwrap(), 44100, rx, Default::default());
    let mut run = |secs: f64| {
        let mut b = vec![0.0; (secs * 44100.0) as usize * 2];
        e.render(&mut b, 2);
        b.iter().fold(0f32, |a, x| a.max(x.abs()))
    };
    let (ev, end) = preview();
    tx.send(Cmd::Load(ev, end)).unwrap();
    tx.send(Cmd::Play(true)).unwrap();
    let old = run(2.0);
    assert!(old > 0.05);
    // 踩着踏板弹到一半换音色：旧的音停下，之后的音照常
    let (back, gone) = channel();
    let v = Box::new(load_voice(&d.join("a.sf2"), 44100).unwrap());
    tx.send(Cmd::Voice(v, back)).unwrap();
    assert!(run(0.1) < old, "旧的音应当停下");
    gone.try_recv().expect("旧音色应当送回来");
    tx.send(Cmd::Seek(1.0)).unwrap();
    assert!(run(1.0) > 0.02);
    // 音量沿用
    tx.send(Cmd::Volume(0.0)).unwrap();
    run(0.1);
    tx.send(swap(builtin(44100).unwrap())).unwrap();
    tx.send(Cmd::Seek(0.0)).unwrap();
    assert!(run(1.0) < 1e-4, "静音时换音色不应出声");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn sounds_are_kept_and_remembered() {
    lang::set("en");
    let d = home("keep");
    let mut s = Sounds::open(&d);
    assert_eq!((s.list.len(), s.current), (3, 0));
    assert_eq!((s.list[0].kind, s.list[0].ready), (Kind::Builtin, true));
    assert_eq!((s.list[1].kind, s.list[1].ready), (Kind::Download, false));
    assert!(s.list[1].bytes > 1 << 20 && s.url(1).unwrap().ends_with("/yamaha-c5.sf2"));
    assert!(s.url(0).is_none() && s.path(0).is_none());

    // 没下完的不收
    let part = s.part(1).unwrap();
    fs::write(&part, b"404").unwrap();
    assert!(s.install(1, &part).is_err() && !part.exists() && !s.list[1].ready);
    let whole = |p: &Path| {
        fs::File::create(p)
            .unwrap()
            .set_len(s.list[1].bytes)
            .unwrap()
    };
    whole(&part);
    s.install(1, &part).unwrap();
    assert!(s.list[1].ready && !part.exists());

    // 导入：同一个文件只留一份，重名的另起名字，目录里的名字不被占用
    let src = d.join("My Piano.sf2");
    fs::write(&src, sf2(0.5)).unwrap();
    assert_eq!(s.import(&src).unwrap(), (3, true));
    assert_eq!(s.import(&src).unwrap(), (3, false));
    fs::write(&src, sf2(0.4)).unwrap();
    let (i, new) = s.import(&src).unwrap();
    assert!(new && s.list[i].name() == "My Piano-2");
    let clash = d.join("yamaha-c5.sf2");
    fs::write(&clash, sf2(0.4)).unwrap();
    let (c, _) = s.import(&clash).unwrap();
    assert_eq!(
        (s.list[c].name(), s.list[c].kind),
        ("yamaha-c5-2", Kind::Imported)
    );

    // 记住选择；删除后回到内置
    let i = s.list.iter().position(|x| x.name() == "My Piano").unwrap();
    s.choose(i).unwrap();
    let mut s = Sounds::open(&d);
    assert_eq!(s.list[s.current].name(), "My Piano");
    assert!(s.start(44100).unwrap().1.is_none());
    s.remove(s.current).unwrap();
    assert_eq!((s.current, Sounds::open(&d).current), (0, 0));
    assert!(s.remove(0).is_err() && src.exists());

    // 选中的文件坏了：说明原因，用内置音色
    s.choose(1).unwrap();
    let mut s = Sounds::open(&d);
    assert_eq!(s.current, 1);
    let why = s.start(44100).unwrap().1.unwrap();
    assert!(why.contains("Yamaha"), "{why}");
    assert_eq!(Sounds::open(&d).current, 0);
    fs::remove_dir_all(d).unwrap();
}
