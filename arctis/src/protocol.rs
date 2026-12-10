//! The transmitter's vendor protocol: every command this tool may send, how frames are built, and how replies read.

use crate::Error;
use steelmc_common::Json;

pub const VENDOR: u16 = 0x1038;
pub const PRODUCT: u16 = 0x12C2;
/// bcdDevice of transmitter firmware 1.1, the only version these commands were read from.
pub const FIRMWARE_BCD: &str = "0101";
/// The vendor interface: 64 bytes in, 64 out, 514 feature, no report IDs. The other two interfaces carry media keys.
pub const DESCRIPTOR: [u8; 37] = [
    0x06, 0xc0, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x06, 0xc1, 0xff, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x09, 0xf0,
    0x95, 0x40, 0x81, 0x02, 0x09, 0xf1, 0x95, 0x40, 0x91, 0x02, 0x09, 0xf2, 0x96, 0x02, 0x02, 0xb1, 0x02, 0xc0,
];

// Every command this can send. Each handler was read in the transmitter's firmware: the reads copy memory into the
// reply, and the writes store a setting in memory and pass it on to the headset. Only SAVE reaches flash.
// Never sent, from reading the firmware: 01 reboots, and 01 00 01 also resets everything and saves it. 02 switches to
// firmware update modes. 0C and 25 write device data. FF is for the factory. 08, 0A, 0E, 1A and 24 weren't traced.
pub const VERSIONS: u8 = 0x10;
pub const EQ_BANDS_READ: u8 = 0x13;
pub const SLEEP_READ: u8 = 0x14;
pub const MIC_READ: u8 = 0x15;
pub const SIDETONE_READ: u8 = 0x16;
pub const SURROUND_READ: u8 = 0x17;
pub const EQ_PRESET_READ: u8 = 0x1B;
pub const STATUS: u8 = 0x20;
pub const HELLO: u8 = 0x23;
pub const READS: [u8; 9] =
    [VERSIONS, EQ_BANDS_READ, SLEEP_READ, MIC_READ, SIDETONE_READ, SURROUND_READ, EQ_PRESET_READ, STATUS, HELLO];

pub const EQ_BANDS_WRITE: u8 = 0x03;
pub const SLEEP_WRITE: u8 = 0x04;
pub const MIC_WRITE: u8 = 0x05;
pub const SIDETONE_WRITE: u8 = 0x06;
pub const SURROUND_WRITE: u8 = 0x07;
pub const SAVE: u8 = 0x09;
pub const EQ_PRESET_WRITE: u8 = 0x0B;

/// The four levels the vendor's own software offers, in dB.
pub const SIDETONE: [(&str, i8); 4] = [("off", -64), ("low", -18), ("medium", -8), ("high", -3)];
pub const MIC_DB: std::ops::RangeInclusive<i64> = -25..=0;
pub const EQ_PRESETS: [(&str, u8); 5] = [("flat", 0), ("bass", 1), ("reference", 2), ("smiley", 3), ("custom", 4)];
pub const CUSTOM: u8 = 4;
/// The bands, in Hz.
pub const EQ_BANDS: [&str; 10] = ["31", "62", "125", "250", "500", "1K", "2K", "4K", "8K", "16K"];
/// One dB, in the transmitter's EQ units.
pub const EQ_UNIT: i32 = 1 << 23;
pub const EQ_LIMIT: i32 = 10 * EQ_UNIT;
pub const SLEEP_MAX_MIN: i64 = 90;

/// A byte as the signed value the transmitter means by it.
pub fn int8(value: u8) -> i64 {
    i64::from(value as i8)
}

pub fn sidetone_name(db: i64) -> Option<&'static str> {
    SIDETONE.iter().find(|(_, level)| i64::from(*level) == db).map(|(name, _)| *name)
}

pub fn preset_name(preset: u8) -> Option<&'static str> {
    EQ_PRESETS.iter().find(|(_, n)| *n == preset).map(|(name, _)| *name)
}

/// The ten EQ bands in a reply or a write: little-endian 32-bit values.
pub fn bands(bytes: &[u8]) -> [i32; 10] {
    std::array::from_fn(|i| i32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().expect("four bytes")))
}

fn ten_bands(args: &[u8]) -> bool {
    args.len() == 40 && bands(args).iter().all(|v| v.unsigned_abs() <= EQ_LIMIT.unsigned_abs())
}

