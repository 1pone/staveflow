//! 从 Bravura 和 Edwin 里取出排版用到的字形轮廓。Bravura 有 889KB，用到的只有几十个字形。
//!
//! 格式（小端）：每个字形是 码点 u32、命令数 u32，然后每条命令是 种类 u32 和 6 个 f32。
//! 单位是线间距，y 向下；种类 0 移动 1 直线 2 二次 3 三次曲线 4 闭合。

use std::path::Path;
use ttf_parser::{Face, OutlineBuilder};

/// 与 src/engrave.rs 的 MusicFont 相同。
const RANGES: [(u32, u32); 22] = [
    (0xE000, 0xE000),
    (0xE050, 0xE062),
    (0xE080, 0xE089),
    (0xE0A2, 0xE0A4),
    (0xE1E7, 0xE1E7),
    (0xE240, 0xE249),
    (0xE260, 0xE264),
    (0xE4A0, 0xE4A5),
    (0xE4A8, 0xE4A9),
    (0xE4AC, 0xE4AD),
    (0xE4C0, 0xE4C1),
    (0xE4E3, 0xE4EA),
    (0xE510, 0xE510),
    (0xE520, 0xE53D),
    (0xE566, 0xE568),
    (0xE56C, 0xE56D),
    (0xE650, 0xE650),
    (0xE655, 0xE655),
    (0xE880, 0xE889),
    (0xEAA4, 0xEAA4),
    (ARPEGGIO, ARPEGGIO),
    (0xED10, 0xED15),
];

/// cresc. 一类的文字用 Edwin 斜体，Lento 一类的标题用粗体。
const TEXT: [(u32, u32); 2] = [(0x21, 0x7E), (0xC0, 0xFF)];

/// 粗体字形的码点加上这么多，与 src/dynamics_draw.rs 的 BOLD 相同。
const BOLD: u32 = 0xF000;

/// 琶音的波浪线在字体里是横的，竖过来用。
const ARPEGGIO: u32 = 0xEAA9;

struct Out {
    k: f32,
    upright: bool,
    n: u32,
    b: Vec<u8>,
}

impl Out {
    fn op(&mut self, kind: u32, v: &[f32]) {
        self.n += 1;
        self.b.extend(kind.to_le_bytes());
        let mut out = [0.0f32; 6];
        for (o, p) in out.chunks_mut(2).zip(v.chunks(2)) {
            let (x, y) = (p[0] * self.k, p[1] * self.k);
            let (x, y) = if self.upright { (0.48 - y, x) } else { (x, y) };
            o.copy_from_slice(&[x, -y]);
        }
        for v in out {
            self.b.extend(v.to_le_bytes());
        }
    }
}

impl OutlineBuilder for Out {
    fn move_to(&mut self, x: f32, y: f32) {
        self.op(0, &[x, y]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.op(1, &[x, y]);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.op(2, &[a, b, x, y]);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.op(3, &[a, b, c, d, x, y]);
    }
    fn close(&mut self) {
        self.op(4, &[]);
    }
}

fn outlines(font: &str, ranges: &[(u32, u32)], shift: u32, all: &mut Vec<u8>) {
    println!("cargo:rerun-if-changed={font}");
    let data = std::fs::read(font).expect(font);
    let face = Face::parse(&data, 0).expect(font);
    for code in ranges.iter().flat_map(|&(a, b)| a..=b) {
        let Some(id) = char::from_u32(code).and_then(|c| face.glyph_index(c)) else {
            continue;
        };
        let mut o = Out {
            // 一个 em 是四个线间距
            k: 4.0 / f32::from(face.units_per_em()),
            upright: code == ARPEGGIO,
            n: 0,
            b: vec![],
        };
        face.outline_glyph(id, &mut o);
        all.extend((code + shift).to_le_bytes());
        all.extend(o.n.to_le_bytes());
        all.extend(o.b);
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut all = vec![];
    outlines("../../assets/font/Bravura.otf", &RANGES, 0, &mut all);
    outlines("../../assets/font/Edwin-Italic.otf", &TEXT, 0, &mut all);
    outlines("../../assets/font/Edwin-Bold.otf", &TEXT, BOLD, &mut all);
    let dir = std::env::var_os("OUT_DIR").unwrap();
    std::fs::write(Path::new(&dir).join("glyphs.bin"), all).unwrap();
}
