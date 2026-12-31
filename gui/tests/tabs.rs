mod support;

use eframe::egui;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use steelmc_app::ask::Confirm;
use steelmc_app::other::input::{Input, at};
use steelmc_app::other::tab::{GearTab, Picks, Shows};
use steelmc_app::other::{Detail, DevicesPage, GearDevices, Scan, name_of};
use steelmc_app::runner::Runner;
use steelmc_common::Json;
use steelmc_devices::Error;

const RIVAL: &str = "1038:1824";
const AEROX: &str = "1038:1858";

struct State {
    found: Vec<Json>,
    covered: Json,
    calls: Vec<Value>,
}

struct Plugged(Arc<Mutex<State>>);

impl GearDevices for Plugged {
    fn scan(&mut self) -> Result<Scan, Error> {
        let state = self.0.lock().unwrap();
        let part = |pair: &Json, i: usize| pair.as_list().unwrap()[i].clone();
        let covered = state.covered.as_obj().unwrap().iter().map(|(pid, p)| (pid.clone(), part(p, 0), part(p, 1)));
        Ok((state.found.clone(), covered.collect()))
    }
    fn status(&mut self, _: &str) -> Result<Json, Error> {
        Ok(Json::Null)
    }
    fn set(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error> {
        self.0.lock().unwrap().calls.push(json!([pid, name, value]));
        Ok(())
    }
    fn apply(&mut self, _: &str, _: &str, _: Option<&str>) -> Result<(), Error> {
        Ok(())
    }
    fn keeps(&mut self) -> Result<bool, Error> {
        Ok(false)
    }
    fn keep(&mut self, _: bool) -> Result<(), Error> {
        Ok(())
    }
    fn save(&mut self, pid: &str) -> Result<(), Error> {
        self.0.lock().unwrap().calls.push(json!([pid, "save"]));
        Ok(())
    }
    fn report_url(&mut self, _: &Json) -> Result<String, Error> {
        Ok(String::new())
    }
    fn check_report_url(&mut self, _: &Json, _: &str) -> Result<String, Error> {
        Ok(String::new())
    }
    fn measure_polling(&mut self, _: &str) -> Result<u32, Error> {
        Ok(0)
    }
}

fn all() -> (Vec<Json>, Json) {
    let recording = Json::parse(include_str!("devices.json")).unwrap();
    let device = at(&recording, "device");
    (at(device, "found").as_list().unwrap().to_vec(), at(device, "covered").clone())
}

fn plugged_in(ids: &[&str]) -> Arc<Mutex<State>> {
    let (found, covered) = all();
    let state = Arc::new(Mutex::new(State { found: Vec::new(), covered, calls: Vec::new() }));
    plug(&state, &found, ids);
    state
}

fn plug(state: &Arc<Mutex<State>>, from: &[Json], ids: &[&str]) {
    let is = |id: &str| from.iter().find(|f| at(f, "id").as_str() == Some(id)).unwrap().clone();
    state.lock().unwrap().found = ids.iter().map(|id| is(id)).collect();
}

fn tab(kind: &'static str, state: &Arc<Mutex<State>>, picks: Picks) -> GearTab {
    let runner = Runner::inline(Box::new(Plugged(state.clone())) as Box<dyn GearDevices>);
    let remembered = Rc::new(|_: &str| Json::obj::<String>([]));
    let page = DevicesPage::new(runner, Confirm::Always(true), Box::new(|_| true), remembered);
    let mut tab = GearTab::new(kind, page, picks);
    assert_eq!(tab.changed(), None, "it hasn't looked yet");
    tab.look();
    tab
}

fn kept_in(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("steelmc-tabs-{}-{name}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn title(tab: &GearTab) -> String {
    tab.gear.current.as_ref().map(name_of).unwrap_or_default()
}

#[test]
fn a_mouse_without_a_page_of_its_own_is_set_on_the_mouse_tab() {
    let state = plugged_in(&[RIVAL, "1038:1640", "1038:2202"]);
    let mut tab = tab("mouse", &state, Picks(None));
    assert_eq!(tab.changed(), Some(Shows::TheSettings));
    assert_eq!((title(&tab).as_str(), tab.pick.items.len()), ("SteelSeries Rival 3", 1));
    assert_eq!(tab.changed(), None);
    let index = tab.gear.inputs.iter().position(|s| s.name == "polling_rate").unwrap();
    tab.gear.apply(index);
    assert_eq!(state.lock().unwrap().calls, [json!(["1824", "polling_rate", "1000"])]);
}

#[test]
fn a_button_is_bound_to_the_key_that_is_typed() {
    let state = plugged_in(&[RIVAL]);
    let mut tab = tab("mouse", &state, Picks(None));
    tab.changed();
    let german = steelmc_app::legend::Legend::new(&support::layouts::keymap("de"));
    tab.gear.relabel(&german);
    let index = tab.gear.inputs.iter().position(|s| s.name == "buttons_mapping").unwrap();
    let Input::Text { text, .. } = &mut tab.gear.inputs[index].input else { panic!("a box to type in") };
    "button4=z".clone_into(text);
    tab.gear.apply(index);
    tab.gear.pump();
    assert_eq!(state.lock().unwrap().calls, [json!(["1824", "buttons_mapping", "button4=y"])]);
    assert!(tab.gear.status.text.contains("button4=z"), "{}", tab.gear.status.text);
}

#[test]
fn with_two_mice_the_tab_lets_you_pick_and_remembers() {
    let path = kept_in("two");
    let state = plugged_in(&[RIVAL, AEROX]);
    let mut first = tab("mouse", &state, Picks(Some(path.clone())));
    assert_eq!(first.changed(), Some(Shows::ItsOwnPage), "the one with a page of its own, until told otherwise");
    assert_eq!(first.pick.texts(), ["SteelSeries Rival 3", "SteelSeries Aerox 9 Wireless"]);
    assert!(!path.exists(), "nothing was picked");

    first.pick.pick(&RIVAL.to_owned());
    assert_eq!((first.changed(), title(&first).as_str()), (Some(Shows::TheSettings), "SteelSeries Rival 3"));
    let mut again = tab("mouse", &state, Picks(Some(path.clone())));
    assert_eq!((again.changed(), title(&again).as_str()), (Some(Shows::TheSettings), "SteelSeries Rival 3"));

    again.pick.pick(&AEROX.to_owned());
    assert_eq!(again.changed(), Some(Shows::ItsOwnPage));
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(kept, json!({ "mouse": AEROX }));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_wireless_mouse_on_its_cable_is_one_mouse() {
    let state = plugged_in(&[AEROX, RIVAL]);
    let cable = [("id", "1038:185a"), ("name", "Aerox 9 Wireless"), ("kind", "mouse"), ("support", "full")];
    state.lock().unwrap().found.push(Json::obj(cable.map(|(key, value)| (key, Json::from(value)))));
    let mut tab = tab("mouse", &state, Picks(None));
    assert_eq!(tab.changed(), Some(Shows::ItsOwnPage));
    assert_eq!(tab.pick.texts(), ["SteelSeries Aerox 9 Wireless", "SteelSeries Rival 3"]);
    tab.pick.pick(&RIVAL.to_owned());
    assert_eq!((tab.changed(), title(&tab).as_str()), (Some(Shows::TheSettings), "SteelSeries Rival 3"));
}

#[test]
fn unplugging_and_plugging_in_again_goes_back_to_the_picked_one() {
    let (found, _) = all();
    let path = kept_in("again");
    let state = plugged_in(&[RIVAL, AEROX]);
    let mut tab = tab("mouse", &state, Picks(Some(path.clone())));
    tab.changed();
    tab.pick.pick(&RIVAL.to_owned());
    tab.changed();
    for (there, shows) in
        [(&[AEROX][..], Shows::ItsOwnPage), (&[AEROX, RIVAL], Shows::TheSettings), (&[], Shows::ItsOwnPage)]
    {
        plug(&state, &found, there);
        tab.look();
        assert_eq!(tab.changed(), Some(shows), "{there:?}");
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn another_mouse_plugged_in_leaves_the_page_that_is_open() {
    let (found, _) = all();
    let state = plugged_in(&[RIVAL]);
    let mut tab = tab("mouse", &state, Picks(None));
    tab.changed();
    plug(&state, &found, &[AEROX, RIVAL]);
    tab.look();
    assert_eq!((tab.changed(), tab.pick.text()), (None, "SteelSeries Rival 3"));
}

#[test]
fn looking_again_keeps_a_running_test_and_what_is_typed() {
    let state = plugged_in(&[RIVAL]);
    let mut tab = tab("mouse", &state, Picks(None));
    tab.changed();
    tab.gear.start_check();
    assert!(tab.gear.guided.is_some());
    tab.look();
    tab.changed();
    assert!(tab.gear.guided.is_some());
}

#[test]
fn a_headset_is_set_through_its_transmitter_only() {
    let state = plugged_in(&["1038:12e0", "1038:12e1", "1038:1859", "1038:2202"]);
    let mut tab = tab("headset", &state, Picks(None));
    assert_eq!(tab.changed(), Some(Shows::TheSettings));
    assert_eq!(tab.pick.texts(), ["Arctis Nova 7"]);
}

#[test]
fn a_tab_draws_what_it_shows_and_one_not_supported_can_be_asked_for() {
    let state = plugged_in(&[RIVAL]);
    let unknown = [("id", Json::from("1038:9999")), ("name", Json::from("New mouse")), ("kind", Json::from("mouse"))];
    state.lock().unwrap().found = vec![Json::obj(unknown)];
    let mut unsupported = tab("mouse", &state, Picks(None));
    assert_eq!(unsupported.changed(), Some(Shows::TheSettings));
    assert!(matches!(unsupported.gear.detail, Detail::Unsupported { .. }));

    let state = plugged_in(&[RIVAL]);
    let mut settings = tab("mouse", &state, Picks(None));
    settings.changed();
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    for tab in [&mut unsupported, &mut settings] {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| tab.show(ui));
        });
    }
}
