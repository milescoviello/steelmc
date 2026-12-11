//! One open connection to the mouse: one command at a time, each waiting for its reply, because the dongle drops
//! anything sent while a forwarded command is pending. Every setting is read back.

use crate::Error;
use crate::protocol::{
    self, Battery, DESCRIPTOR, Dpi, Lighting, MODELS, Model, Reactive, SAVE, SAVE_BLOCKS, TIMER_MAX_MS, TIMER_STEP_MS,
    UNREACHABLE, VENDOR, build_frame, decode_battery, decode_dpi, decode_lighting, decode_reactive, dpi_to_level, hex,
    parse_action, parse_color, polling_hz, record_index, reply_matches,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use steelmc_common::{Json, py_bytes_repr, py_repr};
use steelmc_hid::{Hidraw, OpenError, Transport};

/// The dongle gives up on a forwarded command after 4 s.
const REPLY_TIMEOUT: Duration = Duration::from_millis(4500);
/// How long a polling rate change may take to reconnect.
const RESYNC_TIMEOUT: Duration = Duration::from_secs(15);
/// Long enough to outlast whatever a polling change is doing elsewhere.
const LOCK_TIMEOUT: Duration = Duration::from_secs(20);
/// Saving erases flash, so not on a nearly flat battery.
const LOW_BATTERY_LEVEL: u8 = 2;
pub const VERSION: &str = "0.2.0";

/// The vendor interface of a connected mouse: its node, connection, bcdDevice and product.
pub fn find_device(sysfs: &Path) -> Result<(PathBuf, &'static str, String, u16), Error> {
    for node in steelmc_hid::nodes(sysfs) {
        let Some((_, VENDOR, product)) = node.hid_id() else { continue };
        if node.report_descriptor().ok().as_deref() != Some(&DESCRIPTOR[..]) {
            continue;
        }
        let Some(model) = MODELS.iter().find(|m| m.product == product) else { continue };
        let bcd = node
            .usb_attribute("bcdDevice")
            .ok_or_else(|| Error::Message(format!("Can't read the firmware version of {}.", node.dev.display())))?;
        return Ok((node.dev, model.kind, bcd, product));
    }
    Err(Error::Message("No Aerox 9 Wireless found. Is the dongle plugged in?".to_owned()))
}

/// The model a product ID names, or the first Aerox 9 Wireless with this connection.
pub fn model(product: Option<u16>, kind: &str) -> &'static Model {
    product
        .and_then(|p| MODELS.iter().find(|m| m.product == p))
        .unwrap_or_else(|| MODELS.iter().find(|m| m.kind == kind).expect("both connections are listed"))
}

fn check_firmware(model: &Model, bcd: &str) -> Result<(), Error> {
    if bcd == model.bcd {
        return Ok(());
    }
    Err(Error::Message(format!(
        "Firmware {bcd} isn't {} (bcd {}), the only version this tool's commands were read from on the {}. Stopping \
         rather than guess.",
        model.firmware, model.bcd, model.name
    )))
}

/// An I/O error as Python words one: `[Errno 19] No such device`.
fn lost(e: &std::io::Error) -> Error {
    let text = e.to_string();
    let text = text.split(" (os error").next().unwrap_or(&text);
    Error::Lost(e.raw_os_error().map_or_else(|| text.to_owned(), |n| format!("[Errno {n}] {text}")))
}

/// Something a setter reads back, printed as Python prints it when it didn't take.
pub trait Repr {
    fn repr(&self) -> String;
}

impl Repr for u32 {
    fn repr(&self) -> String {
        self.to_string()
    }
}

impl Repr for i64 {
    fn repr(&self) -> String {
        self.to_string()
    }
}

impl Repr for bool {
    fn repr(&self) -> String {
        if *self { "True" } else { "False" }.to_owned()
    }
}

impl Repr for Option<u32> {
    fn repr(&self) -> String {
        self.map_or_else(|| "None".to_owned(), |v| v.to_string())
    }
}

impl Repr for (Vec<u8>, i64) {
    fn repr(&self) -> String {
        let levels: Vec<String> = self.0.iter().map(u8::to_string).collect();
        format!("([{}], {})", levels.join(", "), self.1)
    }
}

