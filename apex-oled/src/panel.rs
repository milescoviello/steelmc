use std::path::{Path, PathBuf};
use steelmc_hid::{OpenError, Transport, nodes};

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 40;
pub const PAGES: usize = HEIGHT / 8;
pub const FB_LEN: usize = WIDTH * PAGES;

const VENDOR: u16 = 0x1038;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// 5 pages of 128 columns, one byte per column, where bit N is the pixel at y = page * 8 + N.
    Pages,
    /// 40 rows of 16 bytes, the leftmost pixel in each byte's top bit.
    Rows,
}

impl Keyboard {
    fn takes(&self, report_len: usize) -> bool {
        if self.piece_command.is_some() { report_len == PIECES_REPORT_LEN } else { framing(report_len).is_some() }
    }
}

impl std::fmt::Display for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Order::Pages => "page-major (SSD1306 order)",
            Order::Rows => "row by row",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keyboard {
    pub pid: u16,
    pub name: &'static str,
    pub order: Order,
    pub tried_on_a_real_one: bool,
    pub piece_command: Option<u8>,
}

const fn untried(pid: u16, name: &'static str, order: Order) -> Keyboard {
    Keyboard { pid, name, order, tried_on_a_real_one: false, piece_command: None }
}

const FRAME_PIECE: u8 = 0x0C;
const PASSED_ON_BY_THE_DONGLE: u8 = 0x40;

const fn in_pieces(command: u8, keyboard: Keyboard) -> Keyboard {
    Keyboard { piece_command: Some(command), ..keyboard }
}

/// Neither the frame command nor the firmware version tells the order: the command only copies bytes, and 1628 and 1642
/// (1.19.7), 1632 and 1646 (3.24.1), and 1610 and 1640 (4.16.8) share both and differ. Each order here is from that
/// firmware's own drawing code (#101).
pub static KEYBOARDS: [Keyboard; 13] = [
    Keyboard { tried_on_a_real_one: true, ..untried(0x1640, "Apex Pro Gen 3", Order::Pages) },
    Keyboard { tried_on_a_real_one: true, ..untried(0x1642, "Apex Pro TKL Gen 3", Order::Pages) },
    untried(0x1610, "Apex Pro", Order::Rows),
    untried(0x1614, "Apex Pro TKL", Order::Rows),
    untried(0x1628, "Apex Pro TKL (2022)", Order::Rows),
    untried(0x1612, "Apex 7", Order::Rows),
    untried(0x1618, "Apex 7 TKL", Order::Rows),
    untried(0x1652, "Apex 7 (2024)", Order::Pages),
    untried(0x161C, "Apex 5", Order::Rows),
    in_pieces(FRAME_PIECE, untried(0x1632, "Apex Pro TKL Wireless", Order::Rows)),
    in_pieces(FRAME_PIECE | PASSED_ON_BY_THE_DONGLE, untried(0x1630, "Apex Pro TKL Wireless (dongle)", Order::Rows)),
    in_pieces(FRAME_PIECE, untried(0x1646, "Apex Pro TKL Wireless (2024)", Order::Pages)),
    in_pieces(
        FRAME_PIECE | PASSED_ON_BY_THE_DONGLE,
        untried(0x1644, "Apex Pro TKL Wireless (2024, dongle)", Order::Pages),
    ),
];

pub const REPORT: &str = "https://github.com/milescoviello/steelmc/issues/29";

const PIECES_REPORT_LEN: usize = 641;
const PIECE: usize = 80;
const PIECE_WRITE: u8 = 0x01;

pub fn header(report_len: usize, keyboard: Option<&Keyboard>) -> Option<Vec<u8>> {
    match keyboard.and_then(|k| k.piece_command) {
        Some(command) => Some(vec![command, PIECE_WRITE]),
        None => framing(report_len).map(|(head, _)| head.to_vec()),
    }
}

fn framing(report_len: usize) -> Option<(&'static [u8], &'static [u8])> {
    match report_len {
        642 => Some((&[0x61], &[0x00])),
        644 => Some((&[0x38, 0x83, 0x00], &[0x00])),
        _ => None,
    }
}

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

