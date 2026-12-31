//! The definitions keep their order, so the recording's device data is read with the workspace's own Json.

mod support;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect};
use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::ask::Confirm;
use steelmc_app::other::guided::Stage;
use steelmc_app::other::input::{Input, at};
use steelmc_app::other::{Detail, DevicesPage, GearDevices, Scan, Then, name_of};
use steelmc_app::runner::Runner;
use steelmc_common::Json;
use steelmc_devices::Error;
use steelmc_devices::check::{self, Back, Outcome, Restored, SKIPPED, Trial};
use steelmc_devices::definitions::{Covered, Definitions};
use support::{arg_bool, arg_i64, arg_str};

struct State {
    found: Vec<Json>,
    covered: Json,
    report: Json,
    calls: Vec<Value>,
    fail: Option<String>,
    polling: Option<u32>,
    keeps: bool,
}

struct FakeGear(Arc<Mutex<State>>);

impl FakeGear {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().expect("one test at a time")
    }

    fn failing(&self) -> Result<(), Error> {
        self.state().fail.clone().map_or(Ok(()), |message| Err(Error::Message(message)))
    }
}

impl GearDevices for FakeGear {
    fn scan(&mut self) -> Result<Scan, Error> {
        let state = self.state();
        let covered = state.covered.as_obj().unwrap_or_default().iter();
        let covered = covered.map(|(pid, pair)| (pid.clone(), list_item(pair, 0), list_item(pair, 1)));
        Ok((state.found.clone(), covered.collect()))
    }

    fn status(&mut self, _pid: &str) -> Result<Json, Error> {
        self.failing()?;
        Ok(self.state().report.clone())
    }

