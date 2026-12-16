//! Talking to one device its definition covers: sending a setting's reports, reading what it reports about itself, and
//! keeping the values last set here, since most of these devices can't report their settings back.

use crate::definitions::Covered;
use crate::encode::{Value, bytes, frames, strip};
use crate::{Error, System};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use steelmc_common::{Json, py_repr};
use steelmc_hid::{OpenError, Transport, nodes};

/// A pause after every report, so a device that's slow to take one isn't sent the next too soon.
pub const COMMAND_GAP: Duration = Duration::from_millis(50);
/// How long a device has to answer.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(1);

/// (usage page, usage) of a HID report descriptor's first collection.
pub fn top_usage(descriptor: &[u8]) -> Option<(u64, u64)> {
    let (mut page, mut i) = (None, 0);
    while i < descriptor.len() {
        let item = descriptor[i];
        let size = [0, 1, 2, 4][usize::from(item & 3)];
        let data =
            descriptor.get(i + 1..).unwrap_or_default().iter().take(size).rev().fold(0, |n, b| n << 8 | u64::from(*b));
        match item & 0xFC {
            0x04 => page = Some(data),
            0x08 if page.is_some() => return page.map(|p| (p, data)),
            0xA0 => return None,
            _ => {}
        }
        i += 1 + size;
    }
    None
}

/// The hidraw node for one product: the one whose report descriptor starts with the given usage page and usage, when
/// the definition names them, or else the one on the given interface.
pub fn find_node(
    hidraw: &Path,
    pid: &str,
    interface: i64,
    usage_page: Option<i64>,
    usage: Option<i64>,
) -> Option<PathBuf> {
    let wanted = format!(":00001038:0000{}", pid.to_uppercase());
    for node in nodes(hidraw) {
        let Ok(uevent) = node.uevent() else { continue };
        if !uevent.to_uppercase().contains(&wanted) {
            continue;
        }
        if let Some(page) = usage_page {
            let Ok(descriptor) = node.report_descriptor() else { continue };
            let matches = top_usage(&descriptor).is_some_and(|(top_page, top_usage)| {
                i64::try_from(top_page) == Ok(page) && usage.is_none_or(|u| i64::try_from(top_usage) == Ok(u))
            });
            if matches {
                return Some(node.dev);
            }
            continue;
        }
        let Some(number) = std::fs::canonicalize(node.sys.join("device"))
            .ok()
            .and_then(|device| std::fs::read_to_string(device.parent()?.join("bInterfaceNumber")).ok())
            .and_then(|n| i64::from_str_radix(strip(&n), 16).ok())
        else {
            continue;
        };
        if number == interface {
            return Some(node.dev);
        }
    }
    None
}

/// One value from a status reply: a percentage, a yes or no, or null when its condition doesn't hold.
pub fn decode_field(spec: &Json, reply: &[u8]) -> Json {
    let at = |spec: &Json| spec.get("byte").and_then(Json::as_i64).and_then(|b| usize::try_from(b).ok());
    let Some(&raw) = at(spec).and_then(|b| reply.get(b)) else {
        return Json::Null;
    };
    let holds = |list: &Json, value: u8| list.as_list().is_some_and(|l| l.contains(&Json::Int(value.into())));
    if let Some(when) = spec.get("when").filter(|w| w.truthy()) {
        let met = at(when).and_then(|b| reply.get(b)).is_some_and(|v| when.get("is").is_some_and(|is| holds(is, *v)));
        if !met {
            return Json::Null;
        }
    }
    if let Some(is) = spec.get("is") {
        return Json::Bool(holds(is, raw));
    }
    if let Some(not) = spec.get("not") {
        return Json::Bool(!holds(not, raw));
    }
    if let Some(map) = spec.get("map").and_then(Json::as_list) {
        if let Some(zero) = spec.get("zero").filter(|_| raw == 0) {
            return zero.clone();
        }
        let (low, high) = (map[0].as_f64().unwrap_or_default(), map[1].as_f64().unwrap_or_default());
        let percent = ((f64::from(raw) - low) * 100.0 / (high - low)).round_ties_even();
        return Json::Int(percent.clamp(0.0, 100.0) as i64);
    }
    Json::Int(raw.into())
}