impl Repr for Lighting {
    fn repr(&self) -> String {
        format!(
            "{{'brightness': {}, 'idle_brightness': {}, 'smart': {}, 'idle_timeout_ms': {}}}",
            self.brightness,
            self.idle_brightness,
            self.smart.repr(),
            self.idle_timeout_ms
        )
    }
}

impl Repr for Reactive {
    fn repr(&self) -> String {
        format!(
            "{{'enabled': {}, 'random': {}, 'color': {}}}",
            self.enabled.repr(),
            self.random.repr(),
            py_repr(&hex(&self.color))
        )
    }
}

impl Repr for Vec<u8> {
    fn repr(&self) -> String {
        py_bytes_repr(self)
    }
}

/// The lighting settings to change; the rest stay as they are.
#[derive(Clone, Copy, Debug, Default)]
pub struct LightingChange {
    pub brightness: Option<i64>,
    pub idle_brightness: Option<i64>,
    pub smart: Option<bool>,
    pub idle_timeout_ms: Option<i64>,
}

fn is_timer(ms: i64) -> bool {
    (0..=i64::from(TIMER_MAX_MS)).contains(&ms) && ms % i64::from(TIMER_STEP_MS) == 0
}

pub struct Aerox<T: Transport> {
    io: T,
    pub node: String,
    pub kind: &'static str,
    pub bcd: String,
    pub model: &'static Model,
    sleep: fn(Duration),
}

impl Aerox<Hidraw> {
    /// Finds the mouse, checks its firmware, and opens it for this program alone, waiting a while for another one
    /// that has it to let go.
    pub fn open() -> Result<Aerox<Hidraw>, Error> {
        let (node, kind, bcd, product) = find_device(Path::new(steelmc_hid::SYSFS_HIDRAW))?;
        let shown = node.display().to_string();
        check_firmware(model(Some(product), kind), &bcd)?;
        let deadline = Instant::now() + LOCK_TIMEOUT;
        let io = loop {
            match Hidraw::open_exclusive(&node) {
                Ok(io) => break io,
                Err(OpenError::Busy(_)) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
                Err(OpenError::Busy(_)) => {
                    return Err(Error::Message(format!("Another program is holding {shown}. Close it and retry.")));
                }
                Err(OpenError::Permission(_)) => {
                    return Err(Error::Message(format!(
                        "No permission for {shown}. Run ./install.sh to add the udev rule."
                    )));
                }
                Err(OpenError::Other(_, e)) => return Err(lost(&e)),
            }
        };
        Aerox::new(io, &shown, kind, &bcd, Some(product), std::thread::sleep)
    }
}

impl<T: Transport> Aerox<T> {
    /// A connection over `io` to a mouse with this connection, bcdDevice and product; `sleep` paces the read-backs.
    pub fn new(
        io: T,
        node: &str,
        kind: &'static str,
        bcd: &str,
        product: Option<u16>,
        sleep: fn(Duration),
    ) -> Result<Aerox<T>, Error> {
        let model = model(product, kind);
        check_firmware(model, bcd)?;
        Ok(Aerox { io, node: node.to_owned(), kind, bcd: bcd.to_owned(), model, sleep })
    }

    /// Some models have only some commands checked against their firmware. The rest are never sent to them.
    fn check_model(&self, cmd: u8) -> Result<(), Error> {
        if self.model.checked.is_some_and(|checked| !checked.contains(&cmd)) {
            return Err(Error::NotChecked(format!(
                "Not on the {} yet: command {cmd:#04x} hasn't been checked against its firmware, so it isn't sent. \
                 Reading works for firmware, DPI and lighting.",
                self.model.name
            )));
        }
        Ok(())
    }

