use eframe::egui;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::mouse_setups::{Action, MouseSetups, Row, Setups, view};
use steelmc_app::runner::Runner;
use steelmc_focus::Window;
use steelmc_setups::Store;

const NO_SETUPS: [String; 0] = [];

#[derive(Default)]
struct State {
    kept: Store,
    calls: Vec<String>,
    asleep: bool,
    follows: bool,
    hidden: Option<String>,
}

struct Fake(Arc<Mutex<State>>);

impl Setups for Fake {
    fn load(&mut self) -> Result<Store, String> {
        Ok(self.0.lock().unwrap().kept.clone())
    }
    fn keep(&mut self, store: &Store) -> Result<(), String> {
        self.0.lock().unwrap().kept = store.clone();
        Ok(())
    }
    fn current(&mut self, id: &str) -> Result<Value, String> {
        if self.0.lock().unwrap().asleep { Err("It's asleep.".to_owned()) } else { Ok(json!([["of", id]])) }
    }
    fn apply(&mut self, id: &str, setup: &Value) -> Result<(), String> {
        self.0.lock().unwrap().calls.push(format!("{id} {setup}"));
        Ok(())
    }
    fn open_apps(&mut self) -> Result<Vec<Window>, String> {
        let window = |app: &str, title: &str| Window { app: app.to_owned(), title: title.to_owned() };
        let open = vec![window("steam_app_284160", "BeamNG.drive"), window("org.mozilla.firefox", "News")];
        self.0.lock().unwrap().hidden.clone().map_or(Ok(open), Err)
    }
    fn follows(&mut self) -> bool {
        self.0.lock().unwrap().follows
    }
    fn follow(&mut self, on: bool) -> Result<(), String> {
        self.0.lock().unwrap().follows = on;
        Ok(())
    }
}

fn page(state: &Arc<Mutex<State>>, pid: &str) -> MouseSetups {
    let mut page = MouseSetups::new(Runner::inline(Box::new(Fake(state.clone()))));
    page.open(pid, "Some mouse");
    page.pump();
    page
}

fn act(page: &mut MouseSetups, action: Action) -> String {
    page.action(action);
    page.pump();
    page.status.text.clone()
}

#[test]
fn a_setup_is_saved_used_and_deleted() {
    let state = Arc::new(Mutex::new(State::default()));
    let mut page = page(&state, "1824");
    assert_eq!(act(&mut page, Action::SaveAs(" ".to_owned())), "Give the setup a name first.");
    act(&mut page, Action::SaveAs("Gaming".to_owned()));
    assert_eq!(page.setups(), ["Gaming"]);
    assert_eq!(state.lock().unwrap().kept.mice["1824"].setups["Gaming"], json!([["of", "1824"]]));

    act(&mut page, Action::Use("Gaming".to_owned()));
    assert_eq!(state.lock().unwrap().calls, [r#"1824 [["of","1824"]]"#]);
    assert!(page.mouse_changed() && !page.mouse_changed());

    act(&mut page, Action::Add(0));
    act(&mut page, Action::Setup(Row::App(0), Some("Gaming".to_owned())));
    assert_eq!(act(&mut page, Action::Delete("Gaming".to_owned())), "Deleted Gaming.");
    assert_eq!(page.setups(), NO_SETUPS);
    assert_eq!(page.this_mouse().apps[0].setup, None, "no app asks for a setup that's gone");
}

#[test]
fn a_mouse_that_is_asleep_saves_nothing() {
    let state = Arc::new(Mutex::new(State { asleep: true, ..State::default() }));
    let mut page = page(&state, "1824");
    assert_eq!(act(&mut page, Action::SaveAs("Gaming".to_owned())), "It's asleep.");
    assert_eq!(page.setups(), NO_SETUPS);
}

#[test]
fn an_app_gets_its_setup_and_the_mouse_follows_once_turned_on() {
    let state = Arc::new(Mutex::new(State::default()));
    let mut page = page(&state, "1824");
    assert!(!page.can_follow(), "no app has a setup yet");
    for name in ["Gaming", "Desk"] {
        act(&mut page, Action::SaveAs(name.to_owned()));
    }
    assert_eq!(page.apps_to_add().texts(), ["Add an open app", "BeamNG.drive", "Firefox: News"]);
    assert_eq!(act(&mut page, Action::Add(0)), "Added BeamNG.drive. Pick what it gets.");
    assert_eq!(page.apps_to_add().texts(), ["Add an open app", "Firefox: News"]);
    let said = act(&mut page, Action::Setup(Row::App(0), Some("Gaming".to_owned())));
    assert_eq!(said, "BeamNG.drive: the Gaming setup.");
    act(&mut page, Action::Setup(Row::Others, Some("Desk".to_owned())));

    let mouse = state.lock().unwrap().kept.mice["1824"].clone();
    let front = |app: &str| Window { app: app.to_owned(), title: String::new() };
    assert_eq!(mouse.for_window(&front("steam_app_284160")), Some("Gaming"));
    assert_eq!(mouse.for_window(&front("org.kde.konsole")), Some("Desk"));

    assert!(page.can_follow());
    act(&mut page, Action::Follow(true));
    assert!(page.follows && state.lock().unwrap().follows);
    act(&mut page, Action::Follow(false));
    assert!(!page.follows);
    assert_eq!(act(&mut page, Action::Remove(0)), "Removed BeamNG.drive.");
}

#[test]
fn an_aerox_9_is_one_mouse_on_its_dongle_and_its_cable() {
    let state = Arc::new(Mutex::new(State::default()));
    act(&mut page(&state, "1858"), Action::SaveAs("Gaming".to_owned()));
    assert_eq!(page(&state, "185a").setups(), ["Gaming"]);
    assert!(page(&state, "1824").setups().is_empty(), "each mouse has its own");
}

#[test]
fn a_desktop_that_hides_its_windows_says_so_and_setups_still_work() {
    let hidden = Some("GNOME on Wayland doesn't tell.".to_owned());
    let state = Arc::new(Mutex::new(State { hidden, ..State::default() }));
    let mut page = page(&state, "1824");
    act(&mut page, Action::SaveAs("Gaming".to_owned()));
    act(&mut page, Action::AddTitle("BeamNG".to_owned()));
    assert!(!page.can_follow() && page.hidden.is_some());
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    let before = page.store.clone();
    let mut actions = Vec::new();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| view::window(ui, &mut page, &mut actions));
    });
    assert!(actions.is_empty() && page.store == before);
}
