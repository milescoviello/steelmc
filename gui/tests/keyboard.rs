//! Bindings keep apex-analog's order, so they're read from the recording with the workspace's own Json.

mod support;

use support::keys::{Shared, device_step};

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use serde_json::{Map, Value, json};
use steelmc_app::ask::Confirm;
use steelmc_app::keyboard::controller::{controller_rules, parse_controller_rules};
use steelmc_app::keyboard::plate::{NUMPAD_X, Shape, UNIT, key_arg, layout};
use steelmc_app::keyboard::{KeyboardPage, NameAsk};
use steelmc_app::legend::Legend;
use steelmc_app::other::input::at;
use steelmc_app::widgets::number::Spin;
use steelmc_common::Json;
use support::{arg_bool, arg_i64, arg_str, choice};

fn enabled(p: &KeyboardPage, own: bool) -> bool {
    p.content && own
}

fn caps(p: &KeyboardPage) -> Map<String, Value> {
    let cap = |name: &String, c: &steelmc_app::widgets::cap::Cap| {
        json!([c.detail, c.fill, c.marked, p.board.picked.contains(name), c.inert, c.tip, c.live_mm, c.fires_at])
    };
    p.board.caps.iter().map(|(name, c)| (name.clone(), cap(name, c))).collect()
}

fn changed(p: &KeyboardPage) -> Vec<Value> {
    if p.mode != "bindings" {
        return Vec::new();
    }
    let mut out = Vec::new();
    for line in &p.changed {
        out.push(json!([line.text, ""]));
        if let Some((_, name, _)) = &line.remove {
            out.push(json!(["Remove", format!("Put {name} back to what it does out of the box on this layer")]));
        }
    }
    out
}

fn view(p: &KeyboardPage) -> Value {
    let picker = &p.bind_picker;
    let bindings_shown = p.mode == "bindings";
    let placeholder = p.shortcut_placeholder();
    let turn_off: Vec<Value> =
        p.turn_off.iter().map(|(name, command)| json!([format!("Turn off {name}"), command])).collect();
    let features: Map<String, Value> = p.features.iter().map(|(n, on)| (n.clone(), Value::Bool(*on))).collect();
    json!({
        "connection": p.connection, "firmware": p.firmware, "retry": p.retry, "content": p.content,
        "save": p.save_enabled, "status": [p.status.text, p.status.kind], "caps": caps(p),
        "selection": p.selection_label, "set_depth": [p.set_depth_text, enabled(p, p.pick_enabled)],
        "rapid": [enabled(p, p.pick_enabled), enabled(p, p.pick_enabled), p.rapid_distance],
        "depth": [p.depth, p.depth_label()],
        "rapid_tap": [p.rapid_tap, enabled(p, p.rapid_tap_enabled), p.rapid_tap_tip, enabled(p, p.rapid_tap_enabled), p.rapid_pairs],
        "report": p.report, "mode": p.mode, "bindings_mode": [enabled(p, p.bindings_enabled), p.bindings_tip],
        "bind": [p.bind_title, p.bind_layer.qt_index(), p.bind_other.qt_index(), bindings_shown && p.deep_row,
                 p.deep_depth.qt_index(), enabled(p, p.deep_set_enabled), enabled(p, p.bind_apply_enabled),
                 enabled(p, p.bind_apply_enabled), p.bind_note, enabled(p, p.bind_undo_enabled)],
        "bind_picker": [picker.kind.value(), picker.keys, picker.mouse_number.value(), picker.media.value()],
        "changed": [p.changed_title, changed(p)], "ss_color": p.ss_color,
        "effect": [p.effect.qt_index(), p.effect_color, enabled(p, p.effect_has_color())], "features": features,
        "jobs": [p.jobs_label, p.turn_off.is_empty(), turn_off], "presets": choice(&p.preset),
        "shortcut": [p.shortcut_key, p.shortcut_kind.qt_index(), p.shortcut_value, placeholder, !placeholder.is_empty(),
                     enabled(p, p.shortcut_save_enabled), enabled(p, p.shortcut_remove_enabled), p.shortcut_list],
        "screen": [p.screen_state, p.screen_mode.qt_index(), p.screen_power, enabled(p, p.screen_enabled), p.screen_fb],
        "controller": [p.controller_on, p.controller_config],
    })
}

