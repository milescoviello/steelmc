//! Key depth on the keyboard's own screen, handed to apex-oledd, which decides what the panel shows, so the two
//! never fight over it.

use crate::curve::TRAVEL_MM;
use crate::keys::printed;
use crate::lights::positions;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;
use steelmc_common::{Json, base64};
use steelmc_keymap::Keymap;

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 40;
const BYTES: usize = 640;

/// A 5x7 font, five columns per character, bit N of a column being row N.
const FONT: [(char, [u8; 5]); 64] = [
    ('0', [0x3E, 0x51, 0x49, 0x45, 0x3E]),
    ('1', [0x00, 0x42, 0x7F, 0x40, 0x00]),
    ('2', [0x42, 0x61, 0x51, 0x49, 0x46]),
    ('3', [0x21, 0x41, 0x45, 0x4B, 0x31]),
    ('4', [0x18, 0x14, 0x12, 0x7F, 0x10]),
    ('5', [0x27, 0x45, 0x45, 0x45, 0x39]),
    ('6', [0x3C, 0x4A, 0x49, 0x49, 0x30]),
    ('7', [0x01, 0x71, 0x09, 0x05, 0x03]),
    ('8', [0x36, 0x49, 0x49, 0x49, 0x36]),
    ('9', [0x06, 0x49, 0x49, 0x29, 0x1E]),
    ('A', [0x7E, 0x11, 0x11, 0x11, 0x7E]),
    ('B', [0x7F, 0x49, 0x49, 0x49, 0x36]),
    ('C', [0x3E, 0x41, 0x41, 0x41, 0x22]),
    ('D', [0x7F, 0x41, 0x41, 0x22, 0x1C]),
    ('E', [0x7F, 0x49, 0x49, 0x49, 0x41]),
    ('F', [0x7F, 0x09, 0x09, 0x09, 0x01]),
    ('G', [0x3E, 0x41, 0x49, 0x49, 0x7A]),
    ('H', [0x7F, 0x08, 0x08, 0x08, 0x7F]),
    ('I', [0x00, 0x41, 0x7F, 0x41, 0x00]),
    ('J', [0x20, 0x40, 0x41, 0x3F, 0x01]),
    ('K', [0x7F, 0x08, 0x14, 0x22, 0x41]),
    ('L', [0x7F, 0x40, 0x40, 0x40, 0x40]),
    ('M', [0x7F, 0x02, 0x0C, 0x02, 0x7F]),
    ('N', [0x7F, 0x04, 0x08, 0x10, 0x7F]),
    ('O', [0x3E, 0x41, 0x41, 0x41, 0x3E]),
    ('P', [0x7F, 0x09, 0x09, 0x09, 0x06]),
    ('Q', [0x3E, 0x41, 0x51, 0x21, 0x5E]),
    ('R', [0x7F, 0x09, 0x19, 0x29, 0x46]),
    ('S', [0x46, 0x49, 0x49, 0x49, 0x31]),
    ('T', [0x01, 0x01, 0x7F, 0x01, 0x01]),
    ('U', [0x3F, 0x40, 0x40, 0x40, 0x3F]),
    ('V', [0x1F, 0x20, 0x40, 0x20, 0x1F]),
    ('W', [0x3F, 0x40, 0x38, 0x40, 0x3F]),
    ('X', [0x63, 0x14, 0x08, 0x14, 0x63]),
    ('Y', [0x07, 0x08, 0x70, 0x08, 0x07]),
    ('Z', [0x61, 0x51, 0x49, 0x45, 0x43]),
    ('.', [0x00, 0x60, 0x60, 0x00, 0x00]),
    (',', [0x00, 0x50, 0x30, 0x00, 0x00]),
    ('-', [0x08, 0x08, 0x08, 0x08, 0x08]),
    ('=', [0x14, 0x14, 0x14, 0x14, 0x14]),
    ('/', [0x20, 0x10, 0x08, 0x04, 0x02]),
    ('\\', [0x02, 0x04, 0x08, 0x10, 0x20]),
    (';', [0x00, 0x56, 0x36, 0x00, 0x00]),
    ('\'', [0x00, 0x05, 0x03, 0x00, 0x00]),
    ('`', [0x00, 0x01, 0x02, 0x04, 0x00]),
    ('[', [0x00, 0x7F, 0x41, 0x41, 0x00]),
    (']', [0x00, 0x41, 0x41, 0x7F, 0x00]),
    ('#', [0x14, 0x7F, 0x14, 0x7F, 0x14]),
    (' ', [0x00, 0x00, 0x00, 0x00, 0x00]),
    ('m', [0x7C, 0x04, 0x18, 0x04, 0x78]),
    ('\u{c4}', [0x7D, 0x12, 0x12, 0x12, 0x7D]),
    ('\u{d6}', [0x3D, 0x42, 0x42, 0x42, 0x3D]),
    ('\u{dc}', [0x3D, 0x40, 0x40, 0x40, 0x3D]),
    ('\u{df}', [0x7E, 0x01, 0x49, 0x4E, 0x30]),
    ('\u{b4}', [0x00, 0x00, 0x02, 0x01, 0x00]),
    ('^', [0x04, 0x02, 0x01, 0x02, 0x04]),
    ('+', [0x08, 0x08, 0x3E, 0x08, 0x08]),
    ('<', [0x08, 0x14, 0x22, 0x41, 0x00]),
    (':', [0x00, 0x36, 0x36, 0x00, 0x00]),
    ('!', [0x00, 0x00, 0x5F, 0x00, 0x00]),
    ('*', [0x14, 0x08, 0x3E, 0x08, 0x14]),
    ('$', [0x24, 0x2A, 0x7F, 0x2A, 0x12]),
    (')', [0x00, 0x41, 0x22, 0x1C, 0x00]),
    ('@', [0x32, 0x49, 0x79, 0x41, 0x3E]),
];

