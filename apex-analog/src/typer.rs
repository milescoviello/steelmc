//! Type lightly for lowercase and press deep for a capital, or for a key combo chosen per key.
//!
//! A press only sends its keystroke once its depth is settled: it went deep, or it started rising, or another key went
//! down, or it has been held long enough. Keystrokes always go out in the order they were pressed.

use crate::Error;
use crate::codes::keycode;
use crate::effects::SharedInputs;
use crate::holder::{Depths, Holder, KeyHolder, in_channel_order};
use crate::keys::{key_name, sensor};
use crate::mapping::HYSTERESIS_MM;
use std::io::Write;
use std::time::Duration;

const MODIFIERS: [&str; 8] = ["LSHIFT", "RSHIFT", "LCTRL", "RCTRL", "LALT", "RALT", "LGUI", "RGUI"];
const TYPED_KEYS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    Light,
    Deep,
}

struct Press {
    key: &'static str,
    peak: f64,
    since: f64,
    fate: Option<Fate>,
    sent: bool,
    released: bool,
    /// The key code it holds down, once sent as a plain keystroke.
    code: Option<u16>,
}

pub struct PressureTyper {
    holder: KeyHolder,
    at: f64,
    pub deep: f64,
    hold: f64,
    /// Key -> the combo a deep press sends instead of a capital.
    pub combos: Vec<(&'static str, Vec<u16>)>,
    typed: Vec<&'static str>,
    presses: Vec<Press>,
    /// The keys of the presses not sent yet, in the order they went down.
    queue: Vec<&'static str>,
    now: f64,
}

fn code_of(key: &str) -> u16 {
    sensor(key).and_then(|s| s.code).unwrap_or(0)
}

impl PressureTyper {
    pub fn new(
        at: f64,
        deep: f64,
        hold: f64,
        combos: &[(String, String)],
        pause_key: Option<&str>,
        inputs: &SharedInputs,
        sleep: fn(Duration),
    ) -> Result<PressureTyper, Error> {
        let mut holder = KeyHolder::new(true, pause_key, inputs.clone(), sleep)?;
        if deep <= at {
            return Err(Error::Invalid("--deep must be deeper than --at".to_owned()));
        }
        let mut parsed: Vec<(&'static str, Vec<u16>)> = Vec::new();
        for (key, combo) in combos {
            let name = key_name(key)?;
            let codes = combo.split('+').map(keycode).collect::<Result<Vec<u16>, Error>>()?;
            match parsed.iter_mut().find(|(k, _)| *k == name) {
                Some(entry) => entry.1 = codes,
                None => parsed.push((name, codes)),
            }
        }
        let typed: Vec<&'static str> =
            TYPED_KEYS.chars().map(|c| key_name(&c.to_string())).collect::<Result<_, _>>()?;
        holder.keys = in_channel_order(typed.iter().copied().chain(parsed.iter().map(|(k, _)| *k)).chain(MODIFIERS));
        let typed: Vec<&'static str> = holder.keys.iter().copied().filter(|k| !MODIFIERS.contains(k)).collect();
        holder.key_outputs = typed.iter().map(|k| code_of(k)).chain([code_of("LSHIFT")]).collect();
        holder.key_outputs.extend(parsed.iter().flat_map(|(_, combo)| combo.iter().copied()));
        Ok(PressureTyper {
            holder,
            at,
            deep,
            hold,
            combos: parsed,
            typed,
            presses: Vec::new(),
            queue: Vec::new(),
            now: 0.0,
        })
    }

    fn press_of(&mut self, key: &str) -> Option<&mut Press> {
        self.presses.iter_mut().find(|p| p.key == key)
    }

    fn type_keys(&mut self, depths: &Depths, dt: f64) {
        self.now += dt;
        let released: &Depths = &[];
        let depths = if self.holder.paused() { released } else { depths };
        let depth = |key: &str| depths.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, mm)| *mm);
        let modifier_held = MODIFIERS.iter().any(|k| depth(k) >= self.at);
        for i in 0..self.typed.len() {
            let key = self.typed[i];
            let mm = depth(key);
            let (at, deep, hold, now) = (self.at, self.deep, self.hold, self.now);
            let Some(press) = self.press_of(key) else {
                if mm >= at {
                    for earlier in self.queue.clone() {
                        if let Some(p) = self.press_of(earlier) {
                            p.fate = p.fate.or(Some(Fate::Light)); // another key went down, so earlier presses settled
                        }
                    }
                    let fate = modifier_held.then_some(Fate::Light);
                    self.presses.push(Press {
                        key,
                        peak: mm,
                        since: now,
                        fate,
                        sent: false,
                        released: false,
                        code: None,
                    });
                    self.queue.push(key);
                }
                continue;
            };
            press.peak = press.peak.max(mm);
            if press.fate.is_none() {
                if mm >= deep {
                    press.fate = Some(Fate::Deep);
                } else if mm <= press.peak - 0.3 || now - press.since >= hold {
                    press.fate = Some(Fate::Light);
                }
            }
            if mm < at - HYSTERESIS_MM {
                press.fate = press.fate.or(Some(Fate::Light));
                press.released = true;
            }
        }
        self.flush();
    }