fn point(p: &KeyboardPage, at: &Value) -> (i32, i32) {
    match at.as_str() {
        Some(name) => {
            let i = p.board.caps.iter().position(|(n, _)| n == name).expect("a key");
            p.board.geometry[i].center()
        }
        None => (at[0].as_i64().unwrap() as i32, at[1].as_i64().unwrap() as i32),
    }
}

fn drag(p: &mut KeyboardPage, points: &[Value]) {
    p.begin_drag(point(p, &points[0]));
    for at in &points[1..] {
        let to = point(p, at);
        p.continue_drag(to);
    }
    p.end_drag();
}

const RAPID: Spin = Spin { min: 0.1, max: 4.0, step: 0.1, decimals: 1, suffix: " mm" };

fn step(p: &mut KeyboardPage, state: &Shared, s: &Value, ordered: &Json) {
    let name = s[0].as_str().expect("a step name");
    match name {
        "refresh" | "retry" => p.refresh(),
        "data" | "info" | "fail" | "oled" | "oled_fail" => device_step(state, s, ordered),
        "confirm" => p.confirm = Confirm::Always(arg_bool(s, 1)),
        "name" => p.name_ask = NameAsk::Always(arg_str(s, 1), arg_bool(s, 2)),
        "pick" if s[1].is_null() => p.pick(None),
        "pick" => {
            let names: Vec<String> = s[1].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_owned()).collect();
            p.pick(Some(&names.iter().map(String::as_str).collect::<Vec<_>>()));
        }
        "cap" if p.content => p.toggle(&arg_str(s, 1)),
        "drag" => drag(p, s[1].as_array().unwrap()),
        "depth" => {
            let index = arg_i64(s, 1).clamp(0, 19) as usize;
            if index != p.depth {
                p.depth = index;
                p.depth_shown();
            }
        }
        "rapid_distance" => p.rapid_distance = RAPID.fit(s[1].as_f64().unwrap()),
        "rapid_pairs" => p.rapid_pairs = arg_str(s, 1),
        "report" => p.show_report(&arg_str(s, 1)),
        _ => step_panels(p, s),
    }
}

fn step_panels(p: &mut KeyboardPage, s: &Value) {
    let on = |own: bool| p.content && own;
    match s[0].as_str().unwrap() {
        "set_depth" if on(p.pick_enabled) => p.apply_actuation(),
        "rapid_on" if on(p.pick_enabled) => p.apply_rapid(true),
        "rapid_off" if on(p.pick_enabled) => p.apply_rapid(false),
        "rapid_tap" if on(p.rapid_tap_enabled) => {
            p.rapid_tap = !p.rapid_tap;
            p.apply_rapid_tap();
        }
        "rapid_tap_set" if on(p.rapid_tap_enabled) => p.apply_rapid_tap(),
        "mode" if arg_str(s, 1) == "actuation" || on(p.bindings_enabled) => p.set_mode(&arg_str(s, 1)),
        "layer" if p.bind_layer.pick(&arg_str(s, 1)) => p.layer_changed(),
        "other" => {
            p.bind_other.pick(&s[1].as_str().map(str::to_owned));
            p.other_picked();
        }
        "kind" => drop(p.bind_picker.kind.pick(&arg_str(s, 1))),
        "keys" => p.bind_picker.keys = arg_str(s, 1),
        "media" => drop(p.bind_picker.media.pick(&arg_str(s, 1))),
        "bind_apply" if on(p.bind_apply_enabled) => p.apply_binding(),
        "bind_reset" if on(p.bind_apply_enabled) => p.reset_binding(),
        "deep_depth" => drop(p.deep_depth.pick(&s[1].as_f64().unwrap())),
        "deep_set" if on(p.deep_set_enabled) => p.apply_deep(),
        "bind_undo" if on(p.bind_undo_enabled) => p.undo_bindings(),
        "remove_binding" => {
            let wanted = arg_str(s, 1);
            let line = p.changed.iter().find_map(|c| c.remove.clone().filter(|(_, name, _)| name.contains(&wanted)));
            let (key, name, layer) = line.expect("a Remove for that key");
            p.remove_binding(&key, &name, &layer);
        }
        "ss_lights" => p.sync_ss_lights(),
        "ss_color" => p.ss_color_picked(&arg_str(s, 1)),
        _ => step_lighting(p, s),
    }
}

