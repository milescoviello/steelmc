//! What the tray shows: a line for each device, and an icon for the lowest battery.

use crate::batteries::{Level, Reading};

/// One line per device, like "Aerox 9 Wireless: 64%, charging".
pub fn lines(readings: &[Reading]) -> Vec<String> {
    if readings.is_empty() {
        return vec!["No wireless SteelSeries device found".to_owned()];
    }
    readings
        .iter()
        .map(|r| match &r.level {
            Level::Percent { percent, charging: true } => format!("{}: {percent}%, charging", r.name),
            Level::Percent { percent, charging: false } => format!("{}: {percent}%", r.name),
            Level::Volts(volts) => format!("{}: {volts:.2} V", r.name),
            Level::Unknown(why) => format!("{}: {why}", r.name),
        })
        .collect()
}

/// A themed icon for the lowest battery that isn't charging.
pub fn icon(readings: &[Reading]) -> &'static str {
    let lowest = readings
        .iter()
        .filter_map(|r| match r.level {
            Level::Percent { percent, charging: false } => Some(percent),
            _ => None,
        })
        .min();
    match lowest {
        Some(p) if p <= 10 => "battery-caution",
        Some(p) if p <= 20 => "battery-low",
        Some(_) => "battery-good",
        None => "input-mouse",
    }
}
