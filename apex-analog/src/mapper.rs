//! Turns key depths into controller, pedal, axis, mouse, keystroke, macro and command output. Each device is made
//! only if a rule needs it.

use crate::Error;
use crate::effects::SharedInputs;
use crate::holder::{Depths, Holder, KeyHolder, Process, in_channel_order, lock};
use crate::keys::key_name;
use crate::lights::{Board, Lighting, Rgb, clear};
use crate::mapping::{
    MacroEvent, Mapping, SHORTCUT_DOWN, SHORTCUT_HOLD, SHORTCUT_TAKEN, SS_TAP_SECONDS, Target, compile_macro,
    expand_maps,
};
use crate::vdev::{Axes, Gamepad, Mouse, PEDALS, Pedals, STICKS, TRIGGERS, Value};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How `map` shapes depth into output.
pub struct MapOptions<'a> {
    pub deadzone: f64,
    pub full: f64,
    pub curve: f64,
    pub rapid: f64,
    pub mouse_speed: f64,
    pub wheel_speed: f64,
    pub tap_rate: f64,
    pub run_rate: f64,
    pub grab: bool,
    pub pause_key: Option<&'a str>,
    pub toggle: Option<&'a str>,
}

impl Default for MapOptions<'_> {
    fn default() -> Self {
        MapOptions {
            deadzone: 0.3,
            full: 3.5,
            curve: 1.0,
            rapid: 0.0,
            mouse_speed: 1200.0,
            wheel_speed: 15.0,
            tap_rate: 20.0,
            run_rate: 8.0,
            grab: true,
            pause_key: Some("PAUSE"),
            toggle: None,
        }
    }
}

fn get<T: Copy>(list: &[(String, T)], key: &str) -> Option<T> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
}

fn put<K: PartialEq + Clone, T>(list: &mut Vec<(K, T)>, key: &K, value: T) {
    match list.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = value,
        None => list.push((key.clone(), value)),
    }
}

pub struct Mapper {
    holder: KeyHolder,
    pub maps: Vec<Mapping>,
    deadzone: f64,
    full: f64,
    curve: f64,
    mouse_speed: f64,
    wheel_speed: f64,
    tap_rate: f64,
    run_rate: f64,
    pub toggle: Option<&'static str>,
    toggle_down: bool,
    held: Vec<&'static str>,
    ss_taps: Vec<usize>,
    /// Seconds SS has been down, and whether anything else was pressed meanwhile.
    ss_held_for: Option<f64>,
    ss_spoiled: bool,
    pub pads: Vec<(u8, Gamepad)>,
    pub pedals: Option<Pedals>,
    pub axes: Option<Axes>,
    pub mouse: Option<Mouse>,
    macros: Vec<(String, Vec<MacroEvent>)>,
    playing: Option<Box<dyn Process>>,
    /// The command each rule last started.
    processes: Vec<Option<Box<dyn Process>>>,
    remainder: Vec<(String, f64)>,
    buttons: Vec<(String, bool)>,
    /// What each output was last set to, for the screen.
    pub values: Vec<(String, Value)>,
}

fn axis_numbers(maps: &[Mapping], halves: bool) -> BTreeSet<u32> {
    maps.iter()
        .filter_map(|m| match m.target {
            Target::Axis(n, sign) if (sign != 0) == halves => Some(n),
            _ => None,
        })
        .collect()
}

