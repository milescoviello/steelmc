//! Key depths over time turned into presses: events as a key passes a depth, and finished presses with their peak.

use steelmc_common::py_round;

/// A key going past `down` mm, or back above `up` mm, with its speed in mm/s (positive going down).
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub key: &'static str,
    pub down: bool,
    pub mm: f64,
    pub velocity: f64,
    pub time: f64,
}

/// Turns key depths into press and release events.
pub struct Tracker {
    down: f64,
    up: f64,
    previous: Vec<(&'static str, f64, f64)>,
    held: Vec<&'static str>,
}

impl Tracker {
    pub fn new(down: f64, up: f64) -> Tracker {
        Tracker { down, up, previous: Vec::new(), held: Vec::new() }
    }

    pub fn update(&mut self, depths: &[(&'static str, f64)], now: f64) -> Vec<Event> {
        let mut out = Vec::new();
        for &(key, mm) in depths {
            let (last_mm, last_time) =
                self.previous.iter().find(|(k, ..)| *k == key).map_or((mm, now), |&(_, m, t)| (m, t));
            let velocity = if now > last_time { (mm - last_mm) / (now - last_time) } else { 0.0 };
            match self.previous.iter_mut().find(|(k, ..)| *k == key) {
                Some(entry) => *entry = (key, mm, now),
                None => self.previous.push((key, mm, now)),
            }
            let held = self.held.contains(&key);
            if !held && mm >= self.down {
                self.held.push(key);
                out.push(Event { key, down: true, mm: py_round(mm, 2), velocity: py_round(velocity, 1), time: now });
            } else if held && mm <= self.up {
                self.held.retain(|k| *k != key);
                out.push(Event { key, down: false, mm: py_round(mm, 2), velocity: py_round(velocity, 1), time: now });
            }
        }
        out
    }
}

/// One finished press.
#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    pub key: &'static str,
    pub down: f64,
    pub up: f64,
    /// Deepest point in mm.
    pub peak: f64,
    /// Fastest going down, in mm/s.
    pub speed: f64,
}

struct Open {
    down: f64,
    peak: f64,
    speed: f64,
}

/// Turns key depths into finished presses.
pub struct PressLog {
    down: f64,
    up: f64,
    last: Vec<(&'static str, f64, f64)>,
    open: Vec<(&'static str, Open)>,
}

impl Default for PressLog {
    fn default() -> PressLog {
        PressLog::new(0.5, 0.3)
    }
}

impl PressLog {
    pub fn new(down: f64, up: f64) -> PressLog {
        PressLog { down, up, last: Vec::new(), open: Vec::new() }
    }

    pub fn update(&mut self, depths: &[(&'static str, f64)], now: f64) -> Vec<Press> {
        let mut finished = Vec::new();
        for &(key, mm) in depths {
            let (last_mm, last_time) =
                self.last.iter().find(|(k, ..)| *k == key).map_or((mm, now), |&(_, m, t)| (m, t));
            match self.last.iter_mut().find(|(k, ..)| *k == key) {
                Some(entry) => *entry = (key, mm, now),
                None => self.last.push((key, mm, now)),
            }
            match self.open.iter().position(|(k, _)| *k == key) {
                None => {
                    if mm >= self.down {
                        let speed = if now > last_time { (mm - last_mm) / (now - last_time) } else { 0.0 };
                        self.open.push((key, Open { down: now, peak: mm, speed: speed.max(0.0) }));
                    }
                }
                Some(i) => {
                    let press = &mut self.open[i].1;
                    press.peak = press.peak.max(mm);
                    if now > last_time {
                        press.speed = press.speed.max((mm - last_mm) / (now - last_time));
                    }
                    if mm <= self.up {
                        let (_, press) = self.open.remove(i);
                        finished.push(Press { key, down: press.down, up: now, peak: press.peak, speed: press.speed });
                    }
                }
            }
        }
        finished
    }
}
