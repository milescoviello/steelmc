//! Every command this program can send, and the check each write passes before it reaches the keyboard. Each handler
//! was read in firmware 4.16.8. Anything else is refused, and there is no way to override that.

use crate::Error;
use crate::bindings::{check_record, default_binding, default_wheel};
use crate::keys::{bind_name, is_deep, sensor, sensor_by_hid};
use std::ops::RangeInclusive;

/// Each only copies memory into the reply: no flash, no reset, no settings changed.
pub const READS: [(u8, &str); 18] = [
    (0xD7, "14 raw + 14 filtered sensor values for one bank of keys"),
    (0xDA, "each key's calibrated bottom-out and rest values"),
    (0xB1, "each key's press and release actuation points"),
    (0xB2, "each key's mode byte"),
    (0x9E, "whether the OLED's ACTUATION ICON is on"),
    (0xE2, "which saved config is active"),
    (0xE0, "which key turns on the SteelSeries layer while it's held"),
    (0xE3, "what up to 10 keys do, on one layer"),
    (0xE4, "what the volume wheel does, on one layer"),
    (0xB3, "each key's press and release points, or with 2 first, where its deeper press starts"),
    (0xCD, "which keys light up while the SteelSeries layer is on"),
    (0xCE, "the colour those keys light up in"),
    (0xB4, "each key's rapid trigger distance"),
    (0x9A, "whether rapid tap is on"),
    (0x9B, "rapid tap's pairs of keys"),
    (0xB5, "whether each key has protection on"),
    (0xB6, "how much deeper each key has to go while it's protected"),
    (0xB7, "how long protection lasts after a neighbouring key fires"),
];
/// Colours go in the lighting chip's memory and nothing else, so a replug or 3B undoes them.
pub const LIGHTS: [(u8, &str); 2] =
    [(0x3A, "set the colour of up to 15 keys"), (0x3B, "go back to the keyboard's normal lighting")];
/// Each handler stores in memory and reaches no flash save. 31 and 33 ignore LGUI (hid 0xE3).
pub const SETTINGS: [(u8, &str); 9] = [
    (0x31, "set the press and release points of up to 20 keys"),
    (0x32, "set the mode byte of up to 30 keys"),
    (0x33, "with 2 first, set where the deeper press of up to 20 keys starts"),
    (0x34, "set the rapid trigger distance of up to 30 keys"),
    (0x1A, "turn rapid tap on or off"),
    (0x1B, "set rapid tap's pairs of keys"),
    (0x35, "turn protection on or off for up to 30 keys"),
    (0x36, "set how much deeper up to 30 keys have to go while they're protected"),
    (0x37, "set how long protection lasts after a neighbouring key fires"),
];
/// Each stores in memory and reaches no flash save.
pub const BINDS: [(u8, &str); 5] = [
    (0x63, "set what up to 10 keys do, on one layer"),
    (0x64, "set what the volume wheel does, on one layer"),
    (0x60, "choose which key turns on the SteelSeries layer while held"),
    (0x4D, "choose which keys light up while the SteelSeries layer is on"),
    (0x4E, "choose the colour they light up in"),
];
/// The one command that writes flash.
pub const SAVE: u8 = 0x09;

pub const DEEP_OFF: u8 = 255;
pub const RAPID_TRIGGER_MODE: u8 = 2;
pub const RAPID_TAP_PAIRS: usize = 10;
pub const PROTECTION_MAX_MS: u32 = 1000;
pub const RAPID_TAP_MODES: [(&str, u8); 4] = [("last", 0), ("first", 1), ("second", 2), ("neither", 3)];

fn listed(table: &[(u8, &str)], command: u8) -> bool {
    table.iter().any(|(c, _)| *c == command)
}

pub fn is_read(command: u8) -> bool {
    listed(&READS, command)
}

pub fn is_light(command: u8) -> bool {
    listed(&LIGHTS, command)
}

pub fn is_write(command: u8) -> bool {
    is_light(command) || listed(&SETTINGS, command) || listed(&BINDS, command) || command == SAVE
}

fn refuse(message: String) -> Error {
    Error::Invalid(message)
}

pub fn check_write(payload: &[u8]) -> Result<(), Error> {
    match payload.first() {
        Some(0x63) => check_bind(payload),
        Some(0x64) => check_wheel(payload),
        Some(0x60) => check_layer_key(payload),
        Some(0x4D) => check_layer_lights(payload),
        Some(0x4E) => check_layer_light_color(payload),
        Some(0x33) => check_deep_actuation(payload),
        Some(0x34) => check_rapid_distance(payload),
        Some(0x1A) => check_rapid_tap(payload),
        Some(0x1B) => check_rapid_tap_pairs(payload),
        Some(0x35) => check_protection(payload),
        Some(0x36) => check_protection_depth(payload),
        Some(0x37) => check_protection_time(payload),
        _ => Ok(()),
    }
}