/// A battery reply: `{"percent": n}`, with `"charging"` when the definition says where that is. None when the reply is
/// too short to hold it.
pub fn decode_battery(spec: &Json, reply: &[u8]) -> Option<Json> {
    let number = |spec: &Json, key: &str, default: i64| spec.get(key).and_then(Json::as_i64).unwrap_or(default);
    let byte_at =
        |spec: &Json| usize::try_from(number(spec, "byte", 0)).ok().and_then(|b| reply.get(b)).map(|b| i64::from(*b));
    let level = spec.get("level")?;
    let raw = byte_at(level)? & number(level, "mask", 0xFF);
    let percent = (raw + number(level, "plus", 0)) * number(level, "times", 1);
    let mut out = Json::obj([("percent", Json::Int(percent.clamp(0, 100)))]);
    if let Some(charging) = spec.get("charging").filter(|c| c.truthy()) {
        out.insert("charging", Json::Bool(byte_at(charging)? & number(charging, "mask", 0xFF) != 0));
    }
    Some(out)
}

/// One device, opened for a few commands.
pub struct Gear<'a, T: Transport> {
    device: T,
    pid: String,
    family: &'a Json,
    pub name: String,
    remembered: PathBuf,
    pause: fn(Duration),
}

fn lost(e: &io::Error) -> Error {
    Error::Lost(e.to_string())
}

