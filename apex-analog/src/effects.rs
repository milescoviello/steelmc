//! The effects that follow something other than key depth: music, system load, a game's revs, and how much each key
//! gets used.

use crate::Error;
use crate::inputs::{Audio, CarData, Inputs, Stats};
use crate::lights::{Board, Canvas, Colors, Lighting, heat_color, meter_color, positions};
use crate::press::PressLog;
use crate::profile::KeySource;

/// Bars across the keyboard that move with whatever is playing.
pub struct MusicBars {
    canvas: Canvas,
    meter: Option<Box<dyn Audio>>,
    start_meter: Box<dyn FnMut() -> Box<dyn Audio>>,
}

impl MusicBars {
    const WIDTH_UNITS: f64 = 18.25;
    const HEIGHT_UNITS: f64 = 5.25;

    pub fn new(keep: bool, base: [u8; 3], start_meter: Box<dyn FnMut() -> Box<dyn Audio>>) -> MusicBars {
        MusicBars { canvas: Canvas::new(keep, base, 30.0), meter: None, start_meter }
    }

    pub fn bars(levels: &[f64; 14]) -> Colors {
        positions()
            .into_iter()
            .filter_map(|(key, (x, y))| {
                let column = ((x / Self::WIDTH_UNITS * 14.0) as usize).min(13);
                let height = 1.0 - y / Self::HEIGHT_UNITS;
                (levels[column] > 0.02 && height <= levels[column]).then(|| (key.to_owned(), meter_color(height)))
            })
            .collect()
    }
}

impl Lighting for MusicBars {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.canvas.start(kb)?;
        if self.meter.is_none() {
            self.meter = Some((self.start_meter)());
        }
        Ok(())
    }

    fn update(&mut self, kb: &mut Board, _depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        if self.canvas.due(now).is_none() {
            return Ok(());
        }
        let levels = self.meter.as_ref().map_or([0.0; 14], |m| m.levels());
        self.canvas.draw(kb, Self::bars(&levels), now)
    }

    fn stop(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.meter = None;
        crate::lights::clear(kb)
    }
}

/// Opens a game's car data on a UDP port.
pub type OpenCarData = Box<dyn FnMut(u16) -> Result<Box<dyn CarData>, String>>;

pub const STAT_NAMES: [&str; 5] = ["cpu", "ram", "temp", "battery", "gpu"];
const STAT_ROWS: [&[&str]; 4] = [
    &["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"],
    &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="],
    &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]"],
    &["A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'"],
];

/// Rows of keys as meters: the first reading on the F row, then the number row, then down. Other keys stay as they
/// are.
pub struct StatsMeter {
    canvas: Canvas,
    names: Vec<String>,
    stats: Box<dyn Stats>,
}

impl StatsMeter {
    pub fn new(names: &[String], mut stats: Box<dyn Stats>) -> Result<StatsMeter, Error> {
        if names.iter().any(|n| !STAT_NAMES.contains(&n.as_str())) || !(1..=STAT_ROWS.len()).contains(&names.len()) {
            return Err(Error::Invalid(format!(
                "--stats takes up to {} of: {}",
                STAT_ROWS.len(),
                STAT_NAMES.join(" ")
            )));
        }
        stats.read("cpu"); // the first CPU reading only sets the baseline
        Ok(StatsMeter { canvas: Canvas::new(true, [0, 0, 0], 1.0), names: names.to_vec(), stats })
    }
}

impl Lighting for StatsMeter {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.canvas.start(kb)
    }

    fn update(&mut self, kb: &mut Board, _depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        if self.canvas.due(now).is_none() {
            return Ok(());
        }
        let mut wanted = Vec::new();
        for (name, row) in self.names.iter().zip(STAT_ROWS) {
            let lit = (self.stats.read(name) * row.len() as f64).round_ties_even();
            for (i, key) in row.iter().enumerate() {
                let color = if (i as f64) < lit { meter_color(i as f64 / (row.len() - 1) as f64) } else { [0, 0, 0] };
                wanted.push(((*key).to_owned(), color));
            }
        }
        self.canvas.draw(kb, wanted, now)
    }
}

/// Live RPM across the number row, flashing at the shift point, and the current gear on the F row, from BeamNG's
/// OutGauge data. Turn it on in BeamNG under Options, Other, Protocols, with address 127.0.0.1 and the same port.
pub struct RevLights {
    canvas: Canvas,
    port: u16,
    redline: Option<f64>,
    highest: f64,
    latest: Option<(u8, f64, bool)>,
    received: f64,
    data: Option<Box<dyn CarData>>,
    open: OpenCarData,
}

const ROW: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="];

impl RevLights {
    pub fn new(port: u16, redline: Option<f64>, open: OpenCarData) -> RevLights {
        RevLights {
            canvas: Canvas::new(true, [0, 0, 0], 30.0),
            port,
            redline,
            highest: 0.0,
            latest: None,
            received: 0.0,
            data: None,
            open,
        }
    }