fn descriptor(hidraw: &Path, node: &Path) -> Vec<u8> {
    let name = node.file_name().unwrap_or_default();
    std::fs::read(hidraw.join(name).join("device/report_descriptor")).unwrap_or_default()
}

fn keyboard(uevent: &str) -> Option<&'static Keyboard> {
    let uevent = uevent.to_uppercase();
    KEYBOARDS.iter().find(|k| uevent.contains(&format!("HID_ID=0003:{:08X}:{:08X}", u32::from(VENDOR), k.pid)))
}

pub fn find_device(hidraw: &Path) -> Option<(PathBuf, usize, &'static Keyboard)> {
    for node in nodes(hidraw) {
        let (Ok(uevent), Ok(descriptor)) = (node.uevent(), node.report_descriptor()) else { continue };
        let Some(keyboard) = keyboard(&uevent) else { continue };
        if let Some(length) = feature_len(&descriptor).filter(|n| keyboard.takes(*n)) {
            return Some((node.dev, length, keyboard));
        }
    }
    None
}

pub type Bitmap = Vec<bool>;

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

pub fn unpack(frame: &[u8; FB_LEN]) -> Bitmap {
    (0..WIDTH * HEIGHT).map(|i| frame[(i / WIDTH / 8) * WIDTH + i % WIDTH] >> ((i / WIDTH) % 8) & 1 == 1).collect()
}

fn by_rows(frame: &[u8; FB_LEN]) -> [u8; FB_LEN] {
    let lit = unpack(frame);
    std::array::from_fn(|i| lit[i * 8..i * 8 + 8].iter().fold(0, |byte, lit| byte << 1 | u8::from(*lit)))
}

