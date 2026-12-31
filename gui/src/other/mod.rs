mod controls;
pub mod device;
pub mod guided;
mod guided_view;
pub mod input;
pub mod keys_plate;
mod sections;
pub mod tab;
pub mod typed_keys;
pub mod values;
pub mod view;

use crate::ask::{Confirm, Question};
use crate::legend::Legend;
use crate::runner::{Apply, Runner};
use crate::widgets::panel::Status;
use input::{Input, Setting, at};
use keys_plate::KeysPlate;
use steelmc_common::Json;
use steelmc_devices::Error;
use steelmc_devices::definitions::Covered as Covers;

pub type Remembered = std::rc::Rc<dyn Fn(&str) -> Json>;
pub type Scan = (Vec<Json>, Vec<Covered>);
pub type Covered = (Pid, Family, Product);
type Pid = String;
type Family = Json;
type Product = Json;

pub trait GearDevices: Send {
    fn scan(&mut self) -> Result<Scan, Error>;
    fn status(&mut self, pid: &str) -> Result<Json, Error>;
    fn set(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error>;
    fn apply(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error>;
    fn save(&mut self, pid: &str) -> Result<(), Error>;
    fn keeps(&mut self) -> Result<bool, Error>;
    fn keep(&mut self, on: bool) -> Result<(), Error>;
    fn report_url(&mut self, found: &Json) -> Result<String, Error>;
    fn check_report_url(&mut self, found: &Json, tried: &str) -> Result<String, Error>;
    fn measure_polling(&mut self, pid: &str) -> Result<u32, Error>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    Nothing,
    Elsewhere { title: String, note: String },
    Unsupported { title: String },
    Settings { title: String, pid: String, warning: String, untested: bool, can_read: bool, can_save: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pid: String,
    name: String,
    value: Option<String>,
    typed: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Save(String),
    Set(Change),
}

const KEPT: &str = "On. What you set there is set again after each replug and at every login.";
const NOT_KEPT: &str = "Off. What you set there lasts until the keyboard loses power.";
const OWN_TABS: [(&str, &str); 3] = [("mouse", "Mouse"), ("keyboard", "Keyboard"), ("headset", "Headset")];

pub fn pid_of(found: &Json) -> String {
    at(found, "id").py_str().split(':').nth(1).unwrap_or("").to_owned()
}

pub fn name_of(found: &Json) -> String {
    ["product", "name", "id"]
        .iter()
        .map(|key| at(found, key))
        .find(|v| v.truthy())
        .map(Json::py_str)
        .unwrap_or_default()
}

type Job = Runner<Box<dyn GearDevices>, DevicesPage>;

pub struct DevicesPage {
    runner: Job,
    pub confirm: Confirm,
    pub asking: Option<Question<Then>>,
    pub open_url: Box<dyn FnMut(&str) -> bool>,
    remembered: Remembered,
    pub found: Vec<Json>,
    pub covered: Vec<Covered>,
    pub current: Option<Json>,
    pub detail: Detail,
    pub inputs: Vec<Setting>,
    pub readout: String,
    pub status: Status,
    pub guided: Option<guided::Guided>,
    pub plate: Option<KeysPlate>,
    pub iso: bool,
    pub kept: Option<bool>,
    only: Option<&'static str>,
    looked: bool,
    legend: Legend,
}

impl DevicesPage {
    pub fn new(
        runner: Job,
        confirm: Confirm,
        open_url: Box<dyn FnMut(&str) -> bool>,
        remembered: Remembered,
    ) -> DevicesPage {
        DevicesPage {
            runner,
            confirm,
            asking: None,
            open_url,
            remembered,
            found: Vec::new(),
            covered: Vec::new(),
            current: None,
            detail: Detail::Nothing,
            inputs: Vec::new(),
            readout: String::new(),
            status: Status::default(),
            guided: None,
            plate: None,
            iso: false,
            kept: None,
            only: None,
            looked: false,
            legend: Legend::default(),
        }
    }

    #[must_use]
    pub fn only(self, kind: &'static str) -> DevicesPage {
        DevicesPage { only: Some(kind), ..self }
    }

    pub fn relabel(&mut self, legend: &Legend) {
        for setting in &mut self.inputs {
            setting.relabel(&self.legend, legend);
        }
        self.legend = legend.clone();
        if let Some(plate) = self.plate.as_mut() {
            plate.board.relabel(legend);
            plate.show_values(&self.inputs, legend);
        }
    }

    fn belongs(&self, found: &Json) -> bool {
        let set_elsewhere = matches!(at(found, "support").as_str(), Some("part of a supported device" | "paired"));
        self.only.is_none_or(|kind| at(found, "kind").as_str() == Some(kind) && !set_elsewhere)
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

    fn submit(&mut self, job: impl FnOnce(&mut Box<dyn GearDevices>) -> Apply<DevicesPage> + Send + 'static) {
        self.runner.submit(job);
    }

    fn say_failed(&mut self, error: &Error) {
        self.status.say(error.to_string(), "bad");
    }

    pub fn refresh(&mut self) {
        self.submit(|gear| {
            let scan = gear.scan();
            Box::new(move |page: &mut DevicesPage| {
                page.looked = true;
                match scan {
                    Ok((found, covered)) => page.loaded(found, covered),
                    Err(e) => page.say_failed(&e),
                }
            })
        });
    }

    fn loaded(&mut self, found: Vec<Json>, covered: Vec<Covered>) {
        self.found = found.into_iter().filter(|f| self.belongs(f)).collect();
        self.covered = covered;
        let id = self.current.as_ref().map(|c| at(c, "id").clone());
        let again = id.and_then(|id| self.found.iter().find(|d| *at(d, "id") == id).cloned());
        // a tab looks again each time the window comes back, and that mustn't end a test or clear what's typed
        if again.is_some() && (self.only.is_none() || again != self.current) {
            self.show_device(again);
        }
    }

    pub fn covering(&self, pid: &str) -> Option<&Covered> {
        self.covered.iter().find(|(p, ..)| p == pid)
    }

    pub fn support_note(&self, found: &Json) -> String {
        if let Some((_, _, product)) = self.covering(&pid_of(found)) {
            let tried = at(product, "tested_in").truthy();
            return if tried { "Settings here, tried on a real one" } else { "Settings here, experimental" }.to_owned();
        }
        let support = at(found, "support").as_str().unwrap_or("");
        let kind = at(found, "kind").as_str().unwrap_or("");
        let tab = OWN_TABS.iter().find(|(k, _)| *k == kind).map(|(_, tab)| *tab);
        match (support, tab) {
            ("full" | "experimental" | "read-only", Some(tab)) => format!("On the {tab} tab"),
            // the list is in USB port order, so the device it belongs to can come before or after it
            ("part of a supported device", Some(tab)) => format!("Part of a device on the {tab} tab"),
            ("part of a supported device", None) => "Part of another device in this list".to_owned(),
            ("paired", _) => match at(found, "tools").as_list().and_then(<[Json]>::first) {
                Some(tool) if at(found, "tools").truthy() => {
                    format!("Its settings are on its transmitter, {}", tool.py_str())
                }
                _ => "Its settings are on its transmitter".to_owned(),
            },
            _ => "Not supported yet".to_owned(),
        }
    }

    pub fn show_device(&mut self, found: Option<Json>) {
        self.end_check();
        self.inputs.clear();
        self.plate = None;
        self.readout.clear();
        self.current.clone_from(&found);
        let Some(found) = found else {
            self.detail = Detail::Nothing;
            return;
        };
        let (pid, title) = (pid_of(&found), name_of(&found));
        let Some((_, family, product)) = self.covering(&pid).cloned() else {
            let note = self.support_note(&found);
            self.detail = if note.starts_with("On the") || note.starts_with("Its settings") {
                Detail::Elsewhere { title, note: format!("{note}.") }
            } else {
                Detail::Unsupported { title }
            };
            return;
        };
        let tried = at(&product, "tested_in");
        let untested = !tried.truthy();
        let untried = Covers { family: &family, product: &product }.untried();
        let tried = if tried.truthy() && untried.is_empty() {
            format!("Every setting here was tried on a real one, and worked ({}). ", tried.py_str())
        } else if tried.truthy() {
            format!(
                "Every setting here but {} was tried on a real one, and worked ({}). ",
                untried.join(" and "),
                tried.py_str()
            )
        } else {
            "Changing settings here is experimental: nobody has tried them on a real one yet. ".to_owned()
        };
        let checked = at(&product, "firmware_checked");
        let checked = if checked.truthy() {
            format!("Every command is in this model's firmware {}.", checked.py_str())
        } else {
            "Its commands haven't been matched against its own firmware yet.".to_owned()
        };
        let can_read = ["status", "battery", "firmware"].iter().any(|key| at(&family, key).truthy());
        let can_save = at(&family, "save").truthy();
        let last = (self.remembered)(&pid);
        self.inputs = input::settings(&family, &last);
        for setting in &mut self.inputs {
            setting.relabel(&Legend::default(), &self.legend);
        }
        self.plate = KeysPlate::of(&family, &self.inputs, self.iso, &self.legend);
        if self.inputs.iter().any(|setting| setting.forgotten) {
            self.look_at_kept();
        }
        self.detail = Detail::Settings { title, pid, warning: tried + &checked, untested, can_read, can_save };
    }

    pub fn apply(&mut self, index: usize) {
        let Detail::Settings { pid, .. } = &self.detail else { return };
        let pid = pid.clone();
        let setting = &self.inputs[index];
        let (name, typed, value) = (setting.name.clone(), setting.input.value(), setting.value(&self.legend));
        if !matches!(setting.input, Input::Action) && value.as_deref().is_none_or(str::is_empty) {
            self.status.say("Say what to set it to first.", "bad");
            return;
        }
        let saves = self.covering(&pid).is_some_and(|(_, family, product)| Covers { family, product }.saves(&name));
        let change = Change { pid, name, value, typed };
        if !saves {
            self.set_now(change);
            return;
        }
        let question = Question {
            title: "Save to device",
            text: "The device saves this one to its memory at once, with everything else set on it now. Go on?"
                .to_owned(),
            yes: "Set and save",
            then: Then::Set(change),
        };
        if let Some(then) = self.confirm.ask(&mut self.asking, question) {
            self.agreed(then);
        }
    }

    pub fn agreed(&mut self, then: Then) {
        match then {
            Then::Save(pid) => self.save_now(pid),
            Then::Set(change) => self.set_now(change),
        }
    }

    fn set_now(&mut self, Change { pid, name, value, typed }: Change) {
        self.submit(move |gear| {
            let sent = gear.set(&pid, &name, value.as_deref());
            Box::new(move |page: &mut DevicesPage| match sent {
                Ok(()) => {
                    let shown = typed.filter(|v| !v.is_empty()).map(|v| format!(" = {v}")).unwrap_or_default();
                    page.status.say(format!("Sent {name}{shown}. If it didn't take, please report it."), "");
                }
                Err(e) => page.say_failed(&e),
            })
        });
    }

    pub fn read_status(&mut self) {
        let Detail::Settings { pid, .. } = &self.detail else { return };
        let pid = pid.clone();
        self.submit(move |gear| {
            let read = gear.status(&pid);
            Box::new(move |page: &mut DevicesPage| match read {
                Ok(report) => page.readout = readout(&report),
                Err(e) => page.say_failed(&e),
            })
        });
    }

    pub fn save(&mut self) {
        let Detail::Settings { pid, .. } = &self.detail else { return };
        let question = Question {
            title: "Save to device",
            text: "Write the current settings to the device's memory, so they last after it loses power?".to_owned(),
            yes: "Save",
            then: Then::Save(pid.clone()),
        };
        if let Some(then) = self.confirm.ask(&mut self.asking, question) {
            self.agreed(then);
        }
    }

    pub fn save_now(&mut self, pid: String) {
        self.submit(move |gear| {
            let saved = gear.save(&pid);
            Box::new(move |page: &mut DevicesPage| match saved {
                Ok(()) => page.status.say("Saved.", ""),
                Err(e) => page.say_failed(&e),
            })
        });
    }

    fn look_at_kept(&mut self) {
        self.submit(|gear| {
            let keeps = gear.keeps();
            Box::new(move |page: &mut DevicesPage| match keeps {
                Ok(on) => page.kept = Some(on),
                Err(e) => page.say_failed(&e),
            })
        });
    }

    pub fn keep(&mut self, on: bool) {
        self.kept = Some(on);
        self.submit(move |gear| {
            let turned = gear.keep(on);
            let now = gear.keeps();
            Box::new(move |page: &mut DevicesPage| {
                page.kept = now.ok();
                match turned {
                    Ok(()) => page.status.say(if on { KEPT } else { NOT_KEPT }, ""),
                    Err(e) => page.say_failed(&e),
                }
            })
        });
    }

    pub fn send_report(&mut self) {
        let Some(found) = self.current.clone() else { return };
        self.submit(move |gear| {
            let url = gear.report_url(&found);
            Box::new(move |page: &mut DevicesPage| page.opened_report(url))
        });
    }

    fn opened_report(&mut self, url: Result<String, Error>) {
        match url {
            Ok(url) if (self.open_url)(&url) => {
                self.status
                    .say("The report is open in your browser. Nothing is sent until you press Submit there.", "");
            }
            Ok(_) => {
                self.status
                    .say("Couldn't open a browser: steelmc-devices report in a terminal prints the link.", "bad");
            }
            Err(e) => self.say_failed(&e),
        }
    }
}

fn readout(report: &Json) -> String {
    let status = at(report, "status");
    let connected = *at(status, "connected") != Json::Bool(false);
    let mut parts = Vec::new();
    if !connected {
        parts.push("not connected".to_owned());
    }
    let percent = if at(report, "battery").truthy() {
        Some((at(at(report, "battery"), "percent"), at(at(report, "battery"), "charging").truthy()))
    } else {
        (*at(status, "battery") != Json::Null).then(|| (at(status, "battery"), false))
    };
    if let Some((percent, charging)) = percent.filter(|_| connected) {
        let charging = charging || at(status, "charging").truthy();
        parts.push(format!("battery {}%{}", percent.py_str(), if charging { ", charging" } else { "" }));
    }
    for side in ["left", "right"] {
        let level = at(status, &format!("{side}_battery"));
        if *level != Json::Null {
            parts.push(format!("{side} bud {}%", level.py_str()));
        }
    }
    if *at(status, "chat") != Json::Null {
        parts.push(format!("ChatMix game {}%, chat {}%", at(status, "game").py_str(), at(status, "chat").py_str()));
    }
    if at(report, "firmware").truthy() {
        parts.push(format!("firmware {}", at(report, "firmware").py_str()));
    }
    if parts.is_empty() { "It didn't report anything.".to_owned() } else { parts.join(", ") }
}