impl Mapper {
    pub fn new(
        rules: &[String],
        o: &MapOptions,
        macros_path: &Path,
        inputs: &SharedInputs,
        sleep: fn(Duration),
    ) -> Result<Mapper, Error> {
        let mut holder = KeyHolder::new(o.grab, o.pause_key, inputs.clone(), sleep)?;
        if o.full <= o.deadzone {
            return Err(Error::Invalid("--full must be deeper than --deadzone".to_owned()));
        }
        let maps = expand_maps(rules).iter().map(|m| Mapping::parse(m, o.rapid)).collect::<Result<Vec<_>, _>>()?;
        if maps.is_empty() {
            return Err(Error::Invalid("nothing to map. Try: apex-analog map drive".to_owned()));
        }
        let toggle = o.toggle.filter(|t| !t.is_empty()).map(key_name).transpose()?;
        if let Some(toggle) = toggle.filter(|t| SHORTCUT_TAKEN.contains(t) || *t == SHORTCUT_HOLD) {
            return Err(Error::Invalid(format!("SS+{toggle} belongs to the keyboard. Pick another key for --toggle.")));
        }
        let extra: Vec<&'static str> = toggle.map_or_else(Vec::new, |t| vec![t, SHORTCUT_HOLD]);
        holder.keys =
            in_channel_order(maps.iter().map(|m| m.key).chain(maps.iter().filter_map(|m| m.chord)).chain(extra));
        let held = in_channel_order(maps.iter().filter(|m| m.chord.is_none() && !m.ss_tap).map(|m| m.key));
        holder.want_grab = holder.want_grab && !held.is_empty(); // shortcuts never need to take the keyboard
        let (shared, whole) = (axis_numbers(&maps, true), axis_numbers(&maps, false));
        if let Some(both) = shared.intersection(&whole).next() {
            return Err(Error::Invalid(format!(
                "axis:{both} is used whole and as halves. Use axis:N on its own, or axis:N+ and axis:N-."
            )));
        }
        let macros = load_macros(&maps, macros_path)?;
        let mut pads = Vec::new();
        let players: BTreeSet<u8> = maps
            .iter()
            .filter(|m| matches!(m.target, Target::Stick(..) | Target::Trigger(_) | Target::Button(_)))
            .map(|m| m.player)
            .collect();
        let mut made = inputs.borrow_mut();
        for player in players {
            pads.push((player, Gamepad::new(&mut *made, &format!("Apex Analog Player {player} (Xbox 360 layout)"))?));
        }
        let has = |test: fn(&Target) -> bool| maps.iter().any(|m| test(&m.target));
        let pedals = if has(|t| matches!(t, Target::Pedal(_))) { Some(Pedals::new(&mut *made)?) } else { None };
        let axes = if has(|t| matches!(t, Target::Axis(..))) {
            Some(Axes::new(&mut *made, &shared.union(&whole).copied().collect(), &shared)?)
        } else {
            None
        };
        let mouse = if has(|t| matches!(t, Target::MouseAxis(..) | Target::MouseButton(_))) {
            Some(Mouse::new(&mut *made)?)
        } else {
            None
        };
        drop(made);
        holder.key_outputs = maps
            .iter()
            .filter_map(|m| match m.target {
                Target::Key(code) | Target::Tap(code) => Some(code),
                _ => None,
            })
            .collect();
        holder.key_outputs.extend(macros.iter().flat_map(|(_, events)| events.iter().map(|e| e.0)));
        Ok(Mapper {
            holder,
            ss_taps: (0..maps.len()).filter(|&i| maps[i].ss_tap).collect(),
            processes: maps.iter().map(|_| None).collect(),
            maps,
            deadzone: o.deadzone,
            full: o.full,
            curve: o.curve,
            mouse_speed: o.mouse_speed,
            wheel_speed: o.wheel_speed,
            tap_rate: o.tap_rate,
            run_rate: o.run_rate,
            toggle,
            toggle_down: false,
            held,
            ss_held_for: None,
            ss_spoiled: false,
            pads,
            pedals,
            axes,
            mouse,
            macros,
            playing: None,
            remainder: Vec::new(),
            buttons: Vec::new(),
            values: Vec::new(),
        })
    }

