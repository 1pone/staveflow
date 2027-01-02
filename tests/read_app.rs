//! 终端版的全屏读谱：按键、鼠标和发给终端的图片。

use base64::Engine as _;
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{Terminal, backend::TestBackend};
use staveflow::{
    app::App, audio, follow, gfx::Mode, library::Library, midi_in::MidiMsg, sounds::Sounds,
};
use std::collections::HashMap;
use std::io::Read;
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

const CELL: (u16, u16) = (10, 20);
const SIZE: (u16, u16) = (120, 45);

/// 收下图片协议，拼成终端里看到的样子。
#[derive(Default)]
struct Screen {
    /// 编号对应位置（格）和图片
    images: HashMap<u32, (i32, i32, Pixmap)>,
    /// 最近一次收到几张
    sent: usize,
}

impl Screen {
    fn feed(&mut self, out: &[u8]) {
        let s = std::str::from_utf8(out).unwrap();
        self.sent = 0;
        let (mut at, mut head, mut data) = ((0, 0), HashMap::new(), String::new());
        for part in s.split('\x1b') {
            if let Some(p) = part.strip_prefix('[').and_then(|p| p.strip_suffix('H')) {
                let (y, x) = p.split_once(';').unwrap();
                at = (x.parse::<i32>().unwrap() - 1, y.parse::<i32>().unwrap() - 1);
            }
            let Some(g) = part.strip_prefix("_G") else {
                continue;
            };
            let (keys, body) = g.split_once(';').unwrap();
            let keys: HashMap<_, _> = keys.split(',').filter_map(|k| k.split_once('=')).collect();
            let id = |k: &HashMap<&str, &str>| k["i"].parse::<u32>().unwrap();
            if keys.get("a") == Some(&"d") {
                self.images.remove(&id(&keys));
                continue;
            }
            if keys.contains_key("a") {
                head = keys.clone();
                data.clear();
            }
            data.push_str(body);
            if keys["m"] == "0" {
                let z = base64::engine::general_purpose::STANDARD
                    .decode(&data)
                    .unwrap();
                let mut raw = vec![];
                flate2::read::ZlibDecoder::new(&z[..])
                    .read_to_end(&mut raw)
                    .unwrap();
                let n = |k: &str| head[k].parse::<u32>().unwrap();
                // 瀑布是半分辨率的，谱面必须每格整数像素
                if id(&head) > 7100 {
                    assert_eq!(n("s"), n("c") * u32::from(CELL.0));
                    assert_eq!(n("v"), n("r") * u32::from(CELL.1));
                }
                let size = tiny_skia::IntSize::from_wh(n("s"), n("v")).unwrap();
                self.images.insert(
                    id(&head),
                    (at.0, at.1, Pixmap::from_vec(raw, size).unwrap()),
                );
                self.sent += 1;
            }
        }
    }

