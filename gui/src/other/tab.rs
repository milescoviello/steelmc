use super::{DevicesPage, name_of, pid_of};
use crate::keyboard::device::{config_file, keep_json};
use crate::layout::{at, header, page_rect, rows};
use crate::mouse::view::SETUPS_TIP;
use crate::widgets::button::Button;
use crate::widgets::choice::Choice;
use eframe::egui::Ui;
use serde_json::{Map, Value};
use std::path::PathBuf;
use steelmc_common::Json;
use steelmc_devices::definitions::DEDICATED;

#[derive(Clone)]
pub struct Picks(pub Option<PathBuf>);

impl Picks {
    pub fn here() -> Picks {
        Picks(Some(config_file("steelmc/tabs.json")))
    }

    fn all(&self) -> Map<String, Value> {
        let kept = self.0.as_ref().and_then(|path| std::fs::read_to_string(path).ok());
        kept.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    fn of(&self, kind: &str) -> Option<String> {
        self.all().get(kind)?.as_str().map(str::to_owned)
    }

    fn keep(&self, kind: &str, id: &str) -> Result<(), String> {
        let Some(path) = &self.0 else { return Ok(()) };
        let mut all = self.all();
        all.insert(kind.to_owned(), Value::from(id));
        keep_json(path, &Value::Object(all)).map_err(|e| format!("Couldn't remember that in {}: {e}", path.display()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    ItsOwnPage,
    TheSettings,
}

pub struct GearTab {
    pub gear: DevicesPage,
    pub pick: Choice<String>,
    kind: &'static str,
    pub setups_asked: bool,
    devices: Vec<Json>,
    shown: Option<Shown>,
    picks: Picks,
}

type Shown = Option<String>;

fn id_of(found: &Json) -> String {
    super::at(found, "id").py_str()
}

fn has_its_own_page(found: &Json) -> bool {
    DEDICATED.contains(&pid_of(found).as_str())
}

/// A wireless one on its cable is there twice, as itself and as its dongle, and its page finds the right one.
fn once_for_its_own_page(found: &[Json]) -> Vec<Json> {
    let mut seen = false;
    let new = |f: &&Json| !has_its_own_page(f) || !std::mem::replace(&mut seen, true);
    found.iter().filter(new).cloned().collect()
}

impl GearTab {
    pub fn new(kind: &'static str, gear: DevicesPage, picks: Picks) -> GearTab {
        let pick = Choice { items: Vec::new(), index: None };
        GearTab { gear: gear.only(kind), pick, kind, setups_asked: false, devices: Vec::new(), shown: None, picks }
    }

    pub fn look(&mut self) {
        self.gear.refresh();
    }

    fn preferred(&self) -> Option<usize> {
        let kept = self.picks.of(self.kind);
        let first = |wanted: &dyn Fn(&Json) -> bool| self.devices.iter().position(wanted);
        let was_shown = self.shown.clone().flatten();
        first(&|f| Some(id_of(f)) == kept)
            .or_else(|| first(&|f| Some(id_of(f)) == was_shown))
            .or_else(|| first(&has_its_own_page))
            .or_else(|| first(&|f| self.gear.covering(&pid_of(f)).is_some()))
            .or_else(|| first(&|_| true))
    }

    pub fn changed(&mut self) -> Option<Shows> {
        self.gear.pump();
        if !self.gear.looked {
            return None;
        }
        self.devices = once_for_its_own_page(&self.gear.found);
        let items: Vec<(String, String)> = self.devices.iter().map(|f| (name_of(f), id_of(f))).collect();
        if items != self.pick.items {
            self.pick = Choice { items, index: self.preferred() };
        } else if let Some(id) = self.pick.value().filter(|id| self.shown != Some(Some((*id).clone()))) {
            if let Err(why) = self.picks.keep(self.kind, id) {
                self.gear.status.say(why, "bad");
            }
        }
        let now = Some(self.pick.value().cloned());
        if now == self.shown {
            return None;
        }
        self.shown = now;
        let found = self.pick.index.map(|i| self.devices[i].clone());
        self.gear.show_device(found.filter(|f| !has_its_own_page(f)));
        Some(self.shows())
    }

    pub fn device(&self) -> (String, String) {
        let shown = self.pick.index.and_then(|i| self.devices.get(i));
        shown.map_or_else(Default::default, |device| (pid_of(device), name_of(device)))
    }

    pub fn show_again(&mut self) {
        self.gear.show_device(self.gear.current.clone());
    }

    pub fn shows(&self) -> Shows {
        if self.gear.current.is_some() { Shows::TheSettings } else { Shows::ItsOwnPage }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.gear.ask_to_save(ui.ctx());
        let (top, body, bottom) = rows(page_rect(ui));
        let title = self.gear.current.as_ref().map(name_of).unwrap_or_default();
        let (is_a_mouse, mut asked) = (self.kind == "mouse", false);
        at(ui, top, |ui| {
            header(ui, Some(&mut self.pick), (&title, ""), false, |ui| {
                asked = is_a_mouse && Button::new("Setups\u{2026}").show(ui).on_hover_text(SETUPS_TIP).clicked();
            })
        });
        self.setups_asked |= asked;
        at(ui, body, |ui| self.gear.tab_body(ui, self.kind));
        at(ui, bottom, |ui| self.gear.tab_bottom(ui, self.kind));
    }
}
