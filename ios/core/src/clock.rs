//! 画面用的播放时钟。
//!
//! 音频线程每生成一小段声音，就记下它何时出声、对应乐曲的哪一段；画面按「此刻耳朵听到的」
//! 去查，所以输出延迟（蓝牙耳机可达 0.2 秒）不会让画面跑在声音前面。

use std::sync::atomic::{AtomicU64, Ordering::*};

/// 每段的采样数，48kHz 下约 5ms；256 段约 1.4 秒，超过任何输出延迟。
pub const SLICE: usize = 256;
const RING: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rec {
    /// 出声时刻和长度（秒）
    pub host: f64,
    pub dur: f64,
    /// 这一段开头、结尾的乐曲位置
    pub from: f64,
    pub to: f64,
    pub playing: bool,
    /// 这段声音已经执行到第几条走带命令
    pub serial: u64,
}

pub struct Clock {
    recs: Vec<[AtomicU64; 5]>,
    head: AtomicU64,
    sent: AtomicU64,
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            recs: (0..RING).map(|_| Default::default()).collect(),
            head: AtomicU64::new(0),
            sent: AtomicU64::new(0),
        }
    }
}

impl Clock {
    /// 刚发出一条走带命令；返回它的序号。必须在命令入队之后调用。
    pub fn mark(&self) -> u64 {
        self.sent.fetch_add(1, AcqRel) + 1
    }

    /// 音频线程在取命令之前读取。
    pub fn sent(&self) -> u64 {
        self.sent.load(Acquire)
    }

    /// 音频引擎在另一个实例里时（网页版），由收到命令的一方抄录序号。
    pub fn set_sent(&self, serial: u64) {
        self.sent.store(serial, Release);
    }

    /// 最近记下的一段。
    pub fn last(&self) -> Option<Rec> {
        Some(self.get(self.head.load(Acquire).checked_sub(1)?))
    }

    /// 只由音频线程调用；无锁、不分配。
    pub fn push(&self, r: Rec) {
        let h = self.head.load(Relaxed);
        let c = &self.recs[h as usize % RING];
        let v = [
            r.host.to_bits(),
            r.dur.to_bits(),
            r.from.to_bits(),
            r.to.to_bits(),
            r.serial << 1 | u64::from(r.playing),
        ];
        for (c, v) in c.iter().zip(v) {
            c.store(v, Relaxed);
        }
        self.head.store(h + 1, Release);
    }

    fn get(&self, i: u64) -> Rec {
        let v: [u64; 5] = std::array::from_fn(|k| self.recs[i as usize % RING][k].load(Relaxed));
        Rec {
            host: f64::from_bits(v[0]),
            dur: f64::from_bits(v[1]),
            from: f64::from_bits(v[2]),
            to: f64::from_bits(v[3]),
            playing: v[4] & 1 == 1,
            serial: v[4] >> 1,
        }
    }

    /// 时刻 host 听到的位置、是否在播放、执行到第几条命令。
    pub fn at(&self, host: f64) -> Option<(f64, bool, u64)> {
        let head = self.head.load(Acquire);
        // 最旧的几段可能正被改写，不看
        let oldest = head.saturating_sub(RING as u64 - 16);
        let mut i = head.checked_sub(1)?;
        while i > oldest && self.get(i).host > host {
            i -= 1;
        }
        let r = self.get(i);
        // 最新一段之后还没有数据时按原速外推一小会儿；声音停了就停住
        let most = if i + 1 == head { r.dur + 0.05 } else { r.dur };
        let dt = (host - r.host).clamp(0.0, most);
        let pos = if r.to >= r.from {
            r.from + (r.to - r.from) * dt / r.dur.max(1e-9)
        } else {
            r.to // 循环在这一段里跳回了起点
        };
        Some((pos, r.playing, r.serial))
    }
}
