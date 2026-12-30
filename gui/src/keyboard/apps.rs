use super::KeyboardPage;
use super::device::Call;
use super::words::{AUTO_LIGHTS, EFFECTS};
use crate::widgets::choice::Choice;
use crate::widgets::panel::Status;
use serde_json::{Map, Value, json};

const KEEP_SETUP: &str = "Leave the keys as they are";

pub struct OpenApp {
    pub app: String,
    pub name: String,
    pub title: String,
}

pub struct AppRow {
    pub name: String,
    pub tip: String,
    pub setup: Choice<Option<String>>,
    pub lights: Choice<String>,
}

pub struct Apps {
    pub rules: Value,
    pub running: bool,
    pub rows: Vec<AppRow>,
    pub others: AppRow,
    pub open: Vec<OpenApp>,
    pub pick: Choice<Option<usize>>,
    pub title: String,
    pub unreadable: Option<String>,
    pub windows_hidden: Option<String>,
    pub status: Status,
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    App(usize),
    Others,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppsAction {
    Add(usize),
    AddTitle,
    Setup(Row, Option<String>),
    Lights(Row, String),
    Remove(usize),
    LookAgain,
    TurnOn,
    TurnOff,
}

/// Wine and Proton name every window after the game's number or its .exe, which says less than the title.
pub fn app_name(app: &str, title: &str) -> String {
    let from_wine = app.starts_with("steam_app_") || app.to_lowercase().ends_with(".exe");
    if from_wine {
        return if title.is_empty() { app } else { title }.to_owned();
    }
    let reversed_domain = ["org.", "com.", "net.", "io.", "dev.", "app."].iter().any(|tld| app.starts_with(tld));
    let name = if reversed_domain { app.rsplit('.').next().unwrap_or(app) } else { app };
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

fn text<'v>(rule: &'v Value, key: &str) -> Option<&'v str> {
    rule[key].as_str().filter(|t| !t.is_empty())
}

fn row(rule: &Value, presets: &[String]) -> AppRow {
    let mut setup = Choice::new(std::iter::once((KEEP_SETUP.to_owned(), None)));
    setup.items.extend(presets.iter().map(|p| (p.clone(), Some(p.clone()))));
    if let Some(preset) = text(rule, "preset") {
        setup.show_value(&Some(preset.to_owned()), |_| format!("{preset} (deleted)"));
    }
    let mut lights =
        Choice::new(EFFECTS.iter().zip(AUTO_LIGHTS).map(|((label, ..), name)| ((*label).to_owned(), name.to_owned())));
    lights.show_value(&text(rule, "lights").unwrap_or("off").to_owned(), Clone::clone);
    let (app, title) = (text(rule, "app"), text(rule, "window"));
    let name = text(rule, "name").or(app).or(title).unwrap_or("Any app").to_owned();
    let tip = match (app, title) {
        (Some(app), Some(title)) => format!("{app}, with \"{title}\" in the window's title"),
        (Some(app), None) => app.to_owned(),
        (None, Some(title)) => format!("Any window with \"{title}\" in its title"),
        (None, None) => String::new(),
    };
    AppRow { name, tip, setup, lights }
}

impl Apps {
    fn new() -> Apps {
        Apps {
            rules: json!({}),
            running: false,
            rows: Vec::new(),
            others: row(&Value::Null, &[]),
            open: Vec::new(),
            pick: Choice::new(None),
            title: String::new(),
            unreadable: None,
            windows_hidden: None,
            status: Status::default(),
            shown: false,
        }
    }

    fn loaded(&mut self, rules: &Value, running: bool, presets: &[String], lighting: &str) {
        self.unreadable = text(rules, "unreadable").map(str::to_owned);
        self.running = running;
        self.rules = if rules.is_object() && self.unreadable.is_none() { rules.clone() } else { json!({}) };
        if !self.rules["rules"].is_array() {
            self.rules["rules"] = json!([]);
        }
        if !self.rules["default"].is_object() {
            self.rules["default"] = json!({"lights": lighting});
        }
        self.rows = self.rules["rules"].as_array().into_iter().flatten().map(|r| row(r, presets)).collect();
        self.others = row(&self.rules["default"], presets);
        self.show_open_apps();
    }

    fn has_rule_for(&self, app: &str) -> bool {
        let rules = self.rules["rules"].as_array();
        rules.into_iter().flatten().any(|r| text(r, "window").is_none() && r["app"] == app)
    }

    fn show_open_apps(&mut self) {
        let open = self.open.iter().enumerate().filter(|(_, open)| !self.has_rule_for(&open.app));
        let listed = open.map(|(i, open)| {
            let named_by_title = open.name == open.title || open.title.is_empty();
            let label = if named_by_title { open.name.clone() } else { format!("{}: {}", open.name, open.title) };
            (label, Some(i))
        });
        self.pick = Choice::new(std::iter::once(("Add an open app".to_owned(), None)).chain(listed));
    }

    fn hear_open_apps(&mut self, listed: &str) -> Result<(), String> {
        let windows: Vec<Value> = serde_json::from_str(listed)
            .map_err(|e| format!("apex-analog auto --windows printed something this app can't read ({e})."))?;
        let window = |w: &Value| {
            let (app, title) = (text(w, "app")?.to_owned(), text(w, "title").unwrap_or_default().to_owned());
            Some(OpenApp { name: app_name(&app, &title), app, title })
        };
        self.open = windows.iter().filter_map(window).filter(|w| w.app != crate::APP_ID).collect();
        self.show_open_apps();
        Ok(())
    }

