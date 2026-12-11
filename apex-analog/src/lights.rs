//! Lighting that follows the keys: a glow with depth, ripples, and the drawing every effect shares.

use crate::curve::TRAVEL_MM;
use crate::press::Tracker;
use crate::{Error, Keyboard, Link};

pub type Board = Keyboard<Box<dyn Link>>;
pub type Rgb = [u8; 3];
/// Colours per key, in the order they're sent.
pub type Colors = Vec<(String, Rgb)>;

/// Something that lights the keyboard while the keys are read.
pub trait Lighting {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error>;
    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error>;
    /// Puts the normal lighting back.
    fn stop(&mut self, kb: &mut Board) -> Result<(), Error> {
        clear(kb)
    }
}

/// The keyboard's normal lighting back. A keyboard that went away has its lighting reset anyway.
pub fn clear(kb: &mut Board) -> Result<(), Error> {
    match kb.clear_colors() {
        Ok(()) | Err(Error::Disconnected(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

fn get<'a, T>(list: &'a [(String, T)], key: &str) -> Option<&'a T> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn put<T>(list: &mut Vec<(String, T)>, key: &str, value: T) {
    match list.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = value,
        None => list.push((key.to_owned(), value)),
    }
}

/// A colour at a share of its brightness.
pub fn scale(color: Rgb, amount: f64) -> Rgb {
    let amount = amount.clamp(0.0, 1.0);
    color.map(|c| (f64::from(c) * amount) as u8)
}

/// Green at the bottom of a meter, through yellow, to red at the top.
pub fn meter_color(t: f64) -> Rgb {
    if t < 0.6 { [(255.0 * t / 0.6) as u8, 200, 0] } else { [255, (200.0 * (1.0 - (t - 0.6) / 0.4)) as u8, 0] }
}

/// Blue for rarely used, through magenta and red, to yellow for most used.
pub fn heat_color(t: f64) -> Rgb {
    if t < 0.5 { [(510.0 * t) as u8, 0, (255.0 * (1.0 - 2.0 * t)) as u8] } else { [255, (400.0 * (t - 0.5)) as u8, 0] }
}

/// Where each key sits on an ANSI board, in key widths, for effects that move across the keyboard.
pub fn positions() -> Vec<(&'static str, (f64, f64))> {
    let mut out = Vec::new();
    let mut place = |y: f64, x: f64, names: &[&'static str]| {
        for (i, name) in names.iter().enumerate() {
            out.push((*name, (x + i as f64, y)));
        }
    };
    place(0.0, 0.0, &["ESC"]);
    place(0.0, 2.0, &["F1", "F2", "F3", "F4"]);
    place(0.0, 6.5, &["F5", "F6", "F7", "F8"]);
    place(0.0, 11.0, &["F9", "F10", "F11", "F12"]);
    place(0.0, 15.25, &["PRTSC", "SCRLK", "PAUSE"]);
    place(1.25, 0.0, &["`", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="]);
    place(1.25, 13.5, &["BKSP"]);
    place(1.25, 15.25, &["INSERT", "HOME", "PGUP"]);
    place(2.25, 0.25, &["TAB"]);
    place(2.25, 1.5, &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]"]);
    place(2.25, 13.75, &["\\"]);
    place(2.25, 15.25, &["DELETE", "END", "PGDN"]);
    place(3.25, 0.4, &["CAPS"]);
    place(3.25, 1.75, &["A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'"]);
    place(3.25, 13.4, &["ENTER"]);
    place(4.25, 0.6, &["LSHIFT"]);
    place(4.25, 2.25, &["Z", "X", "C", "V", "B", "N", "M", ",", ".", "/"]);
    place(4.25, 13.4, &["RSHIFT"]);
    place(4.25, 16.25, &["UP"]);
    for (name, x) in [
        ("LCTRL", 0.1),
        ("LGUI", 1.35),
        ("LALT", 2.6),
        ("SPACE", 6.5),
        ("RALT", 10.1),
        ("RGUI", 11.35),
        ("SS", 12.6),
        ("RCTRL", 13.85),
        ("LEFT", 15.25),
        ("DOWN", 16.25),
        ("RIGHT", 17.25),
    ] {
        place(5.25, x, &[name]);
    }
    out
}

/// Each key glows with how far it's pressed, and fades after it's let go.
pub struct Glow {
    color: Rgb,
    base: Rgb,
    fade: f64,
    period: f64,
    levels: Vec<(String, f64)>,
    shown: Colors,
    last: f64,
}

impl Glow {
    pub fn new(color: Rgb, base: Rgb, fade: f64) -> Glow {
        Glow { color, base, fade, period: 1.0 / 30.0, levels: Vec::new(), shown: Vec::new(), last: 0.0 }
    }

    /// The new brightness of each key: its depth, or what's left of its fade.
    fn level(&mut self, key: &str, mm: f64, elapsed: f64) -> f64 {
        let mut level = mm / TRAVEL_MM;
        if self.fade > 0.0 {
            level = level.max(get(&self.levels, key).copied().unwrap_or(0.0) - elapsed / self.fade);
        }
        put(&mut self.levels, key, level);
        level
    }
}

impl Lighting for Glow {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.levels.clear();
        self.shown.clear();
        kb.set_all_colors(self.base[0], self.base[1], self.base[2])
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        let elapsed = now - self.last;
        if elapsed < self.period {
            return Ok(());
        }
        self.last = now;
        let mut changes = Vec::new();
        for &(key, mm) in depths {
            let level = self.level(key, mm, elapsed);
            let color: Rgb = std::array::from_fn(|i| {
                (f64::from(self.base[i]) + (f64::from(self.color[i]) - f64::from(self.base[i])) * level) as u8
            });
            if get(&self.shown, key).copied().unwrap_or(self.base) != color {
                put(&mut self.shown, key, color);
                changes.push((key.to_owned(), color));
            }
        }
        if changes.is_empty() { Ok(()) } else { kb.set_colors(&changes) }
    }
}

/// Leaves the keyboard's normal lighting alone: a pressed key glows brighter the deeper it goes, then goes back to
/// normal. The firmware can only release every key at once, so letting go of one releases them all and re-sends the
/// ones still held.
pub struct GlowOverNormal {
    glow: Glow,
}

impl GlowOverNormal {
    /// Brightness of the lightest touch, as a share of the colour.
    const FLOOR: f64 = 0.25;

    pub fn new(color: Rgb, fade: f64) -> GlowOverNormal {
        GlowOverNormal { glow: Glow::new(color, [0, 0, 0], fade) }
    }
}

impl Lighting for GlowOverNormal {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.glow.levels.clear();
        self.glow.shown.clear();
        kb.clear_colors()
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        let elapsed = now - self.glow.last;
        if elapsed < self.glow.period {
            return Ok(());
        }
        self.glow.last = now;
        let mut wanted: Colors = Vec::new();
        for &(key, mm) in depths {
            let level = self.glow.level(key, mm, elapsed);
            if level > 0.0 {
                let strength = Self::FLOOR + (1.0 - Self::FLOOR) * level;
                wanted.push((key.to_owned(), self.glow.color.map(|c| (f64::from(c) * strength) as u8)));
            }
        }
        if self.glow.shown.iter().any(|(k, _)| get(&wanted, k).is_none()) {
            kb.clear_colors()?;
            self.glow.shown.clear();
        }
        let changes: Colors = wanted.iter().filter(|(k, v)| get(&self.glow.shown, k) != Some(v)).cloned().collect();
        if !changes.is_empty() {
            kb.set_colors(&changes)?;
        }
        self.glow.shown = wanted;
        Ok(())
    }
}

/// Drawing shared by the effects: keys an effect leaves out go dark, or back to normal with `keep`.
pub struct Canvas {
    keep: bool,
    base: Rgb,
    period: f64,
    shown: Colors,
    last: f64,
    last_clear: f64,
}

impl Canvas {
    pub fn new(keep: bool, base: Rgb, hz: f64) -> Canvas {
        Canvas { keep, base, period: 1.0 / hz, shown: Vec::new(), last: 0.0, last_clear: 0.0 }
    }

    pub fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.shown.clear();
        self.last = 0.0;
        self.last_clear = 0.0;
        if self.keep { kb.clear_colors() } else { kb.set_all_colors(self.base[0], self.base[1], self.base[2]) }
    }

    /// The time since the last frame, when it's time for another.
    pub fn due(&mut self, now: f64) -> Option<f64> {
        let elapsed = now - self.last;
        if elapsed < self.period {
            return None;
        }
        self.last = now;
        Some(elapsed)
    }

    pub fn draw(&mut self, kb: &mut Board, mut wanted: Colors, now: f64) -> Result<(), Error> {
        let gone: Vec<String> =
            self.shown.iter().map(|(k, _)| k.clone()).filter(|k| get(&wanted, k).is_none()).collect();
        let mut changes: Colors = Vec::new();
        if self.keep {
            if !gone.is_empty() && (wanted.is_empty() || now - self.last_clear >= 0.2) {
                kb.clear_colors()?; // the firmware can only release every key at once
                self.last_clear = now;
                self.shown.clear();
            } else if !gone.is_empty() {
                let mut kept: Colors = gone.iter().map(|k| (k.clone(), *get(&self.shown, k).expect("shown"))).collect();
                for (k, v) in wanted {
                    put(&mut kept, &k, v);
                }
                wanted = kept;
            }
        } else {
            changes = gone.iter().map(|k| (k.clone(), self.base)).collect();
        }
        for (k, v) in &wanted {
            if get(&self.shown, k) != Some(v) {
                put(&mut changes, k, *v);
            }
        }
        if !changes.is_empty() {
            kb.set_colors(&changes)?;
        }
        self.shown = wanted;
        Ok(())
    }
}

