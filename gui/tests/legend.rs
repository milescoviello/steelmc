mod support;

use serde_json::{Value, json};
use std::collections::HashMap;
use steelmc_app::keyboard::controller::{controller_rules, parse_controller_rules};
use steelmc_app::keyboard::plate::{Shape, key_arg, key_label, layout};
use steelmc_app::legend::Legend;
use steelmc_app::other::input::at;
use steelmc_app::other::typed_keys::{self, KeysIn};
use steelmc_app::text::pretty_action;
use steelmc_common::Json;
use support::layouts::{RECORDED, keymap};

const LETTERS_AND_SIGNS: &str = "`1234567890-=QWERTYUIOP[]ASDFGHJKL;'ZXCVBNM,./";

fn legend(layout: &str) -> Legend {
    Legend::new(&keymap(layout))
}

fn keys(shape: Shape) -> Vec<String> {
    layout(shape).into_iter().map(|(name, _)| name.to_owned()).filter(|n| !n.starts_with("KP")).collect()
}

fn typed(layout: &str) -> String {
    let legend = legend(layout);
    LETTERS_AND_SIGNS.chars().map(|k| legend.label(&k.to_string())).collect()
}

#[test]
fn keys_are_called_what_is_printed_on_them() {
    assert_eq!(typed("us"), LETTERS_AND_SIGNS);
    assert_eq!(typed("de"), "^1234567890\u{df}\u{b4}QWERTZUIOP\u{dc}+ASDFGHJKL\u{d6}\u{c4}YXCVBNM,.-");
    assert_eq!(typed("fr"), "\u{b2}1234567890)=AZERTYUIOP^$QSDFGHJKLM\u{f9}WXCVBN,;:!");
    assert_eq!(typed("us(dvorak)"), "`1234567890[]',.PYFGCRL/=AOEUIDHTNS-;QJKXBMWVZ");
    let russian = "\u{401}1234567890-=\u{419}\u{426}\u{423}\u{41a}\u{415}\u{41d}\u{413}\u{428}\u{429}\u{417}\u{425}\
                   \u{42a}\u{424}\u{42b}\u{412}\u{410}\u{41f}\u{420}\u{41e}\u{41b}\u{414}\u{416}\u{42d}\u{42f}\u{427}\
                   \u{421}\u{41c}\u{418}\u{422}\u{42c}\u{411}\u{42e}.";
    assert_eq!(typed("ru"), russian);
    let german = legend("de");
    assert_eq!(["#", "ISO\\", "ENTER", "KP_DOT", "KP7"].map(|k| german.label(k)), ["#", "<", "Enter", ",", "7"]);
    assert_eq!(["I", "'"].map(|k| legend("tr").label(k)), ["I", "\u{130}"]);
}

#[test]
fn without_a_layout_keys_keep_their_us_names() {
    let none = Legend::default();
    for name in keys(Shape::Ansi) {
        assert_eq!(none.label(&name), key_label(&name));
        assert_eq!(none.read_name(&key_arg(&name), |_| true), name);
    }
    assert_eq!(none.show_action("ctrl+["), "ctrl+[");
    assert_eq!(none.read_action(" ctrl+z "), "ctrl+z");
}

#[test]
fn actions_are_typed_and_shown_in_the_layout() {
    let german = legend("de");
    for (typed, sent) in [("ctrl+z", "ctrl+y"), ("ctrl+\u{f6}", "ctrl+;"), ("ctrl++", "ctrl+]"), ("alt+tab", "alt+tab")]
    {
        assert_eq!(german.read_action(typed), sent);
        assert_eq!(german.show_action(sent), typed);
    }
    assert_eq!(german.read_action("ctrl + Z"), "ctrl +y");
    assert_eq!(german.show_action("]+a"), "]+a", "a + in the middle would split");
    for action in ["none", "dpi", "mouse4", "media:next", "builtin:4", "raw:51 1d", "scroll-up", "kp+"] {
        assert_eq!((german.show_action(action), german.read_action(action)), (action.to_owned(), action.to_owned()));
    }
    let pretty = |action, layout| pretty_action(action, &legend(layout));
    assert_eq!(pretty("ctrl+y", "de"), "Ctrl+Z");
    assert_eq!(pretty("-", "de"), "Key \u{df}");
    assert_eq!(pretty("ctrl+c", "ru"), "Ctrl+\u{421}");
    assert_eq!(legend("fr").show_action("ctrl+1"), "ctrl+1");
    assert_eq!(["1", "&"].map(|k| legend("fr").read_action(k)), ["1", "1"]);
    assert_eq!(legend("ru").read_action("ctrl+c"), "ctrl+c", "a letter the layout doesn't have");
}