    /// Whether mapping is paused, shared with whatever shows it.
    pub fn paused_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.holder.paused)
    }

    pub fn has_key_outputs(&self) -> bool {
        !self.holder.key_outputs.is_empty()
    }

    pub fn has_ss_taps(&self) -> bool {
        !self.ss_taps.is_empty()
    }

    fn shape(&self, mm: f64) -> f64 {
        ((mm - self.deadzone) / (self.full - self.deadzone)).clamp(0.0, 1.0).powf(self.curve)
    }

    /// True on the frame SS comes back up after a quick press with nothing else pressed.
    fn ss_tap(&mut self, depths: &Depths, dt: f64) -> bool {
        let down = depth(depths, SHORTCUT_HOLD) >= SHORTCUT_DOWN;
        let others = depths.iter().any(|(k, mm)| *k != SHORTCUT_HOLD && *mm >= SHORTCUT_DOWN);
        if down {
            match self.ss_held_for.as_mut() {
                None => (self.ss_held_for, self.ss_spoiled) = (Some(0.0), others),
                Some(held) => {
                    *held += dt;
                    self.ss_spoiled = self.ss_spoiled || others || *held > SS_TAP_SECONDS;
                }
            }
            return false;
        }
        let tapped = self.ss_held_for.is_some_and(|held| !self.ss_spoiled && !others && held + dt <= SS_TAP_SECONDS);
        self.ss_held_for = None;
        tapped
    }

    /// How far a rule's key counts as pressed. A shortcut's key only counts if SS went down first.
    fn depth_of(&mut self, i: usize, depths: &Depths) -> f64 {
        let m = &mut self.maps[i];
        let mm = depth(depths, m.key);
        let Some(chord) = m.chord else { return mm };
        if depth(depths, chord) < SHORTCUT_DOWN || !m.ready {
            m.ready = mm < SHORTCUT_DOWN;
            return 0.0;
        }
        mm
    }

    /// How many repeats a rule has earned. The first comes as soon as the press starts counting.
    fn owed(&mut self, i: usize, rate: f64, dt: f64) -> u64 {
        let m = &mut self.maps[i];
        if rate <= 0.0 {
            (m.owed, m.active) = (0.0, false);
            return 0;
        }
        m.owed += rate * dt + if m.active { 0.0 } else { 1.0 };
        m.active = true;
        let whole = m.owed.trunc();
        m.owed -= whole;
        whole as u64
    }

    fn run(&mut self, i: usize, command: &str) {
        if self.processes[i].as_mut().is_none_or(|p| p.done()) {
            self.processes[i] = self.holder.inputs.borrow_mut().run(command);
        }
    }

    /// One macro at a time, so a held or repeated press can't pile them up.
    fn play(&mut self, name: &str) {
        let Some(keys) = &self.holder.virtual_keys else { return };
        if self.playing.as_mut().is_none_or(|p| p.done()) {
            let events = self.macros.iter().find(|(n, _)| n == name).map(|(_, e)| e.clone()).unwrap_or_default();
            self.playing = Some(self.holder.inputs.borrow_mut().play(Arc::clone(keys), events));
        }
    }

    /// A one-off: a keystroke pressed and let go, a macro, or a command.
    fn fire(&mut self, i: usize) {
        match self.maps[i].target.clone() {
            Target::Key(code) => {
                self.holder.send(code, 1);
                self.holder.send(code, 0);
            }
            Target::Macro(name) => self.play(&name),
            Target::Run(command) => self.run(i, &command),
            _ => {}
        }
    }

    /// SteelSeries + the toggle key turns everything off, so the keys type again, and on again.
    fn check_toggle(&mut self, toggle: &str, depths: &Depths, err: &mut dyn Write) {
        let pressed = ss_held(depths) && depth(depths, toggle) >= SHORTCUT_DOWN;
        if pressed && !self.toggle_down {
            let paused = !self.holder.paused();
            self.holder.set_paused(paused);
            let _ = writeln!(err, "{}", if paused { "Mapping off: the keys type again." } else { "Mapping on." });
        }
        self.toggle_down = pressed;
    }

    fn map(&mut self, depths: &Depths, dt: f64, err: &mut dyn Write) {
        if let Some(toggle) = self.toggle {
            self.check_toggle(toggle, depths, err);
        }
        let released: &Depths = &[];
        let depths = if self.holder.paused() { released } else { depths };
        if !self.ss_taps.is_empty() && self.ss_tap(depths, dt) {
            for i in self.ss_taps.clone() {
                self.fire(i);
            }
        }
        let mut frame = Frame::default();
        for i in 0..self.maps.len() {
            if !self.maps[i].ss_tap {
                let mm = self.depth_of(i, depths);
                self.add(i, mm, dt, &mut frame);
            }
        }
        self.send_outputs(frame);
    }

    /// Adds one rule's share of this frame, or fires its one-offs.
    fn add(&mut self, i: usize, mm: f64, dt: f64, frame: &mut Frame) {
        let amount = self.shape(mm);
        let player = self.maps[i].player;
        if !frame.pads.iter().any(|(p, _)| *p == player) {
            frame.pads.push((player, Vec::new()));
        }
        let slots = &mut frame.pads.iter_mut().find(|(p, _)| *p == player).expect("added above").1;
        let digital = |m: &mut Mapping| m.digital.as_mut().is_some_and(|d| d.update(mm));
        match self.maps[i].target.clone() {
            Target::Stick(name, sign) => {
                let value = level(get(slots, &name)) + f64::from(sign) * amount;
                put(slots, &name, Value::Level(value));
            }
            Target::Trigger(name) => {
                let value = level(get(slots, &name)).max(amount);
                put(slots, &name, Value::Level(value));
            }
            Target::Button(name) => {
                let value = digital(&mut self.maps[i]) || get(slots, &name) == Some(Value::On(true));
                put(slots, &name, Value::On(value));
            }
            Target::Pedal(name) => {
                let value = get(&frame.pedals, &name).unwrap_or(0.0).max(amount);
                put(&mut frame.pedals, &name, value);
            }
            Target::Axis(n, sign) if sign != 0 => {
                let value = find(&frame.shared, n).unwrap_or(0.0) + f64::from(sign) * amount;
                put(&mut frame.shared, &n, value);
            }
            Target::Axis(n, _) => {
                let value = find(&frame.axes, n).unwrap_or(0.0).max(amount);
                put(&mut frame.axes, &n, value);
            }
            Target::MouseAxis(axis, sign) => {
                let rate = if axis.contains("wheel") { self.wheel_speed } else { self.mouse_speed };
                let value = get(&frame.moves, &axis).unwrap_or(0.0) + f64::from(sign) * amount * rate * dt;
                put(&mut frame.moves, &axis, value);
            }
            Target::MouseButton(name) => {
                let value = digital(&mut self.maps[i]) || get(&frame.clicks, &name).unwrap_or(false);
                put(&mut frame.clicks, &name, value);
            }
            Target::Key(code) => {
                let value = digital(&mut self.maps[i]) || find(&frame.keys, code).unwrap_or(false);
                put(&mut frame.keys, &code, value);
            }
            Target::Macro(name) => {
                let state = digital(&mut self.maps[i]);
                if state && !self.maps[i].active {
                    self.play(&name);
                }
                self.maps[i].active = state;
            }
            Target::Tap(code) => {
                for _ in 0..self.owed(i, amount * self.tap_rate, dt) {
                    self.holder.send(code, 1);
                    self.holder.send(code, 0);
                }
            }
            Target::Run(command) => {
                let fire = if self.maps[i].chord.is_some() {
                    let state = digital(&mut self.maps[i]); // once per press, however long it's held
                    let fire = state && !self.maps[i].active;
                    self.maps[i].active = state;
                    fire
                } else {
                    self.owed(i, amount * self.run_rate, dt) > 0
                };
                if fire {
                    self.run(i, &command);
                }
            }
        }
    }

    fn send_outputs(&mut self, mut frame: Frame) {
        let mut values: Vec<(String, Value)> = Vec::new();
        for (player, pad) in &mut self.pads {
            let set = frame.pads.iter().find(|(p, _)| p == player).map_or(&[][..], |(_, v)| v.as_slice());
            let _ = pad.set(set);
            let prefix = if *player == 1 { String::new() } else { format!("p{player}:") };
            for (name, value) in set {
                put(&mut values, &format!("{prefix}{name}"), *value);
            }
        }
        if let Some(pedals) = self.pedals.as_mut() {
            pedals.set(&frame.pedals);
            for (name, value) in &frame.pedals {
                put(&mut values, name, Value::Level(*value));
            }
        }
        if let Some(axes) = self.axes.as_mut() {
            for &(number, rest) in &axes.rest {
                if rest > 0.0 {
                    let shared = find(&frame.shared, number).unwrap_or(0.0);
                    put(&mut frame.axes, &number, 0.5 + 0.5 * shared.clamp(-1.0, 1.0));
                } else if find(&frame.axes, number).is_none() {
                    frame.axes.push((number, 0.0));
                }
            }
            axes.set(&frame.axes);
            for (number, value) in &frame.axes {
                put(&mut values, &format!("axis:{number}"), Value::Level(*value));
            }
        }
        self.values = values;
        if let Some(mouse) = self.mouse.as_mut() {
            let mut whole: Vec<(String, i64)> = Vec::new();
            for (axis, amount) in &frame.moves {
                let total = get(&self.remainder, axis).unwrap_or(0.0) + amount;
                let count = total.trunc();
                whole.push((axis.clone(), count as i64));
                put(&mut self.remainder, axis, total - count);
            }
            mouse.rel(&whole);
            for (name, state) in &frame.clicks {
                if get(&self.buttons, name) != Some(*state) {
                    put(&mut self.buttons, name, *state);
                    mouse.button(name, *state);
                }
            }
        }
        if let Some(output) = &self.holder.virtual_keys {
            let mut output = lock(output);
            for &(code, state) in &frame.keys {
                if state != output.down.contains(&code) {
                    output.send(code, i32::from(state));
                }
            }
        }
    }
}

