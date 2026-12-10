//! Presses of the keys with no sensor (ESC, the F row, nav keys, arrows, the numpad), from the keyboard's own key
//! events. Only reads them, alongside the desktop, and never takes the keyboard from it. Finds the keyboard again
//! after a replug.

use crate::codes::unsensed;
use crate::profile::KeySource;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

const EV_KEY: u16 = 1;
/// struct input_event on 64-bit Linux: two longs of time, type, code, value.
const EVENT_SIZE: usize = 24;

/// The keyboard's own input devices that type letters.
pub fn physical_key_nodes() -> Vec<PathBuf> {
    let read = |p: PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_owned()).unwrap_or_default();
    let mut names: Vec<String> = std::fs::read_dir("/sys/class/input")
        .map(|entries| entries.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.retain(|n| n.starts_with("event"));
    names.sort();
    names
        .into_iter()
        .filter(|n| {
            let device = PathBuf::from("/sys/class/input").join(n).join("device/id");
            read(device.join("vendor")) == "1038"
                && crate::keyboard::MODELS.iter().any(|(p, _, _)| *p == read(device.join("product")))
        })
        .map(|n| PathBuf::from("/dev/input").join(n))
        .collect()
}

#[derive(Default)]
pub struct KeyEvents {
    files: Vec<File>,
    opened: Option<f64>,
}

impl KeyEvents {
    fn open(&mut self, now: f64) {
        self.opened = Some(now);
        for node in physical_key_nodes() {
            if let Ok(file) = std::fs::OpenOptions::new().read(true).custom_flags(libc_nonblock()).open(node) {
                self.files.push(file);
            }
        }
    }
}

/// O_NONBLOCK, which std has no name for.
fn libc_nonblock() -> i32 {
    rustix::fs::OFlags::NONBLOCK.bits() as i32
}

impl KeySource for KeyEvents {
    fn presses(&mut self, now: f64) -> Vec<&'static str> {
        if self.files.is_empty() && self.opened.is_none_or(|t| now - t >= 2.0) {
            self.open(now);
        }
        let mut names = Vec::new();
        let mut gone = Vec::new();
        for (i, file) in self.files.iter_mut().enumerate() {
            let mut buf = [0u8; EVENT_SIZE * 64];
            loop {
                match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        for event in buf[..n].chunks_exact(EVENT_SIZE) {
                            let kind = u16::from_ne_bytes([event[16], event[17]]);
                            let code = u16::from_ne_bytes([event[18], event[19]]);
                            let value = i32::from_ne_bytes([event[20], event[21], event[22], event[23]]);
                            if let Some(name) = unsensed(code).filter(|_| kind == EV_KEY && value == 1) {
                                names.push(name);
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => {
                        gone.push(i); // unplugged
                        break;
                    }
                }
            }
        }
        for i in gone.into_iter().rev() {
            self.files.remove(i);
        }
        names
    }
}
