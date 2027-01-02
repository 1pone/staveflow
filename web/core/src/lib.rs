//! 浏览器用的一层薄接口。画面、走带、时钟都直接用 iPad 版的 `sf_*` 函数（ios/core），这里只补
//! 浏览器特有的几件事：从内存导入文件；把命令和时钟在两个 wasm 实例之间搬运；把结构体摊平成
//! f64 数组，让 TypeScript 不必知道内存布局。
//!
//! 同一个 .wasm 装载两次：主线程用 `web_*` 和 `sf_*`，AudioWorklet 只用 `audio_*`。
//! 返回的指针都指向实例自己的内存，到下一次同类调用为止有效。
#![allow(clippy::missing_safety_doc)]

pub mod packet;

use anyhow::Result;
use staveflow::{
    audio::{Cmd, Engine, GAIN, Shared, Voice, parse_soundfont},
    library::{Library, Store, load_bytes},
    official::{Official, index_url},
    t,
};
use staveflow_core::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

// ---------- 内存 ----------

/// 给 JavaScript 传入数据用；交给 web_* 函数后由它们释放。
#[unsafe(no_mangle)]
pub extern "C" fn web_alloc(n: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; n].into_boxed_slice()).cast()
}

unsafe fn take(p: *mut u8, n: usize) -> Box<[u8]> {
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n)) }
}

unsafe fn take_name(p: *mut u8, n: usize) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&unsafe { take(p, n) }).into_owned())
}

// ---------- 主线程 ----------

/// 导入的文件留一份在内存，用来认出重复的；长期保存由网页放进 IndexedDB。
#[derive(Default)]
struct Kept(HashMap<PathBuf, Vec<u8>>);

impl Store for Kept {
    fn read(&self, p: &Path) -> Option<Vec<u8>> {
        self.0.get(p).cloned()
    }
    fn write(&mut self, p: &Path, b: &[u8]) -> Result<()> {
        self.0.insert(p.into(), b.into());
        Ok(())
    }
    fn delete(&mut self, p: &Path) -> Result<()> {
        self.0.remove(p);
        Ok(())
    }
}

pub struct Web {
    app: SFApp,
    ends: Ends,
    kept: Kept,
    official: Official,
    text: String,
    out: Vec<u8>,
    nums: [f64; 16],
}

impl Web {
    fn say(&mut self, s: impl Into<String>) {
        self.text = s.into();
    }

    fn nums<const N: usize>(&mut self, v: [f64; N]) -> *const f64 {
        self.nums[..N].copy_from_slice(&v);
        self.nums.as_ptr()
    }
}

fn flag(b: bool) -> f64 {
    f64::from(u8::from(b))
}

/// 失败时返回空指针（内置乐曲损坏，正常不会发生）。
#[unsafe(no_mangle)]
pub extern "C" fn web_new() -> *mut Web {
    let Ok(lib) = Library::detached() else {
        return null_mut();
    };
    let (app, ends) = SFApp::new(lib);
    Box::into_raw(Box::new(Web {
        app,
        ends,
        kept: Kept::default(),
        official: Official::default(),
        text: String::new(),
        out: vec![],
        nums: [0.0; 16],
    }))
}

/// sf_* 函数要的句柄。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_app(w: *mut Web) -> *mut SFApp {
    unsafe { &raw mut (*w).app }
}

/// 换了音色后试听。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_preview(w: &mut Web) {
    w.app.preview();
}

/// 上一次调用留下的文字（UTF-8）：错误信息、曲目信息或文件名。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_text(w: &Web) -> *const u8 {
    w.text.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_text_len(w: &Web) -> usize {
    w.text.len()
}

/// 启动时放回以前导入的文件。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_restore(
    w: &mut Web,
    name: *mut u8,
    name_len: usize,
    data: *mut u8,
    len: usize,
) -> bool {
    let (name, data) = unsafe { (take_name(name, name_len), take(data, len)) };
    let Ok(score) = load_bytes(&name, &data) else {
        return false;
    };
    w.kept.0.insert(name.clone(), data.into());
    w.app.edit_library(|l| l.put(score, name));
    true
}

