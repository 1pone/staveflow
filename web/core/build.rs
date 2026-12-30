//! 从 Bravura 里取出排版用到的字形轮廓。整个字体有 889KB，用到的只有几十个字形。
//!
//! 格式（小端）：每个字形是 码点 u32、命令数 u32，然后每条命令是 种类 u32 和 6 个 f32。
//! 单位是线间距，y 向下；种类 0 移动 1 直线 2 二次 3 三次曲线 4 闭合。

use std::path::Path;
use ttf_parser::{Face, OutlineBuilder};

/// 与 src/engrave.rs 的 MusicFont 相同。
const RANGES: [(u32, u32); 10] = [
    (0xE000, 0xE000),
    (0xE050, 0xE062),
    (0xE080, 0xE089),
    (0xE0A2, 0xE0A4),
    (0xE1E7, 0xE1E7),
    (0xE240, 0xE249),
    (0xE260, 0xE264),
    (0xE4E3, 0xE4EA),
    (0xE510, 0xE510),
    (0xE880, 0xE889),
];

struct Out {
    k: f32,
    n: u32,
    b: Vec<u8>,
}

impl Out {
    fn op(&mut self, kind: u32, v: &[f32]) {
        self.n += 1;
        self.b.extend(kind.to_le_bytes());
        for i in 0..6 {
            let s = if i % 2 == 1 { -self.k } else { self.k };
            self.b
                .extend((v.get(i).map_or(0.0, |v| v * s)).to_le_bytes());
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

fn main() {
    let font = "../../assets/font/Bravura.otf";
    println!("cargo:rerun-if-changed={font}");
    println!("cargo:rerun-if-changed=build.rs");
    let data = std::fs::read(font).expect("assets/font/Bravura.otf");
    let face = Face::parse(&data, 0).expect("Bravura.otf");
    let mut all = vec![];
    for code in RANGES.into_iter().flat_map(|(a, b)| a..=b) {
        let Some(id) = char::from_u32(code).and_then(|c| face.glyph_index(c)) else {
            continue;
        };
        let mut o = Out {
            // 一个 em 是四个线间距
            k: 4.0 / f32::from(face.units_per_em()),
            n: 0,
            b: vec![],
        };
        face.outline_glyph(id, &mut o);
        all.extend(code.to_le_bytes());
        all.extend(o.n.to_le_bytes());
        all.extend(o.b);
    }
    let dir = std::env::var_os("OUT_DIR").unwrap();
    std::fs::write(Path::new(&dir).join("glyphs.bin"), all).unwrap();
}
