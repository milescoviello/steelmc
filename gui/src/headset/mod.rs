pub mod device;
pub mod view;

use crate::ask::{Confirm, Question};
use crate::other::ON_OTHER_DEVICES;
use crate::runner::{Apply, Runner};
use crate::widgets::bands::gain_text;
use crate::widgets::choice::Choice;
use crate::widgets::panel::Status;
use arctis::Error;
use arctis::protocol::{CUSTOM, MIC_DB, SIDETONE};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const SIDETONE_LEVELS: [(&str, &str); 4] = [("Off", "off"), ("Low", "low"), ("Medium", "medium"), ("High", "high")];
pub const EQ_PRESET_LABELS: [(&str, u8); 5] =
    [("Flat", 0), ("Bass boost", 1), ("Reference", 2), ("Smiley", 3), ("Custom", 4)];
const SLEEP_MINUTES: [i64; 7] = [0, 5, 10, 15, 30, 60, 90];
const POLL: Duration = Duration::from_secs(5);
const NOT_CONNECTED: &str = "The headset isn't connected. Turn it on, or bring it closer.";

/// The transmitter, opened for each call so `arctis` in a terminal can use it in between.
pub trait HeadsetDevice: Send {
    fn read(&mut self) -> Result<Value, Error>;
    fn status(&mut self) -> Result<Value, Error>;
    fn call(&mut self, call: &Call) -> Result<(), Error>;
    fn elsewhere(&mut self) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    SetSidetone(i8),
    SetMic(i64),
    SetSurround(bool),
    SetSleep(i64),
    SetEqPreset(u8),
    SetEqBands([f64; 10]),
    Save,
}

impl Call {
    pub fn to_json(&self) -> Value {
        match self {
            Call::SetSidetone(db) => json!(["set_sidetone", db]),
            Call::SetMic(db) => json!(["set_mic", db]),
            Call::SetSurround(on) => json!(["set_surround", on]),
            Call::SetSleep(seconds) => json!(["set_sleep", seconds]),
            Call::SetEqPreset(preset) => json!(["set_eq_preset", preset]),
            Call::SetEqBands(dbs) => json!(["set_eq_bands", dbs]),
            Call::Save => json!(["save"]),
        }
    }
}

fn sleep_label(minutes: i64) -> String {
    if minutes == 0 { "Never".to_owned() } else { format!("After {minutes} min") }
}

type Job = Runner<Box<dyn HeadsetDevice>, HeadsetPage>;

#[allow(clippy::struct_excessive_bools)] // one for each switch and state on the page
pub struct HeadsetPage {
    runner: Job,
    pub confirm: Confirm,
    pub asking: Option<Question<()>>,
    loaded: bool,
    next_poll: Option<Instant>,
    pub connection: String,
    pub firmware: String,
    pub retry: bool,
    pub content: bool,
    pub save_enabled: bool,
    pub status: Status,
    pub link: String,
    pub battery: String,
    pub chatmix: String,
    pub mic_state: String,
    pub sidetone: Choice<String>,
    pub mic: i64,
    pub mic_label: String,
    pub surround: bool,
    pub sleep: Choice<i64>,
    pub preset: Choice<u8>,
    pub bands: [i64; 10],
}

impl HeadsetPage {
    pub fn new(runner: Job, confirm: Confirm) -> HeadsetPage {
        HeadsetPage {
            runner,
            confirm,
            asking: None,
            loaded: false,
            next_poll: None,
            connection: "Looking for the headset".to_owned(),
            firmware: String::new(),
            retry: false,
            content: true,
            save_enabled: true,
            status: Status::default(),
            link: String::new(),
            battery: String::new(),
            chatmix: String::new(),
            mic_state: String::new(),
            sidetone: Choice::new(
                SIDETONE_LEVELS.iter().map(|(label, level)| ((*label).to_owned(), (*level).to_owned())),
            ),
            mic: 0,
            mic_label: String::new(),
            surround: false,
            sleep: Choice::new(SLEEP_MINUTES.iter().map(|m| (sleep_label(*m), *m))),
            preset: Choice::new(EQ_PRESET_LABELS.iter().map(|(label, n)| ((*label).to_owned(), *n))),
            bands: [0; 10],
        }
    }

