//! MusicXML（.musicxml / .xml / .mxl）导入。

use crate::dynamics::{self, Foot, Item, Kind, Run, Sweep};
use crate::lang::tr;
use crate::marks::{self, At, End};
use crate::score::*;
use anyhow::{Context, Result, anyhow, bail};
use roxmltree::{Document, Node, ParsingOptions};
use std::io::{Cursor, Read};

/// 解压后的上限，防止畸形压缩包撑爆内存。
const MAX_XML: u64 = 64 << 20;

pub fn parse_mxl(bytes: &[u8]) -> Result<Score> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .context(tr("Not a valid .mxl archive", "不是有效的 .mxl 压缩包"))?;
    let mut read = |name: &str| -> Result<String> {
        let mut buf = vec![];
        zip.by_name(name)?.take(MAX_XML + 1).read_to_end(&mut buf)?;
        if buf.len() as u64 > MAX_XML {
            bail!(tr("The score file is too large", "乐谱文件过大"));
        }
        decode(&buf)
    };
    let root = read("META-INF/container.xml").ok().and_then(|c| {
        let d = Document::parse_with_options(&c, opts()).ok()?;
        let p = d
            .descendants()
            .find(|n| n.has_tag_name("rootfile"))?
            .attribute("full-path")?
            .to_string();
        Some(p)
    });
    let text = match root {
        Some(p) => read(&p)?,
        None => {
            let name = zip
                .file_names()
                .filter_map(|n| n.ok().map(|n| n.to_string()))
                .find(|n| {
                    !n.starts_with("META-INF") && (n.ends_with(".xml") || n.ends_with(".musicxml"))
                })
                .ok_or_else(|| {
                    anyhow!(tr(
                        "No MusicXML found in the archive",
                        "压缩包里没有 MusicXML"
                    ))
                })?;
            let mut buf = vec![];
            zip.by_name(&name)?.take(MAX_XML).read_to_end(&mut buf)?;
            decode(&buf)?
        }
    };
    parse(&text)
}

/// MusicXML 偶尔以 UTF-16 保存。
pub fn decode(b: &[u8]) -> Result<String> {
    let u16s = |le: bool| -> Vec<u16> {
        b[2..]
            .as_chunks()
            .0
            .iter()
            .map(|&c| {
                if le {
                    u16::from_le_bytes(c)
                } else {
                    u16::from_be_bytes(c)
                }
            })
            .collect()
    };
    Ok(match b {
        [0xFF, 0xFE, ..] => String::from_utf16_lossy(&u16s(true)),
        [0xFE, 0xFF, ..] => String::from_utf16_lossy(&u16s(false)),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(b).into_owned(),
    })
}

fn opts<'a>() -> ParsingOptions<'a> {
    ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    }
}

fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}
fn text<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(n, name)?.text().map(str::trim)
}
fn num<T: std::str::FromStr>(n: Node, name: &str) -> Option<T> {
    text(n, name)?.parse().ok()
}

struct Shift {
    from: i64,
    to: i64,
    staff: u8,
    oct: i8,
}