    fn set(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error> {
        self.failing()?;
        self.state().calls.push(json!(["set", pid, name, value]));
        Ok(())
    }

    fn save(&mut self, pid: &str) -> Result<(), Error> {
        self.failing()?;
        self.state().calls.push(json!(["save", pid]));
        Ok(())
    }

    fn apply(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), Error> {
        self.failing()?;
        self.state().calls.push(json!(["apply", pid, name, value]));
        Ok(())
    }

    fn keeps(&mut self) -> Result<bool, Error> {
        Ok(self.state().keeps)
    }

    fn keep(&mut self, on: bool) -> Result<(), Error> {
        self.failing()?;
        self.state().keeps = on;
        Ok(())
    }

    fn check_report_url(&mut self, found: &Json, tried: &str) -> Result<String, Error> {
        self.failing()?;
        let id = at(found, "id").py_str();
        self.state().calls.push(json!(["check_report", id, tried]));
        Ok(format!("https://example/issue?device={id}&checked"))
    }

    fn measure_polling(&mut self, _pid: &str) -> Result<u32, Error> {
        self.state().polling.ok_or_else(|| Error::Message("It didn't move enough to tell.".to_owned()))
    }

    fn report_url(&mut self, found: &Json) -> Result<String, Error> {
        self.failing()?;
        let id = at(found, "id").py_str();
        self.state().calls.push(json!(["report", id]));
        Ok(format!("https://example/issue?device={id}"))
    }
}

fn list_item(list: &Json, i: usize) -> Json {
    list.as_list().and_then(|items| items.get(i)).cloned().unwrap_or(Json::Null)
}

fn label(text: &str) -> Value {
    json!(["label", text])
}

fn button(text: &str, primary: bool) -> Value {
    json!(["button", text, primary, true])
}

fn list_view(p: &DevicesPage) -> Vec<Value> {
    let mut out = vec![json!(["title", "Plugged in"])];
    if p.found.is_empty() {
        out.push(label("No SteelSeries devices found."));
    }
    for found in &p.found {
        out.push(button(&name_of(found), false));
        out.push(label(&p.support_note(found)));
    }
    out
}

fn input_view(input: &Input) -> Option<Value> {
    Some(match input {
        Input::Choice(choice) => json!(["combo", false, choice.text(), choice.texts()]),
        Input::Number { value, min, max, step } => json!(["spin", value, min, max, step]),
        Input::Text { text, placeholder } => json!(["edit", text, placeholder]),
        Input::Editable { text, items, .. } => json!(["combo", true, text, items]),
        Input::Action => return None,
    })
}

fn detail_view(p: &DevicesPage) -> Vec<Value> {
    match &p.detail {
        Detail::Nothing => vec![label("Pick a device on the left.")],
        Detail::Elsewhere { title, note } => vec![json!(["title", title]), label(note)],
        Detail::Unsupported { title } => vec![
            json!(["title", title]),
            label("This one isn't supported yet. Ask for it: the report says what's needed to add it."),
            button("Ask for it", false),
        ],
        Detail::Settings { title, warning, can_read, can_save, .. } => {
            let mut out = vec![json!(["title", title]), label(warning), label(&p.readout)];
            if *can_read {
                out.push(button("Read battery and status", false));
            }
            for setting in &p.inputs {
                out.push(label(&setting.label));
                out.extend(input_view(&setting.input));
                out.push(button(if setting.input == Input::Action { "Do it" } else { "Set" }, false));
            }
            out.push(button("Report how it went", false));
            if *can_save {
                out.push(button("Save to device", true));
            }
            out
        }
    }
}

fn view(p: &DevicesPage) -> Value {
    let inputs: Vec<&str> = p.inputs.iter().map(|s| s.name.as_str()).collect();
    json!({
        "list": list_view(p), "current": p.current.as_ref().map(|c| at(c, "id").py_str()), "inputs": inputs,
        "detail": detail_view(p), "status": [p.status.text, p.status.kind],
    })
}

fn set_input(p: &mut DevicesPage, name: &str, value: &Value) {
    let setting = p.inputs.iter_mut().find(|s| s.name == name).expect("a setting on the page");
    match &mut setting.input {
        Input::Number { value: v, min, max, .. } => *v = value.as_i64().unwrap_or(0).clamp(*min, *max),
        Input::Choice(choice) => drop(choice.pick(&value.as_str().unwrap_or("").to_owned())),
        Input::Text { text, .. } | Input::Editable { text, .. } => value.as_str().unwrap_or("").clone_into(text),
        Input::Action => {}
    }
}

fn step(p: &mut DevicesPage, state: &Arc<Mutex<State>>, s: &Value) {
    match s[0].as_str().expect("a step name") {
        "refresh" => p.refresh(),
        "pick" => p.show_device(Some(p.found[arg_i64(s, 1) as usize].clone())),
        "input" => set_input(p, &arg_str(s, 1), &s[2]),
        "apply" => {
            let index = p.inputs.iter().position(|setting| setting.name == arg_str(s, 1)).expect("a setting");
            p.apply(index);
        }
        "click" => match arg_str(s, 1).as_str() {
            "Read battery and status" => p.read_status(),
            "Save to device" => p.save(),
            "Report how it went" | "Ask for it" => p.send_report(),
            other => panic!("no button {other}"),
        },
        "status" => state.lock().unwrap().report = Json::parse(&s[1].to_string()).unwrap(),
        "fail" => state.lock().unwrap().fail = s[1].as_str().map(str::to_owned),
        "unplug" => drop(state.lock().unwrap().found.remove(arg_i64(s, 1) as usize)),
        "browser" => {
            let works = arg_bool(s, 1);
            p.open_url = Box::new(move |_| works);
        }
        "confirm" => p.confirm = Confirm::Always(arg_bool(s, 1)),
        other => panic!("no step called {other}"),
    }
}

fn run(device: &Json, start: &Map<String, Value>, case: &Value) -> Vec<String> {
    let state = Arc::new(Mutex::new(State {
        found: at(device, "found").as_list().unwrap_or_default().to_vec(),
        covered: at(device, "covered").clone(),
        report: at(device, "report").clone(),
        calls: Vec::new(),
        fail: None,
        polling: None,
        keeps: false,
    }));
    let remembered = at(device, "remembered").clone();
    let mut page = DevicesPage::new(
        Runner::inline(Box::new(FakeGear(state.clone()))),
        Confirm::Always(true),
        Box::new(|_| true),
        std::rc::Rc::new(move |pid| at(&remembered, pid).clone()),
    );
    page.refresh();
    page.pump();
    let mut shown = start.clone();
    let mut problems = Vec::new();
    for (i, recorded) in case["steps"].as_array().unwrap().iter().enumerate() {
        if i > 0 {
            step(&mut page, &state, &recorded["step"]);
            page.pump();
        }
        support::update(&mut shown, &recorded["view"]);
        let calls = std::mem::take(&mut state.lock().unwrap().calls);
        if Value::from(calls.clone()) != recorded["calls"] {
            problems.push(format!("step {i} {}: calls {calls:?}\n  recorded {}", recorded["step"], recorded["calls"]));
        }
        let differences = support::differences(&shown, &view(&page));
        if !differences.is_empty() {
            problems.push(format!("step {i} {}:\n{}", recorded["step"], differences.join("\n")));
        }
    }
    problems
}

#[test]
fn a_part_without_a_tab_of_its_own_points_into_the_list() {
    let device = |id: &str, kind: Json| {
        Json::obj([
            ("id", Json::from(id)),
            ("product", Json::from("Speaker")),
            ("kind", kind),
            ("support", Json::from("part of a supported device")),
            ("tools", Json::List(Vec::new())),
        ])
    };
    let state = Arc::new(Mutex::new(State {
        found: vec![device("1038:aaa1", Json::Null), device("1038:aaa2", Json::from("headset"))],
        covered: Json::obj::<String>([]),
        report: Json::Null,
        calls: Vec::new(),
        fail: None,
        polling: None,
        keeps: false,
    }));
    let mut page = DevicesPage::new(
        Runner::inline(Box::new(FakeGear(state))),
        Confirm::Always(true),
        Box::new(|_| true),
        std::rc::Rc::new(|_| Json::obj::<String>([])),
    );
    page.refresh();
    page.pump();
    let notes: Vec<String> = page.found.iter().map(|found| page.support_note(found)).collect();
    assert_eq!(notes, ["Part of another device in this list", "Part of a device on the Headset tab"]);
}

#[test]
fn every_recorded_devices_case() {
    let recording = support::load("devices.json");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/devices.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    support::check_all(&recording.cases, |case| run(at(&ordered, "device"), &recording.start, case));
}

fn rival_shown() -> (DevicesPage, Arc<Mutex<State>>) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/devices.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let device = at(&ordered, "device").clone();
    let state = Arc::new(Mutex::new(State {
        found: at(&device, "found").as_list().unwrap_or_default().to_vec(),
        covered: at(&device, "covered").clone(),
        report: at(&device, "report").clone(),
        calls: Vec::new(),
        fail: None,
        polling: None,
        keeps: false,
    }));
    let remembered = at(&device, "remembered").clone();
    let mut page = DevicesPage::new(
        Runner::inline(Box::new(FakeGear(state.clone()))),
        Confirm::Always(true),
        Box::new(|_| true),
        std::rc::Rc::new(move |pid| at(&remembered, pid).clone()),
    );
    page.refresh();
    page.pump();
    let rival = page.found.iter().find(|f| at(f, "id").py_str() == "1038:1824").cloned();
    page.show_device(rival);
    (page, state)
}

