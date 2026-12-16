//! The Apex Pro: the whole keyboard to scale, its keys' actuation and rapid trigger, bindings, lighting, setups and
//! shortcuts, its screen, and every key filling as it's pressed. Everything goes through apex-analog and apex-oledd.

pub mod controller;
pub mod device;
pub mod plate;
pub mod screen;
pub mod stream;
pub mod words;

mod act;
mod bind;
mod load;
mod pick;
mod show_screen;
pub mod view;
mod view_panels;
mod view_plate;

use crate::ask::{Confirm, Question};
use crate::pick::Picker;
use crate::runner::{Apply, Runner};
use crate::widgets::cap::Cap;
use crate::widgets::choice::Choice;
use crate::widgets::panel::Status;
use device::KeyboardDevice;
use plate::{DEPTHS, IRect, area, key_label, layout};
use screen::Screen;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use stream::DepthStream;
use words::{BIND_LAYERS, EFFECTS, FEATURES, OTHER_CONTROLS, SCREEN_MODES, SHORTCUT_KINDS};

const SCREEN_POLL: Duration = Duration::from_millis(400);

/// What a yes to a question goes on to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Save,
    DeletePreset(String),
}

/// How Save as new gets a name: asked for (a dialog), or given (tests). The answer and whether it was OK'd.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameAsk {
    Ask,
    Always(String, bool),
}

/// A drag across the plate: painting keys on (or off) as it goes, or a box from an empty spot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Paint { to: bool, last: (i32, i32) },
    Box { from: (i32, i32), before: HashSet<String> },
}

/// One line of the changed-bindings list: its text, and the key, label and layer its Remove puts back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub text: String,
    pub remove: Option<(String, String, String)>,
}

type Job = Runner<Box<dyn KeyboardDevice>, KeyboardPage>;
type ScreenJob = Runner<Box<dyn Screen>, KeyboardPage>;

#[allow(clippy::struct_excessive_bools)] // one for each switch and state on the page
pub struct KeyboardPage {
    runner: Job,
    screen_runner: ScreenJob,
    pub confirm: Confirm,
    pub asking: Option<Question<Then>>,
    pub name_ask: NameAsk,
    /// Save as new's dialog, while it's open: the name so far.
    pub naming: Option<String>,
    stream: Option<DepthStream>,
    stream_command: Option<Vec<String>>,
    screen_busy: bool,
    next_screen: Option<Instant>,
    pub screen_fb: Option<String>,
    pub screen_image: Option<Vec<u8>>,
    pub settings: Map<String, Value>,
    pub caps: Vec<(String, Cap)>,
    pub geometry: Vec<IRect>,
    pub picked: HashSet<String>,
    pub drag: Option<Drag>,
    pub band: Option<IRect>,
    pressed: HashSet<String>,
    pub shortcuts: Map<String, Value>,
    pub mode: &'static str,
    pub bindings: Option<steelmc_common::Json>,
    bindings_original: Option<steelmc_common::Json>,
    pub controller_config: Value,
    pub controller_on: bool,
    bind_control: Option<String>,
    pub connection: String,
    pub firmware: String,
    pub retry: bool,
    pub content: bool,
    pub save_enabled: bool,
    pub status: Status,
    pub selection_label: String,
    pub set_depth_text: String,
    pub pick_enabled: bool,
    pub depth: usize,
    pub rapid_distance: f64,
    pub rapid_tap: bool,
    pub rapid_tap_enabled: bool,
    pub rapid_tap_tip: String,
    pub rapid_pairs: String,
    pub report: String,
    pub bindings_enabled: bool,
    pub bindings_tip: String,
    pub bind_title: String,
    pub bind_layer: Choice<String>,
    pub bind_other: Choice<Option<String>>,
    pub deep_row: bool,
    pub deep_depth: Choice<f64>,
    pub deep_set_enabled: bool,
    pub bind_apply_enabled: bool,
    pub bind_note: String,
    pub bind_undo_enabled: bool,
    pub bind_picker: Picker,
    pub changed_title: String,
    pub changed: Vec<Changed>,
    pub ss_color: String,
    pub effect: Choice<usize>,
    pub effect_color: String,
    pub features: Vec<(String, bool)>,
    pub jobs_label: String,
    pub turn_off: Vec<(String, String)>,
    pub preset: Choice<String>,
    pub shortcut_key: String,
    pub shortcut_kind: Choice<String>,
    pub shortcut_value: String,
    pub shortcut_save_enabled: bool,
    pub shortcut_remove_enabled: bool,
    pub shortcut_list: String,
    pub screen_state: String,
    pub screen_mode: Choice<String>,
    pub screen_power: String,
    pub screen_enabled: bool,
    pub screen_text: String,
}

