//! Holding keys back on real virtual devices: a keyboard made through uinput stands in for the physical one, and the
//! test holds the virtual keyboard the keys pass through, so nothing reaches the desktop. Skipped without access to
//! /dev/uinput, as on CI.

use apex_analog::holder::{KeyGrab, Swallow};
use apex_analog::vdev::{VirtualKeys, uinput_device};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use steelmc_hid::uinput::{Capabilities, EV_KEY, EV_SYN, Uinput, grab};

const F21: u16 = 191;
const F22: u16 = 192;
const F23: u16 = 193;

fn have_uinput() -> bool {
    std::fs::OpenOptions::new().write(true).open("/dev/uinput").is_ok()
}

/// Opens a virtual device's node once udev has made it readable.
fn open_node(path: &str) -> File {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match std::fs::OpenOptions::new().read(true).custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32).open(path)
        {
            Ok(file) => return file,
            Err(e) if Instant::now() > deadline => panic!("could not open {path}: {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// The key events that arrive within `wait`, and within 50 ms of each other after that.
fn drain(file: &mut File, wait: Duration) -> Vec<(u16, u16, i32)> {
    let (mut out, mut wait) = (Vec::new(), wait);
    loop {
        let deadline = Instant::now() + wait;
        let mut buf = [0u8; 24 * 64];
        let n = loop {
            match file.read(&mut buf) {
                Ok(n) => break n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return out,
            }
        };
        for event in buf[..n].chunks_exact(24) {
            let kind = u16::from_ne_bytes([event[16], event[17]]);
            let code = u16::from_ne_bytes([event[18], event[19]]);
            let value = i32::from_ne_bytes([event[20], event[21], event[22], event[23]]);
            if kind != EV_SYN {
                out.push((kind, code, value));
            }
        }
        wait = Duration::from_millis(50);
    }
}

#[test]
fn holds_back_chosen_keys_passes_the_rest_and_pauses() {
    if !have_uinput() {
        eprintln!("skipped: no access to /dev/uinput");
        return;
    }
    let caps = |keys: Vec<u16>| Capabilities { keys, rels: Vec::new(), abses: Vec::new() };
    let mut physical = Uinput::create("apex-analog test keyboard", (6, 0x1209, 0x00FF, 1), &caps(vec![F21, F22, F23]))
        .expect("test keyboard");
    let node = physical.path().expect("its node");
    let device =
        uinput_device("apex-analog test output", (6, 0x1209, 0x00FE, 1), &caps(vec![F21, F22])).expect("output");
    let output = Arc::new(Mutex::new(VirtualKeys::on(device)));
    let mut out = open_node(&output.lock().unwrap().path);
    grab(&out).expect("hold the output, so only this test sees it");
    let paused = Arc::new(AtomicBool::new(false));
    let mut swallow = Swallow::on(vec![open_node(&node)], &BTreeSet::from([F21]), Some(F23));
    assert_eq!(swallow.capabilities(), BTreeSet::from([F21, F22, F23]));
    assert!(swallow.grab(Some(Arc::clone(&output)), Arc::clone(&paused)));
    let mut tap = |code: u16| {
        for value in [1, 0] {
            physical.emit(EV_KEY, code, value).unwrap();
            physical.emit(EV_SYN, 0, 0).unwrap();
        }
    };
    tap(F21);
    assert_eq!(drain(&mut out, Duration::from_millis(100)), []);
    tap(F22);
    assert_eq!(drain(&mut out, Duration::from_millis(500)), [(EV_KEY, F22, 1), (EV_KEY, F22, 0)]);
    tap(F23); // pause: the held-back key types, and the pause key itself never does
    let deadline = Instant::now() + Duration::from_secs(1);
    while !paused.load(Ordering::Relaxed) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(paused.load(Ordering::Relaxed));
    tap(F21);
    assert_eq!(drain(&mut out, Duration::from_millis(500)), [(EV_KEY, F21, 1), (EV_KEY, F21, 0)]);
    drop(swallow);
}