fn step_lighting(p: &mut KeyboardPage, s: &Value) {
    let on = |own: bool| p.content && own;
    match s[0].as_str().unwrap() {
        "effect" => {
            let index = Some(arg_i64(s, 1) as usize);
            if p.effect.index != index {
                p.effect.index = index;
                p.effect_picked();
            }
        }
        "effect_color" => p.effect_color = arg_str(s, 1),
        "apply_effect" => p.apply_effect(),
        "feature" => {
            let name = arg_str(s, 1);
            let feature = p.features.iter_mut().find(|(n, _)| *n == name).expect("a feature");
            feature.1 = !feature.1;
            let now = feature.1;
            p.toggle_feature(&name, now);
        }
        "stop_job" => p.stop_job(&arg_str(s, 1)),
        "preset" => drop(p.preset.pick(&arg_str(s, 1))),
        "use_preset" => p.use_preset(),
        "save_preset" => p.save_preset(),
        "delete_preset" => p.delete_preset(),
        "shortcut_kind" => p.shortcut_kind.index = Some(arg_i64(s, 1) as usize),
        "shortcut_value" => p.shortcut_value = arg_str(s, 1),
        "shortcut_save" if on(p.shortcut_save_enabled) => p.save_shortcut(),
        "shortcut_remove" if on(p.shortcut_remove_enabled) => p.remove_shortcut(),
        "poll_screen" => p.poll_screen(),
        "screen_mode" => {
            p.screen_mode.pick(&arg_str(s, 1));
            p.mode_picked();
        }
        "screen_power" if on(p.screen_enabled) => p.toggle_screen(),
        "screen_text" => p.screen_text = arg_str(s, 1),
        "screen_send" if on(p.screen_enabled) => p.send_message(),
        "depths" => p.show_depths(s[1].as_object().unwrap()),
        "save" if p.save_enabled => p.save(),
        "save" | "cap" | "set_depth" | "rapid_on" | "rapid_off" | "rapid_tap" | "rapid_tap_set" | "mode" | "layer"
        | "bind_apply" | "bind_reset" | "deep_set" | "bind_undo" | "shortcut_save" | "shortcut_remove"
        | "screen_power" | "screen_send" => {}
        other => panic!("no step called {other}"),
    }
}