    pub fn can_turn_on(&self) -> bool {
        !self.rows.is_empty() && self.unreadable.is_none() && self.windows_hidden.is_none()
    }

    pub fn state(&self) -> &'static str {
        match (self.running, self.rows.is_empty()) {
            (true, _) => "On",
            (false, true) => "Off. Add an app to start.",
            (false, false) => "Off",
        }
    }

    pub fn setup_sticks(&self) -> bool {
        let picked = |row: &AppRow| row.setup.value().is_some_and(Option::is_some);
        self.rows.iter().any(picked) && !picked(&self.others)
    }

    fn rule_mut(&mut self, row: &Row) -> &mut Value {
        match row {
            Row::App(i) => &mut self.rules["rules"][*i],
            Row::Others => &mut self.rules["default"],
        }
    }

    fn named(&self, row: &Row) -> String {
        match row {
            Row::App(i) => self.rows[*i].name.clone(),
            Row::Others => "Every other app".to_owned(),
        }
    }

    fn add(&mut self, mut rule: Map<String, Value>) {
        rule.insert("lights".to_owned(), self.rules["default"]["lights"].clone());
        if let Some(rules) = self.rules["rules"].as_array_mut() {
            rules.push(Value::Object(rule));
        }
    }

    fn change(&mut self, action: AppsAction) -> Option<String> {
        match action {
            AppsAction::Add(i) => {
                let open = self.open.get(i)?;
                let name = open.name.clone();
                let rule = json!({"app": open.app, "name": name});
                self.add(rule.as_object().cloned()?);
                Some(format!("Added {name}. Pick what it gets."))
            }
            AppsAction::AddTitle => {
                let title = std::mem::take(&mut self.title).trim().to_owned();
                if title.is_empty() {
                    self.status.say("Type a part of the window's title first, like BeamNG.", "bad");
                    return None;
                }
                self.add(json!({"window": title}).as_object().cloned()?);
                Some(format!("Added windows with \"{title}\" in the title. Pick what they get."))
            }
            AppsAction::Setup(row, setup) => {
                let said = match &setup {
                    Some(name) => format!("{}: the {name} setup.", self.named(&row)),
                    None => format!("{}: the keys stay as they are.", self.named(&row)),
                };
                let rule = self.rule_mut(&row).as_object_mut()?;
                match setup {
                    Some(name) => drop(rule.insert("preset".to_owned(), Value::from(name))),
                    None => drop(rule.remove("preset")),
                }
                Some(said)
            }
            AppsAction::Lights(row, lights) => {
                let label = EFFECTS.iter().zip(AUTO_LIGHTS).find(|(_, name)| **name == lights).map(|((l, ..), _)| *l);
                let said = format!("{}: {}.", self.named(&row), label.unwrap_or(&lights).to_lowercase());
                self.rule_mut(&row)["lights"] = Value::from(lights);
                Some(said)
            }
            AppsAction::Remove(i) => {
                let name = self.named(&Row::App(i));
                self.rules["rules"].as_array_mut()?.remove(i);
                Some(format!("Removed {name}."))
            }
            AppsAction::LookAgain | AppsAction::TurnOn | AppsAction::TurnOff => None,
        }
    }
}

impl KeyboardPage {
    pub fn open_apps(&mut self) {
        self.apps.get_or_insert_with(Apps::new).shown = true;
        self.show_app_rules();
        self.look_for_open_apps();
    }

    pub(super) fn show_app_rules(&mut self) {
        let presets: Vec<String> = self.preset.items.iter().map(|(_, name)| name.clone()).collect();
        let lighting = AUTO_LIGHTS[self.effect.value().copied().unwrap_or(0)];
        if let Some(apps) = self.apps.as_mut() {
            apps.loaded(&self.app_rules, self.apps_on, &presets, lighting);
        }
    }

    fn look_for_open_apps(&mut self) {
        self.submit(|keyboard| {
            let listed = keyboard.call(&Call::OpenWindows);
            Box::new(move |page: &mut KeyboardPage| {
                let Some(apps) = page.apps.as_mut() else { return };
                apps.windows_hidden = listed.map_err(|e| e.0).and_then(|l| apps.hear_open_apps(&l)).err();
            })
        });
    }

    pub fn apps_action(&mut self, action: AppsAction) {
        let Some(apps) = self.apps.as_mut() else { return };
        let (rules, running) = match action {
            AppsAction::LookAgain => return self.look_for_open_apps(),
            AppsAction::TurnOff => {
                let said = "Off. The keyboard's normal lighting is back.".to_owned();
                return self.apps_call(Call::Stop("auto".to_owned()), said);
            }
            AppsAction::TurnOn => {
                let said = "On. The keyboard follows the app in front, in the lighting effect's place.".to_owned();
                let call = Call::SetAppRules(apps.rules.clone(), true);
                return self.apps_call(call, said);
            }
            change => {
                let Some(said) = apps.change(change) else { return };
                apps.status.say(said, "");
                (apps.rules.clone(), apps.running)
            }
        };
        let said = apps.status.text.clone();
        self.apps_call(Call::SetAppRules(rules, running), said);
    }

    fn apps_call(&mut self, call: Call, said: String) {
        self.submit(move |keyboard| {
            let done = keyboard.call(&call);
            Box::new(move |page: &mut KeyboardPage| {
                if let Some(apps) = page.apps.as_mut() {
                    match done {
                        Ok(_) => apps.status.say(said, ""),
                        Err(e) => apps.status.say(e.0, "bad"),
                    }
                }
                page.refresh();
            })
        });
    }
}