/// 返回条目下标，-1 表示失败。新导入的加上 2^30。web_text 是存放用的文件名或错误信息。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_import(
    w: &mut Web,
    name: *mut u8,
    name_len: usize,
    data: *mut u8,
    len: usize,
) -> i32 {
    let (name, data) = unsafe { (take_name(name, name_len), take(data, len)) };
    let r = load_bytes(&name, &data).and_then(|score| {
        w.app
            .edit_library(|l| l.add(&name, &data, score, &mut w.kept))
    });
    match r {
        Ok((i, new)) => {
            let p = w.app.library().items[i].path.as_ref();
            w.say(p.map_or("".into(), |p| p.to_string_lossy().into_owned()));
            i as i32 + if new { 1 << 30 } else { 0 }
        }
        Err(e) => {
            w.say(format!("{e:#}"));
            -1
        }
    }
}

/// 成功后 web_text 是要从 IndexedDB 删掉的文件名。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_remove(w: &mut Web, i: usize) -> bool {
    let name = w.app.library().items.get(i).and_then(|i| i.path.clone());
    match w.app.edit_library(|l| l.remove_from(i, &mut w.kept)) {
        Ok(()) => {
            w.say(name.unwrap_or_default().to_string_lossy());
            true
        }
        Err(e) => {
            w.say(format!("{e:#}"));
            false
        }
    }
}

/// 整理曲库：0 改乐曲（文字是「曲名 NUL 作曲 NUL 文件夹」），1 新建文件夹，2 文件夹改名，
/// 3 删文件夹，4 恢复内置乐曲，5 放回上次的 web_notes。i 是乐曲或文件夹的下标。
/// 返回文件夹的新下标或 0；失败时是 -1，原因在 web_text。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_arrange(
    w: &mut Web,
    what: u32,
    i: usize,
    level: u8,
    text: *mut u8,
    len: usize,
) -> i32 {
    let text = String::from_utf8_lossy(&unsafe { take(text, len) }).into_owned();
    let r = w.app.edit_library(|l| match what {
        0 => {
            let mut f = text.split('\0');
            let mut next = || f.next().unwrap_or("");
            let (title, composer, folder) = (next(), next(), next());
            l.edit(i, title, composer, level, Some(folder)).map(|_| 0)
        }
        1 => l.add_folder(&text),
        2 => l.rename_folder(i, &text),
        3 => l.remove_folder(i).map(|_| 0),
        4 => l.restore_builtins().map(|_| 0),
        _ => l.set_notes(&text).map(|_| 0),
    });
    match r {
        Ok(i) => i as i32,
        Err(e) => {
            w.say(format!("{e:#}"));
            -1
        }
    }
}

/// web_text 是整理的结果，由网页保存。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_notes(w: &mut Web) {
    let s = w.app.library().notes();
    w.say(s);
}

/// web_text 是用 NUL 分隔的文件夹名。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_folders(w: &mut Web) {
    let s = w.app.library().folders().join("\0");
    w.say(s);
}

/// 每首乐曲一个字节：是否与搜索词相符。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_find(w: &mut Web, query: *mut u8, len: usize) -> *const u8 {
    let query = String::from_utf8_lossy(&unsafe { take(query, len) }).into_owned();
    let l = w.app.library();
    w.out = (0..l.items.len())
        .map(|i| l.matches(i, &query).into())
        .collect();
    w.out.as_ptr()
}

/// [难度, 是否导入, 秒数]；web_text 是「标题 NUL 作曲 NUL 文件夹」。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_item(w: &mut Web, i: usize) -> *const f64 {
    let Some(it) = w.app.library().items.get(i) else {
        return null();
    };
    let v = [
        it.level.unwrap_or(0).into(),
        flag(it.path.is_some()),
        it.secs,
    ];
    let folder = it.folder.as_deref().unwrap_or("");
    let s = format!("{}\0{}\0{folder}", it.title, it.composer);
    w.say(s);
    w.nums(v)
}

// ---------- 官方曲库 ----------

/// web_text 是索引的地址。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_official_url(w: &mut Web) {
    w.say(index_url());
}

/// 换成刚下载的索引，返回有多少首；内容不对时是 -1，原来的列表不变。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_official_receive(w: &mut Web, data: *mut u8, len: usize) -> i32 {
    match w.official.receive(&unsafe { take(data, len) }) {
        Ok(()) => w.official.list.len() as i32,
        Err(e) => {
            w.say(format!("{e:#}"));
            -1
        }
    }
}