fn run(device: &Json, start: &Map<String, Value>, case: &Value, ordered: &Json) -> Vec<String> {
    let (mut page, state) = support::keys::page(device);
    let mut shown = start.clone();
    let mut problems = Vec::new();
    let steps = at(ordered, "steps").as_list().unwrap();
    for (i, recorded) in case["steps"].as_array().unwrap().iter().enumerate() {
        if i > 0 {
            step(&mut page, &state, &recorded["step"], at(&steps[i], "step"));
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
fn every_recorded_keyboard_case() {
    let recording = support::load("keyboard.json");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keyboard.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = at(&ordered, "cases").as_list().unwrap();
    let mut n = 0;
    support::check_all(&recording.cases, |case| {
        n += 1;
        run(at(&ordered, "device"), &recording.start, case, &cases[n - 1])
    });
}

#[test]
fn the_mouse_can_follow_the_lighting_effect() {
    use steelmc_app::keyboard::words::EFFECTS;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keyboard.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut page, state) = support::keys::page(at(&ordered, "device"));
    let ripple = EFFECTS.iter().position(|(_, args, _)| *args == Some(&["lights", "--effect", "ripple"][..])).unwrap();
    page.effect.index = Some(ripple);
    page.effect_mouse = true;
    state.lock().unwrap().calls.clear();
    page.apply_effect();
    page.pump();
    assert_eq!(state.lock().unwrap().calls, [json!(["lights", ["lights", "--effect", "ripple", "--mouse"], null])]);

    let running = at(&ordered, "device").dumps().replacen(
        r#""command": "lights --keep""#,
        r#""command": "lights --effect ripple --mouse""#,
        1,
    );
    let (page, _) = support::keys::page(&Json::parse(&running).unwrap());
    assert_eq!((page.effect.index, page.effect_mouse), (Some(ripple), true));
}

#[test]
fn games_and_switching_by_app_take_the_lighting_effects_place() {
    let ordered = Json::parse(include_str!("keyboard.json")).unwrap();
    let (mut page, state) = support::keys::page(at(&ordered, "device"));
    let on = |page: &KeyboardPage, name: &str| page.features.iter().any(|(n, on)| n == name && *on);
    let lights_run = |page: &mut KeyboardPage, command: &str| {
        let job = json!([{"name": "lights", "on": true, "command": command, "age": "0 min"}]);
        state.lock().unwrap().data["jobs"] = job;
        page.refresh();
        page.pump();
        std::mem::take(&mut state.lock().unwrap().calls)
    };
    assert_eq!((on(&page, "gamesense"), page.lights_taken), (false, ""));
    page.toggle_feature("gamesense", true);
    assert_eq!(lights_run(&mut page, "gamesense --port 4000"), [json!(["start", "gamesense"])]);
    assert!(on(&page, "gamesense") && page.lights_taken.starts_with("Games light the keys now."));
    assert_eq!(page.effect.index, Some(0));

    lights_run(&mut page, "auto");
    assert!(!on(&page, "gamesense") && page.apps_on && page.lights_taken.starts_with("Switch by app picks"));

    page.toggle_feature("gamesense", false);
    assert_eq!(lights_run(&mut page, "lights --keep"), [json!(["stop", "gamesense"])]);
    assert_eq!((on(&page, "gamesense"), page.lights_taken, page.effect.index), (false, "", Some(1)));
}

#[test]
fn protection_shows_on_its_keys_and_is_set_on_the_picked_ones() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keyboard.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut page, state) = support::keys::page(at(&ordered, "device"));
    assert!(!page.protection_enabled, "an apex-analog without the command");
    let protected = |page: &KeyboardPage| -> Vec<String> {
        page.board.caps.iter().filter(|(_, cap)| cap.protected).map(|(name, _)| name.clone()).collect()
    };

    state.lock().unwrap().data["protection"] = json!({
        "ms": 300,
        "keys": {"Q": {"on": true, "deeper": 1.5}, "E": {"on": false, "deeper": 1.5}, "Z": {"on": false, "deeper": 2.0}}
    });
    page.refresh();
    page.pump();
    assert!(page.protection_enabled && page.protection_tip.contains("300 ms"), "{}", page.protection_tip);
    assert_eq!(protected(&page), ["Q"]);
    page.set_mode("bindings");
    assert_eq!(protected(&page).len(), 0);
    page.set_mode("actuation");
    assert_eq!(protected(&page), ["Q"]);

    page.pick(Some(&["Q", "E"]));
    assert_eq!(page.protection_deeper, 1.5);
    page.pick(Some(&["E", "Z"]));
    assert_eq!(page.protection_deeper, 1.5, "keys that differ leave it as it was");
    state.lock().unwrap().calls.clear();
    page.apply_protection(true);
    page.pump();
    page.apply_protection(false);
    page.pump();
    let calls = state.lock().unwrap().calls.clone();
    assert_eq!(
        calls,
        [json!(["set_protection", ["E", "Z"], true, 1.5]), json!(["set_protection", ["E", "Z"], false, null])]
    );
}

const PLATE_AT: Pos2 = pos2(20.0, 20.0);

fn click(page: &mut KeyboardPage, ctx: &egui::Context, right: f64, down: f64) {
    let pos = PLATE_AT + vec2((right * UNIT) as f32, (down * UNIT) as f32);
    let button =
        |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for event in [Event::PointerMoved(pos), button(true), button(false)] {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 400.0));
        let input = egui::RawInput { screen_rect: Some(screen), events: vec![event], ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| page.show_plate(ui, PLATE_AT, screen, &mut None));
        });
    }
}