pub const RAPID_TIP: &str = "Rapid tap: of two keys held together, the last one pressed wins. Hold A, press D, and only D \
                             counts until you let go of it, for clean strafing. Pairs like A/D W/S; A/D:first makes A \
                             always win, :second D, :neither cancels both. SteelSeries + Q on the keyboard turns it on \
                             and off too.";

fn choice_of(items: &[(&str, &str)]) -> Choice<String> {
    Choice::new(items.iter().map(|(label, value)| ((*label).to_owned(), (*value).to_owned())))
}

impl KeyboardPage {
    pub fn new(runner: Job, screen_runner: ScreenJob, confirm: Confirm, stream_command: Option<Vec<String>>) -> Self {
        let keys = layout();
        let caps =
            keys.iter().map(|(name, ..)| ((*name).to_owned(), Cap { inert: true, ..Cap::new(&key_label(name)) }));
        let mut deep_depth = Choice::new(std::iter::once(("the bottom (off)".to_owned(), 0.0)));
        deep_depth.items.extend(DEPTHS.iter().map(|mm| (format!("{mm:.1} mm"), *mm)));
        let mut other = Choice::new(std::iter::once(("Or pick another control".to_owned(), None)));
        other.items.extend(OTHER_CONTROLS.iter().map(|(label, name)| ((*label).to_owned(), Some((*name).to_owned()))));
        let mut page = KeyboardPage {
            runner,
            screen_runner,
            confirm,
            asking: None,
            name_ask: NameAsk::Ask,
            naming: None,
            stream: None,
            stream_command,
            screen_busy: false,
            next_screen: None,
            screen_fb: None,
            screen_image: None,
            settings: Map::new(),
            caps: caps.collect(),
            geometry: keys.iter().map(|&(_, x, y, w, h)| area(x, y, w, h)).collect(),
            picked: HashSet::new(),
            drag: None,
            band: None,
            pressed: HashSet::new(),
            shortcuts: Map::new(),
            mode: "actuation",
            bindings: None,
            bindings_original: None,
            controller_config: controller::defaults(),
            controller_on: false,
            bind_control: None,
            connection: "Looking for the keyboard".to_owned(),
            firmware: String::new(),
            retry: false,
            content: true,
            save_enabled: true,
            status: Status::default(),
            selection_label: "Pick keys to change".to_owned(),
            set_depth_text: "Set actuation".to_owned(),
            pick_enabled: false,
            depth: plate::DEFAULT_DEPTH,
            rapid_distance: 0.2,
            rapid_tap: false,
            rapid_tap_enabled: true,
            rapid_tap_tip: RAPID_TIP.to_owned(),
            rapid_pairs: "A/D".to_owned(),
            report: String::new(),
            bindings_enabled: true,
            bindings_tip: String::new(),
            bind_title: "Pick a key to rebind".to_owned(),
            bind_layer: choice_of(&BIND_LAYERS),
            bind_other: other,
            deep_row: false,
            deep_depth,
            deep_set_enabled: false,
            bind_apply_enabled: false,
            bind_note: String::new(),
            bind_undo_enabled: false,
            bind_picker: Picker::new(&words::bind_action_kinds(), crate::mouse::KEY_PRESETS[0]),
            changed_title: "Your bindings".to_owned(),
            changed: Vec::new(),
            ss_color: "ff2000".to_owned(),
            effect: Choice::new(EFFECTS.iter().enumerate().map(|(i, (label, ..))| ((*label).to_owned(), i))),
            effect_color: "ffffff".to_owned(),
            features: FEATURES.iter().map(|(name, ..)| ((*name).to_owned(), false)).collect(),
            jobs_label: String::new(),
            turn_off: Vec::new(),
            preset: Choice { items: Vec::new(), index: None },
            shortcut_key: "Pick one key".to_owned(),
            shortcut_kind: Choice::new(
                SHORTCUT_KINDS.iter().map(|(label, kind, _)| ((*label).to_owned(), (*kind).to_owned())),
            ),
            shortcut_value: String::new(),
            shortcut_save_enabled: false,
            shortcut_remove_enabled: false,
            shortcut_list: String::new(),
            screen_state: String::new(),
            screen_mode: choice_of(&SCREEN_MODES),
            screen_power: "Turn screen off".to_owned(),
            screen_enabled: true,
            screen_text: String::new(),
        };
        page.selection_changed();
        page
    }