    fn picture(&self) -> Pixmap {
        let (w, h) = (SIZE.0 * CELL.0, SIZE.1 * CELL.1);
        let mut pm = Pixmap::new(w.into(), h.into()).unwrap();
        for (x, y, p) in self.images.values() {
            let (x, y) = (x * i32::from(CELL.0), y * i32::from(CELL.1));
            pm.draw_pixmap(
                x,
                y,
                p.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        pm
    }
}

struct Run {
    app: App,
    term: Terminal<TestBackend>,
    screen: Screen,
}

impl Run {
    /// 画一帧，返回各行文字。
    fn frame(&mut self) -> Vec<String> {
        self.app.update();
        self.term.draw(|f| self.app.draw(f, CELL)).unwrap();
        let mut out = vec![];
        self.app.after_draw(&mut out).unwrap();
        self.screen.feed(&out);
        let b = self.term.backend().buffer();
        let row = |y| (0..b.area.width).map(|x| b[(x, y)].symbol()).collect();
        (0..b.area.height).map(row).collect()
    }

    /// 等画面停下来，返回第一行。
    fn settle(&mut self) -> String {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(400) {
            self.frame();
        }
        self.frame().remove(0)
    }

    fn key(&mut self, k: KeyCode) -> String {
        self.app
            .event(Event::Key(KeyEvent::new(k, KeyModifiers::NONE)));
        self.settle()
    }

    fn mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) {
        let modifiers = KeyModifiers::NONE;
        self.app.event(Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers,
        }));
    }

    fn click(&mut self, x: u16, y: u16) -> String {
        self.mouse(MouseEventKind::Down(MouseButton::Left), x, y);
        self.mouse(MouseEventKind::Up(MouseButton::Left), x, y);
        self.settle()
    }

    /// 红色游标左边缘的 x 和上下端，单位是像素。
    fn cursor(&self) -> Option<(u32, u32, u32)> {
        let pm = self.screen.picture();
        let red = |x: u32, y: u32| {
            let p = pm.pixel(x, y).unwrap();
            p.red() > 180 && p.green() < 110 && p.blue() < 120
        };
        for x in 0..pm.width() {
            let ys: Vec<u32> = (0..pm.height()).filter(|&y| red(x, y)).collect();
            if ys.len() > 60 {
                return Some((x, ys[0], *ys.last().unwrap()));
            }
        }
        None
    }

    /// READ_OUT 指定文件夹时存图，供人查看。
    fn save(&self, name: &str) {
        if let Some(d) = std::env::var_os("READ_OUT") {
            let p = std::path::Path::new(&d).join(format!("term-{name}.png"));
            self.screen.picture().save_png(p).unwrap();
        }
    }
}

