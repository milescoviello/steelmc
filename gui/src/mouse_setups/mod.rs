pub mod device;
pub mod view;

use crate::keyboard::apps::app_name;
use crate::runner::{Apply, Runner};
use crate::widgets::choice::Choice;
use crate::widgets::panel::Status;
use serde_json::Value;
use steelmc_focus::Window;
use steelmc_setups::{App, Mouse, Store};

const AS_IT_IS: &str = "Leave as it is";

pub trait Setups: Send {
    fn load(&mut self) -> Result<Store, String>;
    fn keep(&mut self, store: &Store) -> Result<(), String>;
    fn current(&mut self, id: &str) -> Result<Value, String>;
    fn apply(&mut self, id: &str, setup: &Value) -> Result<(), String>;
    fn open_apps(&mut self) -> Result<Vec<Window>, String>;
    fn follows(&mut self) -> bool;
    fn follow(&mut self, on: bool) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    App(usize),
    Others,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SaveAs(String),
    Use(String),
    Delete(String),
    Add(usize),
    AddTitle(String),
    Setup(Row, Option<String>),
    Remove(usize),
    LookAgain,
    Follow(bool),
}

type Job = Runner<Box<dyn Setups>, MouseSetups>;

#[allow(clippy::struct_excessive_bools)] // one for each state the window shows
pub struct MouseSetups {
    runner: Job,
    pub id: String,
    pub mouse: String,
    pub store: Store,
    pub open: Vec<Window>,
    pub follows: bool,
    pub hidden: Option<String>,
    pub unreadable: bool,
    pub status: Status,
    pub name: String,
    pub title: String,
    pub shown: bool,
    applied: bool,
}

impl MouseSetups {
    pub fn new(runner: Job) -> MouseSetups {
        MouseSetups {
            runner,
            id: String::new(),
            mouse: String::new(),
            store: Store::default(),
            open: Vec::new(),
            follows: false,
            hidden: None,
            unreadable: false,
            status: Status::default(),
            name: String::new(),
            title: String::new(),
            shown: false,
            applied: false,
        }
    }

    pub fn open(&mut self, pid: &str, mouse: &str) {
        steelmc_setups::mice::id_of(pid).clone_into(&mut self.id);
        mouse.clone_into(&mut self.mouse);
        self.status = Status::default();
        self.shown = true;
        self.submit(|setups| {
            let (loaded, follows) = (setups.load(), setups.follows());
            Box::new(move |page: &mut MouseSetups| {
                page.follows = follows;
                page.unreadable = loaded.is_err();
                match loaded {
                    Ok(store) => page.store = store,
                    Err(why) => page.status.say(why, "bad"),
                }
            })
        });
        self.look_for_apps();
    }