pub fn parse(xml: &str) -> Result<Score> {
    let doc = Document::parse_with_options(xml, opts())
        .context(tr("Could not parse the XML", "XML 解析失败"))?;
    let root = doc.root_element();
    if root.has_tag_name("score-timewise") {
        bail!(tr(
            "score-timewise files are not supported; re-export the score with MuseScore",
            "暂不支持 score-timewise 格式，请用 MuseScore 重新导出"
        ));
    }
    if !root.has_tag_name("score-partwise") {
        bail!(tr("This is not a MusicXML score", "这不是 MusicXML 乐谱"));
    }
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = child(root, "work")
        .and_then(|w| text(w, "work-title"))
        .or_else(|| text(root, "movement-title"))
        .map(clean)
        .unwrap_or_default();
    let composer = root
        .descendants()
        .find(|n| n.has_tag_name("creator") && n.attribute("type") == Some("composer"))
        .and_then(|n| n.text())
        .map(clean)
        .unwrap_or_default();

    let mut raw: Vec<RawMeasure> = vec![];
    let mut staff_base = 0u8;
    let mut has_beam = false;
    for (pi, part) in root
        .children()
        .filter(|n| n.has_tag_name("part"))
        .enumerate()
    {
        let staves = part
            .descendants()
            .filter_map(|n| {
                if n.has_tag_name("staves") {
                    n.text()?.trim().parse::<u8>().ok()
                } else {
                    None
                }
            })
            .max()
            .unwrap_or(1);
        parse_part(part, pi, staff_base, &mut raw, &mut has_beam)?;
        staff_base += staves;
    }
    if raw.iter().all(|m| m.notes.is_empty()) {
        bail!(tr("The score contains no notes", "乐谱里没有音符"));
    }
    for m in &mut raw {
        m.notes.sort_by_key(|n| {
            (
                n.start,
                std::cmp::Reverse(n.grace),
                n.staff,
                n.voice,
                n.midi,
            )
        });
        if !has_beam {
            auto_beam(m);
        }
    }
    Ok(Score::from_raw(title, composer, &raw))
}