#[test]
fn full_screen_reading_in_the_terminal() {
    let home = std::env::temp_dir().join(format!("staveflow-read-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: 这个文件只有一个测试，还没有别的线程
    unsafe { std::env::set_var("STAVEFLOW_HOME", &home) };
    let listen = |mode| {
        let au = audio::Audio::start(audio::builtin).unwrap();
        au.send(audio::Cmd::Volume(0.0));
        let lib = Library::open(Some(home.clone())).unwrap();
        let (keys, midi) = std::sync::mpsc::channel();
        let mut app = App::new(lib, Sounds::open(&home), au, midi, mode, false);
        app.open(4);
        let term = Terminal::new(TestBackend::new(SIZE.0, SIZE.1)).unwrap();
        let screen = Screen::default();
        (Run { app, term, screen }, keys)
    };
    let start = |mode| listen(mode).0;

    // 字符显示做不了，直接说明
    let mut r = start(Mode::Text);
    r.key(KeyCode::Char('f'));
    assert!(!r.app.reading());
    assert!(r.frame()[44].contains("needs a terminal that shows images"));

    // 进来先是翻页模式，一屏图片，没变化就不再发
    let mut r = start(Mode::Kitty);
    r.frame();
    assert_eq!(r.screen.images.len(), 2, "谱面和瀑布");
    let head = r.key(KeyCode::Char('f'));
    assert!(r.app.reading());
    assert!(
        head.contains("Measure 1/77") && head.contains("Page 1/"),
        "{head}"
    );
    assert_eq!(r.screen.images.len(), 43usize.div_ceil(3));
    assert_eq!(r.screen.sent, 0, "静止时不重发");
    r.save("page");
    let first = r.cursor().unwrap();

    // 按键、点两侧和滚轮翻页，乐曲不动；回车回来
    assert!(r.key(KeyCode::PageDown).contains("Page 2/"));
    assert!(r.cursor().is_none());
    let head = r.click(118, 20);
    assert!(
        head.contains("Page 3/") && head.contains("back to the cursor"),
        "{head}"
    );
    r.mouse(MouseEventKind::ScrollUp, 60, 20);
    r.mouse(MouseEventKind::ScrollUp, 60, 20);
    assert!(r.settle().contains("Page 2/"), "连着的滚轮只翻一页");
    assert!(r.key(KeyCode::Enter).contains("Page 1/"));
    assert_eq!(r.cursor(), Some(first));

    // 点音符从那里开始；逗号句号移动小节，尖括号改速度
    r.key(KeyCode::Right);
    let head = r.click(60, 8);
    assert!(
        head.contains("Page 2/") && !head.contains("Measure 1/"),
        "{head}"
    );
    assert!(r.cursor().is_some());
    r.key(KeyCode::Home);
    assert!(r.key(KeyCode::Char('.')).contains("Measure 2/77"));
    assert!(r.key(KeyCode::Char('<')).contains("Speed 95%"));

    // 滚动：换行后游标还在同一高度
    let head = r.key(KeyCode::Char('v'));
    assert!(!head.contains("Page"), "{head}");
    let line = r.cursor().unwrap();
    // 音符画在游标上面，两端可能各遮住几个像素；换一行要差两百多
    let same = |c: (u32, u32, u32)| c.1.abs_diff(line.1) < 20;
    let mut seen = vec![r.screen.picture()];
    for _ in 0..6 {
        r.key(KeyCode::Char('.'));
        let c = r.cursor().unwrap();
        assert!(same(c), "{c:?} {line:?}");
        let pm = r.screen.picture();
        seen.extend((Some(&pm) != seen.last()).then_some(pm));
    }
    assert!(seen.len() > 4);
    r.save("scroll");

    // 播放时只重发游标附近的几条；滚走以后不拽回来
    r.app.event(Event::Key(KeyEvent::new(
        KeyCode::Char(' '),
        KeyModifiers::NONE,
    )));
    let (mut sent, t) = (vec![], Instant::now());
    while t.elapsed() < Duration::from_millis(600) {
        r.frame();
        sent.push(r.screen.sent);
    }
    println!("播放 0.6 秒画了 {} 帧，每帧图片数 {sent:?}", sent.len());
    sent.sort();
    assert!((1..=8).contains(&sent[sent.len() / 2]), "{sent:?}");
    for _ in 0..12 {
        r.mouse(MouseEventKind::ScrollDown, 60, 20);
    }
    assert!(r.settle().contains("back to the cursor"));
    assert!(r.cursor().is_none_or(|c| !same(c)));
    r.key(KeyCode::Char(' '));
    r.key(KeyCode::Enter);
    assert!(same(r.cursor().unwrap()));

    // 放大后重新排，留在原处
    let m = |head: &str| {
        head.split("Measure ")
            .nth(1)
            .unwrap()
            .split('/')
            .next()
            .unwrap()
            .to_string()
    };
    let before = m(&r.frame()[0]);
    r.key(KeyCode::Char(']'));
    let head = r.key(KeyCode::Char(']'));
    assert_eq!(m(&head), before);
    assert!(r.cursor().is_some());
    r.save("larger");

    // 退出后清掉图片；模式和大小下次还在
    r.key(KeyCode::Esc);
    assert!(!r.app.reading());
    assert_eq!(r.screen.images.len(), 2, "只剩谱面和瀑布");
    let saved = std::fs::read_to_string(home.join("reading")).unwrap();
    assert!(saved.starts_with("scroll 1.2"), "{saved}");
    let mut r = start(Mode::Kitty);
    assert!(!r.key(KeyCode::Char('f')).contains("Page"));

    // 跟谱：打开后弹下一小节的音，游标就过去；关掉就不动；下次还开着
    let (mut r, keys) = listen(Mode::Kitty);
    keys.send(MidiMsg::Devices(vec!["Piano".into()])).unwrap();
    r.key(KeyCode::Char('f'));
    let play = |r: &mut Run| {
        let sc = &Library::open(None).unwrap().items[4].score;
        for s in follow::steps(sc).iter().filter(|s| s.measure < 2) {
            let all = s.hands[0] | s.hands[1];
            for k in (0..128).filter(|k| all >> k & 1 == 1) {
                keys.send(MidiMsg::On(k, 80)).unwrap();
                keys.send(MidiMsg::Off(k)).unwrap();
            }
            r.frame();
            std::thread::sleep(Duration::from_millis(80));
        }
        r.settle()
    };
    assert!(play(&mut r).contains("Measure 1/77"));
    let head = r.key(KeyCode::Char('k'));
    assert!(head.contains("Following you"), "{head}");
    assert!(play(&mut r).contains("Measure 2/77"));
    let saved = std::fs::read_to_string(home.join("reading")).unwrap();
    assert!(saved.ends_with(" listen\n"), "{saved}");
    assert!(!r.key(KeyCode::Char('k')).contains("Following you"));
    std::fs::remove_dir_all(&home).unwrap();
}
