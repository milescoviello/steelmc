//! The keyboard's screen, through the apex-oledd daemon that owns it: what's on it and why, and the few things the
//! page can ask (pin a view, turn it off and on, show a message).

use super::device::KeyboardError;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 40;

pub trait Screen: Send {
    /// What's on the screen, and why. A daemon too old to say comes back `outdated`, with no picture.
    fn frame(&mut self) -> Result<Value, KeyboardError>;
    fn set_mode(&mut self, mode: &str) -> Result<(), KeyboardError>;
    fn toggle_power(&mut self) -> Result<(), KeyboardError>;
    fn show_message(&mut self, text: &str) -> Result<(), KeyboardError>;
}

/// apex-oledd's socket, in $XDG_RUNTIME_DIR.
pub struct Oledd {
    pub path: PathBuf,
}

impl Oledd {
    pub fn new() -> Oledd {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
        Oledd { path: runtime.join("apex-oledd.sock") }
    }

    fn send(&self, message: &Value) -> Result<Value, KeyboardError> {
        let gone = || KeyboardError("apex-oledd isn't running, so the screen can't be reached.".to_owned());
        let mut socket = UnixStream::connect(&self.path).map_err(|_| gone())?;
        let wait = Some(Duration::from_secs(1));
        socket.set_read_timeout(wait).and_then(|()| socket.set_write_timeout(wait)).map_err(|_| gone())?;
        socket.write_all(format!("{message}\n").as_bytes()).map_err(|_| gone())?;
        let mut data = Vec::new();
        let mut chunk = [0u8; 4096];
        while !data.contains(&b'\n') {
            let n = socket.read(&mut chunk).map_err(|_| gone())?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&chunk[..n]);
        }
        let line = data.split(|b| *b == b'\n').next().unwrap_or_default();
        let text = if line.is_empty() { b"{}".as_slice() } else { line };
        serde_json::from_slice(text)
            .map_err(|_| KeyboardError("apex-oledd sent a reply this app can't read.".to_owned()))
    }
}

impl Default for Oledd {
    fn default() -> Oledd {
        Oledd::new()
    }
}

impl Screen for Oledd {
    fn frame(&mut self) -> Result<Value, KeyboardError> {
        let reply = self.send(&json!({"cmd": "frame"}))?;
        if reply["ok"].as_bool().unwrap_or(false) {
            return Ok(reply);
        }
        let mut status = self.send(&json!({"cmd": "status"}))?;
        if let Some(fields) = status.as_object_mut() {
            fields.insert("fb".to_owned(), Value::Null);
            fields.insert("outdated".to_owned(), Value::Bool(true));
        }
        Ok(status)
    }

    fn set_mode(&mut self, mode: &str) -> Result<(), KeyboardError> {
        self.send(&json!({"cmd": "action", "action": format!("mode:{mode}")})).map(|_| ())
    }

    fn toggle_power(&mut self) -> Result<(), KeyboardError> {
        self.send(&json!({"cmd": "action", "action": "blank"})).map(|_| ())
    }

    fn show_message(&mut self, text: &str) -> Result<(), KeyboardError> {
        self.send(&json!({"cmd": "notify", "lines": [text], "secs": 5, "align": "center"})).map(|_| ())
    }
}

/// The panel's format unpacked to one byte a pixel, 0 or 255: 5 pages of 128 columns, one byte each, bit N = the
/// pixel N rows down that page.
pub fn image(framebuffer: &[u8]) -> Vec<u8> {
    let mut pixels = vec![0u8; WIDTH * HEIGHT];
    for page in 0..HEIGHT / 8 {
        for x in 0..WIDTH {
            let byte = framebuffer.get(page * WIDTH + x).copied().unwrap_or(0);
            for bit in 0..8 {
                if byte >> bit & 1 != 0 {
                    pixels[(page * 8 + bit) * WIDTH + x] = 255;
                }
            }
        }
    }
    pixels
}

/// Why the screen shows what it does, in a line for the panel.
pub fn describe(state: &Value, manual: bool) -> String {
    if state["outdated"].as_bool().unwrap_or(false) {
        return "Restart apex-oledd to see the screen here.".to_owned();
    }
    if state["released"].as_bool().unwrap_or(false) {
        return "Another program is drawing on it.".to_owned();
    }
    if manual {
        return "Turned off.".to_owned();
    }
    if state["blanked"].as_bool().unwrap_or(false) {
        return "Dark until you're back.".to_owned();
    }
    if let Some(forced) = state["forced_mode"].as_str().filter(|f| !f.is_empty()) {
        return format!("Pinned to {}: nothing else can take the screen.", super::words::screen_source(forced));
    }
    match state["source"].as_str().filter(|s| !s.is_empty()) {
        Some(source) => format!("Showing {}.", super::words::screen_source(source)),
        None => String::new(),
    }
}