fn parse_part(
    part: Node,
    pi: usize,
    base: u8,
    raw: &mut Vec<RawMeasure>,
    has_beam: &mut bool,
) -> Result<()> {
    let mut div = 1i64;
    let (mut key, mut time) = (0i32, (4u32, 4u32));
    let mut clefs = [Clef::G, Clef::F];
    let mut tempo = 100.0f64;
    // 这个乐器只占一行谱表
    let alone = !(part.descendants())
        .any(|n| n.has_tag_name("staves") && n.text().is_some_and(|t| t.trim() != "1"));
    // 每个小节里，这个乐器的力度从第几项开始
    let mut loud_from = vec![];
    let mut endings: Vec<u32> = vec![];
    let mut shifts: Vec<Shift> = vec![];
    let mut abs = 0i64;
    let mut starts = vec![];
    // 连线、波浪线的两端
    let mut ends: [Vec<At>; 2] = [vec![], vec![]];

    for (mi, m) in part
        .children()
        .filter(|n| n.has_tag_name("measure"))
        .enumerate()
    {
        if raw.len() <= mi {
            raw.push(RawMeasure::default());
        }
        let (mut cur, mut max, mut last_start) = (0i64, 0i64, 0i64);
        let mut out = std::mem::take(&mut raw[mi]);
        out.number = m.attribute("number").unwrap_or("").to_string();
        loud_from.push(out.loud.len());
        out.tempo = if pi == 0 { tempo } else { out.tempo };
        let mut pending_grace: Vec<usize> = vec![];
        let mut stop_ending = false;
        let mut start_clefs = clefs;

        for e in m.children().filter(|n| n.is_element()) {
            match e.tag_name().name() {
                "attributes" => {
                    if let Some(d) = num::<f64>(e, "divisions") {
                        div = (d as i64).max(1);
                    }
                    if let Some(k) = child(e, "key").and_then(|k| num(k, "fifths")) {
                        key = i32::clamp(k, -7, 7);
                    }
                    if let Some(t) = child(e, "time") {
                        // 形如 3+2 的拍号取和
                        let b = text(t, "beats").map(|b| {
                            b.split('+')
                                .filter_map(|x| x.trim().parse::<u32>().ok())
                                .sum()
                        });
                        if let (Some(b), Some(u)) = (b, num::<u32>(t, "beat-type"))
                            && b > 0
                            && u > 0
                        {
                            time = (b, u);
                        }
                    }
                    for c in e.children().filter(|n| n.has_tag_name("clef")) {
                        let st = (c
                            .attribute("number")
                            .and_then(|n| n.parse::<u8>().ok())
                            .unwrap_or(1)
                            - 1
                            + base)
                            .min(1);
                        let clef = match (text(c, "sign"), num::<i32>(c, "line")) {
                            (Some("F"), _) => Clef::F,
                            (Some("C"), Some(4)) => Clef::Tenor,
                            (Some("C"), _) => Clef::Alto,
                            _ => Clef::G,
                        };
                        if clefs[st as usize] == clef && cur > 0 {
                            continue;
                        }
                        clefs[st as usize] = clef;
                        if cur == 0 {
                            start_clefs[st as usize] = clef;
                        } else {
                            out.clef_changes.push((cur, st, clef));
                        }
                    }
                }
                "backup" => {
                    cur = (cur - num::<f64>(e, "duration").unwrap_or(0.0) as i64 * TPQ / div).max(0)
                }
                "forward" => {
                    cur += num::<f64>(e, "duration").unwrap_or(0.0) as i64 * TPQ / div;
                    max = max.max(cur);
                }
                "barline" => {
                    if let Some(r) = child(e, "repeat") {
                        match r.attribute("direction") {
                            Some("forward") => out.repeat_forward = true,
                            _ => {
                                out.repeat_backward = Some(
                                    r.attribute("times")
                                        .and_then(|t| t.parse().ok())
                                        .unwrap_or(2),
                                )
                            }
                        }
                    }
                    if let Some(en) = child(e, "ending") {
                        if en.attribute("type") == Some("start") {
                            endings = en
                                .attribute("number")
                                .unwrap_or("1")
                                .split(|c: char| !c.is_ascii_digit())
                                .filter_map(|x| x.parse().ok())
                                .collect();
                        } else {
                            stop_ending = true;
                        }
                    }
                }
                "sound" => {
                    if let Some(v) = sound(e, cur, &mut out, &mut tempo) {
                        out.loud.push(Item {
                            at: cur,
                            staff: base,
                            above: base == 1,
                            alone,
                            kind: Kind::Sound(v),
                        });
                    }
                }
                "direction" => {
                    let st = (num::<u8>(e, "staff").unwrap_or(1).max(1) - 1 + base).min(1);
                    let mut metro = None;
                    for d in e
                        .children()
                        .filter(|n| n.has_tag_name("direction-type"))
                        .flat_map(|n| n.children())
                        .filter(|n| n.is_element())
                    {
                        match d.tag_name().name() {
                            "metronome" => metro = metronome(d),
                            "pedal" => {
                                let foot = match d.attribute("type") {
                                    Some("start") => {
                                        out.pedals.push((cur, true));
                                        Foot::Down
                                    }
                                    Some("stop") => {
                                        out.pedals.push((cur, false));
                                        Foot::Up
                                    }
                                    Some("change") => {
                                        out.pedals.push((cur, false));
                                        out.pedals.push((cur + 1, true));
                                        Foot::Again
                                    }
                                    _ => continue,
                                };
                                let yes = |k: &str| d.attribute(k) == Some("yes");
                                out.loud.push(Item {
                                    at: cur,
                                    staff: 1,
                                    above: false,
                                    alone: false,
                                    kind: Kind::Pedal(foot, yes("line") && !yes("sign")),
                                });
                            }
                            "octave-shift" => {
                                let n = if d.attribute("size") == Some("15") {
                                    2
                                } else {
                                    1
                                };
                                match d.attribute("type") {
                                    Some("down") => shifts.push(Shift {
                                        from: abs + cur,
                                        to: i64::MAX,
                                        staff: st,
                                        oct: n,
                                    }),
                                    Some("up") => shifts.push(Shift {
                                        from: abs + cur,
                                        to: i64::MAX,
                                        staff: st,
                                        oct: -n,
                                    }),
                                    Some("stop") => {
                                        if let Some(s) = shifts
                                            .iter_mut()
                                            .rev()
                                            .find(|s| s.staff == st && s.to == i64::MAX)
                                        {
                                            s.to = abs + cur;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            "segno" => out.segno = true,
                            "coda" => {}
                            _ => {}
                        }
                    }
                    let before = out.tempos.len();
                    let mut level = None;
                    if let Some(s) = child(e, "sound") {
                        level = sound(s, cur, &mut out, &mut tempo);
                    }
                    if let (Some(b), true) = (metro, out.tempos.len() == before) {
                        tempo = b;
                        out.tempos.push((cur, b));
                    }
                    let mut kinds = loudness(e);
                    // 谱面上写了力度字母，就不用数据里的数
                    let signs = |k: &Kind| matches!(k, Kind::Text(r) if r.iter().any(|r| matches!(r, Run::Sign(_))));
                    if let Some(v) = level.filter(|_| !kinds.iter().any(signs)) {
                        kinds.push(Kind::Sound(v));
                    }
                    let above = e.attribute("placement") == Some("above");
                    let place = e.attribute("placement").is_some();
                    // 标题没写在哪里的，在最上面
                    let top = !place && kinds.iter().any(|k| matches!(k, Kind::Say(_, true)));
                    out.loud.extend(kinds.into_iter().map(|kind| {
                        let words = matches!(kind, Kind::Say(..) | Kind::Open(_, Sweep::Trail));
                        let title = top && words;
                        Item {
                            at: cur,
                            staff: if title { 0 } else { st },
                            above: above || title,
                            alone,
                            kind,
                        }
                    }));
                }
                "note" => {
                    if child(e, "cue").is_some() {
                        continue;
                    }
                    let grace = child(e, "grace").is_some();
                    let dur = if grace {
                        0
                    } else {
                        (num::<f64>(e, "duration").unwrap_or(0.0) * TPQ as f64 / div as f64).round()
                            as i64
                    };
                    let chord = child(e, "chord").is_some();
                    let start = if chord { last_start } else { cur };
                    if !chord {
                        last_start = cur;
                        cur += dur;
                        max = max.max(cur);
                    }
                    let staff = (num::<u8>(e, "staff").unwrap_or(1).max(1) - 1 + base).min(1);
                    let voice = num::<u16>(e, "voice").unwrap_or(1);
                    let dots = e.children().filter(|n| n.has_tag_name("dot")).count() as u8;
                    let shape = match text(e, "type") {
                        Some(t) => Shape {
                            base: type_base(t),
                            dots,
                        },
                        None => shape_of(if grace { TPQ / 2 } else { dur }),
                    };
                    if let Some(r) = child(e, "rest") {
                        if e.attribute("print-object") != Some("no") {
                            let full =
                                r.attribute("measure") == Some("yes") || text(e, "type").is_none();
                            out.rests.push(Rest {
                                start,
                                dur,
                                staff,
                                voice,
                                shape,
                                full_measure: full,
                            });
                        }
                        continue;
                    }
                    let Some(p) = child(e, "pitch") else { continue };
                    let letter = match text(p, "step") {
                        Some("C") => 0,
                        Some("D") => 1,
                        Some("E") => 2,
                        Some("F") => 3,
                        Some("G") => 4,
                        Some("A") => 5,
                        _ => 6,
                    };
                    let alter = num::<f64>(p, "alter").unwrap_or(0.0).round() as i32;
                    let oct = num::<i32>(p, "octave").unwrap_or(4);
                    let midi = (oct + 1) * 12 + [0, 2, 4, 5, 7, 9, 11][letter as usize] + alter;
                    if !(0..128).contains(&midi) {
                        continue;
                    }
                    let tie = |k: &str| {
                        e.children()
                            .any(|n| n.has_tag_name("tie") && n.attribute("type") == Some(k))
                    };
                    let beam = match e
                        .children()
                        .find(|n| {
                            n.has_tag_name("beam") && n.attribute("number").unwrap_or("1") == "1"
                        })
                        .and_then(|n| n.text())
                        .map(str::trim)
                    {
                        Some("begin") => Beam::Begin,
                        Some("continue") => Beam::Continue,
                        Some("end") => Beam::End,
                        _ => Beam::None,
                    };
                    *has_beam |= beam != Beam::None;
                    let (marks, loose) = marks::read(e, staff, pi);
                    for (ends, loose) in ends.iter_mut().zip(loose) {
                        ends.extend(loose.into_iter().map(|end| At {
                            note: (mi, out.notes.len()),
                            time: (abs + start, 0),
                            end,
                        }));
                    }
                    out.notes.push(Note {
                        start,
                        dur,
                        midi: midi as u8,
                        step: oct * 7 + letter,
                        alter,
                        staff,
                        voice: voice + pi as u16 * 16,
                        shape,
                        stem_up: match text(e, "stem") {
                            Some("up") => Some(true),
                            Some("down") => Some(false),
                            _ => None,
                        },
                        beam,
                        tie_start: tie("start"),
                        tie_stop: tie("stop"),
                        grace: grace as u8,
                        tuplet: child(e, "time-modification").and_then(|t| num(t, "actual-notes")),
                        accidental: None,
                        vel: 80,
                        ottava: 0,
                        marks,
                    });
                    let idx = out.notes.len() - 1;
                    if grace {
                        pending_grace.push(idx);
                        // 新的一个倚音把前面的往前推；和弦成员与同伴同序
                        if !chord {
                            for &g in &pending_grace[..pending_grace.len() - 1] {
                                out.notes[g].grace = (out.notes[g].grace + 1).min(12);
                            }
                        }
                    } else {
                        pending_grace.clear();
                    }
                }
                _ => {}
            }
        }
        // 只有休止符的小节也要有长度
        let nominal = TPQ * 4 * time.0 as i64 / time.1 as i64;
        out.len = out.len.max(if max > 0 { max } else { nominal });
        if pi == 0 {
            out.key = key;
            out.time = time;
            out.endings = endings.clone();
        }
        for (st, clef) in start_clefs.iter().enumerate() {
            if st as u8 >= base {
                out.clefs[st] = *clef;
            }
        }
        if stop_ending {
            endings.clear();
        }
        starts.push(abs);
        abs += out.len;
        raw[mi] = out;
    }
    for (kind, ends) in ends.iter_mut().enumerate() {
        for e in ends.iter_mut() {
            // 倚音离主音越远越早
            e.time.1 = -i16::from(raw[e.note.0].notes[e.note.1].grace);
        }
        for (k, (a, b)) in marks::pair(ends).into_iter().enumerate() {
            let id = (pi as u32) << 24 | k as u32;
            for (at, start) in [(ends[a], true), (ends[b], false)] {
                let note = &mut raw[at.note.0].notes[at.note.1];
                let m = note.marks.get_or_insert_default();
                [&mut m.slurs, &mut m.waves][kind].push(End {
                    id,
                    start,
                    above: at.end.2,
                });
            }
        }
    }
    let mut loud: Vec<(i64, &mut Item)> = vec![];
    for ((r, &from), &s0) in raw.iter_mut().zip(&loud_from).zip(&starts) {
        loud.extend(r.loud[from..].iter_mut().map(|i| (s0 + i.at, i)));
    }
    dynamics::pair(&mut loud, pi as u32);
    // 八度记号：谱面位置移动，实际音高不变
    for (mi, &s0) in starts.iter().enumerate() {
        for n in raw[mi]
            .notes
            .iter_mut()
            .filter(|n| n.voice / 16 == pi as u16)
        {
            if let Some(s) = shifts
                .iter()
                .find(|s| s.staff == n.staff && s0 + n.start >= s.from && s0 + n.start < s.to)
            {
                n.ottava = s.oct;
                n.step -= 7 * s.oct as i32;
            }
        }
    }
    Ok(())
}

/// 返回写在数据里的力度。
fn sound(e: Node, cur: i64, out: &mut RawMeasure, tempo: &mut f64) -> Option<u8> {
    if let Some(t) = e
        .attribute("tempo")
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|t| *t > 0.0)
    {
        *tempo = t;
        out.tempos.push((cur, t));
    }
    let has = |k: &str| e.attribute(k).is_some_and(|v| v != "no");
    out.da_capo |= has("dacapo");
    out.dal_segno |= has("dalsegno");
    out.fine |= has("fine");
    out.to_coda |= has("tocoda");
    out.segno |= has("segno");
    out.coda |= has("coda");
    // 换算后压缩范围，避免 pp 在普通音箱上听不见
    let d = e.attribute("dynamics")?.parse::<f64>().ok()?;
    Some((40.0 + d * 0.5).round().clamp(40.0, 124.0) as u8)
}

/// 一个 <direction> 里的力度字母、文字、楔形。
fn loudness(e: Node) -> Vec<Kind> {
    let parts: Vec<Node> = e
        .children()
        .filter(|n| n.has_tag_name("direction-type"))
        .flat_map(|n| n.children())
        .filter(|n| n.is_element())
        .collect();
    let beside = parts.iter().any(|n| n.has_tag_name("dynamics"));
    let (mut runs, mut out, mut says) = (vec![], vec![], vec![]);
    let sound = child(e, "sound");
    // 跳转的说明另外处理
    let jumps = ["dacapo", "dalsegno", "fine", "tocoda", "coda", "segno"];
    let jump = sound.is_some_and(|s| jumps.iter().any(|k| s.has_attribute(*k)));
    let tempo = sound.is_some_and(|s| s.has_attribute("tempo"));
    for d in &parts {
        match d.tag_name().name() {
            "dynamics" => {
                for x in d.children().filter(|n| n.is_element()) {
                    match x.tag_name().name() {
                        "other-dynamics" => {
                            let t = x.text().unwrap_or("").trim();
                            if dynamics::is_sign(t) {
                                runs.push(Run::Sign(t.into()));
                            } else {
                                runs.extend(dynamics::words(t, true).unwrap_or_default());
                            }
                        }
                        "n" => {}
                        t => runs.push(Run::Sign(t.into())),
                    }
                }
            }
            "words" => {
                let t = d.text().unwrap_or("");
                let bold = d.attribute("font-weight") == Some("bold");
                let title = bold || tempo && d.attribute("font-style") != Some("italic");
                let loud = dynamics::words(t, beside);
                if let Some(w) = loud.filter(|_| !bold || dynamics::title_is_loud(t)) {
                    runs.extend(w);
                } else if !jump && d.attribute("print-object") != Some("no") {
                    says.extend(dynamics::say(t).map(|s| Kind::Say(s, title)));
                }
            }
            _ => {}
        }
    }
    // 虚线跟着文字
    let trail = match (runs.is_empty(), says.is_empty()) {
        (false, _) => Some(Sweep::Dashes),
        (_, false) => Some(Sweep::Trail),
        _ => None,
    };
    if !runs.is_empty() {
        out.push(Kind::Text(runs));
    }
    out.extend(says);
    for d in &parts {
        let n = d.attribute("number").and_then(|n| n.parse().ok());
        let n: u32 = n.unwrap_or(1).min(99);
        match (d.tag_name().name(), d.attribute("type")) {
            ("wedge", Some("crescendo")) => out.push(Kind::Open(n, Sweep::Cresc)),
            ("wedge", Some("diminuendo")) => out.push(Kind::Open(n, Sweep::Dim)),
            ("wedge", Some("stop")) => out.push(Kind::Close(n)),
            ("dashes", Some("start")) => {
                out.extend(trail.map(|shape| Kind::Open(100 + n, shape)));
            }
            ("dashes", Some("stop")) => out.push(Kind::Close(100 + n)),
            _ => {}
        }
    }
    out
}

fn metronome(d: Node) -> Option<f64> {
    let unit = 4.0 / f64::from(1u32 << type_base(text(d, "beat-unit")?));
    let dotted = if child(d, "beat-unit-dot").is_some() {
        1.5
    } else {
        1.0
    };
    let pm: String = text(d, "per-minute")?
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    pm.parse::<f64>()
        .ok()
        .filter(|b| *b > 0.0)
        .map(|b| b * unit * dotted)
}

fn type_base(t: &str) -> u8 {
    match t {
        "whole" | "breve" | "long" => 0,
        "half" => 1,
        "quarter" => 2,
        "eighth" => 3,
        "16th" => 4,
        "32nd" => 5,
        "64th" => 6,
        _ => 7,
    }
}

/// 没写 type 时按时值推断外形。
pub fn shape_of(dur: i64) -> Shape {
    for base in 0..7u8 {
        let v = (TPQ * 4) >> base;
        if dur >= v {
            return Shape {
                base,
                dots: (dur >= v * 3 / 2) as u8,
            };
        }
    }
    Shape { base: 6, dots: 0 }
}
