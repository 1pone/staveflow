//! MIDI 键盘输入，支持热插拔。音符直接送进音频引擎，再抄送一份给界面。

#[cfg(feature = "terminal")]
use {
    crate::audio::Cmd,
    midir::{Ignore, MidiInput, MidiInputConnection},
    std::sync::mpsc::{Receiver, Sender, channel},
    std::time::Duration,
};

#[derive(Clone, Debug, PartialEq)]
pub enum MidiMsg {
    On(u8, u8),
    Off(u8),
    Pedal(bool),
    /// 当前已连接的设备名
    Devices(Vec<String>),
}

pub fn decode(m: &[u8]) -> Option<MidiMsg> {
    match *m {
        [s, k, v, ..] if s & 0xF0 == 0x90 && v > 0 => Some(MidiMsg::On(k & 127, v & 127)),
        [s, k, _, ..] if matches!(s & 0xF0, 0x80 | 0x90) => Some(MidiMsg::Off(k & 127)),
        [s, 64, v, ..] if s & 0xF0 == 0xB0 => Some(MidiMsg::Pedal(v >= 64)),
        _ => None,
    }
}

#[cfg(feature = "terminal")]
pub fn spawn(audio: Sender<Cmd>) -> Receiver<MidiMsg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut conns: Vec<(String, String, MidiInputConnection<()>)> = vec![];
        loop {
            if let Ok(probe) = MidiInput::new("staveflow") {
                let now: Vec<_> = probe
                    .ports()
                    .into_iter()
                    .map(|p| (p.id(), probe.port_name(&p).unwrap_or_default(), p))
                    .collect();
                let before = conns.len();
                conns.retain(|c| now.iter().any(|n| n.0 == c.0));
                let mut changed = conns.len() != before;
                if changed {
                    // 拔掉设备时可能还有键按着
                    let _ = audio.send(Cmd::LiveQuiet);
                }
                for (id, name, port) in now {
                    if conns.iter().any(|c| c.0 == id) {
                        continue;
                    }
                    let Ok(mut inp) = MidiInput::new("staveflow") else {
                        continue;
                    };
                    inp.ignore(Ignore::All);
                    let (a, t) = (audio.clone(), tx.clone());
                    let conn = inp.connect(
                        &port,
                        "staveflow-in",
                        move |_, m, _| {
                            if let Some(m) = decode(m) {
                                let _ = a.send(match m {
                                    MidiMsg::On(k, v) => Cmd::LiveOn(k, v),
                                    MidiMsg::Off(k) => Cmd::LiveOff(k),
                                    MidiMsg::Pedal(d) => Cmd::LivePedal(d),
                                    MidiMsg::Devices(_) => return,
                                });
                                let _ = t.send(m);
                            }
                        },
                        (),
                    );
                    if let Ok(c) = conn {
                        conns.push((id, name, c));
                        changed = true;
                    }
                }
                if changed
                    && tx
                        .send(MidiMsg::Devices(
                            conns.iter().map(|c| c.1.clone()).collect(),
                        ))
                        .is_err()
                {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    rx
}