    fn frame(&mut self, now: f64) -> Colors {
        for (gear, rpm, shift) in self.data.as_mut().map(|d| d.packets()).unwrap_or_default() {
            self.latest = Some((gear, f64::from(rpm), shift));
            self.received = now;
        }
        let Some((gear, rpm, shift_light)) = self.latest.filter(|_| now - self.received <= 1.0) else {
            return Vec::new();
        };
        self.highest = self.highest.max(if rpm < 25000.0 { rpm } else { 0.0 });
        let redline = self.redline.filter(|r| *r != 0.0).unwrap_or_else(|| self.highest.max(3000.0));
        let fraction = (rpm / redline).min(1.0);
        let mut wanted: Colors = Vec::new();
        if shift_light || fraction >= 0.93 {
            let flash = if (now * 8.0) as i64 % 2 == 1 { [255, 0, 0] } else { [255, 255, 255] };
            wanted.extend(ROW.iter().map(|k| ((*k).to_owned(), flash)));
        } else {
            let lit = (fraction * ROW.len() as f64).round_ties_even();
            for (i, key) in ROW.iter().enumerate() {
                let color = if (i as f64) < lit { meter_color(i as f64 / (ROW.len() - 1) as f64) } else { [0, 0, 0] };
                wanted.push(((*key).to_owned(), color));
            }
        }
        if gear == 0 {
            wanted.push(("ESC".to_owned(), [255, 0, 0]));
        } else if (2..=13).contains(&gear) {
            wanted.push((format!("F{}", gear - 1), [255, 255, 255]));
        }
        wanted
    }
}

impl Lighting for RevLights {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.canvas.start(kb)?;
        if self.data.is_none() {
            self.data = Some((self.open)(self.port).map_err(Error::Apex)?);
        }
        Ok(())
    }

    fn update(&mut self, kb: &mut Board, _depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        if self.canvas.due(now).is_none() {
            return Ok(());
        }
        let wanted = self.frame(now);
        self.canvas.draw(kb, wanted, now)
    }

    fn stop(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.data = None;
        crate::lights::clear(kb)
    }
}

/// Lights each key by how much it's used: the typing profile's totals, plus every press since it started.
pub struct TypingHeatmap {
    canvas: Canvas,
    totals: Vec<(String, i64)>,
    log: PressLog,
    events: Option<Box<dyn KeySource>>,
    open_events: Box<dyn FnMut() -> Option<Box<dyn KeySource>>>,
}

impl TypingHeatmap {
    pub fn new(
        keep: bool,
        base: [u8; 3],
        totals: Vec<(String, i64)>,
        open_events: Box<dyn FnMut() -> Option<Box<dyn KeySource>>>,
    ) -> TypingHeatmap {
        TypingHeatmap {
            canvas: Canvas::new(keep, base, 10.0),
            totals,
            log: PressLog::default(),
            events: None,
            open_events,
        }
    }
}

impl Lighting for TypingHeatmap {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.canvas.start(kb)?;
        if self.events.is_none() {
            self.events = (self.open_events)();
        }
        Ok(())
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        // Count on every reading, not just the ones that redraw, or quick presses would be missed.
        let mut pressed: Vec<&str> = self.log.update(depths, now).iter().map(|p| p.key).collect();
        pressed.extend(self.events.as_mut().map(|e| e.presses(now)).unwrap_or_default());
        for key in pressed {
            match self.totals.iter_mut().find(|(k, _)| k == key) {
                Some(entry) => entry.1 += 1,
                None => self.totals.push((key.to_owned(), 1)),
            }
        }
        if self.canvas.due(now).is_none() {
            return Ok(());
        }
        let top = self.totals.iter().map(|(_, c)| *c).max().unwrap_or(0);
        let wanted = if top == 0 {
            Vec::new()
        } else {
            let scale = ((top + 1) as f64).ln();
            self.totals
                .iter()
                .filter(|(_, c)| *c != 0)
                .map(|(k, c)| (k.clone(), heat_color(((*c + 1) as f64).ln() / scale)))
                .collect()
        };
        self.canvas.draw(kb, wanted, now)
    }

    fn stop(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.events = None;
        crate::lights::clear(kb)
    }
}

/// Every effect by name, as `lights --effect` and the per-app rules name them.
pub struct EffectOptions {
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub base: [u8; 3],
    pub fade: Option<f64>,
    pub keep: bool,
    pub stats: Vec<String>,
    pub port: u16,
    pub redline: Option<f64>,
    /// The typing profile's totals, for the heatmap.
    pub totals: Option<Vec<(String, i64)>>,
}

/// The computer the effects read, shared by every effect and restart.
pub type SharedInputs = std::rc::Rc<std::cell::RefCell<dyn Inputs>>;

pub fn make_effect(o: EffectOptions, inputs: &SharedInputs) -> Result<Box<dyn Lighting>, Error> {
    use crate::lights::{Glow, GlowOverNormal, Ripple};
    Ok(match o.name.as_str() {
        "glow" if o.keep => Box::new(GlowOverNormal::new(o.color.unwrap_or([255, 255, 255]), o.fade.unwrap_or(0.1))),
        "glow" => Box::new(Glow::new(o.color.unwrap_or([255, 90, 0]), o.base, o.fade.unwrap_or(0.25))),
        "ripple" => Box::new(Ripple::new(o.color.unwrap_or([0, 170, 255]), o.keep, o.base)),
        "music" => {
            let inputs = std::rc::Rc::clone(inputs);
            Box::new(MusicBars::new(o.keep, o.base, Box::new(move || inputs.borrow_mut().audio())))
        }
        "stats" => Box::new(StatsMeter::new(&o.stats, inputs.borrow_mut().stats())?),
        "rev" => {
            let inputs = std::rc::Rc::clone(inputs);
            Box::new(RevLights::new(o.port, o.redline, Box::new(move |port| inputs.borrow_mut().car_data(port))))
        }
        "heatmap" => {
            let totals = o.totals.ok_or_else(|| {
                Error::Apex("No typing profile yet. Run apex-analog profile and type for a while first.".to_owned())
            })?;
            let inputs = std::rc::Rc::clone(inputs);
            Box::new(TypingHeatmap::new(o.keep, o.base, totals, Box::new(move || inputs.borrow_mut().key_events())))
        }
        other => {
            return Err(Error::Invalid(format!(
                "unknown effect {}. Effects: glow ripple music stats rev heatmap",
                steelmc_common::py_repr(other)
            )));
        }
    })
}
