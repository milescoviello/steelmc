//! Only the allowlisted commands in [`crate::commands`] are ever sent, and only to firmware 4.16.8.

use crate::bindings::Record;
use crate::commands::{self, DEEP_OFF, RAPID_TAP_MODES, RAPID_TAP_PAIRS, SAVE};
use crate::curve::{AT_REST_MM, actuation_level, curve_mm};
use crate::keys::{self, Keys, SENSORS, bind_hid, bind_key, key_name, key_names, led_hid, sensor, sensor_by_hid};
use crate::{Check, Error, Link};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};
use steelmc_common::{float_repr, py_round};

pub const VENDOR: u16 = 0x1038;
/// bcdDevice of firmware 4.16.8, the only version these commands were read from.
pub const FIRMWARE: &str = "0416";
/// Calibration the firmware leaves on channels with no switch fitted.
const NO_MAGNET: (u16, u16) = (2900, 928);
pub const BANK_SIZE: usize = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
    Tested,
    PartlyTested,
    /// Runs the same firmware code as the Gen 3 for every command here, but nobody has changed one yet.
    Experimental,
    ReadOnly,
}

impl Changes {
    pub fn as_str(self) -> &'static str {
        match self {
            Changes::Tested => "tested",
            Changes::PartlyTested => "partly tested",
            Changes::Experimental => "experimental",
            Changes::ReadOnly => "read-only",
        }
    }

    pub fn untried(self, command: u8) -> bool {
        match self {
            Changes::PartlyTested => !SEEN_WORKING.contains(&command),
            Changes::Experimental => true,
            Changes::Tested | Changes::ReadOnly => false,
        }
    }
}

/// From the report in #130.
const SEEN_WORKING: [u8; 14] = [0x3A, 0x3B, 0x31, 0x32, 0x33, 0x34, 0x1A, 0x1B, 0x63, 0x64, 0x4D, 0x35, 0x36, SAVE];

pub const MODELS: [(&str, &str, Changes); 3] = [
    ("1640", "Apex Pro Gen 3", Changes::Tested),
    ("1610", "Apex Pro", Changes::PartlyTested),
    ("1614", "Apex Pro TKL", Changes::Experimental),
];
pub const BOOTLOADERS: [&str; 3] = ["1641", "1611", "1615"];