/// The firmware writes the normal layer for any layer byte but 1 or 2.
fn check_bind(p: &[u8]) -> Result<(), Error> {
    if p.len() < 3 || p[1] > 2 {
        return Err(refuse("refused to send 63: the layer must be 0, 1 or 2".to_owned()));
    }
    let count = usize::from(p[2]);
    if !(1..=10).contains(&count) || p.len() != 3 + 6 * count {
        return Err(refuse("refused to send 63: it takes 1 to 10 keys, 6 bytes each".to_owned()));
    }
    for entry in p[3..].chunks(6) {
        let (hid, record) = (entry[0], &entry[1..]);
        let Some(name) = bind_name(hid) else {
            return Err(refuse(format!("refused to send 63: {hid:#04x} isn't a key that can be bound")));
        };
        if p[1] == 2 && !is_deep(hid) {
            return Err(refuse(format!("refused to send 63: {name} has no sensor, so no deeper press")));
        }
        if record != default_binding(p[1], hid) {
            check_record(record)?; // putting a key back is always allowed
        }
    }
    Ok(())
}

/// Any layer byte but 0 writes the SteelSeries layer.
fn check_wheel(p: &[u8]) -> Result<(), Error> {
    if p.len() != 12 || p[1] > 1 {
        return Err(refuse("refused to send 64: it takes layer 0 or 1, then two 5-byte bindings".to_owned()));
    }
    let (up, down) = default_wheel(p[1]);
    for (record, default) in [(&p[2..7], up), (&p[7..12], down)] {
        if record != default {
            check_record(record)?;
        }
    }
    Ok(())
}

/// Only a key the firmware can bind, so the layer always stays reachable from a real key.
fn check_layer_key(p: &[u8]) -> Result<(), Error> {
    if p.len() != 2 || bind_name(p[1]).is_none() {
        return Err(refuse("refused to send 60: it takes one key the keyboard can bind".to_owned()));
    }
    Ok(())
}

/// The handler reads all 32 bytes, whatever was sent.
fn check_layer_lights(p: &[u8]) -> Result<(), Error> {
    if p.len() != 33 {
        return Err(refuse("refused to send 4D: it takes exactly 32 bytes of key bits".to_owned()));
    }
    Ok(())
}

fn check_layer_light_color(p: &[u8]) -> Result<(), Error> {
    if p.len() != 4 {
        return Err(refuse("refused to send 4E: it takes one colour, three bytes".to_owned()));
    }
    Ok(())
}

fn check_byte_per_key(p: &[u8], allowed: RangeInclusive<u8>, what: &str) -> Result<(), Error> {
    let (command, count) = (p[0], usize::from(p.get(1).copied().unwrap_or(0)));
    if !(1..=30).contains(&count) || p.len() != 2 + 2 * count {
        return Err(refuse(format!("refused to send {command:02X}: it takes 1 to 30 keys, 2 bytes each")));
    }
    for entry in p[2..].chunks(2) {
        if sensor_by_hid(entry[0]).is_none() {
            return Err(refuse(format!("refused to send {command:02X}: {:#04x} has no sensor", entry[0])));
        }
        if !allowed.contains(&entry[1]) {
            return Err(refuse(format!("refused to send {command:02X}: {what}")));
        }
    }
    Ok(())
}

fn check_rapid_distance(p: &[u8]) -> Result<(), Error> {
    check_byte_per_key(p, 1..=40, "the distance is 1 to 40 tenths of a mm")
}

fn check_protection(p: &[u8]) -> Result<(), Error> {
    check_byte_per_key(p, 0..=1, "protection is just 0 or 1")
}

/// The firmware reads the byte as signed, and a negative one makes the key fire sooner.
fn check_protection_depth(p: &[u8]) -> Result<(), Error> {
    check_byte_per_key(p, 1..=40, "protection is 1 to 40 tenths of a mm deeper")
}

fn check_protection_time(p: &[u8]) -> Result<(), Error> {
    let ms = p.get(1..).and_then(|b| <[u8; 4]>::try_from(b).ok()).map(u32::from_le_bytes);
    if !ms.is_some_and(|ms| (1..=PROTECTION_MAX_MS).contains(&ms)) {
        return Err(refuse(format!("refused to send 37: it takes 1 to {PROTECTION_MAX_MS} ms, in 4 bytes")));
    }
    Ok(())
}

