//! The 128x40 OLED on an Apex Pro Gen 3: finding its interface, packing a frame, and sending it.
//!
//! The panel is a feature report on the keyboard's vendor interface (usage page 0xFFC0). Its framebuffer is 128x40
//! at 1 bit per pixel in SSD1306 page-major order: 5 pages of 128 columns, one byte per column, where bit N is the
//! pixel at y = page * 8 + N.

use std::path::{Path, PathBuf};
use steelmc_hid::{OpenError, Transport, nodes};

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 40;
pub const PAGES: usize = HEIGHT / 8;
/// One packed frame.
pub const FB_LEN: usize = WIDTH * PAGES;

const VENDOR: u16 = 0x1038;
/// Apex Pro Gen 3 full size, and TKL.
const PRODUCTS: [u16; 2] = [0x1640, 0x1642];

/// What goes around the framebuffer in the feature report, by the report's length in the HID descriptor: the full-size
/// board takes 0x61 before and 0x00 after, the TKL 38 83 00 00 before.
pub fn framing(length: usize) -> Option<(&'static [u8], &'static [u8])> {
    match length {
        642 => Some((&[0x61], &[0x00])),
        644 => Some((&[0x38, 0x83, 0x00, 0x00], &[])),
        _ => None,
    }
}

/// The byte length of the vendor 0xF2 feature report a descriptor declares, if it's the panel's interface: vendor
/// page 0xFFC0 first, then usage 0xF2 with a 16-bit report count and a feature item.
pub fn feature_len(descriptor: &[u8]) -> Option<usize> {
    if !descriptor.starts_with(&[0x06, 0xC0, 0xFF]) {
        return None;
    }
    let at = descriptor.windows(3).position(|w| w == [0x09, 0xF2, 0x96])?;
    if descriptor.get(at + 5..at + 7) != Some(&[0xB1, 0x02]) {
        return None;
    }
    Some(usize::from(descriptor[at + 3]) | usize::from(descriptor[at + 4]) << 8)
}

/// The descriptor of a hidraw node, by its name under the hidraw class folder, or nothing.
fn descriptor(hidraw: &Path, node: &Path) -> Vec<u8> {
    let name = node.file_name().unwrap_or_default();
    std::fs::read(hidraw.join(name).join("device/report_descriptor")).unwrap_or_default()
}

/// The hidraw node carrying the panel, and its feature report length.
pub fn find_device(hidraw: &Path) -> Option<(PathBuf, usize)> {
    for node in nodes(hidraw) {
        let (Ok(uevent), Ok(descriptor)) = (node.uevent(), node.report_descriptor()) else { continue };
        let uevent = uevent.to_uppercase();
        if !PRODUCTS.iter().any(|p| uevent.contains(&format!("HID_ID=0003:{:08X}:{p:08X}", u32::from(VENDOR)))) {
            continue;
        }
        if let Some(length) = feature_len(&descriptor).filter(|n| framing(*n).is_some()) {
            return Some((node.dev, length));
        }
    }
    None
}

/// A 1-bit frame, row by row: true is a lit pixel.
pub type Bitmap = Vec<bool>;

/// A 128x40 bitmap packed page-major for the panel.
pub fn pack(bitmap: &[bool]) -> [u8; FB_LEN] {
    assert_eq!(bitmap.len(), WIDTH * HEIGHT, "a frame is {WIDTH}x{HEIGHT}");
    let mut frame = [0; FB_LEN];
    for page in 0..PAGES {
        for x in 0..WIDTH {
            frame[page * WIDTH + x] =
                (0..8).filter(|bit| bitmap[(page * 8 + bit) * WIDTH + x]).fold(0, |b, bit| b | 1 << bit);
        }
    }
    frame
}

/// The bitmap a packed frame shows.
pub fn unpack(frame: &[u8; FB_LEN]) -> Bitmap {
    (0..WIDTH * HEIGHT).map(|i| frame[(i / WIDTH / 8) * WIDTH + i % WIDTH] >> ((i / WIDTH) % 8) & 1 == 1).collect()
}

/// Why the panel couldn't be opened, in the words the tool prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoPanel(pub String);

impl std::fmt::Display for NoPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The keyboard's panel, open.
pub struct Display<T: Transport> {
    device: T,
    pub path: PathBuf,
    pub report_len: usize,
}

impl<T: Transport> Display<T> {
    /// Opens the panel at `path`, or the one found when there's no path.
    pub fn open(
        path: Option<&Path>,
        hidraw: &Path,
        open: impl FnOnce(&Path) -> Result<T, OpenError>,
    ) -> Result<Display<T>, NoPanel> {
        let found = match path {
            Some(path) => feature_len(&descriptor(hidraw, path)).map(|n| (path.to_owned(), n)),
            None => find_device(hidraw),
        };
        let Some((path, report_len)) = found.filter(|(_, n)| framing(*n).is_some()) else {
            return Err(NoPanel("No Apex Pro Gen 3 OLED interface found - is the keyboard connected?".to_owned()));
        };
        let device = open(&path).map_err(|e| match e {
            OpenError::Permission(path) => NoPanel(format!(
                "Cannot open {}. Install the udev rule at /etc/udev/rules.d/99-steelseries-apex-oled.rules, or run as \
                 root.",
                path.display()
            )),
            OpenError::Busy(path) => NoPanel(format!("{} is in use by another program.", path.display())),
            OpenError::Other(path, e) => NoPanel(format!("Cannot open {}: {e}", path.display())),
        })?;
        Ok(Display { device, path, report_len })
    }

    /// Sends one packed frame.
    pub fn send(&mut self, frame: &[u8; FB_LEN]) -> std::io::Result<()> {
        let (head, tail) = framing(self.report_len).expect("checked when opened");
        self.device.set_feature(&[&[0][..], head, frame, tail].concat())
    }

    pub fn blank(&mut self) -> std::io::Result<()> {
        self.send(&[0; FB_LEN])
    }
}

#[cfg(test)]
mod tests {
    use super::{FB_LEN, HEIGHT, WIDTH, feature_len, pack, unpack};

    #[test]
    fn packing_is_page_major_and_round_trips() {
        let mut bitmap = vec![false; WIDTH * HEIGHT];
        bitmap[0] = true; // top left: page 0, column 0, bit 0
        bitmap[9 * WIDTH + 5] = true; // y 9: page 1, bit 1
        bitmap[39 * WIDTH + 127] = true; // bottom right: page 4, bit 7
        let frame = pack(&bitmap);
        assert_eq!((frame[0], frame[WIDTH + 5], frame[FB_LEN - 1]), (1, 2, 0x80));
        assert_eq!(frame.iter().map(|b| b.count_ones()).sum::<u32>(), 3);
        assert_eq!(unpack(&frame), bitmap);
    }

    #[test]
    fn the_panel_interface_is_known_by_its_descriptor() {
        let full = [0x06, 0xC0, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x09, 0xF2, 0x96, 0x82, 0x02, 0xB1, 0x02];
        assert_eq!(feature_len(&full), Some(642));
        assert_eq!(feature_len(&full[..12]), None, "no feature item");
        assert_eq!(feature_len(&[0x05, 0x01, 0x09, 0x06]), None, "not the vendor page");
    }
}
