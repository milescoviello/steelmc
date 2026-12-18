//! Every other SteelSeries device plugged in, with the settings its definition offers. Changes there are
//! experimental unless the model has been tried on a real one.

pub mod device;
pub mod guided;
mod guided_view;
pub mod input;
pub mod view;

use crate::ask::{Confirm, Question};
use crate::runner::{Apply, Runner};
use crate::widgets::panel::Status;
use input::{Input, Setting, at};
use steelmc_common::Json;
use steelmc_devices::Error;

/// Every plugged-in device's details, and the products the definitions cover: `(pid, family, product)`, in order.
pub type Scan = (Vec<Json>, Vec<Covered>);
pub type Covered = (String, Json, Json);

/// The devices, through the steelmc-devices crate, opened for each call.
pub trait GearDevices: Send {
    fn scan(&mut self) -> Result<Scan, Error>;
    fn status(&mut self, pid: &str) -> Result<Json, Error>;
    /// Send a setting (`None` for an action), which the crate also remembers.
    fn set(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error>;
    /// Send a setting without remembering it, as a guided check does.
    fn apply(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error>;
    fn save(&mut self, pid: &str) -> Result<(), Error>;
    /// A link to a new issue with what Linux knows about the device filled in.
    fn report_url(&mut self, found: &Json) -> Result<String, Error>;
    /// The same, with a guided check's results as what was tried.
    fn check_report_url(&mut self, found: &Json, tried: &str) -> Result<String, Error>;
}

/// What the right-hand panel shows for the device picked on the left.
#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    Nothing,
    /// Its settings are somewhere else: its own tab, or its transmitter.
    Elsewhere {
        title: String,
        note: String,
    },
    Unsupported {
        title: String,
    },
    Settings {
        title: String,
        pid: String,
        warning: String,
        can_read: bool,
        can_save: bool,
    },
}

const OWN_TABS: [(&str, &str); 3] = [("mouse", "Mouse"), ("keyboard", "Keyboard"), ("headset", "Headset")];

/// The product ID of a found device: `1038:1824` -> `1824`.
pub fn pid_of(found: &Json) -> String {
    at(found, "id").py_str().split(':').nth(1).unwrap_or("").to_owned()
}

/// Its name as the list shows it.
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
    pub asking: Option<Question<String>>,
    /// Opens a link in the browser; false when nothing could.
    pub open_url: Box<dyn FnMut(&str) -> bool>,
    /// What was last set on a device here, read fresh each time a device is shown.
    remembered: Box<dyn Fn(&str) -> Json>,
    pub found: Vec<Json>,
    pub covered: Vec<Covered>,
    pub current: Option<Json>,
    pub detail: Detail,
    pub inputs: Vec<Setting>,
    pub readout: String,
    pub status: Status,
    /// A guided check under way on the device shown.
    pub guided: Option<guided::Guided>,
}

impl DevicesPage {
    pub fn new(
        runner: Job,
        confirm: Confirm,
        open_url: Box<dyn FnMut(&str) -> bool>,
        remembered: Box<dyn Fn(&str) -> Json>,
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

    fn submit(&mut self, job: impl FnOnce(&mut Box<dyn GearDevices>) -> Apply<DevicesPage> + Send + 'static) {
        self.runner.submit(job);
    }

    fn say_failed(&mut self, error: &Error) {
        self.status.say(error.to_string(), "bad");
    }

    pub fn refresh(&mut self) {
        self.submit(|gear| {
            let scan = gear.scan();
            Box::new(move |page: &mut DevicesPage| match scan {
                Ok((found, covered)) => page.loaded(found, covered),
                Err(e) => page.say_failed(&e),
            })
        });
    }

    fn loaded(&mut self, found: Vec<Json>, covered: Vec<Covered>) {
        self.found = found;
        self.covered = covered;
        let id = self.current.as_ref().map(|c| at(c, "id").clone());
        if let Some(again) = id.and_then(|id| self.found.iter().find(|d| *at(d, "id") == id).cloned()) {
            self.show_device(Some(again));
        }
    }

    /// The family and product a definition gives this product ID.
    pub fn covering(&self, pid: &str) -> Option<&Covered> {
        self.covered.iter().find(|(p, ..)| p == pid)
    }

    /// Where this device's settings are, in a few words for the list.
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
        let untried = steelmc_devices::definitions::Covered { family: &family, product: &product }.untried();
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
        self.detail = Detail::Settings { title, pid, warning: tried + &checked, can_read, can_save };
    }

    /// Send what this setting's input holds.
    pub fn apply(&mut self, index: usize) {
        let Detail::Settings { pid, .. } = &self.detail else { return };
        let pid = pid.clone();
        let setting = &self.inputs[index];
        let (name, value) = (setting.name.clone(), setting.input.value());
        if !matches!(setting.input, Input::Action) && value.as_deref().is_none_or(str::is_empty) {
            self.status.say("Say what to set it to first.", "bad");
            return;
        }
        self.submit(move |gear| {
            let sent = gear.set(&pid, &name, value.as_deref());
            Box::new(move |page: &mut DevicesPage| match sent {
                Ok(()) => {
                    let shown = value.filter(|v| !v.is_empty()).map(|v| format!(" = {v}")).unwrap_or_default();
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
            then: pid.clone(),
        };
        if let Some(pid) = self.confirm.ask(&mut self.asking, question) {
            self.save_now(pid);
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

    /// Open a new issue in the browser with the report filled in. Nothing is sent until it's submitted there.
    pub fn send_report(&mut self) {
        let Some(found) = self.current.clone() else { return };
        self.submit(move |gear| {
            let url = gear.report_url(&found);
            Box::new(move |page: &mut DevicesPage| page.opened_report(url))
        });
    }

    /// Opens a report's link in the browser, and says how that went.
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

/// What a status read says, in one line.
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