/// [难度, 字节数, 在曲库里的下标（没有则为 -1）]；web_text 是
/// 「路径 NUL 地址 NUL 曲名 NUL 作曲家 NUL 作品集 NUL 许可证 NUL 署名」。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_official_item(w: &mut Web, i: usize) -> *const f64 {
    let Some(e) = w.official.list.get(i) else {
        return null();
    };
    let piece = w.app.library().official(e).map_or(-1.0, |i| i as f64);
    let v = [e.level.into(), e.bytes as f64, piece];
    let s = [
        &e.path,
        &e.url(),
        e.title(),
        e.composer(),
        e.collection(),
        &e.license,
        &e.credit,
    ]
    .join("\0");
    w.say(s);
    w.nums(v)
}

/// 列表里每首一个字节：是否与搜索词相符。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_official_find(w: &mut Web, query: *mut u8, len: usize) -> *const u8 {
    let query = String::from_utf8_lossy(&unsafe { take(query, len) }).into_owned();
    w.out = vec![0; w.official.list.len()];
    for i in w.official.find(&query) {
        w.out[i] = 1;
    }
    w.out.as_ptr()
}

/// 把下载好的一首放进曲库，返回在曲库里的下标，-1 表示失败。web_text 是存放用的文件名或错误信息。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_official_add(w: &mut Web, i: usize, data: *mut u8, len: usize) -> i32 {
    let data = unsafe { take(data, len) };
    let Some(e) = w.official.list.get(i) else {
        return -1;
    };
    let kept = &mut w.kept;
    match w.app.edit_library(|l| l.download_to(e, &data, kept)) {
        Ok(i) => {
            let name = e.file();
            w.say(name);
            i as i32
        }
        Err(e) => {
            w.say(format!("{e:#}"));
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_play_state(w: &mut Web) -> *const f64 {
    let mut s = std::mem::MaybeUninit::uninit();
    if !unsafe { sf_play_state(&w.app, s.as_mut_ptr()) } {
        return null();
    }
    let s = unsafe { s.assume_init() };
    w.nums([
        s.pos,
        s.end,
        s.tick,
        s.scroll_x.into(),
        s.measure.into(),
        s.measure_count.into(),
        s.bpm,
        s.speed,
        s.window,
        s.loop_start,
        s.loop_end,
        s.loop_.into(),
        flag(s.playing),
        flag(s.metronome),
        flag(s.mute_right),
        flag(s.mute_left),
    ])
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_free_state(w: &mut Web) -> *const f64 {
    let mut s = std::mem::MaybeUninit::uninit();
    if !unsafe { sf_free_state(&w.app, s.as_mut_ptr()) } {
        return null();
    }
    let s = unsafe { s.assume_init() };
    w.nums([
        s.base.into(),
        s.bpm,
        flag(s.metronome),
        flag(s.sustain),
        s.note_count as f64,
    ])
}

/// [图元指针, 数量, 最宽, 下谱表 y, 上界, 下界, 音块指针, 数量, 白键数, 最长, 小节指针, 数量, 最低键, 最高键]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_geometry(w: &mut Web) -> *const f64 {
    let mut g = std::mem::MaybeUninit::uninit();
    if !unsafe { sf_geometry(&w.app, g.as_mut_ptr()) } {
        return null();
    }
    let g = unsafe { g.assume_init() };
    w.nums([
        g.prims as usize as f64,
        g.prim_count as f64,
        g.max_width.into(),
        g.bass_y.into(),
        g.top.into(),
        g.bottom.into(),
        g.blocks as usize as f64,
        g.block_count as f64,
        g.white_count as f64,
        g.max_seconds.into(),
        g.bars as usize as f64,
        g.bar_count as f64,
        g.low_key.into(),
        g.high_key.into(),
    ])
}

/// [图元指针, 数量, 音块指针, 数量, 下谱表 y, 上界, 下界]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_live_geometry(
    w: &mut Web,
    host: f64,
    staff_seconds: f64,
    fall_seconds: f64,
) -> *const f64 {
    let mut g = std::mem::MaybeUninit::uninit();
    if !unsafe {
        sf_live_geometry(
            &mut w.app,
            host,
            staff_seconds,
            fall_seconds,
            g.as_mut_ptr(),
        )
    } {
        return null();
    }
    let g = unsafe { g.assume_init() };
    w.nums([
        g.prims as usize as f64,
        g.prim_count as f64,
        g.blocks as usize as f64,
        g.block_count as f64,
        g.bass_y.into(),
        g.top.into(),
        g.bottom.into(),
    ])
}

/// [图元指针, 数量, 宽度]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_header(w: &mut Web, measure: u32) -> *const f64 {
    let (mut n, mut width) = (0, 0.0);
    let p = unsafe { sf_header(&mut w.app, measure, &mut n, &mut width) };
    w.nums([p as usize as f64, n as f64, width.into()])
}