/// The name of a write and whether it accepts these arguments. The firmware ignores out-of-range surround and preset
/// values, but stores any byte for the others, so these limits are the vendor software's own ranges.
fn write_rule(cmd: u8, args: &[u8]) -> Option<(&'static str, bool)> {
    Some(match cmd {
        EQ_BANDS_WRITE => ("EQ bands", ten_bands(args)),
        SLEEP_WRITE => {
            ("sleep timer", args.len() == 2 && (i64::from(args[0]) << 8 | i64::from(args[1])) <= SLEEP_MAX_MIN * 60)
        }
        MIC_WRITE => ("microphone gain", args.len() == 1 && MIC_DB.contains(&int8(args[0]))),
        SIDETONE_WRITE => ("sidetone", args.len() == 1 && sidetone_name(int8(args[0])).is_some()),
        SURROUND_WRITE => ("surround", args.len() == 1 && args[0] <= 1),
        EQ_PRESET_WRITE => ("EQ preset", args.len() == 1 && preset_name(args[0]).is_some()),
        SAVE => ("save to flash", args.is_empty()),
        _ => return None,
    })
}

/// Refuses any command or argument not on the allowlist, before anything touches the device.
pub fn check_allowed(cmd: u8, args: &[u8]) -> Result<(), Error> {
    if READS.contains(&cmd) {
        if args.is_empty() {
            return Ok(());
        }
        return Err(Error(format!("command {cmd:#04x} takes no arguments")));
    }
    match write_rule(cmd, args) {
        Some((_, true)) => Ok(()),
        Some((name, false)) => Err(Error(format!("command {cmd:#04x} ({name}) doesn't accept {}", py_list(args)))),
        None => Err(Error(format!("command {cmd:#04x} is not on the allowlist"))),
    }
}

/// Report number 0, the command, the selector the firmware requires to be 0, then the arguments, zero padded to 64.
pub fn build_frame(cmd: u8, args: &[u8]) -> Result<[u8; 65], Error> {
    check_allowed(cmd, args)?;
    let mut frame = [0; 65];
    frame[1] = cmd;
    frame[3..3 + args.len()].copy_from_slice(args);
    Ok(frame)
}

fn zeros(data: &[u8]) -> bool {
    data.iter().all(|&b| b == 0)
}

/// Whether a reply has the shape `cmd`'s answer has. Replies don't repeat the command, and the transmitter also sends
/// status reports unasked. Every reply starts from a cleared buffer, so a short answer is followed by zeros, which a
/// status report never is.
pub fn valid(cmd: u8, r: &[u8]) -> bool {
    match cmd {
        VERSIONS => r[..2] == [1, 1],
        EQ_BANDS_READ => zeros(&r[40..]) && ten_bands(&r[..40]),
        SLEEP_READ => zeros(&r[2..]),
        MIC_READ => zeros(&r[1..]) && (-64..64).contains(&int8(r[0])),
        SIDETONE_READ => zeros(&r[1..]),
        SURROUND_READ => zeros(&r[1..]) && r[0] <= 1,
        EQ_PRESET_READ => zeros(&r[1..]) && preset_name(r[0]).is_some(),
        STATUS => r[0] == 0xAA || r[0] == 0x55,
        HELLO => r[..4] == [0xAA, 0x55, 0x23, 0xDC] && zeros(&r[4..]),
        _ => false,
    }
}

/// The status reply. Battery voltage is in millivolts, as the transmitter reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The transmitter is still starting up.
    Starting,
    Ready {
        connected: bool,
        rf_status: u8,
        battery_mv: u16,
        battery_status: u8,
        mic_muted: bool,
        mic_db: i64,
        sidetone_on: bool,
        sidetone_db: i64,
        chat: u8,
        game: u8,
        mode: u8,
    },
}

pub fn decode_status(r: &[u8]) -> Status {
    if r[0] != 0xAA {
        return Status::Starting;
    }
    Status::Ready {
        connected: r[1] == 1,
        rf_status: r[1],
        battery_mv: u16::from(r[2]) << 8 | u16::from(r[3]),
        battery_status: r[4],
        mic_muted: r[5] != 0,
        mic_db: int8(r[6]),
        sidetone_on: r[7] != 0,
        sidetone_db: int8(r[8]),
        chat: r[9],
        game: r[10],
        mode: r[11],
    }
}

impl Status {
    pub fn to_json(&self) -> Json {
        match *self {
            Status::Starting => Json::obj([("ready", Json::Bool(false))]),
            Status::Ready {
                connected,
                rf_status,
                battery_mv,
                battery_status,
                mic_muted,
                mic_db,
                sidetone_on,
                sidetone_db,
                chat,
                game,
                mode,
            } => Json::obj([
                ("ready", Json::Bool(true)),
                ("connected", Json::Bool(connected)),
                ("rf_status", Json::Int(rf_status.into())),
                ("battery_mv", Json::Int(battery_mv.into())),
                ("battery_status", Json::Int(battery_status.into())),
                ("mic_muted", Json::Bool(mic_muted)),
                ("mic_db", Json::Int(mic_db)),
                ("sidetone_on", Json::Bool(sidetone_on)),
                ("sidetone_db", Json::Int(sidetone_db)),
                ("chat", Json::Int(chat.into())),
                ("game", Json::Int(game.into())),
                ("mode", Json::Int(mode.into())),
            ]),
        }
    }