/// Pressing a key sends a wave across the keyboard. Pressing faster makes it stronger.
pub struct Ripple {
    canvas: Canvas,
    color: Rgb,
    tracker: Tracker,
    waves: Vec<((f64, f64), f64, f64)>,
    positions: Vec<(&'static str, (f64, f64))>,
}

impl Ripple {
    const SPEED: f64 = 24.0;
    const WIDTH: f64 = 1.6;
    const LIFE: f64 = 0.9;

    pub fn new(color: Rgb, keep: bool, base: Rgb) -> Ripple {
        Ripple {
            canvas: Canvas::new(keep, base, 25.0),
            color,
            tracker: Tracker::new(0.5, 0.3),
            waves: Vec::new(),
            positions: positions(),
        }
    }

    fn frame(&mut self, depths: &[(&'static str, f64)], now: f64) -> Colors {
        for event in self.tracker.update(depths, now) {
            if let Some((_, at)) = self.positions.iter().find(|(k, _)| *k == event.key).filter(|_| event.down) {
                self.waves.push((*at, now, (0.35 + event.velocity / 250.0).min(1.0)));
            }
        }
        self.waves.retain(|(_, started, _)| now - started < Self::LIFE);
        let mut wanted = Vec::new();
        for &(key, (x, y)) in &self.positions {
            let mut level = depths.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, mm)| *mm) / TRAVEL_MM;
            for &((wave_x, wave_y), started, strength) in &self.waves {
                let age = now - started;
                let ring = (1.0 - ((x - wave_x).hypot(y - wave_y) - age * Self::SPEED).abs() / Self::WIDTH).max(0.0);
                level = level.max(ring * strength * (1.0 - age / Self::LIFE));
            }
            if level >= 0.04 {
                wanted.push((key.to_owned(), scale(self.color, level)));
            }
        }
        wanted
    }
}

impl Lighting for Ripple {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        self.canvas.start(kb)
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        if self.canvas.due(now).is_none() {
            return Ok(());
        }
        let wanted = self.frame(depths, now);
        self.canvas.draw(kb, wanted, now)
    }
}
