//! The mouse in the keyboard's light: an effect's colours carried to the Aerox 9 Wireless's three zones, which take
//! the average colour of the keyboard's left, middle and right thirds.

use crate::Error;
use crate::keys::led_hid;
use crate::lights::{Board, Lighting, Rgb, positions};
use std::collections::BTreeMap;

/// The mouse's zones.
pub trait MouseZones {
    /// The three zones, in order.
    fn set(&mut self, zones: [Rgb; 3]) -> Result<(), String>;
    /// The mouse's own lighting again.
    fn own(&mut self) -> Result<(), String>;
}

/// The left, middle and right thirds of the keyboard's main block, by where each key sits.
const THIRDS: [f64; 2] = [6.1, 12.2];

/// Each zone's colour: the average of the keys shown in its third. A third with no key shown is dark.
pub fn zones_of(shown: &BTreeMap<u8, Rgb>) -> [Rgb; 3] {
    let mut sums = [[0u32; 3]; 3];
    let mut counts = [0u32; 3];
    for (name, (x, _)) in positions() {
        let Some(rgb) = led_hid(name).ok().and_then(|hid| shown.get(&hid)) else { continue };
        let third = THIRDS.iter().filter(|edge| x >= **edge).count();
        counts[third] += 1;
        for (sum, channel) in sums[third].iter_mut().zip(rgb) {
            *sum += u32::from(*channel);
        }
    }
    std::array::from_fn(|i| sums[i].map(|sum| sum.checked_div(counts[i]).map_or(0, |mean| mean as u8)))
}

/// How often the mouse is sent new colours at most, in seconds: it's on a radio link.
const GAP: f64 = 0.2;

/// Sends the zones when they change, no more than five times a second.
pub struct MouseSync {
    out: Box<dyn MouseZones>,
    last: Option<[Rgb; 3]>,
    sent: f64,
    /// Why the mouse couldn't be reached, once it's been said.
    pub trouble: Option<String>,
}

impl MouseSync {
    pub fn new(out: Box<dyn MouseZones>) -> MouseSync {
        MouseSync { out, last: None, sent: f64::NEG_INFINITY, trouble: None }
    }

    pub fn update(&mut self, shown: &BTreeMap<u8, Rgb>, now: f64) {
        let zones = zones_of(shown);
        if self.last == Some(zones) || now - self.sent < GAP {
            return;
        }
        match self.out.set(zones) {
            Ok(()) => (self.last, self.sent) = (Some(zones), now),
            Err(e) => {
                self.sent = now;
                if self.trouble.is_none() {
                    // a job's messages go to its log; the keyboard carries on without the mouse
                    eprintln!("apex-analog: the mouse couldn't be lit: {e}");
                    self.trouble = Some(e);
                }
            }
        }
    }

    /// The mouse's own lighting back, if it was sent anything.
    pub fn end(&mut self) {
        if self.last.take().is_some() {
            let _ = self.out.own();
        }
    }
}

/// An effect on the keyboard, carried to the mouse too.
pub struct MouseToo {
    pub effect: Box<dyn Lighting>,
    pub sync: MouseSync,
}

impl Lighting for MouseToo {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.effect.start(kb)
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        self.effect.update(kb, depths, now)?;
        self.sync.update(kb.shown_colors(), now);
        Ok(())
    }

    fn stop(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.sync.end();
        self.effect.stop(kb)
    }
}

/// The Aerox 9 Wireless, opened for each change so other programs can reach it in between.
pub struct Aerox9;

impl MouseZones for Aerox9 {
    fn set(&mut self, [a, b, c]: [Rgb; 3]) -> Result<(), String> {
        let mut mouse = aerox::Aerox::<steelmc_hid::Hidraw>::open().map_err(|e| e.to_string())?;
        mouse.set_zone_colors(&[(0, a), (1, b), (2, c)]).map_err(|e| e.to_string())
    }

    fn own(&mut self) -> Result<(), String> {
        aerox::Aerox::<steelmc_hid::Hidraw>::open()
            .and_then(|mut mouse| mouse.clear_zone_colors())
            .map_err(|e| e.to_string())
    }
}