fn calls(state: &Arc<Mutex<State>>) -> Vec<Value> {
    std::mem::take(&mut state.lock().unwrap().calls)
}

fn rival_plan(page: &DevicesPage) -> Vec<(String, Result<Trial, String>)> {
    let (_, family, product) = page.covering("1824").unwrap();
    check::plan(Covered { family, product }, &Json::obj([("polling_rate", Json::from("500"))]))
}

fn apply(name: &str, value: Option<&str>) -> Value {
    json!(["apply", "1824", name, value])
}

#[test]
fn a_check_tries_a_setting_asks_and_puts_it_back() {
    let (mut page, state) = rival_shown();
    let plan = rival_plan(&page);
    page.start_check();
    assert_eq!(page.guided.as_ref().unwrap().stage, Stage::Offer(1));
    let first = plan[1].1.clone().unwrap();
    page.try_setting();
    page.pump();
    assert_eq!(page.guided.as_ref().unwrap().stage, Stage::Asking(1));
    assert_eq!(calls(&state), [apply(&first.setting, first.value.as_deref())]);
    page.answer(Some(true));
    page.pump();
    let (setting, value) = check::back_command(&first).unwrap();
    assert_eq!(calls(&state), [apply(&setting, value.as_deref())]);
    let guided = page.guided.as_ref().unwrap();
    assert_eq!(guided.outcomes[1].1, Outcome::Sent { seen: Some(true), back: Restored::Done, measured: None });
    assert_eq!(guided.stage, Stage::Offer(2));
    page.skip_setting();
    assert_eq!(page.guided.as_ref().unwrap().outcomes[2].1, Outcome::NotTried(SKIPPED.into()));
    assert!(calls(&state).is_empty(), "a skipped setting sends nothing");
}

#[test]
fn leaving_a_check_while_it_waits_for_an_answer_puts_the_setting_back() {
    let (mut page, state) = rival_shown();
    let plan = rival_plan(&page);
    page.start_check();
    for _ in 0..3 {
        page.skip_setting();
    }
    let sensitivity = plan[4].1.clone().unwrap();
    assert_eq!(
        (sensitivity.setting.as_str(), &sensitivity.back),
        ("sensitivity", &Back::Value("800, 1600".into(), "its default"))
    );
    page.try_setting();
    page.pump();
    calls(&state);
    page.show_device(None);
    page.pump();
    assert!(page.guided.is_none());
    assert_eq!(calls(&state), [apply("sensitivity", Some("800, 1600"))]);
}

