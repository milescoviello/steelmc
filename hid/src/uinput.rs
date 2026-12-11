//! Virtual input devices through /dev/uinput, and the evdev calls for reading a real keyboard alongside the desktop.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

pub const EV_SYN: u16 = 0;
pub const EV_KEY: u16 = 1;
pub const EV_REL: u16 = 2;
pub const EV_ABS: u16 = 3;

const UI_SET_EVBIT: u64 = 0x4004_5564;
const UI_SET_KEYBIT: u64 = 0x4004_5565;
const UI_SET_RELBIT: u64 = 0x4004_5566;
const UI_SET_ABSBIT: u64 = 0x4004_5567;
const UI_DEV_SETUP: u64 = 0x405C_5503;
const UI_ABS_SETUP: u64 = 0x401C_5504;
const UI_DEV_CREATE: u64 = 0x5501;
const UI_DEV_DESTROY: u64 = 0x5502;
const EVIOCGRAB: u64 = 0x4004_4590;
/// Room for every key code up to KEY_MAX.
const KEY_BYTES: usize = 96;

fn ior(base: u8, number: u64, size: usize) -> u64 {
    (2 << 30) | ((size as u64) << 16) | (u64::from(base) << 8) | number
}

/// An ioctl that passes a plain integer.
fn ioctl_value(fd: i32, request: u64, value: i32) -> io::Result<()> {
    // SAFETY: these requests take an int by value, and fd is open for the call.
    if unsafe { libc::ioctl(fd, request as _, value) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// An ioctl that reads or writes `buf`, whose size the request encodes.
fn ioctl_buffer(fd: i32, request: u64, buf: &mut [u8]) -> io::Result<i32> {
    // SAFETY: the kernel touches at most buf.len() bytes, the size each caller encodes in the request.
    let n = unsafe { libc::ioctl(fd, request as _, buf.as_mut_ptr()) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n) }
}

/// What a virtual device can send: key codes, relative axes, and absolute axes with their ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub keys: Vec<u16>,
    pub rels: Vec<u16>,
    pub abses: Vec<(u16, i32, i32)>,
}

/// One virtual device. It goes away when dropped.
#[derive(Debug)]
pub struct Uinput {
    file: File,
}

impl Uinput {
    /// Creates a device with this name, (bus, vendor, product, version) and capabilities.
    pub fn create(name: &str, ids: (u16, u16, u16, u16), caps: &Capabilities) -> io::Result<Uinput> {
        let file = OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open("/dev/uinput")?;
        let fd = file.as_raw_fd();
        for (kind, bit, codes) in [
            (EV_KEY, UI_SET_KEYBIT, caps.keys.clone()),
            (EV_REL, UI_SET_RELBIT, caps.rels.clone()),
            (EV_ABS, UI_SET_ABSBIT, caps.abses.iter().map(|a| a.0).collect()),
        ] {
            if !codes.is_empty() {
                ioctl_value(fd, UI_SET_EVBIT, i32::from(kind))?;
                for code in codes {
                    ioctl_value(fd, bit, i32::from(code))?;
                }
            }
        }
        // struct uinput_setup: input_id (four u16), name[80], ff_effects_max.
        let mut setup = Vec::with_capacity(92);
        for id in [ids.0, ids.1, ids.2, ids.3] {
            setup.extend(id.to_le_bytes());
        }
        let mut title = [0u8; 80];
        let bytes = name.as_bytes();
        title[..bytes.len().min(79)].copy_from_slice(&bytes[..bytes.len().min(79)]);
        setup.extend(title);
        setup.extend(0u32.to_le_bytes());
        ioctl_buffer(fd, UI_DEV_SETUP, &mut setup)?;
        for &(code, low, high) in &caps.abses {
            // struct uinput_abs_setup: code, padding, then value, minimum, maximum, fuzz, flat, resolution.
            let mut abs = Vec::with_capacity(28);
            abs.extend(code.to_le_bytes());
            abs.extend([0, 0]);
            for value in [0, low, high, 0, 0, 0] {
                abs.extend(value.to_le_bytes());
            }
            ioctl_buffer(fd, UI_ABS_SETUP, &mut abs)?;
        }
        ioctl_value(fd, UI_DEV_CREATE, 0)?;
        Ok(Uinput { file })
    }

    /// The device's `/dev/input/eventN`, once the kernel has made it.
    pub fn path(&self) -> Option<String> {
        let mut buf = [0u8; 64];
        ioctl_buffer(self.file.as_raw_fd(), ior(b'U', 44, 64), &mut buf).ok()?;
        let sysname = String::from_utf8_lossy(buf.split(|&b| b == 0).next()?).into_owned();
        let dir = std::path::Path::new("/sys/devices/virtual/input").join(sysname);
        let mut events: Vec<String> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("event"))
            .collect();
        events.sort();
        events.first().map(|e| format!("/dev/input/{e}"))
    }

    pub fn emit(&mut self, kind: u16, code: u16, value: i32) -> io::Result<()> {
        // struct input_event on 64-bit Linux: two longs of time (zero), type, code, value.
        let mut event = [0u8; 24];
        event[16..18].copy_from_slice(&kind.to_ne_bytes());
        event[18..20].copy_from_slice(&code.to_ne_bytes());
        event[20..24].copy_from_slice(&value.to_ne_bytes());
        self.file.write_all(&event)
    }
}

impl Drop for Uinput {
    fn drop(&mut self) {
        let _ = ioctl_value(self.file.as_raw_fd(), UI_DEV_DESTROY, 0);
    }
}

/// The key codes an input device has.
pub fn key_bits(file: &File) -> io::Result<Vec<u16>> {
    let mut buf = [0u8; KEY_BYTES];
    ioctl_buffer(file.as_raw_fd(), ior(b'E', 0x20 + u64::from(EV_KEY), KEY_BYTES), &mut buf)?;
    Ok((0..KEY_BYTES * 8).filter(|&i| buf[i / 8] >> (i % 8) & 1 == 1).map(|i| i as u16).collect())
}

/// Whether any key on an input device is held down right now.
pub fn any_key_held(file: &File) -> io::Result<bool> {
    let mut buf = [0u8; KEY_BYTES];
    ioctl_buffer(file.as_raw_fd(), ior(b'E', 0x18, KEY_BYTES), &mut buf)?;
    Ok(buf.iter().any(|&b| b != 0))
}

/// Takes the device for this process alone, so its keys stop reaching the desktop. Closing the file lets go.
pub fn grab(file: &File) -> io::Result<()> {
    ioctl_value(file.as_raw_fd(), EVIOCGRAB, 1)
}

#[cfg(test)]
mod tests {
    use super::ior;

    #[test]
    fn requests_match_linux() {
        // UI_GET_SYSNAME(64) and EVIOCGBIT(EV_KEY, 96) as linux/uinput.h and linux/input.h define them.
        assert_eq!(ior(b'U', 44, 64), 0x8040_552C);
        assert_eq!(ior(b'E', 0x21, 96), 0x8060_4521);
    }
}