fn check_rapid_tap(p: &[u8]) -> Result<(), Error> {
    if p.len() != 2 || p[1] > 1 {
        return Err(refuse("refused to send 1A: it takes just 0 or 1".to_owned()));
    }
    Ok(())
}

/// The firmware checks only the first slot and n, and writes each record where its own slot byte says, so every slot is
/// checked here.
fn check_rapid_tap_pairs(p: &[u8]) -> Result<(), Error> {
    let count = usize::from(p.get(1).copied().unwrap_or(0));
    if !(1..=RAPID_TAP_PAIRS).contains(&count) || p.len() != 6 * count {
        return Err(refuse("refused to send 1B: it takes 1 to 10 pairs, 6 bytes each".to_owned()));
    }
    for i in 0..count {
        let (slot, a, b, mode) = (p[2 + 6 * i], p[3 + 6 * i], p[4 + 6 * i], p[5 + 6 * i]);
        if usize::from(slot) != usize::from(p[2]) + i || usize::from(slot) >= RAPID_TAP_PAIRS {
            return Err(refuse("refused to send 1B: the pairs must go in slots 0 to 9, in order".to_owned()));
        }
        if (a, b) != (0, 0) && (sensor_by_hid(a).is_none() || sensor_by_hid(b).is_none() || a == b) {
            return Err(refuse("refused to send 1B: a pair is two different keys with sensors".to_owned()));
        }
        if !RAPID_TAP_MODES.iter().any(|(_, m)| *m == mode) {
            return Err(refuse("refused to send 1B: the mode is 0 to 3".to_owned()));
        }
        if i < count - 1 && (p[6 + 6 * i] != 0 || p[7 + 6 * i] != 0) {
            return Err(refuse("refused to send 1B: the two bytes after each pair are 0".to_owned()));
        }
    }
    Ok(())
}

fn check_deep_actuation(p: &[u8]) -> Result<(), Error> {
    if p.len() < 3 || p[1] != 2 {
        return Err(refuse("refused to send 33: only its second actuation form, 33 02, is used".to_owned()));
    }
    let count = usize::from(p[2]);
    if !(1..=20).contains(&count) || p.len() != 3 + 3 * count {
        return Err(refuse("refused to send 33: it takes 1 to 20 keys, 3 bytes each".to_owned()));
    }
    let lgui = sensor("LGUI").expect("LGUI is in the key table").hid;
    for entry in p[3..].chunks(3) {
        let (hid, press, release) = (entry[0], entry[1], entry[2]);
        if !is_deep(hid) || hid == lgui {
            return Err(refuse(format!("refused to send 33: {hid:#04x} can't have a deeper press")));
        }
        if !(1..=press).contains(&release) {
            return Err(refuse("refused to send 33: release must be from 1 up to the press point".to_owned()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_write, is_read, is_write};

    #[test]
    fn checks() {
        assert!(is_read(0xD7) && !is_read(0x3B));
        assert!(is_write(0x3B) && is_write(0x09) && !is_write(0xD7) && !is_write(0x01));
        check_write(&[0x1A, 1]).unwrap();
        assert!(check_write(&[0x1A, 2]).is_err());
        assert!(check_write(&[0x63, 3, 1, 0x04, 0x51, 0x29, 0, 0, 0]).is_err());
        check_write(&[0x63, 0, 1, 0x39, 0x51, 0x29, 0, 0, 0]).unwrap();
        assert!(check_write(&[0x63, 2, 1, 0x3A, 0x51, 0x29, 0, 0, 0]).is_err());
        assert!(check_write(&[0x33, 2, 1, 0xE3, 50, 46]).is_err());
        assert!(check_write(&[0x34, 1, 0x1A, 41]).is_err());
        check_write(&[0x35, 1, 0x1A, 1]).unwrap();
        assert!(check_write(&[0x35, 1, 0x1A, 2]).is_err());
        assert!(check_write(&[0x35, 2, 0x1A, 1]).is_err());
        check_write(&[0x36, 1, 0x1A, 40]).unwrap();
        for shift in [0, 41, 0xFB] {
            assert!(check_write(&[0x36, 1, 0x1A, shift]).is_err());
        }
        check_write(&[0x37, 0xE8, 3, 0, 0]).unwrap();
        for time in [&[0x37, 0, 0, 0, 0][..], &[0x37, 0xE9, 3, 0, 0], &[0x37, 100, 0, 1, 0], &[0x37, 100]] {
            assert!(check_write(time).is_err());
        }
    }
}