/// 全屏读谱的各行：[图元指针, 数量, 行指针, 数量]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_sheet(w: &mut Web) -> *const f64 {
    let mut s = std::mem::MaybeUninit::uninit();
    if !unsafe { sf_sheet(&w.app, s.as_mut_ptr()) } {
        return null();
    }
    let s = unsafe { s.assume_init() };
    w.nums([
        s.prims as usize as f64,
        s.prim_count as f64,
        s.systems as usize as f64,
        s.system_count as f64,
    ])
}

/// [位置指针, 数量, 游标 x, 上端, 下端, 页, 页数, 游标是否可见, 是否跟随]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_reading(w: &mut Web) -> *const f64 {
    let mut r = std::mem::MaybeUninit::uninit();
    if !unsafe { sf_reading(&mut w.app, r.as_mut_ptr()) } {
        return null();
    }
    let r = unsafe { r.assume_init() };
    w.nums([
        r.places as usize as f64,
        r.place_count as f64,
        r.cursor_x.into(),
        r.cursor_top.into(),
        r.cursor_bottom.into(),
        r.page.into(),
        r.page_count.into(),
        flag(r.cursor),
        flag(r.following),
        flag(r.ahead),
        r.ahead_left.into(),
        r.ahead_top.into(),
        r.ahead_right.into(),
        r.ahead_bottom.into(),
        r.slips as usize as f64,
        r.slip_count as f64,
    ])
}

/// 128 个键的颜色，见 sf_keys。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_keys(w: &mut Web) -> *const u8 {
    w.out.clear();
    w.out.resize(128, 0);
    unsafe { sf_keys(&w.app, w.out.as_mut_ptr()) };
    w.out.as_ptr()
}

/// [左端, 宽, 是否黑键]，单位是整个键盘的 1/312。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_key_span(w: &mut Web, midi: u8) -> *const f64 {
    let (mut x, mut width, mut black) = (0.0, 0.0, false);
    if !unsafe { sf_key_span(midi, &mut x, &mut width, &mut black) } {
        return null();
    }
    w.nums([x.into(), width.into(), flag(black)])
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_midi(w: &mut Web, a: u8, b: u8, c: u8) {
    unsafe { sf_midi_message(&w.ends.midi, [a, b, c].as_ptr(), 3) }
}

/// 把还没送出的命令打包，返回长度；没有命令时为 0。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_commands(w: &mut Web) -> usize {
    let first = w.ends.commands.try_recv();
    w.out.clear();
    if let Ok(c) = first {
        let all = std::iter::once(c).chain(w.ends.commands.try_iter());
        packet::encode(w.ends.clock.sent(), all, &mut w.out);
    }
    w.out.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_commands_data(w: &Web) -> *const u8 {
    w.out.as_ptr()
}

/// 音频引擎报告的一小段：何时出声、对应乐曲哪一段。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_heard(
    w: &mut Web,
    host: f64,
    dur: f64,
    from: f64,
    to: f64,
    playing: bool,
    serial: f64,
) {
    w.ends.clock.push(Rec {
        host,
        dur,
        from,
        to,
        playing,
        serial: serial as u64,
    });
}

static GLYPHS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glyphs.bin"));