/// A 128x40 picture in the panel's format: 5 pages of 128 columns, bit N of a byte being pixel N of that page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub data: Vec<u8>,
}

impl Default for Frame {
    fn default() -> Frame {
        Frame { data: vec![0; BYTES] }
    }
}

impl Frame {
    pub fn pixel(&mut self, x: i64, y: i64) {
        if (0..WIDTH as i64).contains(&x) && (0..HEIGHT as i64).contains(&y) {
            let (x, y) = (x as usize, y as usize);
            self.data[(y / 8) * WIDTH + x] |= 1 << (y % 8);
        }
    }

    pub fn rect(&mut self, x: i64, y: i64, width: i64, height: i64) {
        for column in x..x + width {
            for row in y..y + height {
                self.pixel(column, row);
            }
        }
    }

    pub fn text(&mut self, value: &str, mut x: i64, y: i64, scale: i64) {
        let blank = FONT.iter().find(|(c, _)| *c == ' ').expect("space").1;
        for character in value.chars() {
            let columns = FONT.iter().find(|(c, _)| *c == character).map_or(blank, |(_, g)| *g);
            for (i, bits) in columns.iter().enumerate() {
                for row in 0..7 {
                    if bits >> row & 1 == 1 {
                        self.rect(x + i as i64 * scale, y + row * scale, scale, scale);
                    }
                }
            }
            x += 6 * scale;
        }
    }
}

/// The keyboard's screen gets a small font of its own, so a letter it lacks keeps the key's US name.
pub fn on_screen(name: &str, layout: Option<&Keymap>) -> String {
    let drawn = printed(name, layout).filter(|c| FONT.iter().any(|(known, _)| known == c));
    drawn.map_or_else(|| name.to_owned(), String::from)
}

pub fn depth_frame(name: &str, mm: f64, actuates_at: Option<f64>) -> Frame {
    let mut frame = Frame::default();
    frame.text(name, 0, 0, 2);
    frame.text(&format!("{mm:.1}"), 76, 0, 3);
    let width = WIDTH as f64;
    frame.rect(0, 28, (width * mm / TRAVEL_MM) as i64, 11);
    for x in (0..WIDTH as i64).step_by(2) {
        frame.pixel(x, 27);
        frame.pixel(x, 39);
    }
    if let Some(at) = actuates_at {
        let mark = ((width * at / TRAVEL_MM) as i64).min(WIDTH as i64 - 1);
        frame.rect(mark, 24, 1, 16);
    }
    frame
}

pub fn map_frame(depths: &[(&str, f64)]) -> Frame {
    let mut frame = Frame::default();
    for (key, (x, y)) in positions() {
        let Some(&(_, mm)) = depths.iter().find(|(k, _)| *k == key) else { continue };
        let (left, top) = ((x * 6.9) as i64, (y * 6.2) as i64);
        frame.pixel(left + 2, top + 5);
        if mm > 0.0 {
            let height = 1 + (5.0 * mm / TRAVEL_MM) as i64;
            frame.rect(left, top + 6 - height, 5, height);
        }
    }
    frame
}

pub fn socket_path(runtime: &Path) -> std::path::PathBuf {
    runtime.join("apex-oledd.sock")
}

/// Hands a frame to apex-oledd for `seconds`, unless replaced sooner.
pub fn send(frame: &Frame, seconds: f64, path: &Path) -> std::io::Result<()> {
    call(
        &Json::obj([
            ("cmd", Json::from("notify")),
            ("secs", Json::Float(seconds)),
            ("invert", Json::Bool(false)),
            ("fb", Json::Str(base64(&frame.data))),
        ]),
        path,
    )
}

/// Hands lines of text to apex-oledd to draw in its own fonts for `seconds`, unless replaced sooner.
pub fn send_lines(lines: &[String], seconds: f64, path: &Path) -> std::io::Result<()> {
    let lines = Json::List(lines.iter().map(|l| Json::from(l.as_str())).collect());
    call(&Json::obj([("cmd", Json::from("notify")), ("secs", Json::Float(seconds)), ("lines", lines)]), path)
}