/// What every rule adds up to in one frame, by output, in the order the rules first name each.
#[derive(Default)]
struct Frame {
    pads: Vec<(u8, Vec<(String, Value)>)>,
    pedals: Vec<(String, f64)>,
    axes: Vec<(u32, f64)>,
    /// Axes two keys share, from -1 to 1.
    shared: Vec<(u32, f64)>,
    keys: Vec<(u16, bool)>,
    moves: Vec<(String, f64)>,
    clicks: Vec<(String, bool)>,
}

fn find<K: PartialEq + Copy, T: Copy>(list: &[(K, T)], key: K) -> Option<T> {
    list.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn level(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Level(v)) => v,
        Some(Value::On(b)) => f64::from(u8::from(b)),
        None => 0.0,
    }
}

fn depth(depths: &Depths, key: &str) -> f64 {
    depths.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, mm)| *mm)
}

pub fn ss_held(depths: &Depths) -> bool {
    depth(depths, SHORTCUT_HOLD) >= SHORTCUT_DOWN
}

/// The saved macros the rules fire, as key events.
fn load_macros(maps: &[Mapping], path: &Path) -> Result<Vec<(String, Vec<MacroEvent>)>, Error> {
    let wanted: BTreeSet<&str> = maps
        .iter()
        .filter_map(|m| match &m.target {
            Target::Macro(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let saved = crate::config::load_json(path).map_err(|e| Error::Apex(format!("{}: {e}", path.display())))?;
    let missing: Vec<&str> = wanted.iter().copied().filter(|n| saved.get(n).is_none()).collect();
    if !missing.is_empty() {
        return Err(Error::Invalid(format!(
            "No macro called {}. Save one with: apex-analog macro add NAME STEP...",
            missing.join(" ")
        )));
    }
    wanted
        .into_iter()
        .map(|name| {
            let steps = saved[name].as_array().cloned().unwrap_or_default();
            Ok((name.to_owned(), compile_macro(&steps)?))
        })
        .collect()
}

impl Holder for Mapper {
    fn keys(&self) -> &[&'static str] {
        &self.holder.keys
    }

    /// While SS is down with a tap rule waiting, every key, to see whether it's part of a combo.
    fn wants_every_key(&self) -> bool {
        !self.ss_taps.is_empty() && self.ss_held_for.is_some()
    }

    fn attach(&mut self, err: &mut dyn Write) -> Result<(), Error> {
        let held = self.held.clone();
        self.holder.attach(&held, err)
    }

    fn update(&mut self, depths: &Depths, dt: f64, err: &mut dyn Write) -> Result<(), Error> {
        self.map(depths, dt, err);
        Ok(())
    }

    fn release(&mut self, err: &mut dyn Write) -> Result<(), Error> {
        for m in &mut self.maps {
            if let Some(d) = m.digital.as_mut() {
                d.down = false;
            }
        }
        self.ss_held_for = None; // a keyboard that went away mid-press isn't a tap
        self.map(&[], 0.0, err);
        self.holder.stop_holding();
        Ok(())
    }

    fn close(&mut self, err: &mut dyn Write) -> Result<(), Error> {
        self.release(err)?;
        if let Some(playing) = self.playing.as_mut() {
            playing.wait();
        }
        self.pads.clear();
        self.pedals = None;
        self.axes = None;
        self.mouse = None;
        self.holder.close_keys();
        Ok(())
    }

    fn lines(&self, rate: f64) -> Vec<String> {
        let rules: Vec<&str> = self.maps.iter().map(|m| m.text.as_str()).collect();
        let mut lines = vec![format!("apex-analog  {rate:.0} updates/s  {}", rules.join(" ")), String::new()];
        for (name, value) in &self.values {
            let bare = name.rsplit(':').next().unwrap_or(name);
            let amount = level(Some(*value));
            if STICKS.iter().any(|(n, _)| *n == bare) {
                let half = 20;
                let left = (20.0 * (-amount).max(0.0)) as usize;
                let right = (20.0 * amount.max(0.0)) as usize;
                lines.push(format!(
                    "{name:10}|{}{}|{}{}| {amount:+.2}",
                    " ".repeat(half - left.min(half)),
                    "#".repeat(left),
                    "#".repeat(right),
                    " ".repeat(half - right.min(half))
                ));
            } else if TRIGGERS.iter().chain(&PEDALS).any(|(n, _)| *n == bare) {
                let n = (41.0 * amount) as usize;
                lines.push(format!("{name:10}|{}{}| {amount:.2}", "#".repeat(n), " ".repeat(41 - n.min(41))));
            } else {
                lines.push(format!("{name:10}{}", if amount == 0.0 { "off" } else { "ON" }));
            }
        }
        if self.mouse.is_some() {
            lines.push("mouse is live".to_owned());
        }
        if self.has_key_outputs() {
            lines.push("keystrokes are live".to_owned());
        }
        lines.extend(self.holder.lines());
        lines
    }
}

/// While the SteelSeries key is held, lights the toggle key: one colour while mapping is on, another while it's off.
pub struct ToggleGlow {
    toggle: &'static str,
    paused: Arc<AtomicBool>,
    on: Rgb,
    off: Rgb,
    then: Option<Box<dyn Lighting>>,
    shown: Option<Rgb>,
}

impl ToggleGlow {
    pub fn new(
        toggle: &'static str,
        paused: Arc<AtomicBool>,
        on: Rgb,
        off: Rgb,
        then: Option<Box<dyn Lighting>>,
    ) -> Self {
        ToggleGlow { toggle, paused, on, off, then, shown: None }
    }
}

impl Lighting for ToggleGlow {
    fn start(&mut self, kb: &mut Board) -> Result<(), Error> {
        if let Some(then) = self.then.as_mut() {
            then.start(kb)?;
        }
        Ok(())
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        if let Some(then) = self.then.as_mut() {
            then.update(kb, depths, now)?;
        }
        let want = ss_held(depths).then(|| if self.paused.load(Ordering::Relaxed) { self.off } else { self.on });
        if want != self.shown {
            match want {
                Some(color) => kb.set_colors(&[(self.toggle.to_owned(), color)])?,
                None => kb.clear_colors()?,
            }
            self.shown = want;
        }
        Ok(())
    }

    fn stop(&mut self, kb: &mut Board) -> Result<(), Error> {
        if self.shown.take().is_some() {
            clear(kb)?;
        }
        if let Some(then) = self.then.as_mut() {
            then.stop(kb)?;
        }
        Ok(())
    }
}
