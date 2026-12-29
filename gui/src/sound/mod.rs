pub mod device;
pub mod view;

use crate::runner::{Apply, Runner};
use crate::widgets::choice::Choice;
use crate::widgets::panel::Status;
use serde_json::Value;
use std::time::{Duration, Instant};
use steelmc_audio::cli::Change;
use steelmc_audio::control::{Endpoint, Running};
use steelmc_audio::eq::{Bands, LIMIT, MIC_PRESETS, OUTPUT_PRESETS, preset_name};
use steelmc_audio::mix::Mix;
use steelmc_audio::settings::Settings;

const POLL: Duration = Duration::from_secs(2);
pub const GAIN_LIMIT: i64 = (LIMIT * 10.0) as i64;
const APPLIED: &str = "Changes apply right away. Nothing is changed on the headset itself.";

#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub settings: Settings,
    pub running: Option<Running>,
    pub outputs: Vec<Endpoint>,
    pub mics: Vec<Endpoint>,
    pub at_login: bool,
}

pub trait SoundDevice: Send {
    fn hear(&mut self) -> Result<Heard, String>;
    fn turn(&mut self, on: bool) -> Result<(), String>;
    fn change(&mut self, change: Change) -> Result<(), String>;
    fn start_at_login(&mut self, on: bool) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Off,
    Named(&'static str),
    Own,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Output,
    Mic,
}

pub struct Equalizer {
    presets: &'static [(&'static str, Bands)],
    pub preset: Choice<Preset>,
    pub gains: [i64; 10],
}

type Job = Runner<Box<dyn SoundDevice>, SoundPage>;

#[allow(clippy::struct_excessive_bools)] // one for each switch on the page
pub struct SoundPage {
    runner: Job,
    next_poll: Option<Instant>,
    pub held: bool,
    pub content: bool,
    pub retry: bool,
    pub on: bool,
    pub turning: bool,
    pub title: String,
    pub detail: String,
    pub status: Status,
    pub at_login: bool,
    pub output: Choice<Option<String>>,
    pub mic: Choice<Option<String>>,
    pub mix: bool,
    pub mix_text: String,
    pub balance: i64,
    pub balance_enabled: bool,
    pub output_eq: Equalizer,
    pub mic_eq: Equalizer,
}

impl Equalizer {
    fn new(presets: &'static [(&'static str, Bands)]) -> Equalizer {
        let mut preset = Choice::new([("Off".to_owned(), Preset::Off)]);
        preset.items.extend(presets.iter().map(|(name, _)| (capitalized(name), Preset::Named(name))));
        Equalizer { presets, preset, gains: [0; 10] }
    }

    fn show(&mut self, bands: Option<&Bands>) {
        self.gains = bands.map_or([0; 10], |b| b.map(|gain| (gain * 10.0).round() as i64));
        let preset = bands.map_or(Preset::Off, |b| preset_name(b, self.presets).map_or(Preset::Own, Preset::Named));
        self.preset.items.truncate(1 + self.presets.len());
        self.preset.show_value(&preset, |_| "Your own".to_owned());
    }

    fn picked(&mut self) -> Option<Bands> {
        match self.preset.value().copied()? {
            Preset::Off => None,
            Preset::Named(name) => self.presets.iter().find(|(n, _)| *n == name).map(|(_, bands)| *bands),
            Preset::Own => Some(self.bands()),
        }
    }

    fn bands(&self) -> Bands {
        self.gains.map(|gain| gain as f64 / 10.0)
    }
}

fn capitalized(name: &str) -> String {
    name[..1].to_uppercase() + &name[1..]
}

impl SoundPage {
    pub fn new(runner: Job) -> SoundPage {
        SoundPage {
            runner,
            next_poll: None,
            held: false,
            content: false,
            retry: false,
            on: false,
            turning: false,
            title: "Looking for PipeWire".to_owned(),
            detail: String::new(),
            status: Status::default(),
            at_login: false,
            output: Choice::new([("The SteelSeries headset".to_owned(), None)]),
            mic: Choice::new([("The headset's own".to_owned(), None)]),
            mix: true,
            mix_text: String::new(),
            balance: 0,
            balance_enabled: true,
            output_eq: Equalizer::new(&OUTPUT_PRESETS),
            mic_eq: Equalizer::new(&MIC_PRESETS),
        }
    }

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

    pub fn tick(&mut self, visible: bool) -> Option<Instant> {
        let now = Instant::now();
        match (visible, self.next_poll) {
            (false, _) => self.next_poll = None,
            (true, None) => {
                self.next_poll = Some(now + POLL);
                self.refresh();
            }
            (true, Some(at)) if now >= at => {
                self.next_poll = Some(now + POLL);
                self.refresh();
            }
            _ => {}
        }
        self.pump();
        self.next_poll
    }

    fn submit(&mut self, job: impl FnOnce(&mut Box<dyn SoundDevice>) -> Apply<SoundPage> + Send + 'static) {
        self.runner.submit(job);
    }

    pub fn refresh(&mut self) {
        self.submit(|sound| {
            let heard = sound.hear();
            Box::new(move |page: &mut SoundPage| match heard {
                Ok(heard) => page.show_heard(&heard),
                Err(e) => page.lost(e),
            })
        });
    }

    fn lost(&mut self, error: String) {
        self.content = false;
        self.retry = true;
        "PipeWire not reachable".clone_into(&mut self.title);
        self.detail.clear();
        self.status.say(error, "bad");
    }

