//! 发声与播放时钟。音序器跑在音频回调里，画面读取它的位置，所以声画不会漂移。

use crate::lang::tr;
use crate::score::{Score, TPQ, TimeMap};
use crate::t;
use anyhow::{Result, anyhow, bail};
use rustysynth::{SoundFont, SoundFontError, Synthesizer, SynthesizerSettings};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender};
#[cfg(feature = "terminal")]
use {
    anyhow::Context,
    cpal::traits::{DeviceTrait, HostTrait, StreamTrait},
    std::sync::mpsc::channel,
    std::time::{Duration, Instant},
};

const LIVE: i32 = 2;
/// 内置音色偏轻，补一点增益。
pub const GAIN: f32 = 2.0;
/// 内置音色试奏一段的响度（不加增益），其他音色向它看齐。
const LOUDNESS: f32 = 0.06;
/// 音序器的时间粒度（采样数），44.1kHz 下约 1.5ms。
const CHUNK: usize = 64;
/// 跳转后隔这么多秒才恢复踏板。合成器在渲染时才真正松开音，立刻踩回去会把旧的音留住。
const REPEDAL: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EvKind {
    Off(u8, u8),
    Pedal(bool),
    On(u8, u8, u8),
    Click(bool),
}

#[derive(Clone, Copy, Debug)]
pub struct Ev {
    pub t: f64,
    pub k: EvKind,
}

pub enum Cmd {
    /// 换一套音色。换下来的那套送回去，不在音频线程里释放
    Voice(Box<Voice>, Sender<Box<Voice>>),
    Load(Vec<Ev>, f64),
    Play(bool),
    Seek(f64),
    Speed(f64),
    Mute(u8, bool),
    Loop(Option<(f64, f64)>),
    Volume(f32),
    Metronome(bool),
    /// 自由演奏里的独立节拍器
    FreeMetronome(Option<f64>),
    LiveOn(u8, u8),
    LiveOff(u8),
    LivePedal(bool),
    LiveQuiet,
}

#[derive(Default)]
pub struct Shared {
    pos: AtomicU64,
    playing: AtomicBool,
}

impl Shared {
    pub fn pos(&self) -> f64 {
        f64::from_bits(self.pos.load(Relaxed))
    }
    pub fn playing(&self) -> bool {
        self.playing.load(Relaxed)
    }
}

/// 把乐谱变成按秒排序的事件表。
pub fn events(sc: &Score, tm: &TimeMap) -> (Vec<Ev>, f64) {
    let mut ev = vec![];
    let mut last: std::collections::HashMap<(u8, u8), usize> = Default::default();
    let mut notes = sc.play.clone();
    // 同一只手同一个键重叠时，前一个音先放开
    for i in 0..notes.len() {
        let n = notes[i].clone();
        if let Some(p) = last.insert((n.hand, n.midi), i) {
            notes[p].end = notes[p].end.min(n.start);
        }
    }
    for n in notes.iter().filter(|n| n.end > n.start) {
        ev.push(Ev {
            t: tm.sec(n.start as f64),
            k: EvKind::On(n.hand & 1, n.midi, n.vel),
        });
        ev.push(Ev {
            t: tm.sec(n.end as f64),
            k: EvKind::Off(n.hand & 1, n.midi),
        });
    }
    for &(t, d) in &sc.pedals {
        ev.push(Ev {
            t: tm.sec(t as f64),
            k: EvKind::Pedal(d),
        });
    }
    for m in &sc.measures {
        let beat = beat_len(m.time);
        let mut t = 0;
        while t < m.len {
            ev.push(Ev {
                t: tm.sec((m.start + t) as f64),
                k: EvKind::Click(t == 0),
            });
            t += beat;
        }
    }
    let rank = |k: &EvKind| match k {
        EvKind::Off(..) => 0,
        EvKind::Pedal(_) => 1,
        _ => 2,
    };
    ev.sort_by(|a, b| a.t.total_cmp(&b.t).then(rank(&a.k).cmp(&rank(&b.k))));
    let end = tm
        .sec(sc.end_tick() as f64)
        .max(ev.last().map_or(0.0, |e| e.t));
    (ev, end)
}

