mod support;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, vec2};
use serde_json::{Value, json};
use steelmc_app::keyboard::KeyboardPage;
use steelmc_app::keyboard::apps::{Apps, AppsAction, Row, app_name};
use steelmc_app::keyboard::apps_view::window;
use steelmc_app::other::input::at;
use steelmc_common::Json;
use support::keys::Shared;

fn page_with(data: &[(&str, Value)]) -> (KeyboardPage, Shared) {
    let device = Json::parse(include_str!("keyboard.json")).unwrap();
    let (mut page, state) = support::keys::page(at(&device, "device"));
    for (key, value) in data {
        state.lock().unwrap().data[*key] = value.clone();
    }
    page.refresh();
    page.pump();
    page.open_apps();
    page.pump();
    state.lock().unwrap().calls.clear();
    (page, state)
}

fn open_windows() -> Value {
    json!([{"app": "org.mozilla.firefox", "title": "News"}, {"app": "steam_app_284160", "title": "BeamNG.drive"},
           {"app": "net.local.steelmc", "title": "Switch by app"}])
}

fn act(page: &mut KeyboardPage, action: AppsAction) {
    page.apps_action(action);
    page.pump();
}

fn apps(page: &KeyboardPage) -> &Apps {
    page.apps.as_ref().expect("the window is open")
}

fn calls(state: &Shared) -> Vec<Value> {
    std::mem::take(&mut state.lock().unwrap().calls)
}

#[test]
fn an_open_app_gets_a_setup_and_lighting_and_switching_starts() {
    let (mut page, state) = page_with(&[("open_windows", open_windows())]);
    assert_eq!(apps(&page).pick.texts(), ["Add an open app", "Firefox: News", "BeamNG.drive"]);
    assert!(!apps(&page).can_turn_on(), "there's no app to switch for");

    act(&mut page, AppsAction::Add(1));
    let added = json!({"app": "steam_app_284160", "name": "BeamNG.drive", "lights": "glow-keep"});
    let others = json!({"lights": "glow-keep"});
    assert_eq!(calls(&state), [json!(["set_app_rules", {"rules": [added], "default": others}, false])]);
    assert_eq!(apps(&page).pick.texts(), ["Add an open app", "Firefox: News"], "it has its row now");

    act(&mut page, AppsAction::Setup(Row::App(0), Some("gaming".to_owned())));
    assert!(apps(&page).setup_sticks(), "nothing puts the keys back");
    act(&mut page, AppsAction::Setup(Row::Others, Some("typing".to_owned())));
    assert!(!apps(&page).setup_sticks());
    act(&mut page, AppsAction::Lights(Row::App(0), "ripple".to_owned()));
    assert_eq!(apps(&page).status.text, "BeamNG.drive: ripples from each press.");
    calls(&state);

    act(&mut page, AppsAction::TurnOn);
    let rule = json!({"app": "steam_app_284160", "name": "BeamNG.drive", "lights": "ripple", "preset": "gaming"});
    let rules = json!({"rules": [rule], "default": {"lights": "glow-keep", "preset": "typing"}});
    assert_eq!(calls(&state), [json!(["set_app_rules", rules, true])]);
    assert!(page.apps_on && apps(&page).running);

    act(&mut page, AppsAction::Setup(Row::Others, None));
    assert_eq!(calls(&state)[0][2], true, "a change while it's on takes effect at once");
    act(&mut page, AppsAction::TurnOff);
    assert_eq!(calls(&state), [json!(["stop", "auto"])]);
    assert!(!page.apps_on && !apps(&page).running);
}