    pub fn request(&mut self, cmd: u8, args: &[u8]) -> Result<Vec<u8>, Error> {
        self.check_model(cmd)?;
        let frame = build_frame(cmd, args)?; // refuses before anything touches the device
        while self.io.read(64, Duration::ZERO).map_err(|e| lost(&e))?.is_some() {} // queued data isn't an answer
        self.io.write(&frame).map_err(|e| lost(&e))?;
        let end = Instant::now() + REPLY_TIMEOUT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let Some(reply) = self.io.read(64, left).map_err(|e| lost(&e))? else { break };
            if reply.get(..2) == Some(&UNREACHABLE[..]) {
                return Err(Error::Unreachable(
                    "The mouse didn't answer. It's off, asleep or out of range: move it and retry.".to_owned(),
                ));
            }
            if reply_matches(cmd, &reply) {
                return Ok(reply);
            }
        }
        Err(Error::Unreachable(format!("No reply to {cmd:#04x}. If the mouse is asleep, move it and retry.")))
    }

    /// Sends a write and checks its status byte: 0 means the mouse took it.
    fn write(&mut self, cmd: u8, args: &[u8]) -> Result<(), Error> {
        let reply = self.request(cmd, args)?;
        if reply[1] != 0 {
            return Err(Error::Message(format!("The mouse refused command {cmd:#04x} (status {}).", reply[1])));
        }
        Ok(())
    }

    /// Settings apply a moment after the reply, so the read-back gets a few tries.
    fn confirm<V: PartialEq + Repr>(
        &mut self,
        what: &str,
        mut read: impl FnMut(&mut Self) -> Result<V, Error>,
        want: &V,
    ) -> Result<(), Error> {
        let mut got = None;
        for _ in 0..5 {
            let value = read(self)?;
            if value == *want {
                return Ok(());
            }
            got = Some(value);
            (self.sleep)(Duration::from_millis(50));
        }
        let got = got.expect("read five times").repr();
        Err(Error::Message(format!("Setting {what} didn't take: wanted {}, read {got}.", want.repr())))
    }

    /// Waits out a radio re-sync. A link check can't fail just because the link is down.
    fn wait_for_link(&mut self) -> Result<(), Error> {
        let end = Instant::now() + RESYNC_TIMEOUT;
        while Instant::now() < end {
            match self.link_up() {
                Ok(true) => return Ok(()),
                Ok(false) | Err(Error::Unreachable(_)) => {}
                Err(e) => return Err(e),
            }
            (self.sleep)(Duration::from_millis(100));
        }
        Err(Error::Unreachable(
            "The mouse didn't reconnect after the change. Move it, or turn it off and on.".to_owned(),
        ))
    }

    /// A version string or git hash.
    pub fn string(&mut self, cmd: u8, which: u8) -> Result<String, Error> {
        let reply = self.request(cmd, &[which])?;
        let text = reply.split(|&b| b == 0).next().unwrap_or_default();
        Ok(text.iter().map(|&b| if b.is_ascii() { char::from(b) } else { '\u{FFFD}' }).collect())
    }

    /// True when the mouse is reachable. Plugged in directly, it always is.
    pub fn link_up(&mut self) -> Result<bool, Error> {
        Ok(self.kind == "wired" || self.request(0xBC, &[])?[1] == 1)
    }

    pub fn check_mouse_firmware(&mut self) -> Result<String, Error> {
        let version = self.string(0xD0, 0)?;
        if version != self.model.firmware {
            return Err(Error::Message(format!(
                "Mouse firmware {version} isn't {}, the only version this tool's commands were read from.",
                self.model.firmware
            )));
        }
        Ok(version)
    }

    /// Stops here unless the mouse is reachable and on the firmware these commands are from.
    pub fn ready(&mut self) -> Result<String, Error> {
        if !self.link_up()? {
            return Err(Error::Unreachable(
                "The mouse isn't connected. It's off, asleep or out of range: move it and retry.".to_owned(),
            ));
        }
        self.check_mouse_firmware()
    }

    pub fn battery(&mut self) -> Result<Battery, Error> {
        Ok(decode_battery(&self.request(0xD2, &[])?))
    }

    /// The polling rate's index and, if it's a known one, its rate in Hz.
    pub fn polling(&mut self) -> Result<(u8, Option<u32>), Error> {
        let index = self.request(0xEB, &[])?[1];
        Ok((index, polling_hz(index)))
    }

    pub fn dpi(&mut self) -> Result<Dpi, Error> {
        Ok(decode_dpi(&self.request(0xED, &[])?))
    }

    pub fn sleep_ms(&mut self) -> Result<u32, Error> {
        let reply = self.request(0xE9, &[])?;
        Ok(u32::from_le_bytes([reply[1], reply[2], reply[3], reply[4]]))
    }

    pub fn low_power(&mut self) -> Result<bool, Error> {
        Ok(self.request(0xE8, &[])?[1] != 0)
    }

    pub fn lighting(&mut self) -> Result<Lighting, Error> {
        Ok(decode_lighting(&self.request(0xE3, &[])?))
    }

    pub fn reactive(&mut self) -> Result<Reactive, Error> {
        Ok(decode_reactive(&self.request(0xE6, &[])?))
    }

    /// All 20 button records, 5 bytes each.
    pub fn button_records(&mut self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(100);
        for (page, n) in [(0, 30), (1, 30), (2, 40)] {
            out.extend_from_slice(&self.request(0xEA, &[page])?[1..=n]);
        }
        Ok(out)
    }

    pub fn set_polling(&mut self, hz: u32) -> Result<(), Error> {
        let Some(&(index, _)) = protocol::POLLING_HZ.iter().find(|(_, h)| *h == hz) else {
            return Err(Error::Message(format!("Polling rate must be one of [125, 250, 500, 1000], not {hz}.")));
        };
        if self.polling()?.1 == Some(hz) {
            return Ok(());
        }
        self.write(0x6B, &[index])?;
        // The dongle re-syncs its radio to the new rate: the link drops for about 1.2 s (measured).
        (self.sleep)(Duration::from_millis(200));
        self.wait_for_link()?;
        self.confirm("polling rate", |m| Ok(m.polling()?.1), &Some(hz))
    }

    /// Sets every stage. A stage's value is what the sensor runs at when it's selected.
    pub fn set_dpi(&mut self, dpis: &[i64], current: i64) -> Result<(), Error> {
        if !(1..=5).contains(&dpis.len()) {
            return Err(Error::Message("Pick 1 to 5 DPI stages.".to_owned()));
        }
        if !(0..dpis.len() as i64).contains(&current) {
            return Err(Error::Message(format!("Stage {} doesn't exist: there are {}.", current + 1, dpis.len())));
        }
        let levels = dpis.iter().map(|&d| dpi_to_level(d)).collect::<Result<Vec<u8>, Error>>()?;
        let mut args = vec![levels.len() as u8, current as u8];
        args.extend(&levels);
        args.resize(7, 0);
        self.write(0x6D, &args)?;
        self.confirm("DPI", |m| Ok((m.dpi()?.levels, i64::from(m.dpi()?.current))), &(levels, current))
    }

    pub fn set_stage(&mut self, stage: i64) -> Result<(), Error> {
        let count = self.dpi()?.count;
        if !(0..i64::from(count)).contains(&stage) {
            return Err(Error::Message(format!("Stage {} doesn't exist: there are {count}.", stage + 1)));
        }
        self.write(0x6E, &[stage as u8])?;
        self.confirm("DPI stage", |m| Ok(i64::from(m.dpi()?.current)), &stage)
    }

    pub fn set_sleep_ms(&mut self, ms: i64) -> Result<(), Error> {
        if !is_timer(ms) {
            return Err(Error::Message("Sleep time must be off or up to 20 minutes, in half minutes.".to_owned()));
        }
        self.write(0x69, &(ms as u32).to_le_bytes())?;
        self.confirm("sleep time", |m| Ok(i64::from(m.sleep_ms()?)), &ms)
    }

    pub fn set_low_power(&mut self, on: bool) -> Result<(), Error> {
        self.write(0x68, &[u8::from(on)])?;
        self.confirm("low power mode", Self::low_power, &on)
    }

    /// Only the values given change: the command sets all four, so the rest are read first.
    pub fn set_lighting(&mut self, change: LightingChange) -> Result<(), Error> {
        let now = self.lighting()?;
        let brightness = change.brightness.unwrap_or(now.brightness.into());
        let idle_brightness = change.idle_brightness.unwrap_or(now.idle_brightness.into());
        let timeout = change.idle_timeout_ms.unwrap_or(now.idle_timeout_ms.into());
        if !(0..=15).contains(&brightness) || !(0..=15).contains(&idle_brightness) {
            return Err(Error::Message("Brightness runs from 0 to 15.".to_owned()));
        }
        if !is_timer(timeout) {
            return Err(Error::Message(
                "The idle timeout must be off or up to 20 minutes, in half minutes.".to_owned(),
            ));
        }
        let want = Lighting {
            brightness: brightness as u8,
            idle_brightness: idle_brightness as u8,
            smart: change.smart.unwrap_or(now.smart),
            idle_timeout_ms: timeout as u32,
        };
        let mut args = vec![want.brightness, want.idle_brightness, u8::from(want.smart), 0];
        args.extend(want.idle_timeout_ms.to_le_bytes());
        self.write(0x63, &args)?;
        self.confirm("lighting", Self::lighting, &want)
    }

    pub fn set_reactive(
        &mut self,
        enabled: Option<bool>,
        random: Option<bool>,
        color: Option<&str>,
    ) -> Result<(), Error> {
        let now = self.reactive()?;
        let want = Reactive {
            enabled: enabled.unwrap_or(now.enabled),
            random: random.unwrap_or(now.random),
            color: color.map(parse_color).transpose()?.unwrap_or(now.color),
        };
        let [r, g, b] = want.color;
        self.write(0x66, &[u8::from(want.enabled), u8::from(want.random), r, g, b])?;
        self.confirm("reactive lighting", Self::reactive, &want)
    }

    /// Temporary colours, zone (0 to 2) and colour. Not part of what `save` stores.
    pub fn set_zone_colors(&mut self, colors: &[(u8, [u8; 3])]) -> Result<(), Error> {
        if !(1..=3).contains(&colors.len()) {
            return Err(Error::Message("Pick 1 to 3 zones.".to_owned()));
        }
        let mut args = vec![colors.len() as u8];
        for (zone, [r, g, b]) in colors {
            args.extend([*zone, *r, *g, *b]);
        }
        self.write(0x61, &args)
    }

    pub fn clear_zone_colors(&mut self) -> Result<(), Error> {
        self.write(0x62, &[])
    }

    /// Writes full button records, one command per page that changed.
    pub fn set_records(&mut self, records: &[u8]) -> Result<(), Error> {
        if records.len() != 100 {
            return Err(Error::Message("Expected 100 bytes of button records.".to_owned()));
        }
        let now = self.button_records()?;
        for (page, start, end) in [(0u8, 0, 30), (1, 30, 60), (2, 60, 100)] {
            if now[start..end] != records[start..end] {
                let mut args = vec![page];
                args.extend(&records[start..end]);
                self.write(0x6A, &args)?;
            }
        }
        self.confirm("buttons", Self::button_records, &records.to_vec())
    }

    pub fn bind(&mut self, button: &str, action: &str) -> Result<(), Error> {
        let index = record_index(button)?;
        let record = parse_action(action)?;
        let mut records = self.button_records()?;
        records[index * 5..index * 5 + 5].copy_from_slice(&record);
        self.set_records(&records)
    }

    /// Erases and rewrites flash: `config`, `lighting` or `all`. Only changed blocks are written; the firmware tracks
    /// that.
    pub fn save(&mut self, what: &str) -> Result<(), Error> {
        let blocks: Vec<u8> =
            if what == "all" {
                SAVE_BLOCKS.iter().map(|(_, b)| *b).collect()
            } else {
                let block = SAVE_BLOCKS.iter().find(|(n, _)| *n == what).map(|(_, b)| *b);
                vec![block.ok_or_else(|| {
                    Error::Message(format!("Save 'config', 'lighting' or 'all', not {}.", py_repr(what)))
                })?]
            };
        let battery = self.battery()?;
        if battery.level <= LOW_BATTERY_LEVEL && !battery.charging {
            return Err(Error::Message("The battery is nearly flat. Charge it first: saving erases flash.".to_owned()));
        }
        for block in blocks {
            self.write(SAVE, &[block])?;
        }
        Ok(())
    }

    pub fn backup(&mut self) -> Result<Json, Error> {
        Ok(Json::obj([
            ("tool", Json::from(format!("aerox {VERSION}"))),
            ("firmware", Json::from(self.string(0xD0, 0)?)),
            ("polling_hz", self.polling()?.1.map_or(Json::Null, |hz| Json::Int(hz.into()))),
            ("dpi", dpi_json(&self.dpi()?)),
            ("sleep_ms", Json::Int(self.sleep_ms()?.into())),
            ("low_power", Json::Bool(self.low_power()?)),
            ("lighting", lighting_json(&self.lighting()?)),
            ("reactive", reactive_json(&self.reactive()?)),
            ("button_records", Json::from(hex(&self.button_records()?))),
        ]))
    }

    /// Puts a backup back, in RAM. `save` afterwards makes it permanent.
    pub fn restore(&mut self, saved: &Value) -> Result<(), Error> {
        let bad = || Error::Message("That isn't a backup aerox made.".to_owned());
        let number = |v: &Value| v.as_i64().ok_or_else(bad);
        let dpi = &saved["dpi"];
        let dpis = dpi["dpi"].as_array().ok_or_else(bad)?;
        let current = number(&dpi["current"])?;
        if dpis.iter().any(Value::is_null) {
            let count = number(&dpi["count"])?;
            let mut args = vec![count as u8, current as u8];
            for level in dpi["levels"].as_array().ok_or_else(bad)? {
                args.push(number(level)? as u8);
            }
            args.extend(std::iter::repeat_n(0, (5 - count).max(0) as usize));
            self.write(0x6D, &args)?;
        } else {
            let dpis = dpis.iter().map(number).collect::<Result<Vec<i64>, Error>>()?;
            self.set_dpi(&dpis, current)?;
        }
        self.set_polling(u32::try_from(number(&saved["polling_hz"])?).map_err(|_| bad())?)?;
        let sleep = number(&saved["sleep_ms"])?;
        if i64::from(self.sleep_ms()?) != sleep {
            self.set_sleep_ms(sleep)?;
        }
        self.set_low_power(saved["low_power"].as_bool().ok_or_else(bad)?)?;
        let light = &saved["lighting"];
        self.set_lighting(LightingChange {
            brightness: Some(number(&light["brightness"])?),
            idle_brightness: Some(number(&light["idle_brightness"])?),
            smart: Some(light["smart"].as_bool().ok_or_else(bad)?),
            idle_timeout_ms: Some(number(&light["idle_timeout_ms"])?),
        })?;
        let reactive = &saved["reactive"];
        let color = reactive["color"].as_str().ok_or_else(bad)?;
        self.set_reactive(
            Some(reactive["enabled"].as_bool().ok_or_else(bad)?),
            Some(reactive["random"].as_bool().ok_or_else(bad)?),
            Some(color),
        )?;
        let text = saved["button_records"].as_str().ok_or_else(bad)?;
        let records = (0..text.len() / 2)
            .map(|i| text.get(2 * i..2 * i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()).ok_or_else(bad))
            .collect::<Result<Vec<u8>, Error>>()?;
        self.set_records(&records)
    }
}

pub fn dpi_json(d: &Dpi) -> Json {
    Json::obj([
        ("count", Json::Int(d.count.into())),
        ("current", Json::Int(d.current.into())),
        ("levels", Json::List(d.levels.iter().map(|&v| Json::Int(v.into())).collect())),
        ("dpi", Json::List(d.dpi().iter().map(|v| v.map_or(Json::Null, |dpi| Json::Int(dpi.into()))).collect())),
    ])
}

pub fn lighting_json(l: &Lighting) -> Json {
    Json::obj([
        ("brightness", Json::Int(l.brightness.into())),
        ("idle_brightness", Json::Int(l.idle_brightness.into())),
        ("smart", Json::Bool(l.smart)),
        ("idle_timeout_ms", Json::Int(l.idle_timeout_ms.into())),
    ])
}

pub fn reactive_json(r: &Reactive) -> Json {
    Json::obj([
        ("enabled", Json::Bool(r.enabled)),
        ("random", Json::Bool(r.random)),
        ("color", Json::from(hex(&r.color))),
    ])
}
