//! Where each wireless device's battery comes from: the Aerox 9 Wireless and the Arctis 9 through their own tools,
//! and every other device whose definition reads a battery, through steelmc-devices. A device that isn't plugged in
//! gives nothing; one that can't be read says why.

use steelmc_devices::System;
use steelmc_devices::definitions::{Definitions, catalog};
use steelmc_devices::gear::Gear;
use steelmc_devices::scan::scan;
use steelmc_hid::Hidraw;

/// How full a battery is, as the device tells it.
#[derive(Clone, Debug, PartialEq)]
pub enum Level {
    Percent {
        percent: u8,
        charging: bool,
    },
    /// The Arctis 9 gives only its voltage, and how that maps to a percentage isn't known.
    Volts(f64),
    /// It couldn't be read, and why.
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub name: String,
    pub level: Level,
}

pub trait Source {
    fn read(&mut self) -> Vec<Reading>;
}

pub struct Aerox9;

impl Source for Aerox9 {
    fn read(&mut self) -> Vec<Reading> {
        let Ok(mut mouse) = aerox::Aerox::<Hidraw>::open() else { return Vec::new() };
        let level = match mouse.ready().and_then(|_| mouse.battery()) {
            Ok(battery) => Level::Percent { percent: battery.percent, charging: battery.charging },
            Err(e) => Level::Unknown(e.to_string()),
        };
        vec![Reading { name: "Aerox 9 Wireless".to_owned(), level }]
    }
}

pub struct Arctis9;

impl Source for Arctis9 {
    fn read(&mut self) -> Vec<Reading> {
        let Ok(mut headset) = arctis::Arctis::<Hidraw>::open() else { return Vec::new() };
        let level = match headset.status() {
            Ok(arctis::protocol::Status::Ready { connected: true, battery_mv, .. }) => {
                Level::Volts(f64::from(battery_mv) / 1000.0)
            }
            Ok(arctis::protocol::Status::Ready { .. }) => Level::Unknown("the headset is off or out of range".into()),
            Ok(arctis::protocol::Status::Starting) => Level::Unknown("the transmitter is starting up".into()),
            Err(e) => Level::Unknown(e.to_string()),
        };
        vec![Reading { name: "Arctis 9 Wireless".to_owned(), level }]
    }
}

/// Every plugged-in device a definition covers that reads its battery.
pub struct Covered {
    pub system: System,
    pub definitions: Definitions,
}

impl Source for Covered {
    fn read(&mut self) -> Vec<Reading> {
        let mut out = Vec::new();
        for found in scan(&self.system.usb, &catalog(), &self.definitions) {
            let pid = found.pid();
            let Some(covered) = self.definitions.find(&pid) else { continue };
            if covered.family.get("battery").is_none_or(|b| !b.truthy()) {
                continue;
            }
            let read = Gear::open(&pid, covered, &self.system, Hidraw::open, std::thread::sleep)
                .and_then(|mut gear| gear.battery());
            let level = match read {
                Ok(battery) => match battery.get("percent").and_then(steelmc_common::Json::as_i64) {
                    Some(percent) => Level::Percent {
                        percent: u8::try_from(percent.clamp(0, 100)).unwrap_or(0),
                        charging: battery.get("charging").is_some_and(steelmc_common::Json::truthy),
                    },
                    None => Level::Unknown("it gave no level".to_owned()),
                },
                Err(e) => Level::Unknown(e.to_string()),
            };
            out.push(Reading { name: covered.name(), level });
        }
        out
    }
}