fn piece_report(command: u8, offset: u16, piece: &[u8]) -> Vec<u8> {
    let length = u16::try_from(piece.len()).expect("at most a frame");
    let mut report = [&[0, command, PIECE_WRITE][..], &offset.to_le_bytes(), &length.to_le_bytes(), piece].concat();
    report.resize(1 + PIECES_REPORT_LEN, 0);
    report
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoPanel(pub String);

impl std::fmt::Display for NoPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub struct Display<T: Transport> {
    device: T,
    pub path: PathBuf,
    pub report_len: usize,
    pub keyboard: Option<&'static Keyboard>,
}

impl<T: Transport> Display<T> {
    pub fn open(
        path: Option<&Path>,
        hidraw: &Path,
        open: impl FnOnce(&Path) -> Result<T, OpenError>,
    ) -> Result<Display<T>, NoPanel> {
        let found = match path {
            Some(path) => {
                let owner =
                    std::fs::read_to_string(hidraw.join(path.file_name().unwrap_or_default()).join("device/uevent"))
                        .ok()
                        .and_then(|uevent| keyboard(&uevent));
                feature_len(&descriptor(hidraw, path)).map(|n| (path.to_owned(), n, owner))
            }
            None => find_device(hidraw).map(|(path, n, owner)| (path, n, Some(owner))),
        };
        let takes = |n: usize, k: Option<&Keyboard>| k.map_or_else(|| framing(n).is_some(), |k| k.takes(n));
        let Some((path, report_len, keyboard)) = found.filter(|(_, n, k)| takes(*n, *k)) else {
            return Err(NoPanel("No Apex keyboard screen found - is the keyboard connected?".to_owned()));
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
        Ok(Display { device, path, report_len, keyboard })
    }

    pub fn note(&self) -> Option<String> {
        let name = self.keyboard.filter(|k| !k.tried_on_a_real_one)?.name;
        Some(format!(
            "the screen on the {name} hasn't been tried here yet. Frames go out in the order its firmware draws in; \
             please say how it went at {REPORT}"
        ))
    }

    pub fn order(&self) -> Order {
        self.keyboard.map_or(Order::Pages, |k| k.order)
    }

    pub fn send(&mut self, frame: &[u8; FB_LEN]) -> std::io::Result<()> {
        let frame = match self.order() {
            Order::Pages => *frame,
            Order::Rows => by_rows(frame),
        };
        if let Some(command) = self.keyboard.and_then(|k| k.piece_command) {
            return (0..)
                .step_by(PIECE)
                .zip(frame.chunks(PIECE))
                .try_for_each(|(offset, piece)| self.device.set_feature(&piece_report(command, offset, piece)));
        }
        let (head, tail) = framing(self.report_len).expect("checked when opened");
        self.device.set_feature(&[&[0][..], head, &frame, tail].concat())
    }

    pub fn blank(&mut self) -> std::io::Result<()> {
        self.send(&[0; FB_LEN])
    }
}

#[cfg(test)]
mod tests {
    use super::{Display, FB_LEN, HEIGHT, KEYBOARDS, Order, WIDTH, by_rows, feature_len, keyboard, pack, unpack};
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use steelmc_hid::Transport;

    fn three_pixels() -> Vec<bool> {
        let mut bitmap = vec![false; WIDTH * HEIGHT];
        for (x, y) in [(0, 0), (5, 9), (127, 39)] {
            bitmap[y * WIDTH + x] = true;
        }
        bitmap
    }

    #[test]
    fn packing_is_page_major_and_round_trips() {
        let frame = pack(&three_pixels());
        assert_eq!((frame[0], frame[WIDTH + 5], frame[FB_LEN - 1]), (1, 2, 0x80));
        assert_eq!(frame.iter().map(|b| b.count_ones()).sum::<u32>(), 3);
        assert_eq!(unpack(&frame), three_pixels());
    }

    #[test]
    fn rows_run_left_to_right_from_the_top_bit() {
        let rows = by_rows(&pack(&three_pixels()));
        assert_eq!((rows[0], rows[9 * WIDTH / 8], rows[FB_LEN - 1]), (0x80, 0x04, 0x01));
        assert_eq!(rows.iter().map(|b| b.count_ones()).sum::<u32>(), 3);
    }

    #[test]
    fn the_panel_interface_is_known_by_its_descriptor() {
        assert_eq!(feature_len(&FULL_SIZE), Some(642));
        assert_eq!(feature_len(&FULL_SIZE[..12]), None, "no feature item");
        assert_eq!(feature_len(&[0x05, 0x01, 0x09, 0x06]), None, "not the vendor page");
    }

    const FULL_SIZE: [u8; 14] = [0x06, 0xC0, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x09, 0xF2, 0x96, 0x82, 0x02, 0xB1, 0x02];

    #[derive(Default)]
    struct Sent(Vec<Vec<u8>>);

    impl Transport for Sent {
        fn write(&mut self, _: &[u8]) -> std::io::Result<()> {
            unreachable!("frames are feature reports")
        }
        fn read(&mut self, _: usize, _: Duration) -> std::io::Result<Option<Vec<u8>>> {
            unreachable!("nothing is read")
        }
        fn set_feature(&mut self, report: &[u8]) -> std::io::Result<()> {
            self.0.push(report.to_vec());
            Ok(())
        }
        fn get_feature(&mut self, _: u8, _: usize) -> std::io::Result<Vec<u8>> {
            unreachable!("nothing is read")
        }
    }

    fn plugged_in(pid: u16, descriptor: &[u8]) -> Display<Sent> {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let unique = MADE.fetch_add(1, Ordering::Relaxed);
        let hidraw = std::env::temp_dir().join(format!("apex-oled-panel-{}-{unique}", std::process::id()));
        let device = hidraw.join("hidraw0/device");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("uevent"), format!("HID_ID=0003:00001038:{pid:08X}\n")).unwrap();
        std::fs::write(device.join("report_descriptor"), descriptor).unwrap();
        let display = Display::open(None, &hidraw, |_: &Path| Ok(Sent::default())).unwrap();
        std::fs::remove_dir_all(&hidraw).unwrap();
        display
    }

    #[test]
    fn each_keyboard_gets_frames_in_its_own_order() {
        let frame = pack(&three_pixels());
        let mut tkl = FULL_SIZE;
        tkl[10] = 0x84;
        let full_size: (&[u8], &[u8]) = (&[0, 0x61], &[0]);
        let tkl_framing: (&[u8], &[u8]) = (&[0, 0x38, 0x83, 0], &[0]);
        for (pid, order, descriptor, (head, tail)) in [
            (0x1640, Order::Pages, FULL_SIZE, full_size),
            (0x1652, Order::Pages, FULL_SIZE, full_size),
            (0x1610, Order::Rows, FULL_SIZE, full_size),
            (0x1614, Order::Rows, FULL_SIZE, full_size),
            (0x1612, Order::Rows, FULL_SIZE, full_size),
            (0x1618, Order::Rows, FULL_SIZE, full_size),
            (0x161C, Order::Rows, FULL_SIZE, full_size),
            (0x1642, Order::Pages, tkl, tkl_framing),
            (0x1628, Order::Rows, tkl, tkl_framing),
        ] {
            let mut display = plugged_in(pid, &descriptor);
            display.send(&frame).unwrap();
            let pixels = if order == Order::Rows { by_rows(&frame) } else { frame };
            assert_eq!(display.device.0, [[head, &pixels, tail].concat()], "1038:{pid:04x}");
        }
    }

    #[test]
    fn a_tkl_wireless_gets_its_frame_in_eight_pieces() {
        let from_its_report = "06c0ff0901a10106c1ff150026ff00750809f09540810209f19540910209f2968102b102c0";
        let descriptor = steelmc_hid::unhex(from_its_report).unwrap();
        let frame = pack(&three_pixels());
        for (pid, command, pixels_sent) in [
            (0x1632, 0x0C, by_rows(&frame)),
            (0x1630, 0x4C, by_rows(&frame)),
            (0x1646, 0x0C, frame),
            (0x1644, 0x4C, frame),
        ] {
            let mut display = plugged_in(pid, &descriptor);
            display.send(&frame).unwrap();
            let sent = &display.device.0;
            assert!(sent.len() == 8 && sent.iter().all(|r| r.len() == 642 && r[..3] == [0, command, 1]), "{sent:?}");
            let offsets: Vec<u16> = sent.iter().map(|r| u16::from_le_bytes([r[3], r[4]])).collect();
            assert_eq!(offsets, [0, 80, 160, 240, 320, 400, 480, 560]);
            let pixels: Vec<u8> = sent.iter().flat_map(|r| r[7..7 + usize::from(r[5])].to_vec()).collect();
            assert_eq!(pixels, pixels_sent, "1038:{pid:04x}");
            assert!(sent.iter().all(|r| r[6] == 0 && r[87..].iter().all(|b| *b == 0)));
        }
    }

    #[test]
    fn a_tkl_frame_starts_at_the_fourth_byte() {
        let mut descriptor = FULL_SIZE;
        descriptor[10] = 0x84;
        let mut display = plugged_in(0x1642, &descriptor);
        let frame = pack(&three_pixels());
        display.send(&frame).unwrap();
        assert_eq!(display.device.0, [[&[0, 0x38, 0x83, 0][..], &frame, &[0]].concat()]);
    }

    #[test]
    fn earlier_apex_keyboards_are_found_and_said_to_be_untried() {
        let named = |uevent| keyboard(uevent).map(|k| k.name);
        assert_eq!(named("DRIVER=hid-generic\nHID_ID=0003:00001038:00001612\n"), Some("Apex 7"));
        assert_eq!(named("HID_ID=0003:00001038:00001620"), None);
        let note = plugged_in(0x1612, &FULL_SIZE).note().unwrap();
        assert!(note.starts_with("the screen on the Apex 7 hasn't been tried here yet"), "{note}");
        assert_eq!(plugged_in(KEYBOARDS[0].pid, &FULL_SIZE).note(), None);
    }
}