    /// The status as the command line says it.
    pub fn describe(&self) -> String {
        let Status::Ready { connected, battery_mv, mic_muted, mic_db, sidetone_on, sidetone_db, chat, game, .. } =
            *self
        else {
            return "The transmitter is starting up. Try again in a moment.".to_owned();
        };
        let headset = if connected {
            format!("Headset: connected, battery {:.2} V", f64::from(battery_mv) / 1000.0)
        } else {
            "Headset: not connected. Turn it on, or bring it closer.".to_owned()
        };
        let sidetone = if sidetone_on {
            format!(
                "Sidetone: {}",
                sidetone_name(sidetone_db).map_or_else(|| format!("{sidetone_db} dB"), str::to_owned)
            )
        } else {
            "Sidetone: off".to_owned()
        };
        [
            headset,
            format!("ChatMix: chat {chat}, game {game}"),
            format!("Mic: {}, gain {mic_db} dB", if mic_muted { "muted" } else { "on" }),
            sidetone,
        ]
        .join("\n")
    }
}

/// The firmware versions reply, in the order the command line lists them.
pub fn decode_versions(r: &[u8]) -> Vec<(&'static str, String)> {
    let joined = |bytes: &[u8]| bytes.iter().map(u8::to_string).collect::<Vec<_>>().join(".");
    vec![
        ("transmitter", format!("{}.{}", r[1], r[0])),
        ("conexant", joined(&r[2..6])),
        ("codec", format!("{}.{}", r[6], r[7])),
        ("headset", format!("{}.{}", r[9], r[8])),
        ("radio_transmitter", ascii(&r[10..14])),
        ("radio_headset", ascii(&r[14..18])),
        ("bluetooth", format!("{}.{}", r[18], r[19])),
    ]
}

/// ASCII text, other bytes replaced by U+FFFD, without the zero padding at either end.
fn ascii(bytes: &[u8]) -> String {
    let text: String = bytes.iter().map(|&b| if b.is_ascii() { char::from(b) } else { '\u{fffd}' }).collect();
    text.trim_matches('\0').to_owned()
}

/// A list of numbers as Python prints one: `[1, 2, 3]`.
pub fn py_list<T: ToString>(values: &[T]) -> String {
    format!("[{}]", values.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::{EQ_LIMIT, READS, build_frame, check_allowed};

    /// What reading the firmware said must never be sent.
    const NEVER: [u8; 14] = [0x01, 0x02, 0x0C, 0x25, 0xFF, 0x08, 0x0A, 0x0E, 0x1A, 0x24, 0x2A, 0x2B, 0x2C, 0x0D];

    #[test]
    fn only_the_allowlist_gets_through() {
        let writes = [0x03, 0x04, 0x05, 0x06, 0x07, 0x09, 0x0B];
        for cmd in 0..=255u8 {
            let allowed = READS.contains(&cmd) || writes.contains(&cmd);
            assert!(!(allowed && NEVER.contains(&cmd)), "{cmd:#04x}");
            if !allowed {
                assert!(build_frame(cmd, &[]).is_err(), "{cmd:#04x}");
            }
        }
    }

    #[test]
    fn arguments_are_checked() {
        let limit: Vec<u8> = [EQ_LIMIT; 10].iter().flat_map(|v| v.to_le_bytes()).collect();
        let over: Vec<u8> = [EQ_LIMIT + 1; 10].iter().flat_map(|v| v.to_le_bytes()).collect();
        let int8 = |db: i8| db as u8;
        let good: [(u8, Vec<u8>); 10] = [
            (0x06, vec![int8(-18)]),
            (0x06, vec![int8(-64)]),
            (0x05, vec![int8(-25)]),
            (0x05, vec![0]),
            (0x07, vec![1]),
            (0x0B, vec![4]),
            (0x04, vec![0, 0]),
            (0x04, vec![0x15, 0x18]),
            (0x03, limit),
            (0x09, vec![]),
        ];
        for (cmd, args) in &good {
            check_allowed(*cmd, args).unwrap();
        }
        let bad: [(u8, Vec<u8>); 12] = [
            (0x06, vec![int8(-20)]),
            (0x06, vec![]),
            (0x05, vec![int8(-26)]),
            (0x05, vec![1]),
            (0x07, vec![2]),
            (0x0B, vec![5]),
            (0x04, vec![0x15, 0x19]),
            (0x03, over),
            (0x03, vec![0; 39]),
            (0x09, vec![0]),
            (0x20, vec![1]),
            (0x16, vec![0]),
        ];
        for (cmd, args) in &bad {
            assert!(check_allowed(*cmd, args).is_err(), "{cmd:#04x} {args:?}");
        }
    }

    #[test]
    fn frames_carry_the_zero_selector() {
        let frame = build_frame(0x06, &[0xEE]).unwrap();
        assert_eq!(frame.len(), 65);
        assert_eq!(&frame[..4], &[0x00, 0x06, 0x00, 0xEE]);
        assert!(frame[4..].iter().all(|&b| b == 0));
    }
}
