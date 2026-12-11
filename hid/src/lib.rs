//! Device access for the steelmc tools: hidraw interfaces found through sysfs, virtual input devices through uinput,
//! a MIDI port through the ALSA sequencer, JPEG decoding through libjpeg-turbo, and text through FreeType and raqm. [`Replay`] stands in for a device in tests, answering from what a tool
//! was recorded sending and receiving. Every `unsafe` call in steelmc lives in this crate.

pub mod alsa;
#[cfg(feature = "fixtures")]
pub mod fixtures;
pub mod freetype;
mod hidraw;
mod replay;
mod sysfs;
pub mod turbojpeg;
pub mod uinput;

pub use hidraw::{Hidraw, OpenError};
pub use replay::{Event, Replay};
pub use sysfs::{Node, nodes};

use std::io;
use std::time::Duration;

/// Where the kernel lists hidraw devices.
pub const SYSFS_HIDRAW: &str = "/sys/class/hidraw";

/// What a tool needs from a device.
pub trait Transport {
    /// Sends one output report. The first byte is the report number, 0 for a device without numbered reports.
    fn write(&mut self, report: &[u8]) -> io::Result<()>;
    /// The next input report, at most `len` bytes, or `None` when nothing arrives within `timeout`.
    fn read(&mut self, len: usize, timeout: Duration) -> io::Result<Option<Vec<u8>>>;
    /// Sends a feature report. The first byte is the report number.
    fn set_feature(&mut self, report: &[u8]) -> io::Result<()>;
    /// Reads feature report `id` into a `len`-byte buffer, report number first, and returns what the device filled in.
    fn get_feature(&mut self, id: u8, len: usize) -> io::Result<Vec<u8>>;
}

impl<T: Transport + ?Sized> Transport for &mut T {
    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        (**self).write(report)
    }
    fn read(&mut self, len: usize, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        (**self).read(len, timeout)
    }
    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        (**self).set_feature(report)
    }
    fn get_feature(&mut self, id: u8, len: usize) -> io::Result<Vec<u8>> {
        (**self).get_feature(id, len)
    }
}

/// Lowercase hex without separators, as the fixtures store reports.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// The bytes of a hex string as [`hex`] writes it.
pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::{hex, unhex};

    #[test]
    fn hex_round_trip() {
        assert_eq!(hex(&[0x00, 0x23, 0xff]), "0023ff");
        assert_eq!(unhex("0023ff"), Some(vec![0x00, 0x23, 0xff]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
    }
}
