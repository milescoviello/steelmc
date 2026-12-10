//! One open connection to the transmitter: one command at a time, with the vendor software's gap between them.

use crate::Error;
use crate::protocol::{
    self, CUSTOM, DESCRIPTOR, EQ_BANDS_READ, EQ_BANDS_WRITE, EQ_PRESET_READ, EQ_PRESET_WRITE, EQ_UNIT, FIRMWARE_BCD,
    HELLO, MIC_READ, MIC_WRITE, PRODUCT, READS, SAVE, SIDETONE_READ, SIDETONE_WRITE, SLEEP_READ, SLEEP_WRITE, STATUS,
    SURROUND_READ, SURROUND_WRITE, Status, VENDOR, VERSIONS, int8, py_list,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use steelmc_hid::{Hidraw, OpenError, Transport};

/// Between commands, as the vendor's own software leaves.
const COMMAND_GAP: Duration = Duration::from_millis(20);
/// Replies come within a few milliseconds.
const REPLY_TIMEOUT: Duration = Duration::from_millis(350);
const READ_TRIES: usize = 3;
const CONFIRM_TRIES: usize = 5;
const CONFIRM_GAP: Duration = Duration::from_millis(50);

/// The vendor interface of a connected Arctis 9 transmitter, and its bcdDevice.
pub fn find_device(sysfs: &Path) -> Result<(PathBuf, String), Error> {
    for node in steelmc_hid::nodes(sysfs) {
        let Some((_, VENDOR, PRODUCT)) = node.hid_id() else { continue };
        if node.report_descriptor().ok().as_deref() != Some(&DESCRIPTOR[..]) {
            continue;
        }
        let bcd = node
            .usb_attribute("bcdDevice")
            .ok_or_else(|| Error(format!("Can't read the firmware version of {}.", node.dev.display())))?;
        return Ok((node.dev, bcd));
    }
    Err(Error("No Arctis 9 transmitter found. Is it plugged in?".to_owned()))
}

pub struct Arctis<T: Transport> {
    io: T,
    sleep: fn(Duration),
}

impl Arctis<Hidraw> {
    /// Finds the transmitter, checks its firmware, and opens it for this program alone.
    pub fn open() -> Result<Arctis<Hidraw>, Error> {
        let (node, bcd) = find_device(Path::new(steelmc_hid::SYSFS_HIDRAW))?;
        check_firmware(&bcd)?;
        let io = Hidraw::open_exclusive(&node).map_err(|e| match e {
            OpenError::Permission(_) => {
                Error(format!("No permission for {}. Run ./install.sh to add the udev rule.", node.display()))
            }
            OpenError::Busy(_) => Error(format!("Another program is holding {}. Close it and retry.", node.display())),
            OpenError::Other(_, e) => Error(format!("Can't open {}: {e}", node.display())),
        })?;
        Arctis::new(io, &bcd, std::thread::sleep)
    }
}

fn check_firmware(bcd: &str) -> Result<(), Error> {
    if bcd == FIRMWARE_BCD {
        return Ok(());
    }
    Err(Error(format!(
        "Transmitter firmware {bcd} isn't 1.1 (bcd {FIRMWARE_BCD}), the only version this tool's commands were read \
         from. Stopping rather than guess."
    )))
}

fn lost(e: &std::io::Error) -> Error {
    Error(format!("Lost the transmitter ({e}). Replug it and retry."))
}

impl<T: Transport> Arctis<T> {
    /// A connection over `io` to a transmitter with this bcdDevice; `sleep` paces the commands.
    pub fn new(io: T, bcd: &str, sleep: fn(Duration)) -> Result<Arctis<T>, Error> {
        check_firmware(bcd)?;
        Ok(Arctis { io, sleep })
    }

    fn send(&mut self, cmd: u8, args: &[u8]) -> Result<(), Error> {
        let frame = protocol::build_frame(cmd, args)?; // refuses before anything touches the device
        while self.io.read(64, Duration::ZERO).map_err(|e| lost(&e))?.is_some() {} // queued data isn't an answer
        self.io.write(&frame).map_err(|e| lost(&e))
    }

    /// Sends a read and returns the first reply that has its shape. A reply can go missing while the transmitter is
    /// busy with one of its own reports, and a read changes nothing, so it's asked again.
    pub fn read(&mut self, cmd: u8) -> Result<Vec<u8>, Error> {
        if !READS.contains(&cmd) {
            return Err(Error(format!("command {cmd:#04x} is not a read")));
        }
        let reply = self.read_tries(cmd);
        (self.sleep)(COMMAND_GAP);
        reply
    }

    fn read_tries(&mut self, cmd: u8) -> Result<Vec<u8>, Error> {
        for _ in 0..READ_TRIES {
            self.send(cmd, &[])?;
            let end = Instant::now() + REPLY_TIMEOUT;
            loop {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                match self.io.read(64, left).map_err(|e| lost(&e))? {
                    Some(reply) if reply.len() >= 64 && protocol::valid(cmd, &reply) => return Ok(reply),
                    Some(_) => {}
                    None => break,
                }
            }
            (self.sleep)(COMMAND_GAP);
        }
        Err(Error(format!("No reply to {cmd:#04x}. Replug the transmitter and retry.")))
    }

    /// Writes get no reply. Each setter reads its value back.
    fn write(&mut self, cmd: u8, args: &[u8]) -> Result<(), Error> {
        self.send(cmd, args)?;
        (self.sleep)(COMMAND_GAP);
        Ok(())
    }

    /// Checks the transmitter answers and runs the firmware these commands were read from.
    pub fn ready(&mut self) -> Result<(), Error> {
        if self.read(HELLO)?[..4] != [0xAA, 0x55, 0x23, 0xDC] {
            return Err(Error("The transmitter answered oddly. Replug it and retry.".to_owned()));
        }
        let versions = self.versions()?;
        let transmitter = &versions[0].1;
        if transmitter != "1.1" {
            return Err(Error(format!("Transmitter firmware {transmitter} isn't 1.1. Stopping rather than guess.")));
        }
        Ok(())
    }

    pub fn status(&mut self) -> Result<Status, Error> {
        Ok(protocol::decode_status(&self.read(STATUS)?))
    }

    pub fn versions(&mut self) -> Result<Vec<(&'static str, String)>, Error> {
        Ok(protocol::decode_versions(&self.read(VERSIONS)?))
    }

    pub fn sidetone(&mut self) -> Result<i64, Error> {
        Ok(int8(self.read(SIDETONE_READ)?[0]))
    }

    pub fn mic(&mut self) -> Result<i64, Error> {
        Ok(int8(self.read(MIC_READ)?[0]))
    }

    pub fn surround(&mut self) -> Result<bool, Error> {
        Ok(self.read(SURROUND_READ)?[0] != 0)
    }

    pub fn eq_preset(&mut self) -> Result<u8, Error> {
        Ok(self.read(EQ_PRESET_READ)?[0])
    }

    /// The ten bands in the transmitter's units.
    pub fn eq_band_values(&mut self) -> Result<[i32; 10], Error> {
        Ok(protocol::bands(&self.read(EQ_BANDS_READ)?[..40]))
    }

    /// The ten bands in dB.
    pub fn eq_bands(&mut self) -> Result<[f64; 10], Error> {
        Ok(self.eq_band_values()?.map(|v| f64::from(v) / f64::from(EQ_UNIT)))
    }

    pub fn sleep_seconds(&mut self) -> Result<u16, Error> {
        let reply = self.read(SLEEP_READ)?;
        Ok(u16::from(reply[0]) << 8 | u16::from(reply[1]))
    }

    fn confirm<V: PartialEq + Repr>(
        &mut self,
        what: &str,
        read: fn(&mut Self) -> Result<V, Error>,
        want: &V,
    ) -> Result<(), Error> {
        let mut got = None;
        for _ in 0..CONFIRM_TRIES {
            let value = read(self)?;
            if value == *want {
                return Ok(());
            }
            (self.sleep)(CONFIRM_GAP);
            got = Some(value);
        }
        let got = got.expect("CONFIRM_TRIES is not zero");
        Err(Error(format!("Setting {what} didn't take: wanted {}, read {}.", want.repr(), got.repr())))
    }

    pub fn set_sidetone(&mut self, db: i8) -> Result<(), Error> {
        self.write(SIDETONE_WRITE, &[db as u8])?;
        self.confirm("sidetone", Self::sidetone, &i64::from(db))
    }

    pub fn set_mic(&mut self, db: i8) -> Result<(), Error> {
        self.write(MIC_WRITE, &[db as u8])?;
        self.confirm("microphone gain", Self::mic, &i64::from(db))
    }

    pub fn set_surround(&mut self, on: bool) -> Result<(), Error> {
        self.write(SURROUND_WRITE, &[u8::from(on)])?;
        self.confirm("surround", Self::surround, &on)
    }

    pub fn set_eq_preset(&mut self, preset: u8) -> Result<(), Error> {
        self.write(EQ_PRESET_WRITE, &[preset])?;
        self.confirm("EQ preset", Self::eq_preset, &preset)
    }

    /// Sets the ten bands, in dB, and switches to the custom preset.
    pub fn set_eq_bands(&mut self, dbs: &[f64; 10]) -> Result<(), Error> {
        let values = dbs.map(|db| (db * f64::from(EQ_UNIT)).round_ties_even() as i32);
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write(EQ_BANDS_WRITE, &bytes)?;
        self.confirm("EQ bands", Self::eq_band_values, &values)?;
        self.set_eq_preset(CUSTOM)
    }

    pub fn set_sleep(&mut self, seconds: u16) -> Result<(), Error> {
        self.write(SLEEP_WRITE, &seconds.to_be_bytes())?;
        self.confirm("sleep timer", Self::sleep_seconds, &seconds)
    }

    /// Writes the current settings to the transmitter's flash.
    pub fn save(&mut self) -> Result<(), Error> {
        self.write(SAVE, &[])
    }
}

/// A value as Python prints it in a message.
trait Repr {
    fn repr(&self) -> String;
}

impl Repr for i64 {
    fn repr(&self) -> String {
        self.to_string()
    }
}

impl Repr for u8 {
    fn repr(&self) -> String {
        self.to_string()
    }
}

impl Repr for u16 {
    fn repr(&self) -> String {
        self.to_string()
    }
}

impl Repr for bool {
    fn repr(&self) -> String {
        if *self { "True" } else { "False" }.to_owned()
    }
}

impl Repr for [i32; 10] {
    fn repr(&self) -> String {
        py_list(self)
    }
}

#[cfg(test)]
mod tests {
    use super::{Arctis, find_device};
    use crate::protocol::DESCRIPTOR;
    use std::fs;
    use std::path::{Path, PathBuf};
    use steelmc_hid::Replay;

    fn fake_node(root: &Path, name: &str, id: &str, descriptor: &[u8], bcd: &str) {
        let usb = root.join("usb").join(name);
        let hid = usb.join("hid");
        fs::create_dir_all(&hid).unwrap();
        fs::write(usb.join("bcdDevice"), format!("{bcd}\n")).unwrap();
        fs::write(hid.join("uevent"), format!("HID_ID=0003:{id}\n")).unwrap();
        fs::write(hid.join("report_descriptor"), descriptor).unwrap();
        fs::create_dir_all(root.join("sys").join(name)).unwrap();
        std::os::unix::fs::symlink(&hid, root.join("sys").join(name).join("device")).unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("arctis-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn finds_only_the_vendor_interface() {
        let root = scratch("find");
        fake_node(&root, "hidraw16", "00001038:000012C2", &[0x05, 0x0c, 0x09, 0x01, 0xa1, 0x01], "0101"); // media keys
        fake_node(&root, "hidraw19", "00001038:000012C4", &DESCRIPTOR, "0101"); // the other device on the hub
        fake_node(&root, "hidraw17", "00001038:000012C2", &DESCRIPTOR, "0101");
        assert_eq!(find_device(&root.join("sys")).unwrap(), (PathBuf::from("/dev/hidraw17"), "0101".to_owned()));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn nothing_connected() {
        let root = scratch("none");
        fs::create_dir_all(&root).unwrap();
        assert!(find_device(&root).unwrap_err().0.starts_with("No Arctis 9"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn other_firmware_is_refused() {
        let Err(e) = Arctis::new(Replay::new([]), "0102", |_| {}) else { panic!("accepted firmware 0102") };
        assert!(e.0.contains("isn't 1.1"), "{e}");
    }
}