fn measuring_polling() -> (DevicesPage, Arc<Mutex<State>>, Trial) {
    let (mut page, state) = rival_shown();
    let polling = rival_plan(&page)[3].1.clone().unwrap();
    assert_eq!(
        (polling.setting.as_str(), &polling.back),
        ("polling_rate", &Back::Value("500".into(), "last set here"))
    );
    page.start_check();
    page.skip_setting();
    page.skip_setting();
    page.try_setting();
    page.pump();
    assert_eq!(calls(&state), [apply("polling_rate", polling.value.as_deref())]);
    assert_eq!(page.guided.as_ref().unwrap().stage, Stage::Asking(3));
    (page, state, polling)
}

#[test]
fn a_polling_rate_is_measured_and_a_mouse_that_held_still_can_be_measured_again() {
    let (mut page, state, polling) = measuring_polling();
    page.measure();
    assert_eq!(page.guided.as_ref().unwrap().stage, Stage::Measuring(3));
    page.pump();
    assert_eq!(page.guided.as_ref().unwrap().stage, Stage::Asking(3));
    assert_eq!(page.status.text, "It didn't move enough to tell.");
    assert!(calls(&state).is_empty(), "it goes back only once it's measured");

    let set: u32 = polling.value.unwrap().parse().unwrap();
    state.lock().unwrap().polling = Some(set + 3);
    page.measure();
    page.pump();
    assert_eq!(calls(&state), [apply("polling_rate", Some("500"))]);
    assert_eq!(page.status.text, "", "what went wrong before is no longer true");
    let guided = page.guided.as_ref().unwrap();
    let took = Outcome::Sent { seen: Some(true), back: Restored::Done, measured: Some(set + 3) };
    assert_eq!((&guided.outcomes[3].1, guided.stage), (&took, Stage::Offer(4)));
}

#[test]
fn leaving_a_check_while_it_measures_or_sends_puts_the_setting_back_once() {
    let (mut page, state, _) = measuring_polling();
    state.lock().unwrap().polling = Some(500);
    page.measure();
    page.show_device(None);
    page.pump();
    assert_eq!(calls(&state), [apply("polling_rate", Some("500"))]);

    let (mut page, state) = rival_shown();
    let first = rival_plan(&page)[1].1.clone().unwrap();
    page.start_check();
    page.try_setting();
    page.show_device(None);
    page.pump();
    let (setting, value) = check::back_command(&first).unwrap();
    assert_eq!(calls(&state), [apply(&first.setting, first.value.as_deref()), apply(&setting, value.as_deref())]);
}

#[test]
fn stopping_marks_the_rest_and_the_report_carries_the_results() {
    let (mut page, state) = rival_shown();
    let plan = rival_plan(&page);
    page.start_check();
    page.stop_check();
    let guided = page.guided.as_ref().unwrap();
    assert_eq!(guided.stage, Stage::Done);
    let mut want = Vec::new();
    check::stop(&plan, &mut want);
    assert_eq!(guided.outcomes, want);
    let tried = check::tried_text(&plan, &want);
    page.report_check();
    page.pump();
    assert_eq!(calls(&state), [json!(["check_report", "1038:1824", tried])]);
    assert_eq!(page.status.text, "The report is open in your browser. Nothing is sent until you press Submit there.");
    page.end_check();
    assert!(page.guided.is_none());
}

#[test]
fn a_setting_the_device_refuses_is_marked_failed_and_the_check_goes_on() {
    let (mut page, state) = rival_shown();
    page.start_check();
    state.lock().unwrap().fail = Some("The Rival 3 didn't answer.".into());
    page.try_setting();
    page.pump();
    let guided = page.guided.as_ref().unwrap();
    assert_eq!(guided.outcomes[1].1, Outcome::Failed("The Rival 3 didn't answer.".into()));
    assert_eq!(guided.stage, Stage::Offer(2));
}