impl<'a, T: Transport> Gear<'a, T> {
    /// Finds the product's control interface and opens it with `open`.
    pub fn open(
        pid: &str,
        covered: Covered<'a>,
        system: &System,
        open: impl FnOnce(&Path) -> Result<T, OpenError>,
        pause: fn(Duration),
    ) -> Result<Gear<'a, T>, Error> {
        let name = covered.name();
        let number = |key: &str| covered.product.get(key).and_then(Json::as_i64);
        let node =
            find_node(&system.hidraw, pid, number("interface").unwrap_or(-1), number("usage_page"), number("usage"))
                .ok_or_else(|| {
                    Error::Message(format!("The {name} isn't plugged in, or its control interface isn't there."))
                })?;
        let device = open(&node).map_err(|e| match e {
            OpenError::Permission(node) => Error::Message(format!(
                "No permission for {}. Run devices/install.sh to add the udev rule.",
                node.display()
            )),
            OpenError::Busy(node) => Error::Message(format!("{} is in use by another program.", node.display())),
            OpenError::Other(node, e) => Error::Message(format!("Couldn't open {}: {e}", node.display())),
        })?;
        Ok(Gear::new(device, pid, covered, system, pause))
    }

    /// A device already open.
    pub fn new(device: T, pid: &str, covered: Covered<'a>, system: &System, pause: fn(Duration)) -> Gear<'a, T> {
        Gear {
            device,
            pid: pid.to_owned(),
            family: covered.family,
            name: covered.name(),
            remembered: system.remembered.clone(),
            pause,
        }
    }

    pub fn has_save(&self) -> bool {
        self.family.get("save").is_some_and(Json::truthy)
    }

    /// Sends one report. Families marked raw list the exact bytes, report ID first, padded to their packet size;
    /// the rest get report 0 put in front. Anything the device sent unasked is read away first.
    fn send(&mut self, spec: &Json, data: &[u8]) -> Result<(), Error> {
        let report = if self.family.get("raw").is_some_and(Json::truthy) {
            let packet = self.family.get("packet").and_then(Json::as_i64).unwrap_or(0);
            let mut report = data.to_vec();
            report.resize(report.len().max(usize::try_from(packet).unwrap_or(0)), 0);
            report
        } else {
            [&[0][..], data].concat()
        };
        while self.device.read(64, Duration::ZERO).map_err(|e| lost(&e))?.is_some() {}
        let feature = spec.get("report").and_then(Json::as_str) == Some("feature")
            || self.family.get("feature").is_some_and(Json::truthy);
        if feature { self.device.set_feature(&report) } else { self.device.write(&report) }.map_err(|e| lost(&e))?;
        (self.pause)(COMMAND_GAP);
        Ok(())
    }

    fn reply(&mut self, length: i64) -> Result<Vec<u8>, Error> {
        let length = usize::try_from(length).unwrap_or(0).max(64);
        match self.device.read(length, REPLY_TIMEOUT).map_err(|e| lost(&e))? {
            Some(reply) => Ok(reply),
            None => {
                Err(Error::Message(format!("The {} didn't answer. If it's wireless, wake it and retry.", self.name)))
            }
        }
    }

    fn too_short(&self) -> Error {
        Error::Message(format!("The {}'s answer was too short to read.", self.name))
    }

    /// Sends a setting, remembers it, and returns its first report.
    pub fn set(&mut self, name: &str, value: Value<'_>) -> Result<Vec<u8>, Error> {
        let sent = self.apply(name, value)?;
        remember(&self.remembered, &self.pid, name, value)
            .map_err(|e| Error::Message(format!("Sent, but couldn't keep it in {}: {e}", self.remembered.display())))?;
        Ok(sent)
    }

    /// Sends a setting without remembering it, and returns its first report.
    pub fn apply(&mut self, name: &str, value: Value<'_>) -> Result<Vec<u8>, Error> {
        let settings = self.family.get("settings").and_then(Json::as_obj).unwrap_or_default();
        let Some((_, spec)) = settings.iter().find(|(n, _)| n == name) else {
            let names: Vec<&str> = settings.iter().map(|(n, _)| n.as_str()).collect();
            return Err(Error::Refused(format!(
                "The {} has no setting {}. It has: {}.",
                self.name,
                py_repr(name),
                names.join(", ")
            )));
        };
        let reports = frames(spec, value)?;
        self.extras(spec, "before")?;
        for data in &reports {
            self.send(spec, data)?;
            if let Some(length) = spec.get("readback_length").and_then(Json::as_i64).filter(|n| *n != 0) {
                self.reply(length)?;
            }
        }
        self.extras(spec, "then")?;
        Ok(reports.into_iter().next().unwrap_or_default())
    }

    /// Fixed reports sent before or after a setting: a list of bytes sent the setting's way, or `{command, report,
    /// packet_length}` for one that goes another way, like an output report after a feature report.
    fn extras(&mut self, spec: &Json, key: &str) -> Result<(), Error> {
        for extra in spec.get(key).and_then(Json::as_list).unwrap_or_default() {
            if extra.as_obj().is_some() {
                let mut data = bytes(extra, "command");
                if let Some(length) = extra.get("packet_length").and_then(Json::as_i64).filter(|n| *n != 0) {
                    data.resize(data.len().max(usize::try_from(length).unwrap_or(0)), 0);
                }
                self.send(extra, &data)?;
            } else {
                let data: Vec<u8> =
                    extra.as_list().unwrap_or_default().iter().filter_map(Json::as_i64).map(|b| b as u8).collect();
                self.send(spec, &data)?;
            }
        }
        Ok(())
    }

    /// What the device reports about itself: battery, charging, whether a wireless one is connected, ChatMix.
    pub fn status(&mut self, product: &Json) -> Result<Json, Error> {
        let mut out = Json::Obj(Vec::new());
        for read in self.family.get("status").and_then(Json::as_list).unwrap_or_default() {
            self.send(read, &bytes(read, "command"))?;
            let reply = self.reply(read.get("length").and_then(Json::as_i64).unwrap_or(0))?;
            for (name, spec) in read.get("fields").and_then(Json::as_obj).unwrap_or_default() {
                let mut spec = spec.clone();
                if let Some(map) = product.get("battery_map").filter(|_| name == "battery") {
                    spec.insert("map", map.clone());
                }
                out.insert(name, decode_field(&spec, &reply));
            }
        }
        Ok(out)
    }

    pub fn battery(&mut self) -> Result<Json, Error> {
        let Some(spec) = self.family.get("battery").filter(|s| s.truthy()) else {
            return Ok(Json::Null);
        };
        self.send(spec, &bytes(spec, "command"))?;
        let reply = self.reply(spec.get("length").and_then(Json::as_i64).unwrap_or(0))?;
        decode_battery(spec, &reply).ok_or_else(|| self.too_short())
    }

    pub fn firmware(&mut self) -> Result<Json, Error> {
        let Some(spec) = self.family.get("firmware").filter(|s| s.truthy()) else {
            return Ok(Json::Null);
        };
        self.send(spec, &bytes(spec, "command"))?;
        let length = spec.get("length").and_then(Json::as_i64).unwrap_or(0);
        let reply = self.reply(length)?;
        let parts: Vec<String> = reply.iter().take(usize::try_from(length).unwrap_or(0)).map(u8::to_string).collect();
        Ok(Json::Str(parts.join(".")))
    }

    /// Keeps the current settings after the device loses power.
    pub fn save(&mut self) -> Result<(), Error> {
        let Some(spec) = self.family.get("save").filter(|s| s.truthy()) else {
            return Err(Error::Message(format!(
                "The {} keeps its settings without saving, or saving isn't known for it.",
                self.name
            )));
        };
        self.extras(spec, "before")?;
        let mut data = bytes(spec, "command");
        if let Some(slot) = spec.get("slot").filter(|s| s.truthy()) {
            // save over the config that's active now, which the device reports
            let number = |key: &str| slot.get(key).and_then(Json::as_i64).unwrap_or(0);
            self.send(slot, &bytes(slot, "command"))?;
            let reply = self.reply(number("length"))?;
            let current = usize::try_from(number("byte"))
                .ok()
                .and_then(|b| reply.get(b).copied())
                .ok_or_else(|| self.too_short())?;
            if !(number("first")..=number("last")).contains(&i64::from(current)) {
                return Err(Error::Message(format!(
                    "The {} reported config {current}, which isn't one it has. Nothing was saved.",
                    self.name
                )));
            }
            data.push(current);
        }
        if let Some(length) = spec.get("packet_length").and_then(Json::as_i64).filter(|n| *n != 0) {
            data.resize(data.len().max(usize::try_from(length).unwrap_or(0)), 0);
        }
        self.send(spec, &data)?;
        if let Some(length) = spec.get("readback_length").and_then(Json::as_i64).filter(|n| *n != 0) {
            self.reply(length)?;
        }
        self.extras(spec, "then")
    }
}

