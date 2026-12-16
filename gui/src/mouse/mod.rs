//! The Aerox 9 Wireless: its buttons, DPI stages, polling, power and lighting. Changes apply right away and last
//! until the mouse powers off, unless saved. The page keeps what it loaded first, so they can be undone.

pub mod device;
pub mod view;

use crate::ask::{Confirm, Question, Timer};
use crate::pick::Picker;
use crate::runner::{Apply, Runner};
use crate::text::{capitalize, timer_label};
use crate::widgets::cap::Cap;
use crate::widgets::choice::Choice;
use crate::widgets::panel::Status;
use aerox::Error;
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};

/// Physical order on the side grid, from GG's button numbering: three across, four down.
pub const SIDE_GRID: [[&str; 3]; 4] = [
    ["side 1", "side 2", "side 3"],
    ["side 4", "side 5", "side 6"],
    ["side 7", "side 8", "side 9"],
    ["side 10", "side 11", "side 12"],
];
pub const TOP_BUTTONS: [&str; 8] =
    ["left", "middle", "right", "tilt left", "tilt right", "dpi", "wheel up", "wheel down"];
pub const ACTION_KINDS: [(&str, &str); 9] = [
    ("Keyboard keys", "keys"),
    ("Mouse button", "mouse"),
    ("Next DPI stage", "dpi"),
    ("Scroll up", "scroll-up"),
    ("Scroll down", "scroll-down"),
    ("Tilt left", "tilt-left"),
    ("Tilt right", "tilt-right"),
    ("Media key", "media"),
    ("Nothing", "none"),
];
pub const KEY_PRESETS: [&str; 17] = [
    "alt+tab",
    "ctrl+c",
    "ctrl+v",
    "ctrl+x",
    "ctrl+z",
    "ctrl+shift+z",
    "ctrl+w",
    "ctrl+t",
    "ctrl+shift+t",
    "alt+f4",
    "meta",
    "esc",
    "enter",
    "printscreen",
    "f13",
    "f14",
    "f15",
];
const POLL: Duration = Duration::from_secs(20);

pub fn button_label(name: &str) -> String {
    let named = [
        ("left", "Left"),
        ("right", "Right"),
        ("middle", "Wheel click"),
        ("tilt left", "Tilt left"),
        ("tilt right", "Tilt right"),
        ("dpi", "DPI button"),
        ("wheel up", "Wheel up"),
        ("wheel down", "Wheel down"),
    ];
    named.iter().find(|(n, _)| *n == name).map_or_else(|| capitalize(name), |(_, label)| (*label).to_owned())
}

/// The mouse, opened for each call so `aerox` in a terminal can use it in between.
pub trait MouseDevice: Send {
    fn read(&mut self) -> Result<Value, Error>;
    fn battery(&mut self) -> Result<Value, Error>;
    /// A change, or `Call::Buttons`, which gives the buttons back.
    fn call(&mut self, call: &Call) -> Result<Value, Error>;
    fn undo(&mut self, backup: &Value) -> Result<(), Error>;
}

/// What the page asks of the mouse.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    SetStage(i64),
    SetDpi(Vec<i64>, i64),
    SetPolling(i64),
    SetSleepMs(i64),
    SetLowPower(bool),
    SetLighting { brightness: i64, idle_brightness: i64, smart: bool, idle_timeout_ms: i64 },
    SetReactive { enabled: bool, random: bool, color: String },
    SetZoneColors(usize, String),
    ClearZoneColors,
    Bind(String, [u8; 5]),
    Buttons,
    Save,
}

impl Call {
    /// As `[method, args, kwargs]`, the way the recordings write calls.
    pub fn to_json(&self) -> Value {
        match self {
            Call::SetStage(stage) => json!(["set_stage", [stage], {}]),
            Call::SetDpi(dpis, current) => json!(["set_dpi", [dpis, current], {}]),
            Call::SetPolling(hz) => json!(["set_polling", [hz], {}]),
            Call::SetSleepMs(ms) => json!(["set_sleep_ms", [ms], {}]),
            Call::SetLowPower(on) => json!(["set_low_power", [on], {}]),
            Call::SetLighting { brightness, idle_brightness, smart, idle_timeout_ms } => json!(["set_lighting", [], {
                "brightness": brightness, "idle_brightness": idle_brightness, "smart": smart,
                "idle_timeout_ms": idle_timeout_ms}]),
            Call::SetReactive { enabled, random, color } => {
                json!(["set_reactive", [], {"enabled": enabled, "random": random, "color": color}])
            }
            Call::SetZoneColors(zone, color) => json!(["set_zone_colors", [{zone.to_string(): color}], {}]),
            Call::ClearZoneColors => json!(["clear_zone_colors", [], {}]),
            Call::Bind(name, record) => json!(["bind", [name, aerox::protocol::hex(record)], {}]),
            Call::Buttons => json!(["buttons", [], {}]),
            Call::Save => json!(["save", [], {}]),
        }
    }
}

/// What a finished change does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Nothing,
    ReloadButtons,
}

type Job = Runner<Box<dyn MouseDevice>, MousePage>;