#[test]
fn every_layout_names_every_key_and_reads_it_back() {
    let (mut layouts, mut wrong) = (0, Vec::new());
    for layout in RECORDED["layouts"].as_object().unwrap().keys() {
        let legend = legend(layout);
        layouts += 1;
        for shape in [Shape::Ansi, Shape::Iso] {
            let keys = keys(shape);
            let there = |name: &str| keys.iter().any(|k| k == name);
            let mut labels: HashMap<String, Vec<&String>> = HashMap::new();
            for name in &keys {
                let label = legend.label(name);
                assert!(!label.trim().is_empty() && !label.contains(char::is_control), "{layout}: {name}");
                labels.entry(label.to_lowercase()).or_default().push(name);
            }
            for (label, same) in labels {
                let [name] = same.as_slice() else { continue };
                for taken in [['=', '#', ' '], ['/', ',', ':']] {
                    let line = legend.show_name(name, &taken);
                    assert!(!line.contains(taken), "{layout}: {line}");
                    let read = legend.read_name(&line, there);
                    if read != **name {
                        wrong.push(format!("{layout}: {name} is {label}, written {line}, read as {read}"));
                    }
                }
            }
        }
    }
    assert_eq!((layouts, wrong), (594, Vec::new()));
}

#[test]
fn a_german_keyboard_is_german_all_over_the_page() {
    let ordered = Json::parse(include_str!("keyboard.json")).unwrap();
    let (mut page, state) = support::keys::page(at(&ordered, "device"));
    page.open_controller();
    let pairs = page.rapid_pairs.clone();
    page.relabel(&legend("de"));
    assert_eq!(page.rapid_pairs, pairs);
    assert_eq!((page.cap("Y").title.as_str(), page.cap("Z").title.as_str()), ("Z", "Y"));

    state.lock().unwrap().calls.clear();
    let calls = |page: &mut steelmc_app::keyboard::KeyboardPage| {
        page.pump();
        std::mem::take(&mut state.lock().unwrap().calls)
    };
    page.rapid_tap = true;
    page.rapid_pairs = "y/x -/\u{f6}:first".to_owned();
    page.apply_rapid_tap();
    assert_eq!(calls(&mut page)[0], json!(["set_rapid_tap", true, ["Z/X", "SLASH/SEMICOLON:first"]]));

    page.pick(Some(&["Y"]));
    assert_eq!(page.selection_label, "Picked Z");
    page.shortcut_kind.pick(&"keys".to_owned());
    page.shortcut_value = "ctrl+z".to_owned();
    page.save_shortcut();
    assert_eq!(calls(&mut page)[0], json!(["add_shortcut", "Y", "keys", "ctrl+y"]));
    assert_eq!(page.status.text, "Saved the shortcut on Z.");

    page.set_mode("bindings");
    page.pick(Some(&["Y"]));
    page.bind_picker.keys = "ctrl+z".to_owned();
    page.bind_picker.kind.pick(&"keys".to_owned());
    page.apply_binding();
    assert_eq!(calls(&mut page)[0], json!(["bind", ["Y"], "ctrl+y", "base"]));
    assert_eq!(page.status.text, "Z now does Ctrl+Z.");

    let pad = page.pad.as_ref().unwrap();
    assert_eq!(pad.board.cap("Y").title, "Z");
    assert!(pad.toggle.items.iter().any(|(label, key)| label == "SteelSeries + Z" && key.as_deref() == Some("Y")));
}

#[test]
fn a_layout_that_changes_while_the_app_is_open_takes_what_is_typed_along() {
    let ordered = Json::parse(include_str!("keyboard.json")).unwrap();
    let (mut page, _state) = support::keys::page(at(&ordered, "device"));
    page.rapid_pairs = "A/D W/S:first".to_owned();
    page.bind_picker.keys = "ctrl+q".to_owned();
    page.relabel(&legend("fr"));
    assert_eq!((page.rapid_pairs.as_str(), page.bind_picker.keys.as_str()), ("Q/D Z/S:first", "ctrl+a"));
    page.relabel(&legend("us"));
    assert_eq!((page.rapid_pairs.as_str(), page.bind_picker.keys.as_str()), ("A/D W/S:first", "ctrl+q"));
}

#[test]
fn keys_typed_for_other_devices_follow_the_layout() {
    let german = legend("de");
    for (keys_in, typed, sent) in [
        (KeysIn::KeyIsValue, "1.5,y=0.5,\u{f6}=2,comma=3", "1.5,z=0.5,semicolon=2,comma=3"),
        (KeysIn::ButtonIsKey, "button4=z,button5=disable,button3=-", "button4=y,button5=disable,button3=slash"),
    ] {
        assert_eq!(typed_keys::read(&german, typed, keys_in), sent);
        assert_eq!(typed_keys::show(&german, sent, keys_in), typed);
        let us = Legend::default();
        assert_eq!(
            (typed_keys::read(&us, sent, keys_in), typed_keys::show(&us, sent, keys_in)),
            (sent.into(), sent.into())
        );
    }
}

#[test]
fn controller_rules_are_written_in_the_layout() {
    let german = legend("de");
    let keys: Vec<String> = ["Y", "#", ";", "`"].map(str::to_owned).to_vec();
    let setup: serde_json::Map<String, Value> = keys.iter().map(|k| (k.clone(), json!("a"))).collect();
    let rules = controller_rules(&setup, &german);
    assert_eq!(rules, "HASH=a\n\u{d6}=a\nZ=a\n^=a");
    assert_eq!(parse_controller_rules(&rules, &keys, &german), Ok(setup));
}