fn apex_shown(confirm: Confirm) -> (DevicesPage, Arc<Mutex<State>>) {
    let definitions = Definitions::load();
    let covered = definitions.find("1202").expect("the Apex");
    let found = Json::obj([
        ("id", Json::from("1038:1202")),
        ("product", Json::from("SteelSeries Apex Gaming Keyboard")),
        ("kind", Json::from("keyboard")),
    ]);
    let state = Arc::new(Mutex::new(State {
        found: vec![found.clone()],
        covered: Json::obj([("1202", Json::List(vec![covered.family.clone(), covered.product.clone()]))]),
        report: Json::Null,
        calls: Vec::new(),
        fail: None,
        polling: None,
        keeps: false,
    }));
    let mut page = DevicesPage::new(
        Runner::inline(Box::new(FakeGear(state.clone()))),
        confirm,
        Box::new(|_| true),
        std::rc::Rc::new(|_| Json::obj::<String>([])),
    );
    page.refresh();
    page.pump();
    page.show_device(Some(found));
    (page, state)
}

#[test]
fn a_setting_the_device_saves_by_itself_is_asked_about_first() {
    let (mut page, state) = apex_shown(Confirm::Ask);
    let index = |page: &DevicesPage, name: &str| page.inputs.iter().position(|s| s.name == name).expect("a setting");
    set_input(&mut page, "polling_rate", &json!("500"));
    page.apply(index(&page, "polling_rate"));
    page.pump();
    assert!(calls(&state).is_empty(), "nothing is sent before the answer");
    let question = page.asking.take().expect("a question");
    assert_eq!(question.yes, "Set and save");
    assert!(matches!(question.then, Then::Set(_)));
    page.agreed(question.then);
    page.pump();
    assert_eq!(calls(&state), [json!(["set", "1202", "polling_rate", "500"])]);

    set_input(&mut page, "brightness", &json!(3));
    page.apply(index(&page, "brightness"));
    page.pump();
    assert!(page.asking.is_none());
    assert_eq!(calls(&state), [json!(["set", "1202", "brightness", "3"])]);
}

const SCREEN: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(1285.0, 900.0) };

fn draw(page: &mut DevicesPage, ctx: &egui::Context, events: Vec<Event>) -> egui::FullOutput {
    let input = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| page.show(ui));
    })
}

fn place_of(page: &mut DevicesPage, ctx: &egui::Context, text: &str) -> Pos2 {
    draw(page, ctx, Vec::new());
    let shown = draw(page, ctx, Vec::new()).shapes.into_iter().find_map(|drawn| match drawn.shape {
        egui::Shape::Text(t) if t.galley.text() == text => Some((drawn.clip_rect, t.visual_bounding_rect().center())),
        _ => None,
    });
    let (visible, place) = shown.unwrap_or_else(|| panic!("{text} isn't drawn"));
    assert!(visible.contains(place), "{text} is out of sight");
    place
}

fn click(page: &mut DevicesPage, ctx: &egui::Context, pos: Pos2) {
    let button =
        |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for event in [Event::PointerMoved(pos), button(true), button(false)] {
        draw(page, ctx, vec![event]);
        page.pump();
    }
}

#[test]
fn a_setting_the_keyboard_forgets_can_be_set_again_after_every_replug() {
    let (mut page, state) = apex_shown(Confirm::Ask);
    page.pump();
    let forgotten: Vec<&str> = page.inputs.iter().filter(|s| s.forgotten).map(|s| s.name.as_str()).collect();
    assert_eq!((forgotten, page.kept), (vec!["extra_keys"], Some(false)));
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    let place = place_of(&mut page, &ctx, "Set it again after a replug");
    click(&mut page, &ctx, place);
    assert!(page.kept == Some(true) && state.lock().unwrap().keeps);
    click(&mut page, &ctx, place);
    assert!(page.kept == Some(false) && !state.lock().unwrap().keeps);

    state.lock().unwrap().fail = Some("No space left on device".to_owned());
    page.keep(true);
    page.pump();
    assert_eq!((page.kept, page.status.text.as_str()), (Some(false), "No space left on device"));
}

#[test]
fn a_device_nobody_has_tried_offers_its_test_right_under_saying_so() {
    let (mut page, _) = rival_shown();
    assert!(matches!(&page.detail, Detail::Settings { untested: true, .. }));
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    let started_at = (60..250).step_by(6).find(|&down| {
        click(&mut page, &ctx, Pos2::new(440.0, down as f32));
        page.guided.is_some()
    });
    assert!(started_at.is_some_and(|down| down < 180), "{started_at:?}");

    let tested = page.found.iter().find(|f| at(f, "id").py_str() == "1038:1630").cloned();
    page.show_device(Some(tested.expect("the recording has one")));
    assert!(matches!(&page.detail, Detail::Settings { untested: false, .. }));
}