#[allow(clippy::struct_excessive_bools)] // one for each check box and switch on the page
pub struct MousePage {
    runner: Job,
    pub confirm: Confirm,
    pub asking: Option<Question<()>>,
    pub connected: bool,
    pub dirty: bool,
    pub backup: Option<Value>,
    buttons: Map<String, Value>,
    pub selected: Option<String>,
    pub dpi_timer: Timer,
    pub light_timer: Timer,
    next_poll: Option<Instant>,
    pub connection: String,
    pub firmware: String,
    pub battery: String,
    pub meter: (u8, bool, String),
    pub retry: bool,
    pub content: bool,
    pub status: Status,
    pub stages: [i64; 5],
    pub stage_used: [bool; 5],
    pub stage_checked: Option<usize>,
    pub stage_count: Choice<i64>,
    pub polling: Choice<i64>,
    pub sleep: Choice<i64>,
    pub idle_timeout: Choice<i64>,
    pub low_power: bool,
    pub brightness: i64,
    pub idle_brightness: i64,
    pub smart: bool,
    pub reactive: bool,
    pub reactive_random: bool,
    pub reactive_color: String,
    pub zones: [String; 3],
    pub caps: Vec<(String, Cap)>,
    pub editing: String,
    pub bind_text: String,
    pub bind_enabled: bool,
    pub default_enabled: bool,
    pub picker: Picker,
    pub save_enabled: bool,
    pub undo_enabled: bool,
}

fn timers() -> Choice<i64> {
    let step = i64::from(aerox::protocol::TIMER_STEP_MS);
    Choice::new((0..=i64::from(aerox::protocol::TIMER_MAX_MS) / step).map(|i| (timer_label(i * step), i * step)))
}

fn caps() -> Vec<(String, Cap)> {
    let side = SIDE_GRID.iter().flatten().map(|name| ((*name).to_owned(), Cap::new(&name[5..])));
    let top = TOP_BUTTONS.iter().map(|name| ((*name).to_owned(), Cap::new(&button_label(name))));
    side.chain(top).collect()
}

impl MousePage {
    pub fn new(runner: Job, confirm: Confirm) -> MousePage {
        let mut polling: Vec<i64> = aerox::protocol::POLLING_HZ.iter().map(|(_, hz)| i64::from(*hz)).collect();
        polling.sort_unstable_by(|a, b| b.cmp(a));
        MousePage {
            runner,
            confirm,
            asking: None,
            connected: false,
            dirty: false,
            backup: None,
            buttons: Map::new(),
            selected: None,
            dpi_timer: Timer::new(400),
            light_timer: Timer::new(300),
            next_poll: None,
            connection: "Looking for the mouse".to_owned(),
            firmware: String::new(),
            battery: String::new(),
            meter: (0, false, String::new()),
            retry: false,
            content: true,
            status: Status::default(),
            stages: [100; 5],
            stage_used: [true; 5],
            stage_checked: None,
            stage_count: Choice::new((1..=5).map(|n| (format!("{n} stage{}", if n > 1 { "s" } else { "" }), n))),
            polling: Choice::new(polling.into_iter().map(|hz| (format!("{hz} Hz"), hz))),
            sleep: timers(),
            idle_timeout: timers(),
            low_power: false,
            brightness: 0,
            idle_brightness: 0,
            smart: false,
            reactive: false,
            reactive_random: false,
            reactive_color: "ffffff".to_owned(),
            zones: ["000000".to_owned(), "000000".to_owned(), "000000".to_owned()],
            caps: caps(),
            editing: "Pick a button above".to_owned(),
            bind_text: "Bind".to_owned(),
            bind_enabled: false,
            default_enabled: false,
            picker: Picker::new(&ACTION_KINDS, KEY_PRESETS[0]),
            save_enabled: false,
            undo_enabled: false,
        }
    }

    /// Apply finished calls, and the ones they start in turn when those finish straight away.
    pub fn pump(&mut self) {
        loop {
            let done = self.runner.finished();
            if done.is_empty() {
                return;
            }
            for apply in done {
                apply(self);
            }
        }
    }

    /// Timers and the battery poll, while the page is on screen. When to look again.
    pub fn tick(&mut self, visible: bool) -> Option<Instant> {
        let now = Instant::now();
        self.fire_timers(Some(now));
        match (visible, self.next_poll) {
            (false, _) => self.next_poll = None,
            (true, None) => self.next_poll = Some(now + POLL),
            (true, Some(at)) if now >= at => {
                self.next_poll = Some(now + POLL);
                self.poll();
            }
            _ => {}
        }
        self.pump();
        [self.dpi_timer.due(), self.light_timer.due(), self.next_poll].into_iter().flatten().min()
    }

    /// Send what the timers hold back, when they're due (`now`), or straight away (None).
    pub fn fire_timers(&mut self, now: Option<Instant>) {
        if self.dpi_timer.fire(now) {
            self.apply_dpi();
        }
        if self.light_timer.fire(now) {
            self.apply_lighting();
        }
        self.pump();
    }

    pub fn cap(&self, name: &str) -> &Cap {
        &self.caps.iter().find(|(n, _)| n == name).expect("a button on the page").1
    }

    fn cap_mut(&mut self, name: &str) -> &mut Cap {
        &mut self.caps.iter_mut().find(|(n, _)| n == name).expect("a button on the page").1
    }

    fn submit(&mut self, job: impl FnOnce(&mut Box<dyn MouseDevice>) -> Apply<MousePage> + Send + 'static) {
        self.runner.submit(job);
    }
}

mod change;
mod load;