pub fn beat_len(time: (u32, u32)) -> i64 {
    if time.1 == 8 && time.0.is_multiple_of(3) {
        TPQ * 3 / 2
    } else {
        TPQ * 4 / i64::from(time.1)
    }
}

/// 一套可以出声的音色。
pub struct Voice {
    synth: Synthesizer,
    gain: f32,
}

impl Voice {
    pub fn new(sf: &Arc<SoundFont>, sr: u32, gain: f32) -> Result<Voice> {
        let mut set = SynthesizerSettings::new(sr as i32);
        set.maximum_polyphony = 128;
        let synth = Synthesizer::new(sf, &set).map_err(|e| {
            anyhow!(t!(
                "Could not start the synthesizer: {e}",
                "合成器初始化失败：{e}"
            ))
        })?;
        Ok(Voice { synth, gain })
    }

    /// 音色库录得有轻有重：先试奏一段，把响度调到和内置音色一样。
    pub fn matched(sf: &Arc<SoundFont>, sr: u32) -> Result<Voice> {
        let mut v = Voice::new(sf, sr, GAIN)?;
        let rms = v.loudness(sr);
        if rms < 1e-5 {
            bail!(tr(
                "This soundfont makes no sound on the piano keys",
                "这个音色库在钢琴键上没有声音"
            ));
        }
        v.gain = (GAIN * LOUDNESS / rms).clamp(0.05, 40.0);
        Ok(v)
    }

    /// 从低到高弹几个音，返回整段的均方根。
    fn loudness(&mut self, sr: u32) -> f32 {
        self.synth.set_master_volume(1.0);
        let n = sr as usize / 4;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        let mut sum = 0.0;
        let keys = [36, 48, 55, 60, 64, 67, 72, 84];
        for k in keys {
            self.synth.note_on(0, k, 80);
            self.synth.render(&mut l, &mut r);
            self.synth.note_off(0, k);
            sum += l.iter().chain(&r).map(|x| x * x).sum::<f32>();
        }
        self.synth.reset();
        (sum / (keys.len() * n * 2) as f32).sqrt()
    }
}

pub struct Engine {
    voice: Voice,
    volume: f32,
    rx: Receiver<Cmd>,
    shared: Arc<Shared>,
    sr: f64,
    ev: Vec<Ev>,
    idx: usize,
    end: f64,
    pos: f64,
    /// 离恢复踏板还有多少秒；只在播放时倒数，所以暂停时踏板总是松开的
    repedal: Option<f64>,
    speed: f64,
    playing: bool,
    mute: [bool; 2],
    lp: Option<(f64, f64)>,
    metro: bool,
    free: Option<f64>,
    free_t: f64,
    free_n: u32,
    click: (f32, f32, f32), // 相位、步进、包络
    buf: (Vec<f32>, Vec<f32>),
}

impl Engine {
    pub fn new(voice: Voice, sr: u32, rx: Receiver<Cmd>, shared: Arc<Shared>) -> Engine {
        let mut e = Engine {
            voice,
            volume: 0.8,
            rx,
            shared,
            sr: f64::from(sr),
            ev: vec![],
            idx: 0,
            end: 0.0,
            pos: 0.0,
            repedal: None,
            speed: 1.0,
            playing: false,
            mute: [false; 2],
            lp: None,
            metro: false,
            free: None,
            free_t: 0.0,
            free_n: 0,
            click: (0.0, 0.0, 0.0),
            buf: (vec![0.0; CHUNK], vec![0.0; CHUNK]),
        };
        e.set_volume(e.volume);
        e
    }

    fn set_volume(&mut self, v: f32) {
        self.volume = v;
        self.voice.synth.set_master_volume(v * self.voice.gain);
    }