#[test]
fn clicking_the_wheel_or_its_button_picks_it_for_a_binding() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keyboard.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut page, state) = support::keys::page(at(&ordered, "device"));
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    page.pick(Some(&["W"]));

    for (down, title) in
        [(0.1, "Wheel up, normally"), (0.5, "Wheel down, normally"), (0.8, "Button under the wheel, normally")]
    {
        click(&mut page, &ctx, NUMPAD_X + 3.5, down);
        assert_eq!((page.mode, page.bind_title.as_str(), page.bind_apply_enabled), ("bindings", title, true));
        assert_eq!(page.selected_keys().len(), 0);
    }
    click(&mut page, &ctx, NUMPAD_X + 3.5, 0.1);
    page.bind_picker.set_action("media:next");
    state.lock().unwrap().calls.clear();
    page.apply_binding();
    page.pump();
    assert_eq!(state.lock().unwrap().calls, [json!(["bind", ["WHEEL_UP"], "media:next", "base"])]);

    click(&mut page, &ctx, NUMPAD_X + 0.5, 1.8);
    assert_eq!((page.bind_title.as_str(), page.selected_keys().len()), ("Num, normally", 1));
}

#[test]
fn the_wheel_leaves_the_picked_keys_alone_without_bindings() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keyboard.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut page, state) = support::keys::page(at(&ordered, "device"));
    state.lock().unwrap().bindings = None;
    page.refresh();
    page.pump();
    page.pick(Some(&["W"]));
    page.pick_control("WHEEL_UP");
    assert_eq!((page.mode, page.selected_keys()), ("actuation", vec!["W".to_owned()]));
}

#[test]
fn a_keyboard_with_the_iso_keys_is_drawn_as_one() {
    let ordered = Json::parse(include_str!("keyboard.json")).unwrap();
    let (mut page, state) = support::keys::page(at(&ordered, "device"));
    let ansi = state.lock().unwrap().data["info"]["keys"].clone();
    page.open_controller();
    page.pick(Some(&["W"]));
    let mut iso = ansi.clone();
    let key = iso.as_object_mut().unwrap().remove("\\").unwrap();
    iso["#"] = key.clone();
    iso["ISO\\"] = key;
    let replug = |page: &mut KeyboardPage, keys: &Value| {
        state.lock().unwrap().data["info"]["keys"] = keys.clone();
        page.refresh();
        page.pump();
    };
    let drawn = |page: &KeyboardPage| {
        let pad = page.pad.as_ref().unwrap().board.names();
        assert_eq!(pad, page.board.names());
        ["\\", "#", "ISO\\"].map(|name| pad.iter().any(|n| n == name))
    };
    assert_eq!(drawn(&page), [true, false, false]);
    replug(&mut page, &iso);
    assert_eq!(drawn(&page), [false, true, true]);
    assert_eq!(page.selected_keys().len(), 0, "another keyboard's picks");

    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    for (right, down, picked) in [
        (1.7, 4.7, vec!["ISO\\"]),
        (13.2, 3.7, vec!["#", "ISO\\"]),
        (13.6, 3.7, vec!["ISO\\"]),
        (13.6, 2.7, vec!["ISO\\", "ENTER"]),
        (14.5, 3.7, vec!["ISO\\"]),
    ] {
        click(&mut page, &ctx, right, down);
        assert_eq!(page.selected_keys(), picked, "after a click at {right}, {down}");
    }
    state.lock().unwrap().calls.clear();
    page.pick(None);
    assert_eq!(page.selected_keys().len(), iso.as_object().unwrap().len());

    replug(&mut page, &ansi);
    assert_eq!(drawn(&page), [true, false, false]);
}

#[test]
fn every_key_drawn_is_spelled_as_apex_analog_reads_it() {
    let keys: Value = serde_json::from_str(include_str!("../../apex-analog/tests/app_keys.json")).unwrap();
    let sends = keys["sends"].as_array().unwrap();
    let skips = keys["skips"].as_array().unwrap();
    let us = Legend::default();
    for (shape, with_sensors) in [(Shape::Ansi, 61), (Shape::Iso, 62)] {
        let mut sent = Vec::new();
        for (name, _) in layout(shape) {
            if sends.contains(&json!([name, key_arg(name)])) {
                sent.push(name.to_owned());
            } else {
                assert!(name.starts_with("KP") || skips.contains(&json!(name)), "{name} as {}", key_arg(name));
            }
        }
        assert_eq!(sent.len(), with_sensors, "{shape:?}");
        let setup: Map<String, Value> = sent.iter().map(|name| (name.clone(), json!("a"))).collect();
        assert_eq!(parse_controller_rules(&controller_rules(&setup, &us), &sent, &us), Ok(setup), "{shape:?}");
    }
}