    fn flush(&mut self) {
        while let Some(&first) = self.queue.first() {
            let Some(index) = self.presses.iter().position(|p| p.key == first && p.fate.is_some()) else { break };
            self.queue.remove(0);
            if self.holder.virtual_keys.is_some() {
                self.send_down(index);
            }
            self.presses[index].sent = true;
        }
        let mut i = 0;
        while i < self.presses.len() {
            let press = &self.presses[i];
            if press.released && press.sent {
                if let Some(code) = press.code {
                    self.holder.send(code, 0);
                }
                self.presses.remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn send_down(&mut self, index: usize) {
        let (key, fate) = (self.presses[index].key, self.presses[index].fate);
        if fate == Some(Fate::Deep) {
            if let Some((_, combo)) = self.combos.iter().find(|(k, _)| *k == key) {
                for &c in combo {
                    self.holder.send(c, 1);
                }
                for &c in combo.iter().rev() {
                    self.holder.send(c, 0);
                }
                return;
            }
        }
        let code = code_of(key);
        self.presses[index].code = Some(code);
        if fate == Some(Fate::Deep) {
            let shift = code_of("LSHIFT");
            self.holder.send(shift, 1);
            self.holder.send(code, 1);
            self.holder.send(shift, 0);
        } else {
            self.holder.send(code, 1);
        }
    }
}

impl Holder for PressureTyper {
    fn keys(&self) -> &[&'static str] {
        &self.holder.keys
    }

    fn attach(&mut self, err: &mut dyn Write) -> Result<(), Error> {
        let held = self.typed.clone();
        self.holder.attach(&held, err)
    }

    fn update(&mut self, depths: &Depths, dt: f64, _err: &mut dyn Write) -> Result<(), Error> {
        self.type_keys(depths, dt);
        Ok(())
    }

    fn release(&mut self, _err: &mut dyn Write) -> Result<(), Error> {
        self.type_keys(&[], 0.0);
        self.holder.stop_holding();
        Ok(())
    }

    fn close(&mut self, err: &mut dyn Write) -> Result<(), Error> {
        self.release(err)?;
        self.holder.close_keys();
        Ok(())
    }

    fn lines(&self, rate: f64) -> Vec<String> {
        let mut lines = vec![
            format!("apex-analog type  {rate:.0} updates/s"),
            String::new(),
            format!(
                "Press light for lowercase. Past {:.1} mm gives a capital or the other symbol on that key.",
                self.deep
            ),
        ];
        if !self.combos.is_empty() {
            lines.push(format!("Deep combos: {}", self.combos.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(" ")));
        }
        lines.extend(self.holder.lines());
        lines
    }
}