/// Takes away what was handed to apex-oledd, so it shows its own views again.
pub fn clear(path: &Path) -> std::io::Result<()> {
    call(&Json::obj([("cmd", Json::from("clear"))]), path)
}

/// One message to apex-oledd, and its answer read away.
fn call(message: &Json, path: &Path) -> std::io::Result<()> {
    let mut client = UnixStream::connect(path)?;
    client.set_read_timeout(Some(Duration::from_millis(500)))?;
    client.set_write_timeout(Some(Duration::from_millis(500)))?;
    client.write_all(format!("{}\n", message.dumps()).as_bytes())?;
    let mut reply = [0; 4096];
    match client.read(&mut reply) {
        Ok(_) => Ok(()),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::{depth_frame, map_frame, on_screen};
    use steelmc_common::base64;

    /// Frames drawn by the Python version, base64.
    const PYTHON: &[(&str, &str)] = &[
        (
            "depth",
            "//8AAMDAAAD//wAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADg4OAcHBwcHBwcHB/j4+AAAAAAAAAAAAAAAAAAAAAAAAAAAAP///8fHx8fHx8fHxwcHBwAPDzAwDw8wMA8PAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAgICAcHBwDg4OAQEBAAAAAAAAgICAgICAAAAAAAAAAAAAgYGBAQEBAQEBAQEB/v7+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAcHBwfHx8cHBwcHBwcHBwAAAAAAAAfHx8fHx8AAAAAAAAAAAADAwMcHBwcHBwcHBwDAwMA+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw//D48Pjw+PD48Pjw+PD48Pjw+PAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAD/f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f4AAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAA==",
        ),
        (
            "depth-none",
            "PDzDw8PDw8MDAwAA///Dw8PDw8M8PAAA/PwDAwMDAwP8/AAA/PwDAwMDAwMMDAAA///Dw8PDw8MDAwAAAAAAAAAAAAAAAAAAAAAAAAAAAMDAwDg4OP///wAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPj4+AcHBwcHB8fHx/j4+AAwMDAwMDAwMA8PAAA/PwAAAAAAAAAAAAA/PwMDAwMDAz8/AAAPDzAwMDAwMAwMAAA/PzAwMDAwMDAwAAAAAAAAAAAAAAAAAAAAAAAAfn5+cXFxcHBw////cHBwAAAAAAAAgICAgICAAAAAAAAAAAAA////cHBwDg4OAQEB////AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAfHx8AAAAAAAAAAAAfHx8fHx8AAAAAAAAAAAADAwMcHBwcHBwcHBwDAwMA+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD48Pjw+PD/f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//f/9//3//fw==",
        ),
        (
            "depth-zero",
            "/PwDAwMDAwP8/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPj4+AcHBwcHB8fHx/j4+AAAAAAAAAAAAAAAAAAAAAAAAAAAAPj4+AcHBwcHB8fHx/j4+AA/PwMDAwMDAz8/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA////cHBwDg4OAQEB////AAAAAAAAgICAgICAAAAAAAAAAAAA////cHBwDg4OAQEB////AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADAwMcHBwcHBwcHBwDAwMAAAAAAAAfHx8fHx8AAAAAAAAAAAADAwMcHBwcHBwcHBwDAwMACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACP+AAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACAAIAAgACA/w==",
        ),
        (
            "map",
            "ICAgICAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPDw8PDwBwcHBwcAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAwMDAwMAAAACAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADAwMDAwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==",
        ),
        (
            "map-empty",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==",
        ),
    ];

    #[test]
    fn the_screen_names_a_key_as_the_layout_does_if_it_can_draw_that() {
        let mut symbols = vec![0; 2 * 128];
        for (code, alone, shifted) in [(21, 0x7A, 0x5A), (26, 0xFC, 0xDC), (16, 0x6CA, 0x6EA)] {
            symbols[2 * (code + 8)..][..2].copy_from_slice(&[alone, shifted]);
        }
        let map = steelmc_keymap::Keymap::new(0, 2, symbols);
        assert_eq!(["Y", "[", "Q", "SPACE"].map(|k| on_screen(k, Some(&map))), ["Z", "\u{dc}", "Q", "SPACE"]);
        assert_eq!(on_screen("Y", None), "Y");
    }

    #[test]
    fn frames_match_python() {
        let frames = [
            ("depth", depth_frame("W", 2.5, Some(1.89))),
            ("depth-none", depth_frame("SPACE", 4.0, None)),
            ("depth-zero", depth_frame("A", 0.0, Some(4.0))),
            ("map", map_frame(&[("W", 2.0), ("A", 4.0), ("S", 0.0), ("SPACE", 1.0), ("ESC", 0.5)])),
            ("map-empty", map_frame(&[])),
        ];
        for (name, frame) in frames {
            let want = PYTHON.iter().find(|(n, _)| *n == name).expect("recorded").1;
            assert_eq!(base64(&frame.data), want, "{name}");
        }
    }
}