#[test]
fn what_the_window_does_not_show_stays_in_the_rules() {
    let rules = json!({"rules": [{"window": "BeamNG", "mouse": "dpi 800", "headset": ["eq bass"], "lights": "ripple-keep"},
                                 {"app": "firefox", "preset": "gone"}],
                       "default": {"lights": "off"}, "more": 1});
    let (mut page, state) = page_with(&[("app_rules", rules.clone()), ("open_windows", json!([]))]);
    let rows = &apps(&page).rows;
    assert_eq!((rows[0].name.as_str(), rows[0].lights.text()), ("BeamNG", "ripple-keep"));
    assert_eq!((rows[1].name.as_str(), rows[1].setup.text()), ("firefox", "gone (deleted)"));

    act(&mut page, AppsAction::Setup(Row::App(0), Some("gaming".to_owned())));
    let mut wanted = rules;
    wanted["rules"][0]["preset"] = json!("gaming");
    assert_eq!(calls(&state), [json!(["set_app_rules", wanted, false])]);

    act(&mut page, AppsAction::Remove(0));
    assert_eq!(calls(&state)[0][1]["rules"], json!([{"app": "firefox", "preset": "gone"}]));
}

#[test]
fn a_title_can_be_typed_for_an_app_that_is_not_open() {
    let (mut page, state) = page_with(&[("open_windows", json!([]))]);
    act(&mut page, AppsAction::AddTitle);
    assert_eq!(calls(&state).len(), 0);
    assert_eq!(apps(&page).status.kind, "bad");
    page.apps.as_mut().unwrap().title = " Counter-Strike ".to_owned();
    act(&mut page, AppsAction::AddTitle);
    assert_eq!(calls(&state)[0][1]["rules"], json!([{"window": "Counter-Strike", "lights": "glow-keep"}]));
    assert_eq!(apps(&page).title, "");
}

#[test]
fn it_says_why_it_cannot_switch_and_does_not_start() {
    let hidden = json!("GNOME on Wayland doesn't tell other programs which window is focused.");
    let one = json!({"rules": [{"app": "firefox"}]});
    let (page, _) = page_with(&[("app_rules", one.clone()), ("windows_hidden", hidden)]);
    assert!(apps(&page).windows_hidden.as_ref().unwrap().starts_with("GNOME"));
    assert!(!apps(&page).can_turn_on());

    let (page, _) = page_with(&[("app_rules", json!({"unreadable": "auto.json has a mistake in it"}))]);
    assert_eq!(apps(&page).unreadable.as_deref(), Some("auto.json has a mistake in it"));
    assert!(!apps(&page).can_turn_on());

    let (page, _) = page_with(&[("app_rules", one), ("open_windows", json!([]))]);
    assert!(apps(&page).can_turn_on());
}

#[test]
fn apps_are_named_by_what_a_person_would_call_them() {
    for (app, title, name) in [
        ("org.mozilla.firefox", "News", "Firefox"),
        ("Alacritty", "~", "Alacritty"),
        ("steam_app_284160", "BeamNG.drive", "BeamNG.drive"),
        ("steam_app_284160", "", "steam_app_284160"),
        ("Launcher.EXE", "Game Launcher", "Game Launcher"),
        ("dev.zed.Zed", "main.rs", "Zed"),
    ] {
        assert_eq!(app_name(app, title), name);
    }
}

const SCREEN: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(860.0, 560.0) };

fn click(page: &mut KeyboardPage, ctx: &egui::Context, pos: Pos2) -> Vec<AppsAction> {
    let button =
        |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let mut actions = Vec::new();
    for event in [Event::PointerMoved(pos), button(true), button(false)] {
        let input = egui::RawInput { screen_rect: Some(SCREEN), events: vec![event], ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| {
                window(ui, page.apps.as_mut().unwrap(), &mut actions);
            });
        });
    }
    actions
}

#[test]
fn its_buttons_are_where_they_are_drawn() {
    let two = json!({"rules": [{"app": "firefox"}, {"app": "steam"}]});
    let (mut page, _) = page_with(&[("app_rules", two), ("open_windows", json!([]))]);
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    let turn_on = SCREEN.right_top() + vec2(-40.0, 27.0);
    assert_eq!(click(&mut page, &ctx, turn_on), [AppsAction::TurnOn]);
    let removes: Vec<AppsAction> = (60..360)
        .step_by(4)
        .flat_map(|down| click(&mut page, &ctx, SCREEN.right_top() + vec2(-70.0, down as f32)))
        .collect();
    assert!(removes.contains(&AppsAction::Remove(0)) && removes.contains(&AppsAction::Remove(1)), "{removes:?}");
}