    fn quiet(&mut self) {
        for ch in 0..2 {
            self.voice.synth.process_midi_message(ch, 0xB0, 64, 0);
            self.voice.synth.note_off_all_channel(ch, false);
        }
    }

    fn seek(&mut self, t: f64) {
        self.quiet();
        self.pos = t.clamp(0.0, self.end);
        self.idx = self.ev.partition_point(|e| e.t < self.pos - 1e-9);
        self.restore_pedal();
    }

    /// 播放时按当前位置恢复踏板状态。
    fn restore_pedal(&mut self) {
        let last = self.ev[..self.idx].iter().rev().find_map(|e| match e.k {
            EvKind::Pedal(d) => Some(d),
            _ => None,
        });
        self.repedal = (last == Some(true)).then_some(REPEDAL);
    }

    fn pedal(&mut self, d: bool) {
        self.repedal = None;
        for ch in 0..2 {
            self.voice
                .synth
                .process_midi_message(ch, 0xB0, 64, if d { 127 } else { 0 });
        }
    }

    fn cmd(&mut self, c: Cmd) {
        match c {
            Cmd::Voice(mut v, back) => {
                std::mem::swap(&mut self.voice, &mut v);
                self.set_volume(self.volume);
                if self.playing {
                    self.restore_pedal();
                }
                let _ = back.send(v);
            }
            Cmd::Load(ev, end) => {
                self.ev = ev;
                self.end = end;
                self.lp = None;
                self.playing = false;
                self.mute = [false; 2];
                self.seek(0.0);
            }
            Cmd::Play(p) => {
                if p && self.pos >= self.end {
                    self.seek(0.0);
                }
                if !p {
                    self.quiet();
                    self.restore_pedal();
                }
                self.playing = p;
            }
            Cmd::Seek(t) => self.seek(t),
            Cmd::Speed(s) => self.speed = s,
            Cmd::Mute(h, m) => {
                self.mute[h as usize & 1] = m;
                if m {
                    self.voice
                        .synth
                        .note_off_all_channel(i32::from(h & 1), false);
                }
            }
            Cmd::Loop(l) => self.lp = l,
            Cmd::Volume(v) => self.set_volume(v),
            Cmd::Metronome(m) => self.metro = m,
            Cmd::FreeMetronome(b) => {
                self.free = b;
                self.free_t = 0.0;
                self.free_n = 0;
            }
            Cmd::LiveOn(k, v) => self.voice.synth.note_on(LIVE, k.into(), v.into()),
            Cmd::LiveOff(k) => self.voice.synth.note_off(LIVE, k.into()),
            Cmd::LivePedal(d) => {
                self.voice
                    .synth
                    .process_midi_message(LIVE, 0xB0, 64, if d { 127 } else { 0 })
            }
            Cmd::LiveQuiet => {
                self.voice.synth.process_midi_message(LIVE, 0xB0, 64, 0);
                self.voice.synth.note_off_all_channel(LIVE, false);
            }
        }
    }

    fn tick(&mut self, strong: bool) {
        let f = if strong { 1760.0 } else { 1175.0 };
        self.click = (
            0.0,
            f * std::f32::consts::TAU / self.sr as f32,
            if strong { 0.35 } else { 0.22 },
        );
    }