    fn submit(&mut self, job: impl FnOnce(&mut Box<dyn Setups>) -> Apply<MouseSetups> + Send + 'static) {
        self.runner.submit(job);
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

    pub fn mouse_changed(&mut self) -> bool {
        std::mem::take(&mut self.applied)
    }

    fn look_for_apps(&mut self) {
        self.submit(|setups| {
            let open = setups.open_apps();
            Box::new(move |page: &mut MouseSetups| {
                page.hidden = open.as_ref().err().cloned();
                page.open = open.unwrap_or_default().into_iter().filter(|w| w.app != crate::APP_ID).collect();
            })
        });
    }

    pub fn this_mouse(&self) -> Mouse {
        self.store.mice.get(&self.id).cloned().unwrap_or_default()
    }

    pub fn setups(&self) -> Vec<String> {
        self.this_mouse().setups.into_keys().collect()
    }

    pub fn setup_choice(&self, picked: Option<&str>) -> Choice<Option<String>> {
        let kept = self.setups().into_iter().map(|name| (name.clone(), Some(name)));
        let mut choice = Choice::new(std::iter::once((AS_IT_IS.to_owned(), None)).chain(kept));
        choice.show_value(&picked.map(str::to_owned), |name| {
            format!("{} (deleted)", name.as_deref().unwrap_or_default())
        });
        choice
    }

    pub fn apps_to_add(&self) -> Choice<Option<usize>> {
        let has = self.this_mouse().apps;
        let new = |w: &Window| !has.iter().any(|app| app.title.is_empty() && app.app == w.app);
        let listed = self.open.iter().enumerate().filter(|(_, w)| new(w)).map(|(i, w)| {
            let name = app_name(&w.app, &w.title);
            let label = if name == w.title || w.title.is_empty() { name } else { format!("{name}: {}", w.title) };
            (label, Some(i))
        });
        Choice::new(std::iter::once(("Add an open app".to_owned(), None)).chain(listed))
    }

    pub fn can_follow(&self) -> bool {
        self.hidden.is_none() && !self.unreadable && self.store.mice.values().any(|mouse| !mouse.apps.is_empty())
    }

    pub fn action(&mut self, action: Action) {
        match action {
            Action::SaveAs(name) => self.save_as(name.trim().to_owned()),
            Action::Use(name) => self.use_now(name),
            Action::LookAgain => self.look_for_apps(),
            Action::Follow(on) => self.follow(on),
            change => {
                let mut mouse = self.this_mouse();
                if let Some(said) = self.change(&mut mouse, change) {
                    self.keep(mouse, said);
                }
            }
        }
    }

    fn change(&self, mouse: &mut Mouse, action: Action) -> Option<String> {
        Some(match action {
            Action::Delete(name) => {
                mouse.setups.remove(&name)?;
                let picks = mouse.apps.iter_mut().map(|app| &mut app.setup).chain([&mut mouse.otherwise]);
                picks.filter(|pick| pick.as_ref() == Some(&name)).for_each(|pick| *pick = None);
                format!("Deleted {name}.")
            }
            Action::Add(i) => {
                let window = self.open.get(i)?;
                let name = app_name(&window.app, &window.title);
                let said = format!("Added {name}. Pick what it gets.");
                mouse.apps.push(App { app: window.app.clone(), name, ..App::default() });
                said
            }
            Action::AddTitle(title) => {
                let title = title.trim().to_owned();
                if title.is_empty() {
                    return None;
                }
                let said = format!("Added windows with \"{title}\" in the title. Pick what they get.");
                mouse.apps.push(App { title, ..App::default() });
                said
            }
            Action::Setup(row, setup) => {
                let (named, pick) = match row {
                    Row::App(i) => {
                        let app = mouse.apps.get_mut(i)?;
                        (app_label(app), &mut app.setup)
                    }
                    Row::Others => ("Every other app".to_owned(), &mut mouse.otherwise),
                };
                pick.clone_from(&setup);
                format!(
                    "{named}: {}.",
                    setup.map_or("the mouse stays as it is".to_owned(), |name| format!("the {name} setup"))
                )
            }
            Action::Remove(i) if i < mouse.apps.len() => format!("Removed {}.", app_label(&mouse.apps.remove(i))),
            _ => return None,
        })
    }

    fn keep(&mut self, mouse: Mouse, said: String) {
        let mut store = self.store.clone();
        store.mice.insert(self.id.clone(), mouse);
        self.submit(move |setups| {
            let kept = setups.keep(&store);
            Box::new(move |page: &mut MouseSetups| match kept {
                Ok(()) => {
                    page.store = store;
                    page.status.say(said, "");
                }
                Err(why) => page.status.say(why, "bad"),
            })
        });
    }

    fn save_as(&mut self, name: String) {
        if name.is_empty() {
            self.status.say("Give the setup a name first.", "bad");
            return;
        }
        self.name.clear();
        let id = self.id.clone();
        self.submit(move |setups| {
            let current = setups.current(&id);
            Box::new(move |page: &mut MouseSetups| match current {
                Ok(setup) => {
                    let mut mouse = page.this_mouse();
                    mouse.setups.insert(name.clone(), setup);
                    page.keep(mouse, format!("Saved {name}, with what's set on the mouse now."));
                }
                Err(why) => page.status.say(why, "bad"),
            })
        });
    }

    fn use_now(&mut self, name: String) {
        let Some(setup) = self.this_mouse().setups.remove(&name) else { return };
        let id = self.id.clone();
        self.submit(move |setups| {
            let done = setups.apply(&id, &setup);
            Box::new(move |page: &mut MouseSetups| match done {
                Ok(()) => {
                    page.applied = true;
                    page.status.say(format!("Using {name}. It lasts until the mouse powers off."), "");
                }
                Err(why) => page.status.say(why, "bad"),
            })
        });
    }

    fn follow(&mut self, on: bool) {
        self.submit(move |setups| {
            let done = setups.follow(on);
            let follows = setups.follows();
            Box::new(move |page: &mut MouseSetups| {
                page.follows = follows || (on && done.is_ok());
                match done {
                    Ok(()) if on => page.status.say("On, now and at every login.", ""),
                    Ok(()) => page.status.say("Off. The mouse keeps the setup it has.", ""),
                    Err(why) => page.status.say(why, "bad"),
                }
            })
        });
    }
}

pub fn app_label(app: &App) -> String {
    let named = [&app.name, &app.app, &app.title].into_iter().find(|text| !text.is_empty());
    named.map_or_else(|| "Any app".to_owned(), Clone::clone)
}