pub fn experimental_note(model: &str, changes: Changes) -> String {
    let (what, them) = if changes == Changes::PartlyTested {
        (
            format!(
                "Nearly every setting works on the {model}, an owner reports. Moving the SteelSeries layer to another key, \
                 its glow colour, and how long protection lasts are experimental."
            ),
            "them",
        )
    } else {
        (format!("Changing settings on the {model} is experimental."), "it")
    };
    format!(
        "{what} Its firmware runs the same code as the Apex Pro Gen 3's for this, but nobody has tried {them} on a real \
         one yet. A change that isn't saved goes away when you unplug the keyboard. Please report whether it worked."
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub press: f64,
    pub release: f64,
    pub press_raw: u8,
    pub release_raw: u8,
}

impl Point {
    fn from_raw(press: u8, release: u8) -> Point {
        Point {
            press: py_round(curve_mm(f64::from(press)), 2),
            release: py_round(curve_mm(f64::from(release)), 2),
            press_raw: press,
            release_raw: release,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub a: String,
    pub b: String,
    pub mode: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Protection {
    pub on: bool,
    pub deeper_mm: f64,
}

pub type PerKey<T> = Vec<(&'static str, T)>;

fn put<T>(map: &mut PerKey<T>, key: &'static str, value: T) {
    match map.iter_mut().find(|(k, _)| *k == key) {
        Some(entry) => entry.1 = value,
        None => map.push((key, value)),
    }
}

fn hid_of(name: &str) -> u8 {
    sensor(name).expect("key_names only gives keys with sensors").hid
}

pub fn check_firmware(firmware: &str) -> Result<(), Error> {
    if firmware == FIRMWARE {
        return Ok(());
    }
    Err(Error::Apex(format!(
        "Refusing to run: this keyboard's firmware is {firmware}, and the commands here were only checked on {FIRMWARE} \
         (4.16.8). On other firmware they could do something else."
    )))
}

pub struct Keyboard<L: Link> {
    link: L,
    pub node: String,
    pub firmware: String,
    pub product: String,
    pub model: String,
    pub changes: Changes,
    calibration: BTreeMap<&'static str, (u16, u16)>,
    pub keys: Vec<&'static str>,
    rate: Option<f64>,
    shown: BTreeMap<u8, [u8; 3]>,
}

impl<L: Link> Keyboard<L> {
    /// The firmware has been checked by whoever opened `link`.
    pub fn new(link: L, node: &str, firmware: &str, product: &str) -> Result<Keyboard<L>, Error> {
        let (model, changes) = MODELS
            .iter()
            .find(|(p, _, _)| *p == product)
            .map_or_else(|| (format!("keyboard {product}"), Changes::ReadOnly), |(_, m, c)| ((*m).to_owned(), *c));
        let mut keyboard = Keyboard {
            link,
            node: node.to_owned(),
            firmware: firmware.to_owned(),
            product: product.to_owned(),
            model,
            changes,
            calibration: BTreeMap::new(),
            keys: Vec::new(),
            rate: None,
            shown: BTreeMap::new(),
        };
        keyboard.load_calibration()?;
        Ok(keyboard)
    }

    pub fn boxed(self) -> Keyboard<Box<dyn Link>>
    where
        L: 'static,
    {
        Keyboard {
            link: Box::new(self.link),
            node: self.node,
            firmware: self.firmware,
            product: self.product,
            model: self.model,
            changes: self.changes,
            calibration: self.calibration,
            keys: self.keys,
            rate: self.rate,
            shown: self.shown,
        }
    }

    pub fn calibration(&self) -> &BTreeMap<&'static str, (u16, u16)> {
        &self.calibration
    }

    pub fn writable(&self) -> bool {
        self.changes != Changes::ReadOnly
    }

    fn load_calibration(&mut self) -> Result<(), Error> {
        let names: Vec<&'static str> = SENSORS.iter().map(|s| s.name).collect();
        for (name, value) in self.per_key(0xDA, 5, 5, &names)? {
            let top = u16::from_le_bytes([value[0], value[1]]);
            let rest = u16::from_le_bytes([value[2], value[3]]);
            if (top, rest) != NO_MAGNET && top > rest && rest > 0 {
                self.calibration.insert(name, (top, rest));
            }
        }
        self.keys = SENSORS.iter().map(|s| s.name).filter(|n| self.calibration.contains_key(n)).collect();
        Ok(())
    }

    fn ask(&mut self, payload: &[u8], valid: Check) -> Result<Vec<u8>, Error> {
        if !payload.first().is_some_and(|&c| commands::is_read(c)) {
            return Err(Error::Invalid(format!(
                "refused to send [{}]: not a known read command",
                payload.first().map_or_else(String::new, u8::to_string)
            )));
        }
        self.link.ask(payload, valid)
    }

    pub fn write_command(&mut self, payload: &[u8]) -> Result<(), Error> {
        if !payload.first().is_some_and(|&c| commands::is_write(c)) {
            return Err(Error::Invalid(format!(
                "refused to send [{}]: not a known write command",
                payload.first().map_or_else(String::new, u8::to_string)
            )));
        }
        if !self.writable() {
            return Err(Error::Apex(format!(
                "Changing settings isn't on the {} yet. Reading key depth and everything built on it works.",
                self.model
            )));
        }
        if self.changes.untried(payload[0]) {
            self.link.experimental(&experimental_note(&self.model, self.changes));
        }
        commands::check_write(payload)?;
        self.link.write(payload)
    }

    fn per_key(
        &mut self,
        command: u8,
        request_stride: usize,
        reply_stride: usize,
        names: &[&'static str],
    ) -> Result<Vec<(&'static str, Vec<u8>)>, Error> {
        let mut out = Vec::new();
        for part in names.chunks(12) {
            let hids: Vec<u8> = part.iter().map(|n| hid_of(n)).collect();
            let mut request = vec![command, part.len() as u8];
            for &hid in &hids {
                request.push(hid);
                request.extend(std::iter::repeat_n(0, request_stride - 1));
            }
            let valid = |r: &[u8]| {
                r.len() >= hids.len() * reply_stride && hids.iter().enumerate().all(|(i, &h)| r[i * reply_stride] == h)
            };
            let reply = self.ask(&request, Some(&valid))?;
            for (i, name) in part.iter().enumerate() {
                out.push((*name, reply[i * reply_stride + 1..(i + 1) * reply_stride].to_vec()));
            }
        }
        Ok(out)
    }

    fn names_or_all(&self, keys: &Keys) -> Result<Vec<&'static str>, Error> {
        Ok(key_names(keys)?.filter(|names| !names.is_empty()).unwrap_or_else(|| self.keys.clone()))
    }

    fn names_to_change(&self, keys: &Keys) -> Result<Vec<&'static str>, Error> {
        Ok(key_names(keys)?.unwrap_or_else(|| self.keys.clone()))
    }

    fn bank(&mut self, bank: u8) -> Result<[u16; BANK_SIZE], Error> {
        Ok(bank_values(&self.ask(&[0xD7, bank], Some(&valid_bank))?))
    }

    pub fn stream_at(&mut self, hz: f64) {
        self.rate = Some(hz);
    }

    pub fn raw(&mut self, keys: &Keys) -> Result<PerKey<u16>, Error> {
        let names = self.names_or_all(keys)?;
        let missing: Vec<&str> = names.iter().filter(|n| !self.calibration.contains_key(*n)).copied().collect();
        if !missing.is_empty() {
            return Err(Error::Invalid(format!("no sensor fitted on this keyboard for: {}", missing.join(" "))));
        }
        let channels: BTreeMap<usize, &'static str> =
            names.iter().map(|n| (usize::from(sensor(n).expect("fitted").channel), *n)).collect();
        let banks: BTreeSet<usize> = channels.keys().map(|c| c / BANK_SIZE).collect();
        let numbers: Vec<u8> = banks.iter().map(|&b| b as u8 + 1).collect();
        let shared = match self.rate {
            Some(hz) => self.link.frame(&numbers, hz)?,
            None => None,
        };
        let mut out = Vec::new();
        for (n, bank) in banks.into_iter().enumerate() {
            let values = match shared.as_ref().map(|replies| &replies[n]).filter(|reply| valid_bank(reply)) {
                Some(reply) => bank_values(reply),
                None => self.bank(bank as u8 + 1)?,
            };
            for (i, value) in values.into_iter().enumerate() {
                if let Some(name) = channels.get(&(bank * BANK_SIZE + i)) {
                    out.push((*name, value));
                }
            }
        }
        Ok(out)
    }

    pub fn read(&mut self, keys: &Keys) -> Result<PerKey<f64>, Error> {
        let raw = self.raw(keys)?;
        Ok(raw
            .into_iter()
            .map(|(name, value)| {
                let (top, rest) = self.calibration[name];
                let mm = curve_mm(255.0 * (f64::from(value) - f64::from(rest)) / (f64::from(top) - f64::from(rest)));
                (name, if mm >= AT_REST_MM { mm } else { 0.0 })
            })
            .collect())
    }

    pub fn channels(&mut self) -> Result<Vec<(usize, u16)>, Error> {
        let mut out = Vec::new();
        for bank in 0..5 {
            for (i, value) in self.bank(bank as u8 + 1)?.into_iter().enumerate() {
                out.push((bank * BANK_SIZE + i, value));
            }
        }
        Ok(out)
    }

    pub fn actuation(&mut self, keys: &Keys) -> Result<PerKey<(Point, u8)>, Error> {
        let names = self.names_or_all(keys)?;
        let mut out: PerKey<(Point, u8)> = Vec::new();
        for (name, value) in self.per_key(0xB1, 3, 3, &names)? {
            put(&mut out, name, (Point::from_raw(value[0], value[1]), 0));
        }
        for (name, value) in self.per_key(0xB2, 2, 2, &names)? {
            if let Some(entry) = out.iter_mut().find(|(k, _)| *k == name) {
                entry.1.1 = value[0];
            }
        }
        Ok(out)
    }

    pub fn actuation_icon(&mut self) -> Result<bool, Error> {
        Ok(self.ask(&[0x9E], None)?[0] != 0)
    }

    pub fn set_actuation(&mut self, keys: &Keys, mm: f64) -> Result<f64, Error> {
        let (level, press, release) = actuation_level(mm)?;
        self.set_actuation_points(keys, press, release)?;
        Ok(level)
    }

    pub fn set_actuation_points(&mut self, keys: &Keys, press: u8, release: u8) -> Result<(), Error> {
        let names: Vec<&str> = self.names_to_change(keys)?.into_iter().filter(|n| *n != "LGUI").collect();
        for part in names.chunks(20) {
            let mut payload = vec![0x31, part.len() as u8];
            payload.extend(part.iter().flat_map(|n| [hid_of(n), press, release]));
            self.write_command(&payload)?;
        }
        Ok(())
    }

    pub fn set_mode(&mut self, keys: &Keys, mode: u8) -> Result<(), Error> {
        self.set_byte(0x32, keys, mode)
    }

    pub fn rapid_distance(&mut self, keys: &Keys) -> Result<PerKey<f64>, Error> {
        let names = self.names_or_all(keys)?;
        Ok(self.per_key(0xB4, 2, 2, &names)?.into_iter().map(|(n, v)| (n, f64::from(v[0]) / 10.0)).collect())
    }

    pub fn set_rapid_distance(&mut self, keys: &Keys, mm: f64) -> Result<f64, Error> {
        self.set_tenths(0x34, keys, mm, "the rapid trigger distance")
    }

    fn set_tenths(&mut self, command: u8, keys: &Keys, mm: f64, what: &str) -> Result<f64, Error> {
        let tenths = (mm * 10.0).round_ties_even();
        if !(1.0..=40.0).contains(&tenths) {
            return Err(Error::Invalid(format!("{what} must be from 0.1 to 4.0 mm, not {}", float_repr(mm))));
        }
        self.set_byte(command, keys, tenths as u8)?;
        Ok(tenths / 10.0)
    }

    fn set_byte(&mut self, command: u8, keys: &Keys, value: u8) -> Result<(), Error> {
        let names = self.names_to_change(keys)?;
        for part in names.chunks(30) {
            let mut payload = vec![command, part.len() as u8];
            payload.extend(part.iter().flat_map(|n| [hid_of(n), value]));
            self.write_command(&payload)?;
        }
        Ok(())
    }

    pub fn protection(&mut self, keys: &Keys) -> Result<PerKey<Protection>, Error> {
        let names = self.names_or_all(keys)?;
        let on = self.per_key(0xB5, 2, 2, &names)?;
        let deeper = self.per_key(0xB6, 2, 2, &names)?;
        let both = |(on, deeper): (Vec<u8>, Vec<u8>)| Protection {
            on: on[0] == 1,
            deeper_mm: f64::from(i8::from_le_bytes([deeper[0]])) / 10.0,
        };
        Ok(on.into_iter().zip(deeper).map(|((n, on), (_, deeper))| (n, both((on, deeper)))).collect())
    }

    pub fn protection_ms(&mut self) -> Result<u32, Error> {
        let reply = self.ask(&[0xB7], Some(&|r: &[u8]| r.len() >= 5 && r[4..].iter().all(|&b| b == 0)))?;
        Ok(u32::from_le_bytes([reply[0], reply[1], reply[2], reply[3]]))
    }

    pub fn set_protection(&mut self, keys: &Keys, on: bool) -> Result<(), Error> {
        self.set_byte(0x35, keys, on.into())
    }

    pub fn set_protection_depth(&mut self, keys: &Keys, mm: f64) -> Result<f64, Error> {
        self.set_tenths(0x36, keys, mm, "how much deeper a protected key has to go")
    }

    pub fn set_protection_ms(&mut self, ms: u32) -> Result<(), Error> {
        let [a, b, c, d] = ms.to_le_bytes();
        self.write_command(&[0x37, a, b, c, d])
    }

    pub fn rapid_tap(&mut self) -> Result<(bool, Vec<Pair>), Error> {
        let on =
            self.ask(&[0x9A], Some(&|r: &[u8]| r.len() >= 2 && r[0] <= 1 && r[1..].iter().all(|&b| b == 0)))?[0] == 1;
        let pairs = RAPID_TAP_PAIRS as u8;
        let valid = |r: &[u8]| r.len() >= 3 + 6 * RAPID_TAP_PAIRS && r[0] == 0x9B && r[2] == pairs && r[3] == 0;
        let reply = self.ask(&[0x9B, pairs, 0], Some(&valid))?;
        let name = |hid: u8| sensor_by_hid(hid).map_or_else(|| format!("{hid:#04x}"), |s| s.name.to_owned());
        let mode = |m: u8| {
            RAPID_TAP_MODES.iter().find(|(_, v)| *v == m).map_or_else(|| m.to_string(), |(n, _)| (*n).to_owned())
        };
        let found = (0..RAPID_TAP_PAIRS)
            .map(|i| (reply[4 + 6 * i], reply[5 + 6 * i], reply[6 + 6 * i] & 0x7F))
            .filter(|&(a, b, _)| a != 0 && b != 0)
            .map(|(a, b, m)| Pair { a: name(a), b: name(b), mode: mode(m) })
            .collect();
        Ok((on, found))
    }

    pub fn set_rapid_tap(&mut self, on: Option<bool>, pairs: Option<&[Pair]>) -> Result<(), Error> {
        if let Some(pairs) = pairs {
            if pairs.len() > RAPID_TAP_PAIRS {
                return Err(Error::Invalid(format!("rapid tap takes up to {RAPID_TAP_PAIRS} pairs")));
            }
            let mut payload = vec![0x1B, RAPID_TAP_PAIRS as u8];
            for slot in 0..RAPID_TAP_PAIRS {
                let record = match pairs.get(slot) {
                    Some(pair) => {
                        let (a, b) = (key_name(&pair.a)?, key_name(&pair.b)?);
                        if a == b {
                            return Err(Error::Invalid(format!(
                                "a rapid tap pair needs two different keys, not {a} twice"
                            )));
                        }
                        let mode = RAPID_TAP_MODES.iter().find(|(n, _)| *n == pair.mode).ok_or_else(|| {
                            Error::Invalid(format!(
                                "the rapid tap mode is one of last, first, second, neither, not {}",
                                pair.mode
                            ))
                        })?;
                        [slot as u8, hid_of(a), hid_of(b), mode.1]
                    }
                    None => [slot as u8, 0, 0, 0], // an empty slot: the firmware skips a pair with no keys
                };
                payload.extend(record);
                if slot < RAPID_TAP_PAIRS - 1 {
                    payload.extend([0, 0]);
                }
            }
            self.write_command(&payload)?;
        }
        if let Some(on) = on {
            self.write_command(&[0x1A, u8::from(on)])?;
        }
        Ok(())
    }

    pub fn deep_actuation(&mut self, keys: &Keys) -> Result<PerKey<Option<Point>>, Error> {
        let names = self.names_or_all(keys)?;
        let mut out = Vec::new();
        for part in names.chunks(20) {
            let hids: Vec<u8> = part.iter().map(|n| hid_of(n)).collect();
            let mut request = vec![0xB3, 2, part.len() as u8];
            request.extend(hids.iter().flat_map(|&h| [h, 0, 0]));
            let valid = |r: &[u8]| r.len() >= 3 * hids.len() && hids.iter().enumerate().all(|(i, &h)| r[3 * i] == h);
            let reply = self.ask(&request, Some(&valid))?;
            for (i, name) in part.iter().enumerate() {
                let (press, release) = (reply[3 * i + 1], reply[3 * i + 2]);
                put(&mut out, name, (press < DEEP_OFF).then(|| Point::from_raw(press, release)));
            }
        }
        Ok(out)
    }

    /// The keyboard ignores a point shallower than the key's first one, and LGUI can't have one.
    pub fn set_deep_actuation(&mut self, keys: &Keys, mm: Option<f64>) -> Result<(), Error> {
        let (press, release) = match mm {
            None => (DEEP_OFF, DEEP_OFF),
            Some(mm) => {
                let (_, press, release) = actuation_level(mm)?;
                (press, release)
            }
        };
        let names: Vec<&str> = self.names_to_change(keys)?.into_iter().filter(|n| *n != "LGUI").collect();
        for part in names.chunks(20) {
            let mut payload = vec![0x33, 2, part.len() as u8];
            payload.extend(part.iter().flat_map(|n| [hid_of(n), press, release]));
            self.write_command(&payload)?;
        }
        Ok(())
    }

    pub fn active_slot(&mut self) -> Result<u8, Error> {
        Ok(self.ask(&[0xE2], None)?[0])
    }

    /// The firmware doesn't check the slot, so it's checked here.
    pub fn save_to_keyboard(&mut self, slot: i64) -> Result<(), Error> {
        let slot = u8::try_from(slot)
            .ok()
            .filter(|s| (1..=5).contains(s))
            .ok_or_else(|| Error::Invalid(format!("config slot must be 1 to 5, not {slot}")))?;
        self.write_command(&[SAVE, slot])?;
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            match self.ask(&[0xE2], None) {
                Ok(_) => return Ok(()),
                Err(Error::Disconnected(_)) if Instant::now() <= deadline => {} // busy while it writes
                Err(e) => return Err(e),
            }
        }
    }

    pub fn bindings(&mut self, layer: i64, keys: Option<&[String]>) -> Result<PerKey<Record>, Error> {
        let layer = u8::try_from(layer)
            .ok()
            .filter(|l| *l <= 2)
            .ok_or_else(|| Error::Invalid(format!("layer must be 0, 1 or 2, not {layer}")))?;
        let names: Vec<&'static str> = match keys {
            None => keys::bind_hids().filter(|(_, hid)| layer != 2 || keys::is_deep(*hid)).map(|(n, _)| n).collect(),
            Some(keys) => {
                let names = keys.iter().map(|k| bind_key(k)).collect::<Result<Vec<_>, _>>()?;
                if names.iter().any(|n| keys::WHEEL_DIRECTIONS.contains(n)) {
                    return Err(Error::Invalid("The wheel's bindings come from Keyboard.wheel().".to_owned()));
                }
                names
            }
        };
        if layer == 2 {
            // The firmware's read goes out of step after a key without a sensor, so never ask about one on this layer.
            let flat: Vec<&str> = names.iter().filter(|n| !keys::is_deep(bind_hid(n).unwrap_or(0))).copied().collect();
            if !flat.is_empty() {
                return Err(Error::Invalid(format!("No sensor, so no deeper press: {}", flat.join(" "))));
            }
        }
        let mut out = Vec::new();
        for part in names.chunks(10) {
            let hids: Vec<u8> = part.iter().map(|n| bind_hid(n).expect("bindable")).collect();
            let mut request = vec![0xE3, layer, part.len() as u8];
            request.extend(hids.iter().flat_map(|&h| [h, 0, 0, 0, 0, 0]));
            let valid = |r: &[u8]| r.len() >= 6 * hids.len() && hids.iter().enumerate().all(|(i, &h)| r[6 * i] == h);
            let reply = self.ask(&request, Some(&valid))?;
            for (i, name) in part.iter().enumerate() {
                put(&mut out, name, reply[6 * i + 1..6 * i + 6].try_into().expect("five bytes"));
            }
        }
        Ok(out)
    }

    /// A key that does something on the SteelSeries layer lights up while it's on, as the keyboard's own ones do.
    pub fn set_bindings(&mut self, layer: u8, changes: &[(String, Record)]) -> Result<(), Error> {
        let items: Vec<(u8, Record)> = changes
            .iter()
            .map(|(name, record)| {
                let name = bind_key(name)?;
                let hid = bind_hid(name).ok_or_else(|| Error::Invalid(format!("{name} is set with set_wheel")))?;
                Ok((hid, *record))
            })
            .collect::<Result<_, Error>>()?;
        for part in items.chunks(10) {
            let mut payload = vec![0x63, layer, part.len() as u8];
            payload.extend(part.iter().flat_map(|(hid, record)| std::iter::once(*hid).chain(*record)));
            self.write_command(&payload)?;
        }
        if layer == 1 {
            let mut lights = self.layer_lights()?;
            for (hid, record) in &items {
                if record[0] == 0 {
                    lights.remove(hid);
                } else {
                    lights.insert(*hid);
                }
            }
            self.set_layer_lights(&lights)?;
        }
        Ok(())
    }

    pub fn layer_lights(&mut self) -> Result<BTreeSet<u8>, Error> {
        let reply = self.ask(&[0xCD], Some(&|r: &[u8]| r.len() >= 32))?;
        Ok((0..=255u8).filter(|&hid| reply[usize::from(hid / 8)] >> (hid % 8) & 1 == 1).collect())
    }

    pub fn layer_light_color(&mut self) -> Result<[u8; 3], Error> {
        let reply = self.ask(&[0xCE], Some(&|r: &[u8]| r.len() >= 3))?;
        Ok([reply[0], reply[1], reply[2]])
    }

    pub fn set_layer_light_color(&mut self, rgb: [u8; 3]) -> Result<(), Error> {
        self.write_command(&[0x4E, rgb[0], rgb[1], rgb[2]])
    }

    pub fn set_layer_lights(&mut self, hids: &BTreeSet<u8>) -> Result<(), Error> {
        let mut payload = vec![0x4D];
        payload.extend(
            (0..32).map(|byte| (0..8).fold(0u8, |m, bit| m | u8::from(hids.contains(&(byte * 8 + bit))) << bit)),
        );
        self.write_command(&payload)
    }

    pub fn wheel(&mut self, layer: i64) -> Result<(Record, Record), Error> {
        let layer = u8::try_from(layer)
            .ok()
            .filter(|l| *l <= 1)
            .ok_or_else(|| Error::Invalid(format!("the wheel has layer 0 or 1, not {layer}")))?;
        let reply = self.ask(&[0xE4, layer], Some(&|r: &[u8]| r.len() >= 10))?;
        Ok((reply[..5].try_into().expect("five"), reply[5..10].try_into().expect("five")))
    }

    pub fn set_wheel(&mut self, layer: u8, up: Record, down: Record) -> Result<(), Error> {
        let mut payload = vec![0x64, layer];
        payload.extend(up.iter().chain(&down));
        self.write_command(&payload)
    }

    pub fn layer_key(&mut self) -> Result<u8, Error> {
        Ok(self.ask(&[0xE0], None)?[0])
    }

    pub fn set_layer_key(&mut self, key: &str) -> Result<(), Error> {
        let name = bind_key(key)?;
        let hid =
            bind_hid(name).ok_or_else(|| Error::Invalid(format!("{name} can't turn on the SteelSeries layer")))?;
        self.write_command(&[0x60, hid])
    }

    fn send_colors(&mut self, items: &[[u8; 4]]) -> Result<(), Error> {
        for part in items.chunks(15) {
            let mut payload = vec![0x3A, part.len() as u8];
            payload.extend(part.iter().flatten());
            self.send_light(&payload)?;
            self.shown.extend(part.iter().map(|[hid, r, g, b]| (*hid, [*r, *g, *b])));
        }
        Ok(())
    }

    pub fn shown_colors(&self) -> &BTreeMap<u8, [u8; 3]> {
        &self.shown
    }

    fn send_light(&mut self, payload: &[u8]) -> Result<(), Error> {
        if !commands::is_light(payload[0]) {
            return Err(Error::Invalid(format!("refused to send [{}]: not a lighting command", payload[0])));
        }
        self.write_command(payload)
    }

    /// Only keys with a sensor tell whether they're there.
    pub fn has_key(&self, name: &str) -> bool {
        sensor(name).is_none() || self.calibration.contains_key(name)
    }

    pub fn set_colors(&mut self, colors: &[(String, [u8; 3])]) -> Result<(), Error> {
        let items =
            colors.iter().map(|(key, [r, g, b])| Ok([led_hid(key)?, *r, *g, *b])).collect::<Result<Vec<_>, Error>>()?;
        self.send_colors(&items)
    }

    pub fn set_hid_colors(&mut self, colors: &[(u8, [u8; 3])]) -> Result<(), Error> {
        if let Some((hid, _)) = colors.iter().find(|(hid, _)| !keys::LED_HIDS.contains(hid)) {
            return Err(Error::Invalid(format!("The keyboard has no LED for HID usage {hid:#04x}.")));
        }
        let items: Vec<[u8; 4]> = colors.iter().map(|(hid, [r, g, b])| [*hid, *r, *g, *b]).collect();
        self.send_colors(&items)
    }

    pub fn set_all_colors(&mut self, r: u8, g: u8, b: u8) -> Result<(), Error> {
        let items: Vec<[u8; 4]> = keys::LED_HIDS.iter().map(|&hid| [hid, r, g, b]).collect();
        self.send_colors(&items)
    }

    pub fn clear_colors(&mut self) -> Result<(), Error> {
        self.send_light(&[0x3B])?;
        self.shown.clear();
        Ok(())
    }
}

/// D7 replies carry no ID. A stray report (menu use on the keyboard sends some) is mostly zeros; sensors never read 0.
fn bank_values(reply: &[u8]) -> [u16; BANK_SIZE] {
    std::array::from_fn(|i| u16::from_le_bytes([reply[28 + 2 * i], reply[29 + 2 * i]]))
}

pub(crate) fn valid_bank(reply: &[u8]) -> bool {
    reply.len() >= 56 && reply[..56].chunks(2).all(|v| (1..4096).contains(&u16::from_le_bytes([v[0], v[1]])))
}

impl<T: steelmc_hid::Transport + Send> crate::daemon::Device for Keyboard<crate::Direct<T>> {
    fn exchange_once(&mut self, payload: &[u8]) -> Result<Vec<u8>, Error> {
        self.link.exchange_once(payload)
    }

    fn write_command(&mut self, payload: &[u8]) -> Result<(), Error> {
        Keyboard::write_command(self, payload)
    }

    fn identity(&self) -> (&str, &str, &str) {
        (&self.node, &self.firmware, &self.product)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::{Lighting, Ripple};

    #[derive(Default)]
    struct Watched {
        notes: Vec<String>,
        sent: Vec<u8>,
    }

    impl Link for Watched {
        fn ask(&mut self, payload: &[u8], _valid: Check) -> Result<Vec<u8>, Error> {
            panic!("nothing here reads: {payload:02x?}")
        }
        fn write(&mut self, payload: &[u8]) -> Result<(), Error> {
            self.sent.push(payload[0]);
            Ok(())
        }
        fn experimental(&mut self, note: &str) {
            self.notes.push(note.to_owned());
        }
    }

    fn board<L: Link>(product: &str, link: L, keys: Vec<&'static str>) -> Keyboard<L> {
        let (_, model, changes) = MODELS.into_iter().find(|(p, ..)| *p == product).expect("a model");
        Keyboard {
            link,
            node: String::new(),
            firmware: FIRMWARE.to_owned(),
            product: product.to_owned(),
            model: model.to_owned(),
            changes,
            calibration: keys.iter().map(|key| (*key, (900, 3300))).collect(),
            keys,
            rate: None,
            shown: BTreeMap::new(),
        }
    }

    fn lit_by_a_press_of_z(without: &[&str]) -> BTreeSet<&'static str> {
        let keys = SENSORS.iter().map(|s| s.name).filter(|name| !without.contains(name)).collect();
        let mut kb = board::<Box<dyn Link>>("1640", Box::new(Watched::default()), keys);
        let mut ripple = Ripple::new([255, 0, 0], true, [0, 0, 0]);
        ripple.start(&mut kb).expect("started");
        let mut lit = BTreeSet::new();
        for frame in 0..24 {
            let mm = if frame == 0 { 0.0 } else { 3.0 };
            ripple.update(&mut kb, &[("Z", mm)], 1.0 + f64::from(frame) * 0.04).expect("drawn");
            lit.extend(kb.shown_colors().keys().filter_map(|hid| sensor_by_hid(*hid)).map(|s| s.name));
        }
        lit
    }

    #[test]
    fn a_ripple_lights_the_keys_the_board_has() {
        let extra = |lit: BTreeSet<&str>| ["#", "ISO\\", "\\"].map(|key| lit.contains(key));
        assert_eq!(extra(lit_by_a_press_of_z(&["#", "ISO\\"])), [false, false, true], "ANSI");
        assert_eq!(extra(lit_by_a_press_of_z(&["\\"])), [true, true, false], "ISO");
    }

    fn notes_after(product: &str, writes: &[&[u8]]) -> Vec<String> {
        let mut keyboard = board(product, Watched::default(), Vec::new());
        for write in writes {
            keyboard.write_command(write).expect("a write that passes its check");
        }
        assert_eq!(keyboard.link.sent, writes.iter().map(|w| w[0]).collect::<Vec<_>>());
        keyboard.link.notes
    }

    #[test]
    fn a_change_warns_only_where_nobody_has_seen_it_work() {
        let seen: [&[u8]; 14] = [
            &[0x3A, 1, 4, 255, 0, 0],
            &[0x3B],
            &[0x31, 1, 4, 34, 31],
            &[0x32, 1, 4, 2],
            &[0x34, 1, 4, 5],
            &[0x1A, 1],
            &[0x63, 0, 1, 0x39, 0x51, 0x29, 0, 0, 0],
            &[0x63, 1, 1, 0x39, 0x51, 0x29, 0, 0, 0],
            &[0x63, 2, 1, 0x04, 0x51, 0x29, 0, 0, 0],
            &[0x35, 1, 4, 1],
            &[0x36, 1, 4, 20],
            &[0x33, 2, 1, 4, 50, 46],
            &[0x64, 0, 0x61, 0xE9, 0, 0, 0, 0x61, 0xEA, 0, 0, 0],
            &[SAVE, 1],
        ];
        let unseen: [&[u8]; 3] = [&[0x60, 0x39], &[0x4E, 255, 32, 0], &[0x37, 0xF4, 1, 0, 0]];
        assert_eq!(notes_after("1640", &seen).len(), 0);
        assert_eq!(notes_after("1640", &unseen).len(), 0);
        assert_eq!(notes_after("1610", &seen).len(), 0);
        let notes = notes_after("1610", &unseen);
        assert_eq!(notes.len(), 3);
        assert!(notes[0].starts_with("Nearly every setting works on the Apex Pro, an owner reports."), "{notes:?}");
        let notes = notes_after("1614", &seen);
        assert_eq!(notes.len(), 14);
        assert!(notes[0].starts_with("Changing settings on the Apex Pro TKL is experimental."), "{notes:?}");
    }
}