/// Everything set here, by product ID. Anything unreadable, or not an object, counts as nothing set yet.
pub fn remembered_all(path: &Path) -> Json {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| Json::parse(&text).ok())
        .filter(|data| data.as_obj().is_some())
        .unwrap_or(Json::Obj(Vec::new()))
}

/// The values last set here on one product, in the order they were first set.
pub fn remembered(path: &Path, pid: &str) -> Json {
    let all = remembered_all(path);
    if pid.is_empty() {
        return all;
    }
    all.get(pid).filter(|values| values.as_obj().is_some()).cloned().unwrap_or(Json::Obj(Vec::new()))
}

/// Adds one value to what's remembered, writing the file whole and then moving it into place.
pub fn remember(path: &Path, pid: &str, name: &str, value: Value<'_>) -> io::Result<()> {
    let mut data = remembered_all(path);
    let mut values = data.get(pid).filter(|v| v.as_obj().is_some()).cloned().unwrap_or(Json::Obj(Vec::new()));
    values.insert(name, value.map_or(Json::Null, Json::from));
    data.insert(pid, values);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    std::fs::write(&temporary, data.dumps_indented(1))?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::{decode_battery, decode_field, remember, remembered, top_usage};
    use steelmc_common::Json;

    #[test]
    fn top_usage_of_a_descriptor() {
        assert_eq!(top_usage(&[0x06, 0xC0, 0xFF, 0x09, 0x01, 0xA1, 0x01]), Some((0xFFC0, 1)));
        assert_eq!(top_usage(&[0x05, 0x01, 0x09, 0x06, 0xA1, 0x01]), Some((1, 6)));
        assert_eq!(top_usage(&[0xA1, 0x01]), None);
        assert_eq!(top_usage(&[0x06, 0xC0]), None, "cut short");
    }

    #[test]
    fn short_replies_are_not_read_past() {
        let spec = Json::parse(r#"{"byte": 5, "when": {"byte": 9, "is": [1]}}"#).unwrap();
        assert_eq!(decode_field(&spec, &[0; 6]), Json::Null, "the condition's byte isn't there");
        let battery = Json::parse(r#"{"level": {"byte": 3}, "charging": {"byte": 1}}"#).unwrap();
        assert_eq!(decode_battery(&battery, &[0; 3]), None);
        assert_eq!(decode_battery(&battery, &[0, 1, 0, 50]).unwrap().dumps(), r#"{"percent": 50, "charging": true}"#);
    }

    #[test]
    fn remembering_starts_over_from_a_file_that_is_not_an_object() {
        let dir = std::env::temp_dir().join(format!("steelmc-devices-remember-{}", std::process::id()));
        let path = dir.join("steelmc/devices.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"1824": "fast", "1838": {"dpi": "800"}}"#).unwrap();
        assert_eq!(remembered(&path, "1824"), Json::Obj(Vec::new()));
        remember(&path, "1824", "polling_rate", Some("500")).unwrap();
        remember(&path, "1824", "reset", None).unwrap();
        let want = "{\n \"1824\": {\n  \"polling_rate\": \"500\",\n  \"reset\": null\n },\n \"1838\": {\n  \"dpi\": \"800\"\n }\n}";
        assert_eq!(std::fs::read_to_string(&path).unwrap(), want);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