    /// 生成交错立体声；channels 可以是 1 或更多。
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        while let Ok(c) = self.rx.try_recv() {
            self.cmd(c);
        }
        for block in out.chunks_mut(CHUNK * channels) {
            let n = block.len() / channels;
            let dt = n as f64 / self.sr;
            if self.playing {
                if let Some(left) = &mut self.repedal {
                    *left -= dt;
                    if *left <= 0.0 {
                        self.pedal(true);
                    }
                }
                while self.idx < self.ev.len() && self.ev[self.idx].t <= self.pos {
                    match self.ev[self.idx].k {
                        EvKind::On(h, k, v) if !self.mute[h as usize] => {
                            self.voice.synth.note_on(h.into(), k.into(), v.into())
                        }
                        EvKind::Off(h, k) => self.voice.synth.note_off(h.into(), k.into()),
                        EvKind::Pedal(d) => self.pedal(d),
                        EvKind::Click(s) if self.metro => self.tick(s),
                        _ => {}
                    }
                    self.idx += 1;
                }
                self.pos += dt * self.speed;
                if let Some((a, b)) = self.lp {
                    if self.pos >= b {
                        self.seek(a);
                    }
                } else if self.pos >= self.end {
                    self.pos = self.end;
                    self.playing = false;
                    self.quiet();
                }
            }
            if let Some(bpm) = self.free {
                self.free_t -= dt;
                if self.free_t <= 0.0 {
                    self.tick(self.free_n.is_multiple_of(4));
                    self.free_n += 1;
                    self.free_t += 60.0 / bpm;
                }
            }
            let (l, r) = (&mut self.buf.0[..n], &mut self.buf.1[..n]);
            self.voice.synth.render(l, r);
            for (i, f) in block.chunks_mut(channels).enumerate() {
                let mut c = 0.0;
                if self.click.2 > 0.001 {
                    c = self.click.0.sin() * self.click.2;
                    self.click.0 += self.click.1;
                    self.click.2 *= 1.0 - 90.0 / self.sr as f32;
                }
                // 软限幅，避免大和弦削波
                let (a, b) = (soft(l[i] + c), soft(r[i] + c));
                if channels == 1 {
                    f[0] = (a + b) / 2.0;
                } else {
                    f.fill(0.0);
                    f[0] = a;
                    f[1] = b;
                }
            }
        }
        self.shared.pos.store(self.pos.to_bits(), Relaxed);
        self.shared.playing.store(self.playing, Relaxed);
    }
}

/// 换一套音色的命令；换下来的在另一个线程里释放。
pub fn swap(v: Voice) -> Cmd {
    let (tx, rx) = std::sync::mpsc::channel();
    // 网页里没有线程，用不到这里
    std::thread::spawn(move || drop(rx.recv()));
    Cmd::Voice(Box::new(v), tx)
}

/// 换音色后试听的一小段：一串踩着踏板的琶音，由轻到重，跨四个八度。
pub fn preview() -> (Vec<Ev>, f64) {
    let mut ev = vec![Ev {
        t: 0.0,
        k: EvKind::Pedal(true),
    }];
    for (i, k) in [36, 43, 52, 55, 60, 64, 67, 72, 76, 84]
        .into_iter()
        .enumerate()
    {
        ev.push(Ev {
            t: 0.16 * i as f64,
            k: EvKind::On(0, k, 58 + 4 * i as u8),
        });
    }
    ev.push(Ev {
        t: 3.4,
        k: EvKind::Pedal(false),
    });
    for k in [36, 43, 52, 55, 60, 64, 67, 72, 76, 84] {
        ev.push(Ev {
            t: 3.4,
            k: EvKind::Off(0, k),
        });
    }
    (ev, 4.0)
}

fn soft(x: f32) -> f32 {
    if x.abs() < 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((x.abs() - 0.8) / 0.2).tanh())
    }
}

#[cfg(feature = "terminal")]
pub struct Audio {
    pub tx: Sender<Cmd>,
    pub sr: u32,
    pub shared: Arc<Shared>,
    /// 没有输出设备时给出原因，此时仍能静音播放。
    pub warning: Option<String>,
    _stream: Option<cpal::Stream>,
}

/// 内置音色。
#[cfg(feature = "terminal")]
pub fn builtin(sr: u32) -> Result<Voice> {
    let sf = parse_soundfont(include_bytes!(
        "../assets/soundfont/UprightPianoKW-small.sf2"
    ))?;
    Voice::new(&sf, sr, GAIN)
}