    /// Apply finished calls, and the ones they start in turn when those finish straight away.
    pub fn pump(&mut self) {
        loop {
            let mut done = self.runner.finished();
            done.extend(self.screen_runner.finished());
            if done.is_empty() {
                return;
            }
            for apply in done {
                apply(self);
            }
        }
    }

    fn submit(&mut self, job: impl FnOnce(&mut Box<dyn KeyboardDevice>) -> Apply<KeyboardPage> + Send + 'static) {
        self.runner.submit(job);
    }

    fn submit_screen(&mut self, job: impl FnOnce(&mut Box<dyn Screen>) -> Apply<KeyboardPage> + Send + 'static) {
        self.screen_runner.submit(job);
    }

    pub fn cap(&self, name: &str) -> &Cap {
        &self.caps.iter().find(|(n, _)| n == name).expect("a key on the plate").1
    }

    fn cap_mut(&mut self, name: &str) -> &mut Cap {
        &mut self.caps.iter_mut().find(|(n, _)| n == name).expect("a key on the plate").1
    }

    /// The keys picked on the plate, in the plate's order.
    pub fn selected_keys(&self) -> Vec<String> {
        self.caps.iter().filter(|(n, _)| self.picked.contains(n)).map(|(n, _)| n.clone()).collect()
    }

    /// The stream, the screen poll and finished calls, while the page is on screen. When to look again.
    pub fn tick(&mut self, visible: bool) -> Option<Instant> {
        self.watch(visible);
        self.pump();
        let retry = self.stream.as_ref().and_then(DepthStream::retry_at);
        let stream = self.stream.as_ref().map(|_| Instant::now() + Duration::from_millis(16)).filter(|_| visible);
        [self.next_screen, retry, stream].into_iter().flatten().min()
    }

    fn watch(&mut self, visible: bool) {
        if !visible {
            if let Some(depths) = self.stream.as_mut().and_then(DepthStream::stop) {
                self.show_depths(&depths);
            }
            self.next_screen = None;
            return;
        }
        if let Some(command) = self.stream_command.clone() {
            let stream = self.stream.get_or_insert_with(|| DepthStream::new(command, stream::RETRY));
            stream.start();
            if let Some(depths) = stream.poll() {
                self.show_depths(&depths);
            }
        }
        if self.next_screen.is_none_or(|at| Instant::now() >= at) {
            self.next_screen = Some(Instant::now() + SCREEN_POLL);
            self.poll_screen();
        }
    }

    /// Fill each key to how far it's pressed. Keys that came up since last time go back to empty.
    pub fn show_depths(&mut self, depths: &Map<String, Value>) {
        let names: Vec<String> = self.pressed.iter().cloned().chain(depths.keys().cloned()).collect();
        for name in names {
            if let Some((_, cap)) = self.caps.iter_mut().find(|(n, _)| *n == name).filter(|(_, c)| !c.inert) {
                cap.live_mm = depths.get(&name).and_then(Value::as_f64).unwrap_or(0.0);
            }
        }
        self.pressed = depths.keys().cloned().collect();
    }
}
