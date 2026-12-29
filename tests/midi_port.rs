//! 需要系统 MIDI 服务，默认不跑：cargo test --release --test midi_port -- --ignored
#[cfg(unix)]
#[test]
#[ignore]
fn hot_plugged_keyboard_reaches_app_and_synth() {
    use midir::{MidiOutput, os::unix::VirtualOutput};
    use staveflow::{
        audio::Cmd,
        midi_in::{MidiMsg, spawn},
    };
    use std::{sync::mpsc::channel, time::Duration};
    let (tx, synth) = channel();
    let ui = spawn(tx);
    std::thread::sleep(Duration::from_millis(500));
    let mut out = MidiOutput::new("t")
        .unwrap()
        .create_virtual("Staveflow Test")
        .unwrap();
    let wait = Duration::from_secs(6);
    loop {
        if let MidiMsg::Devices(d) = ui.recv_timeout(wait).expect("没有识别到新设备")
            && d.iter().any(|n| n.contains("Staveflow Test"))
        {
            break;
        }
    }
    out.send(&[0x90, 64, 100]).unwrap();
    assert_eq!(ui.recv_timeout(wait).unwrap(), MidiMsg::On(64, 100));
    assert!(matches!(
        synth.recv_timeout(wait).unwrap(),
        Cmd::LiveOn(64, 100)
    ));
    out.send(&[0x80, 64, 0]).unwrap();
    assert_eq!(ui.recv_timeout(wait).unwrap(), MidiMsg::Off(64));
    drop(out);
    assert_eq!(ui.recv_timeout(wait).unwrap(), MidiMsg::Devices(vec![]));
}