    pub fn band_label(&self, i: usize) -> String {
        gain_text(self.bands[i])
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
            (true, None) => self.next_poll = Some(now + POLL),
            (true, Some(at)) if now >= at => {
                self.next_poll = Some(now + POLL);
                self.poll();
            }
            _ => {}
        }
        self.pump();
        self.next_poll
    }

    fn submit(&mut self, job: impl FnOnce(&mut Box<dyn HeadsetDevice>) -> Apply<HeadsetPage> + Send + 'static) {
        self.runner.submit(job);
    }

    pub fn refresh(&mut self) {
        self.submit(|headset| {
            let read = headset.read();
            let elsewhere = if read.is_err() { headset.elsewhere() } else { None };
            Box::new(move |page: &mut HeadsetPage| match read {
                Ok(data) => page.loaded(&data),
                Err(e) => page.lost(&e, elsewhere.as_deref()),
            })
        });
    }

    pub fn poll(&mut self) {
        if self.loaded {
            self.submit(|headset| {
                let read = headset.status();
                Box::new(move |page: &mut HeadsetPage| {
                    if let Ok(status) = read {
                        page.show_status(&status);
                    }
                })
            });
        }
    }

    fn loaded(&mut self, data: &Value) {
        self.loaded = true;
        self.retry = false;
        self.content = true;
        self.save_enabled = true;
        "Arctis 9 Wireless".clone_into(&mut self.connection);
        let versions = &data["versions"];
        self.firmware = format!(
            "transmitter {}, headset {}",
            versions["transmitter"].as_str().unwrap_or(""),
            versions["headset"].as_str().unwrap_or("")
        );
        self.show_status(&data["status"]);
        let db = data["sidetone"].as_i64().unwrap_or(0);
        let level = SIDETONE.iter().find(|(_, d)| i64::from(*d) == db).map(|(name, _)| (*name).to_owned());
        self.sidetone.index = Some(level.and_then(|l| self.sidetone.find(&l)).unwrap_or(0));
        self.mic = data["mic"].as_i64().unwrap_or(0).clamp(*MIC_DB.start(), *MIC_DB.end());
        self.mic_label = format!("{} dB", data["mic"].as_i64().unwrap_or(0));
        self.surround = data["surround"].as_bool().unwrap_or(false);
        self.sleep.show_value(&data["sleep"].as_i64().unwrap_or(0).div_euclid(60), |m| sleep_label(*m));
        let preset = data["preset"].as_u64().and_then(|p| u8::try_from(p).ok());
        self.preset.index = Some(preset.and_then(|p| self.preset.find(&p)).unwrap_or(0));
        for (band, db) in self.bands.iter_mut().zip(data["bands"].as_array().into_iter().flatten()) {
            *band = ((db.as_f64().unwrap_or(0.0) * 10.0).round_ties_even() as i64).clamp(-100, 100);
        }
        if self.status.text.is_empty() {
            self.status.say("Changes apply right away. Save to keep them after the transmitter loses power.", "");
        }
    }

    pub fn show_status(&mut self, status: &Value) {
        if status["ready"] != true {
            NOT_CONNECTED.clone_into(&mut self.link);
            for told in [&mut self.battery, &mut self.chatmix, &mut self.mic_state] {
                told.clear();
            }
            return;
        }
        if status["connected"] == true {
            "Connected".clone_into(&mut self.link);
            self.battery = format!("Battery {:.2} V", status["battery_mv"].as_f64().unwrap_or(0.0) / 1000.0);
        } else {
            NOT_CONNECTED.clone_into(&mut self.link);
            self.battery.clear();
        }
        self.chatmix = format!("ChatMix: chat {}, game {}", status["chat"], status["game"]);
        let muted = status["mic_muted"] == true;
        (if muted { "Mic muted" } else { "Mic on" }).clone_into(&mut self.mic_state);
    }

    fn lost(&mut self, error: &Error, elsewhere: Option<&str>) {
        self.loaded = false;
        self.content = false;
        self.save_enabled = false;
        elsewhere.unwrap_or("Headset not reachable").clone_into(&mut self.connection);
        self.firmware.clear();
        self.retry = true;
        match elsewhere {
            Some(_) => self.status.say(format!("{ON_OTHER_DEVICES} This page is for the Arctis 9 Wireless."), ""),
            None => self.status.say(error.to_string(), "bad"),
        }
    }

    fn apply(&mut self, calls: Vec<Call>, message: String) {
        self.submit(move |headset| {
            let done = calls.iter().try_for_each(|call| headset.call(call));
            Box::new(move |page: &mut HeadsetPage| match done {
                Ok(()) => {
                    page.status.say(message, "");
                    page.refresh();
                }
                Err(e) => page.status.say(e.to_string(), "bad"),
            })
        });
    }

    pub fn sidetone_picked(&mut self) {
        let Some(level) = self.sidetone.value().cloned() else { return };
        let db = SIDETONE.iter().find(|(name, _)| *name == level).map_or(0, |(_, db)| *db);
        self.apply(vec![Call::SetSidetone(db)], format!("Sidetone: {level}."));
    }

    pub fn mic_changed(&mut self) {
        self.mic_label = format!("{} dB", self.mic);
    }

    pub fn mic_picked(&mut self) {
        self.apply(vec![Call::SetMic(self.mic)], format!("Mic gain: {} dB.", self.mic));
    }

    pub fn surround_picked(&mut self) {
        let on = if self.surround { "on" } else { "off" };
        self.apply(vec![Call::SetSurround(self.surround)], format!("Surround {on}."));
    }

    pub fn sleep_picked(&mut self) {
        let Some(minutes) = self.sleep.value().copied() else { return };
        let message = if minutes == 0 {
            "The headset never turns itself off.".to_owned()
        } else {
            format!("The headset turns off after {minutes} min without sound.")
        };
        self.apply(vec![Call::SetSleep(minutes * 60)], message);
    }

    pub fn preset_picked(&mut self) {
        let Some(preset) = self.preset.value().copied() else { return };
        self.apply(vec![Call::SetEqPreset(preset)], format!("EQ: {}.", self.preset.text()));
    }

    pub fn bands_picked(&mut self) {
        let dbs = self.bands.map(|b| b as f64 / 10.0);
        self.apply(vec![Call::SetEqBands(dbs), Call::SetEqPreset(CUSTOM)], "EQ: your own bands.".to_owned());
    }

    pub fn save(&mut self) {
        let question = Question {
            title: "Save to transmitter",
            text: "Write the current settings to the transmitter's flash, so they come back after it loses power?"
                .to_owned(),
            yes: "Save to transmitter",
            then: (),
        };
        if self.confirm.ask(&mut self.asking, question).is_some() {
            self.save_now();
        }
    }

    pub fn save_now(&mut self) {
        self.apply(vec![Call::Save], "Saved to the transmitter.".to_owned());
    }
}