/// 磁盘上的音色库。
#[cfg(feature = "terminal")]
pub fn load_voice(p: &std::path::Path, sr: u32) -> Result<Voice> {
    let why = || t!("Cannot read soundfont {}", "读不到音色库 {}", p.display());
    let f = std::fs::File::open(p).with_context(why)?;
    Voice::matched(&read_soundfont(&mut std::io::BufReader::new(f))?, sr)
}

pub fn parse_soundfont(mut bytes: &[u8]) -> Result<Arc<SoundFont>> {
    read_soundfont(&mut bytes)
}

fn read_soundfont(r: &mut impl std::io::Read) -> Result<Arc<SoundFont>> {
    Ok(Arc::new(SoundFont::new(r).map_err(|e| match e {
        SoundFontError::UnsupportedSampleFormat => anyhow!(tr(
            "Compressed soundfonts (.sf3) are not supported; use an .sf2 file",
            "不支持压缩格式的音色库（.sf3），请用 .sf2"
        )),
        e => anyhow!(t!("Invalid soundfont: {e}", "音色库无效：{e}")),
    })?))
}

#[cfg(feature = "terminal")]
impl Audio {
    /// `voice` 按设备的采样率准备第一套音色。
    pub fn start(voice: impl FnOnce(u32) -> Result<Voice>) -> Result<Audio> {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel();
        let dev = cpal::default_host().default_output_device();
        let mut why = tr("No audio output device found", "找不到音频输出设备").to_string();
        if let Some(dev) = dev {
            match dev.default_output_config() {
                Ok(sup) => {
                    let fmt = sup.sample_format();
                    let cfg: cpal::StreamConfig = sup.into();
                    let ch = cfg.channels as usize;
                    // 流建好后才把真正的引擎交给回调，这样失败时 rx 还在手里
                    let (etx, erx) = channel::<Engine>();
                    let mut eng: Option<Engine> = None;
                    let mut fill = move |out: &mut [f32]| {
                        if eng.is_none() {
                            eng = erx.try_recv().ok();
                        }
                        match &mut eng {
                            Some(e) => e.render(out, ch),
                            None => out.fill(0.0),
                        }
                    };
                    let err = |_| {};
                    let stream = if fmt == cpal::SampleFormat::F32 {
                        dev.build_output_stream(cfg, move |d: &mut [f32], _: &_| fill(d), err, None)
                    } else {
                        let mut tmp = vec![];
                        dev.build_output_stream(
                            cfg,
                            move |d: &mut [i16], _: &_| {
                                tmp.resize(d.len(), 0.0);
                                fill(&mut tmp);
                                for (o, s) in d.iter_mut().zip(&tmp) {
                                    *o = (s * 32767.0) as i16;
                                }
                            },
                            err,
                            None,
                        )
                    };
                    match stream.and_then(|s| s.play().map(|_| s)) {
                        Ok(s) => {
                            let sr = cfg.sample_rate;
                            etx.send(Engine::new(voice(sr)?, sr, rx, shared.clone()))
                                .ok();
                            return Ok(Audio {
                                tx,
                                sr,
                                shared,
                                warning: None,
                                _stream: Some(s),
                            });
                        }
                        Err(e) => {
                            why = t!("Cannot open the audio device: {e}", "打不开音频设备：{e}")
                        }
                    }
                }
                Err(e) => {
                    why = t!(
                        "Cannot read the audio device settings: {e}",
                        "读不到音频设备配置：{e}"
                    )
                }
            }
        }
        // 没有声卡也照常走时间
        let sr = 22050;
        let mut eng = Engine::new(voice(sr)?, sr, rx, shared.clone());
        std::thread::spawn(move || {
            let t0 = Instant::now();
            let (mut done, mut b) = (0u64, vec![0.0; 256]);
            loop {
                while (done as f64) < t0.elapsed().as_secs_f64() * f64::from(sr) {
                    eng.render(&mut b, 1);
                    done += 256;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        Ok(Audio {
            tx,
            sr,
            shared,
            warning: Some(why),
            _stream: None,
        })
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}
