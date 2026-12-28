//! Only sends the read commands in [`commands::READS`], plus lighting, settings and bindings when asked, and only to
//! the firmware they were checked on. The one flash write, [`commands::SAVE`], runs only when asked.

pub mod bindings;
pub mod cli;
pub mod codes;
pub mod commands;
pub mod config;
pub mod curve;
pub mod daemon;
pub mod effects;
pub mod gamesense;
pub mod holder;
pub mod inputs;
pub mod keyboard;
pub mod keyevents;
pub mod keys;
pub mod lights;
pub mod mapper;
pub mod mapping;
pub mod midi;
pub mod mouse_sync;
pub mod net;
pub mod oled;
pub mod pace;
pub mod press;
pub mod profile;
pub mod remote;
pub mod typer;
pub mod vdev;
pub mod window;

pub use keyboard::Keyboard;
pub use keys::Keys;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use steelmc_hid::{Hidraw, OpenError, Transport};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid(String),
    Apex(String),
    NotFound(String),
    AccessDenied(String),
    Disconnected(String),
    Closed,
}

impl Error {
    pub fn message(&self) -> &str {
        match self {
            Error::Invalid(m)
            | Error::Apex(m)
            | Error::NotFound(m)
            | Error::AccessDenied(m)
            | Error::Disconnected(m) => m,
            Error::Closed => "",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

/// Replies can't say which question they answer, so each read brings a check for its own.
pub type Check<'a> = Option<&'a dyn Fn(&[u8]) -> bool>;

pub trait Link {
    fn ask(&mut self, payload: &[u8], valid: Check) -> Result<Vec<u8>, Error>;
    fn write(&mut self, payload: &[u8]) -> Result<(), Error>;
    fn experimental(&mut self, note: &str);
    fn frame(&mut self, _banks: &[u8], _hz: f64) -> Result<Option<Vec<Vec<u8>>>, Error> {
        Ok(None)
    }
}

/// Seconds to leave after a command that gets no reply. One that arrives straight after appears to replace it.
const WRITE_GAP: Duration = Duration::from_millis(5);
/// A reply normally takes 1 ms, but one can get lost right after a write, so a read is retried soon.
const REPLY_TIMEOUT: Duration = Duration::from_millis(30);
const ASK_TRIES: usize = 10;

/// Only one program can open the keyboard: replies carry no ID.
pub struct Direct<T: Transport> {
    io: T,
    sleep: fn(Duration),
}

impl<T: Transport> Direct<T> {
    pub fn new(io: T, sleep: fn(Duration)) -> Direct<T> {
        Direct { io, sleep }
    }
}

fn packet(payload: &[u8]) -> [u8; 65] {
    let mut packet = [0; 65];
    let n = payload.len().min(64);
    packet[1..=n].copy_from_slice(&payload[..n]);
    packet
}

fn lost(e: &std::io::Error) -> Error {
    Error::Disconnected(format!("Lost the keyboard: {e}"))
}

impl<T: Transport> Direct<T> {
    pub fn exchange_once(&mut self, payload: &[u8]) -> Result<Vec<u8>, Error> {
        while self.io.read(64, Duration::ZERO).map_err(|e| lost(&e))?.is_some() {}
        self.io.write(&packet(payload)).map_err(|e| lost(&e))?;
        Ok(self.io.read(64, REPLY_TIMEOUT).map_err(|e| lost(&e))?.unwrap_or_default())
    }
}

impl<T: Transport> Link for Direct<T> {
    fn ask(&mut self, payload: &[u8], valid: Check) -> Result<Vec<u8>, Error> {
        let packet = packet(payload);
        for _ in 0..ASK_TRIES {
            while self.io.read(64, Duration::ZERO).map_err(|e| lost(&e))?.is_some() {} // never leave an old reply waiting
            self.io.write(&packet).map_err(|e| lost(&e))?;
            let deadline = Instant::now() + REPLY_TIMEOUT;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                match self.io.read(64, left).map_err(|e| lost(&e))? {
                    Some(reply) if valid.is_none_or(|check| check(&reply)) => return Ok(reply),
                    Some(_) => {}
                    None => break,
                }
            }
        }
        Err(Error::Disconnected("The keyboard stopped answering.".to_owned()))
    }

    fn write(&mut self, payload: &[u8]) -> Result<(), Error> {
        self.io.write(&packet(payload)).map_err(|e| lost(&e))?;
        (self.sleep)(WRITE_GAP);
        Ok(())
    }

    fn experimental(&mut self, _note: &str) {}
}

pub fn find_control_node(sysfs: &Path) -> Option<(PathBuf, String, &'static str)> {
    for node in steelmc_hid::nodes(sysfs) {
        let Some((_, keyboard::VENDOR, product)) = node.hid_id() else { continue };
        let Some(&(model, _, _)) = keyboard::MODELS.iter().find(|(p, _, _)| *p == format!("{product:04x}")) else {
            continue;
        };
        if !node.report_descriptor().is_ok_and(|d| d.starts_with(&[0x06, 0xc0, 0xff])) {
            continue;
        }
        let firmware = node.usb_attribute("bcdDevice").unwrap_or_default();
        return Some((node.dev, firmware, model));
    }
    None
}

fn usb_product_present(product: &str) -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else { return false };
    let read = |dir: &Path, name: &str| std::fs::read_to_string(dir.join(name)).map(|s| s.trim().to_owned()).ok();
    entries.filter_map(Result::ok).any(|entry| {
        let dir = entry.path();
        read(&dir, "idVendor").as_deref() == Some("1038") && read(&dir, "idProduct").as_deref() == Some(product)
    })
}

impl Keyboard<Direct<Hidraw>> {
    pub fn open_direct() -> Result<Keyboard<Direct<Hidraw>>, Error> {
        let Some((node, firmware, product)) = find_control_node(Path::new(steelmc_hid::SYSFS_HIDRAW)) else {
            if keyboard::BOOTLOADERS.iter().any(|p| usb_product_present(p)) {
                return Err(Error::NotFound(
                    "The keyboard is in its emergency bootloader (flashing red). Repair it with SteelSeries GG on \
                     Windows or macOS."
                        .to_owned(),
                ));
            }
            return Err(Error::NotFound(
                "No Apex Pro found (1038:1640 or another model this works with). Is it plugged in?".to_owned(),
            ));
        };
        keyboard::check_firmware(&firmware)?;
        let shown = node.display().to_string();
        let io = Hidraw::open_exclusive(&node).map_err(|e| match e {
            OpenError::Permission(_) => Error::AccessDenied(format!(
                "No permission for {shown}. Run ./install.sh from the apex-analog folder once."
            )),
            OpenError::Busy(_) => Error::AccessDenied(
                "Another program is using the keyboard directly. Replies carry no ID, so only one can.".to_owned(),
            ),
            OpenError::Other(_, e) => Error::Apex(format!("Can't open {shown}: {e}")),
        })?;
        Keyboard::new(Direct::new(io, std::thread::sleep), &shown, &firmware, product)
    }
}

impl Link for Box<dyn Link> {
    fn ask(&mut self, payload: &[u8], valid: Check) -> Result<Vec<u8>, Error> {
        (**self).ask(payload, valid)
    }
    fn write(&mut self, payload: &[u8]) -> Result<(), Error> {
        (**self).write(payload)
    }
    fn experimental(&mut self, note: &str) {
        (**self).experimental(note);
    }
    fn frame(&mut self, banks: &[u8], hz: f64) -> Result<Option<Vec<Vec<u8>>>, Error> {
        (**self).frame(banks, hz)
    }
}

pub fn in_job() -> bool {
    std::env::var_os("APEX_ANALOG_JOB").is_some_and(|v| !v.is_empty())
}

impl Keyboard<Box<dyn Link>> {
    pub fn open() -> Result<Keyboard<Box<dyn Link>>, Error> {
        let mut daemon = match remote::Remote::connect(&remote::socket_path()) {
            Ok(daemon) => daemon,
            Err(_) if in_job() => return Err(Error::NotFound("The apex-analog daemon isn't running.".to_owned())),
            Err(_) => return Keyboard::open_direct().map(Keyboard::boxed),
        };
        let info: serde_json::Value = serde_json::from_slice(&daemon.call(remote::OPEN, &[])?)
            .map_err(|e| Error::Apex(format!("The apex-analog daemon answered oddly: {e}")))?;
        let text = |key: &str| info[key].as_str().map(str::to_owned);
        let (node, firmware) = (text("node").unwrap_or_default(), text("firmware").unwrap_or_default());
        let product = text("product").unwrap_or_else(|| "1640".to_owned());
        Keyboard::new(Box::new(daemon), &node, &firmware, &product)
    }
}
