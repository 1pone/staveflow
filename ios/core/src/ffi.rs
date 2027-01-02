//! 与 include/staveflow_core.h 逐字段对应的结构。

use staveflow::engrave::{Prim, Shape2};
use std::ffi::c_char;

pub const UNITS: u16 = 312;

const LINE: u32 = 1;
const BEAM: u32 = 2;
const TIE: u32 = 3;
pub const TINTED: u32 = 4;
const LEFT: u32 = 8;
const FAINT: u32 = 16;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SFPrim {
    pub x0: f32,
    pub x1: f32,
    pub a: [f32; 5],
    pub glyph: u32,
    pub start: f32,
    pub end: f32,
    pub flags: u32,
    pub pad: u32,
}

impl From<&Prim> for SFPrim {
    fn from(p: &Prim) -> SFPrim {
        let (kind, glyph, a) = match p.s {
            Shape2::Glyph(c, x, y, s) => (0, c as u32, [x, y, s, 0.0, 0.0]),
            Shape2::Line(x0, y0, x1, y1, t) => (LINE, 0, [x0, y0, x1, y1, t]),
            Shape2::Beam(x0, y0, x1, y1, t) => (BEAM, 0, [x0, y0, x1, y1, t]),
            Shape2::Tie(x0, x1, y, h, fall) => (TIE, 0, [x0, x1, y, h, fall]),
        };
        let mut flags = kind | if p.faint { FAINT } else { 0 };
        let (mut start, mut end) = (f32::INFINITY, f32::INFINITY);
        if let Some(t) = p.tint {
            flags |= TINTED | if t.hand & 1 == 1 { LEFT } else { 0 };
            (start, end) = (t.start as f32, t.end as f32);
        }
        SFPrim {
            x0: p.x,
            x1: p.x1,
            a,
            glyph,
            start,
            end,
            flags,
            pad: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SFBlock {
    pub x: f32,
    pub width: f32,
    pub start: f32,
    pub end: f32,
    pub room: f32,
    pub left_hand: u32,
    pub black: u32,
    pub midi: u32,
}

const _: () = assert!(size_of::<SFPrim>() == 48 && size_of::<SFBlock>() == 32);

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SFSystem {
    pub first: u32,
    pub count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SFPlace {
    pub system: u32,
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
pub struct SFSheet {
    pub prims: *const SFPrim,
    pub prim_count: usize,
    pub systems: *const SFSystem,
    pub system_count: usize,
}

#[repr(C)]
pub struct SFReading {
    pub places: *const SFPlace,
    pub place_count: usize,
    pub cursor_x: f32,
    pub cursor_top: f32,
    pub cursor_bottom: f32,
    pub page: u32,
    pub page_count: u32,
    pub cursor: bool,
    pub following: bool,
    pub paged: bool,
    pub ahead: bool,
    pub ahead_left: f32,
    pub ahead_top: f32,
    pub ahead_right: f32,
    pub ahead_bottom: f32,
    pub slips: *const SFPrim,
    pub slip_count: usize,
}

#[repr(C)]
pub struct SFGeometry {
    pub prims: *const SFPrim,
    pub prim_count: usize,
    pub max_width: f32,
    pub bass_y: f32,
    pub top: f32,
    pub bottom: f32,
    pub blocks: *const SFBlock,
    pub block_count: usize,
    pub white_count: usize,
    pub max_seconds: f32,
    pub bars: *const f64,
    pub bar_count: usize,
    pub low_key: u8,
    pub high_key: u8,
}

#[repr(C)]
pub struct SFItem {
    pub title: *const c_char,
    pub composer: *const c_char,
    pub level: u8,
    pub imported: bool,
    pub seconds: f64,
    pub folder: i32,
}

#[repr(C)]
#[derive(Debug)]
pub struct SFPlayState {
    pub pos: f64,
    pub end: f64,
    pub tick: f64,
    pub scroll_x: f32,
    pub measure: u32,
    pub measure_count: u32,
    pub bpm: f64,
    pub speed: f64,
    pub window: f64,
    pub loop_start: f64,
    pub loop_end: f64,
    pub playing: bool,
    pub metronome: bool,
    pub mute_right: bool,
    pub mute_left: bool,
    pub loop_: u8,
}

#[repr(C)]
#[derive(Debug)]
pub struct SFFreeState {
    pub base: u8,
    pub bpm: f64,
    pub metronome: bool,
    pub sustain: bool,
    pub note_count: usize,
}

#[repr(C)]
pub struct SFLiveGeometry {
    pub prims: *const SFPrim,
    pub prim_count: usize,
    pub blocks: *const SFBlock,
    pub block_count: usize,
    pub bass_y: f32,
    pub top: f32,
    pub bottom: f32,
}