/// 音乐字形的轮廓，格式见 build.rs。
#[unsafe(no_mangle)]
pub extern "C" fn web_glyphs() -> *const u8 {
    GLYPHS.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn web_glyphs_len() -> usize {
    GLYPHS.len()
}

// ---------- AudioWorklet ----------

/// 一次最多生成的采样数；浏览器目前固定用 128。
const FRAMES: usize = 1024;
/// 攒够这么长才报告一次位置，约每秒一百次。
const REPORT: f64 = 0.01;

pub struct Speaker {
    render: Option<SFRender>,
    clock: Arc<Clock>,
    tx: Sender<Cmd>,
    rx: Option<Receiver<Cmd>>,
    sr: u32,
    left: [f32; FRAMES],
    right: [f32; FRAMES],
    /// 还没报告的一段
    span: Option<Rec>,
    report: [f64; 6],
    text: String,
}

#[unsafe(no_mangle)]
pub extern "C" fn audio_new(sample_rate: u32) -> *mut Speaker {
    let (tx, rx) = channel();
    Box::into_raw(Box::new(Speaker {
        render: None,
        clock: Arc::default(),
        tx,
        rx: Some(rx),
        sr: sample_rate,
        left: [0.0; FRAMES],
        right: [0.0; FRAMES],
        span: None,
        report: [0.0; 6],
        text: String::new(),
    }))
}

/// 音色库到了。第一套到来之前收到的命令都还排着队；之后再来的就换上。内置的那套不用量响度。
/// 失败时返回 false，原因在 audio_text，原来的音色照常。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_soundfont(
    s: &mut Speaker,
    data: *mut u8,
    len: usize,
    builtin: bool,
) -> bool {
    let data = unsafe { take(data, len) };
    let make = || -> Result<Voice> {
        let font = parse_soundfont(&data)?;
        drop(data);
        if builtin {
            Voice::new(&font, s.sr, GAIN)
        } else {
            Voice::matched(&font, s.sr)
        }
    };
    match make() {
        Ok(v) => {
            if let Some(rx) = s.rx.take() {
                let shared = Arc::<Shared>::default();
                let e = Engine::new(v, s.sr, rx, shared.clone());
                s.render = Some(SFRender::new(e, shared, s.clock.clone(), s.sr));
            } else {
                let _ = s.tx.send(Cmd::Voice(Box::new(v), channel().0));
            }
            true
        }
        Err(e) => {
            s.text = t!("Cannot use this sound: {e:#}", "这套音色用不了：{e:#}");
            false
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_text(s: &Speaker) -> *const u8 {
    s.text.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_text_len(s: &Speaker) -> usize {
    s.text.len()
}

/// 收下 web_commands 打的一包命令。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_commands(s: &mut Speaker, data: *mut u8, len: usize) {
    let data = unsafe { take(data, len) };
    let done = packet::decode(&data, |c| {
        let _ = s.tx.send(c);
    });
    if let Some(serial) = done {
        s.clock.set_sent(serial);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_left(s: &Speaker) -> *const f32 {
    s.left.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_right(s: &Speaker) -> *const f32 {
    s.right.as_ptr()
}

/// 生成一段声音。有新的位置要报告时返回指向
/// [出声时刻, 长度, 起点, 终点, 是否播放, 序号] 的指针，否则为空。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_render(s: &mut Speaker, host: f64, frames: u32) -> *const f64 {
    let n = frames.min(FRAMES as u32);
    let Some(r) = &mut s.render else {
        return null();
    };
    unsafe { sf_render(r, host, s.left.as_mut_ptr(), s.right.as_mut_ptr(), n) };
    let Some(now) = s.clock.last() else {
        return null();
    };
    let whole = match s.span.take() {
        None => now,
        Some(a) if joins(&a, &now) => Rec {
            dur: a.dur + now.dur,
            to: now.to,
            ..a
        },
        Some(a) => {
            s.span = Some(now);
            return s.say(a);
        }
    };
    if whole.dur >= REPORT {
        return s.say(whole);
    }
    s.span = Some(whole);
    null()
}

/// 两段首尾相接、匀速，可以并成一段。
fn joins(a: &Rec, b: &Rec) -> bool {
    (a.playing, a.serial) == (b.playing, b.serial)
        && (a.to - b.from).abs() < 1e-9
        && (a.host + a.dur - b.host).abs() < 1e-3
        && b.to >= b.from
        && ((a.to - a.from) * b.dur - (b.to - b.from) * a.dur).abs() < 1e-9
}

impl Speaker {
    fn say(&mut self, r: Rec) -> *const f64 {
        self.report = [
            r.host,
            r.dur,
            r.from,
            r.to,
            flag(r.playing),
            r.serial as f64,
        ];
        self.report.as_ptr()
    }
}
