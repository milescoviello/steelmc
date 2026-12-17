//! When to say a battery is low: once as it falls to 20%, once more at 10%, and again only after it's been charging
//! or back above 25%.

use crate::batteries::{Level, Reading};
use std::collections::BTreeMap;

pub const THRESHOLDS: [u8; 2] = [20, 10];
/// Above this, or charging, a device can be told about again.
const RECOVERED: u8 = 25;

#[derive(Debug, Default)]
pub struct Alerts {
    /// The lowest threshold each device has been told about.
    told: BTreeMap<String, u8>,
}

impl Alerts {
    /// What to say about these readings: one line for each device that has just fallen to a threshold.
    pub fn check(&mut self, readings: &[Reading]) -> Vec<String> {
        let mut out = Vec::new();
        for reading in readings {
            let Level::Percent { percent, charging } = reading.level else { continue };
            if charging || percent > RECOVERED {
                self.told.remove(&reading.name);
                continue;
            }
            let Some(reached) = THRESHOLDS.iter().copied().filter(|t| percent <= *t).min() else { continue };
            if self.told.get(&reading.name).is_none_or(|told| reached < *told) {
                self.told.insert(reading.name.clone(), reached);
                out.push(format!("{} battery low: {percent}%", reading.name));
            }
        }
        out
    }
}
