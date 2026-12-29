//! 把像素图送进终端：Kitty 图片协议（Kitty、Ghostty、WezTerm、iTerm2 3.6+），否则退回盲文字符。

use base64::Engine as _;
use flate2::{Compression, write::ZlibEncoder};
use ratatui::layout::Rect;
use std::io::{self, Read, Write};
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Kitty,
    Text,
}

/// 直接问终端是否支持图片。需在 raw 模式下、事件循环开始前调用。
pub fn detect() -> Mode {
    let mut out = io::stdout();
    // 末尾附带设备属性查询，不支持图片的终端也会回这一条，不必等到超时
    let _ = out.write_all(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[c");
    let _ = out.flush();
    let mut got = vec![];
    let end = std::time::Instant::now() + std::time::Duration::from_millis(600);
    loop {
        let left = end
            .saturating_duration_since(std::time::Instant::now())
            .as_millis() as i32;
        let mut p = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: p 是有效的单元素数组
        if left <= 0 || unsafe { libc::poll(&mut p, 1, left) } <= 0 {
            break;
        }
        let mut b = [0u8; 256];
        match io::stdin().lock().read(&mut b) {
            Ok(n) if n > 0 => got.extend_from_slice(&b[..n]),
            _ => break,
        }
        let s = String::from_utf8_lossy(&got);
        if s.rfind("\x1b[?").is_some_and(|i| s[i..].contains('c')) {
            break;
        }
    }
    if String::from_utf8_lossy(&got).contains("i=31;OK") {
        Mode::Kitty
    } else {
        Mode::Text
    }
}

/// 双缓冲显示：先贴新帧再删旧帧，不会闪。
pub struct Kitty {
    /// 每个显示区轮流使用 base、base+1 两个图片编号
    base: u32,
    cur: u32,
}

impl Kitty {
    pub fn new(base: u32) -> Kitty {
        Kitty { base, cur: 0 }
    }

    pub fn show(&mut self, out: &mut impl Write, pm: &Pixmap, area: Rect) -> io::Result<()> {
        let old = self.cur;
        let id = if old == self.base {
            self.base + 1
        } else {
            self.base
        };
        // 必须发四通道：iTerm2 收到 RGB 会逐字节补 alpha，一帧要几十毫秒
        let mut z = ZlibEncoder::new(Vec::with_capacity(1 << 16), Compression::fast());
        z.write_all(pm.data())?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(z.finish()?);
        let mut buf = Vec::with_capacity(b64.len() + 1024);
        write!(buf, "\x1b7\x1b[{};{}H", area.y + 1, area.x + 1)?;
        let n = b64.len().div_ceil(4096);
        for (i, c) in b64.as_bytes().chunks(4096).enumerate() {
            let more = (i + 1 < n) as u8;
            if i == 0 {
                write!(
                    buf,
                    "\x1b_Ga=T,f=32,o=z,i={id},p=1,q=2,C=1,z=-1,s={},v={},c={},r={},m={more};",
                    pm.width(),
                    pm.height(),
                    area.width,
                    area.height
                )?;
            } else {
                write!(buf, "\x1b_Gm={more},q=2;")?;
            }
            buf.extend_from_slice(c);
            buf.extend_from_slice(b"\x1b\\");
        }
        if old != 0 {
            write!(buf, "\x1b_Ga=d,d=I,i={old},q=2;\x1b\\")?;
        }
        buf.extend_from_slice(b"\x1b8");
        self.cur = id;
        out.write_all(&buf)
    }

    pub fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.cur != 0 {
            write!(out, "\x1b_Ga=d,d=I,i={},q=2;\x1b\\", self.cur)?;
            self.cur = 0;
        }
        Ok(())
    }
}

/// 按终端的消化速度出帧。
///
/// 只管往外写的话，慢终端会把几十帧排在队列里，按暂停要等它们全部放完才有反应。
/// 这里每帧后附一次光标位置查询，终端答复说明它处理到了那里；预先多发一次查询，
/// 于是读到的总是上一帧的答复：始终只有一帧在途、一帧在画，既不积压也不空等。
#[derive(Default)]
pub struct Pacer {
    primed: bool,
    dead: bool,
}

impl Pacer {
    pub fn frame_done(&mut self) -> io::Result<()> {
        if self.dead {
            return Ok(());
        }
        if !self.primed {
            io::stdout().write_all(b"\x1b[6n")?;
            io::stdout().flush()?;
            self.primed = true;
        }
        // 个别终端不回答，等一次超时后就不再问
        self.dead = crossterm::cursor::position().is_err();
        Ok(())
    }

    /// 收回还在路上的答复，免得退出后漏到 shell 里。
    pub fn finish(&mut self) {
        if self.primed && !self.dead {
            let end = std::time::Instant::now() + std::time::Duration::from_millis(120);
            while std::time::Instant::now() < end {
                if crossterm::event::poll(std::time::Duration::from_millis(30)).unwrap_or(false) {
                    let _ = crossterm::event::read();
                }
            }
        }
        self.primed = false;
    }
}