    fn show_heard(&mut self, heard: &Heard) {
        let settings = &heard.settings;
        if !self.content {
            self.status.say(APPLIED, "");
        }
        self.content = true;
        self.retry = false;
        self.on = settings.on && heard.running.is_some();
        self.show_running(heard.running.as_ref().and_then(|r| r.state.as_ref()), settings.balance);
        // a slider being dragged would jump back to what was last saved
        if self.held {
            return;
        }
        self.at_login = heard.at_login;
        offer(&mut self.output, &heard.outputs, settings.output.as_ref());
        offer(&mut self.mic, &heard.mics, settings.mic.as_ref());
        self.mix = settings.mix;
        self.balance = i64::from(settings.balance);
        self.output_eq.show(settings.eq.as_ref());
        self.mic_eq.show(settings.mic_eq.as_ref());
    }

    fn show_running(&mut self, state: Option<&Value>, balance: i8) {
        let field = |key: &str| state.and_then(|s| s.get(key));
        let playing = field("running") == Some(&Value::Bool(true));
        let output = field("output").and_then(Value::as_str).unwrap_or_default();
        self.detail.clear();
        if !self.on {
            "Off".clone_into(&mut self.title);
        } else if playing {
            self.title = format!("Playing to {output}");
        } else if output.is_empty() {
            "Waiting for the headset".clone_into(&mut self.title);
            "Plug it in, or pick another output.".clone_into(&mut self.detail);
        } else {
            "Waiting".clone_into(&mut self.title);
            field("note").and_then(Value::as_str).unwrap_or_default().clone_into(&mut self.detail);
        }
        let mixer = field("mix").and_then(Value::as_str).filter(|_| self.on);
        self.balance_enabled = !matches!(mixer, Some("the headset" | "dial"));
        self.mix_text = match mixer {
            Some("the headset") => "This headset mixes them itself: turn its dial.".to_owned(),
            Some("dial") => {
                let percent = |key: &str| field(key).and_then(Value::as_u64).unwrap_or(0);
                format!("Set by the headset's dial: Game {}%, Chat {}%", percent("game"), percent("chat"))
            }
            _ if self.held => self.balance_text(),
            _ => balance_text(balance),
        };
    }

    fn balance_text(&self) -> String {
        balance_text(self.balance_to_save())
    }

    fn balance_to_save(&self) -> i8 {
        i8::try_from(self.balance.clamp(-100, 100)).unwrap_or(0)
    }

    pub fn turn(&mut self, on: bool) {
        self.turning = true;
        self.status.say(if on { "Turning it on." } else { "Turning it off." }, "");
        self.submit(move |sound| {
            let done = sound.turn(on);
            Box::new(move |page: &mut SoundPage| {
                page.turning = false;
                page.finish(done, if on { APPLIED } else { "Off: the outputs it made are gone." });
            })
        });
    }

    fn change(&mut self, change: Change) {
        self.submit(move |sound| {
            let done = sound.change(change);
            Box::new(move |page: &mut SoundPage| page.finish(done, APPLIED))
        });
    }

    fn finish(&mut self, done: Result<(), String>, message: &str) {
        match done {
            Ok(()) => self.status.say(message, ""),
            Err(e) => self.status.say(e, "bad"),
        }
        self.refresh();
    }

    pub fn at_login_picked(&mut self) {
        let on = self.at_login;
        self.submit(move |sound| {
            let done = sound.start_at_login(on);
            let message = if on { "It starts at your next login, while it's on." } else { "It won't start at login." };
            Box::new(move |page: &mut SoundPage| page.finish(done, message))
        });
    }

    pub fn output_picked(&mut self) {
        self.change(Change::Output(self.output.value().cloned().flatten()));
    }

    pub fn mic_picked(&mut self) {
        self.change(Change::Mic(self.mic.value().cloned().flatten()));
    }

    pub fn mix_picked(&mut self) {
        self.change(Change::Mix(self.mix));
    }

    pub fn balance_moved(&mut self) {
        self.mix_text = self.balance_text();
    }

    pub fn balance_picked(&mut self) {
        self.change(Change::Balance(self.balance_to_save()));
    }

    pub fn equalizer(&mut self, side: Side) -> &mut Equalizer {
        match side {
            Side::Output => &mut self.output_eq,
            Side::Mic => &mut self.mic_eq,
        }
    }

    pub fn preset_picked(&mut self, side: Side) {
        let bands = self.equalizer(side).picked();
        self.set_eq(side, bands);
    }

    pub fn gains_picked(&mut self, side: Side) {
        let bands = self.equalizer(side).bands();
        self.set_eq(side, Some(bands));
    }

    fn set_eq(&mut self, side: Side, bands: Option<Bands>) {
        self.change(match side {
            Side::Output => Change::Eq(bands),
            Side::Mic => Change::MicEq(bands),
        });
    }
}

fn balance_text(balance: i8) -> String {
    let mix = Mix::from_balance(balance);
    format!("Game {}%, Chat {}%", mix.game, mix.chat)
}

fn offer(choice: &mut Choice<Option<String>>, endpoints: &[Endpoint], chosen: Option<&String>) {
    choice.items.truncate(1);
    choice.items.extend(endpoints.iter().map(|e| (e.description.clone(), Some(e.name.clone()))));
    choice.show_value(&chosen.cloned(), |name| format!("{} (not there now)", name.as_deref().unwrap_or_default()));
}
