mod support;

use steelmc_app::legend::Legend;
use steelmc_app::other::input::{Input, Setting, at, settings};
use steelmc_app::other::keys_plate::KeysPlate;
use steelmc_common::Json;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::encode::frames;

fn open(pid: &str, legend: &Legend) -> (Json, Vec<Setting>, KeysPlate) {
    let definitions = Definitions::load();
    let family = definitions.find(pid).unwrap().family.clone();
    let mut inputs = settings(&family, &Json::obj::<String>([]));
    for setting in &mut inputs {
        setting.relabel(&Legend::default(), legend);
    }
    let plate = KeysPlate::of(&family, &inputs, false, legend).unwrap();
    (family, inputs, plate)
}

fn text(setting: &Setting) -> &str {
    let (Input::Text { text, .. } | Input::Editable { text, .. }) = &setting.input else { panic!("a text") };
    text
}

fn set(plate: &mut KeysPlate, inputs: &mut [Setting], legend: &Legend, keys: &[&str], label: &str, to: &str) -> usize {
    plate.board.pick_only(&keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>());
    let which = plate.settings.iter().position(|s| s.label == label).unwrap();
    to.clone_into(&mut plate.settings[which].value);
    plate.write(which, inputs, legend)
}

#[test]
fn picked_keys_get_their_own_value_and_the_rest_keep_theirs() {
    let us = Legend::default();
    let (family, mut inputs, mut plate) = open("1642", &us);
    let actuation = set(&mut plate, &mut inputs, &us, &["W", "A", "SS"], "Actuation point (mm)", "0.5");
    assert_eq!(text(&inputs[actuation]), "1.8,0xf0=0.5,a=0.5,w=0.5");
    assert_eq!((plate.board.cap("W").detail.as_str(), plate.board.cap("S").detail.as_str()), ("0.5", "1.8"));
    assert!(plate.board.cap("W").marked && !plate.board.cap("S").marked);
    let spec = at(at(&family, "settings"), "actuation");
    let sent = frames(spec, inputs[actuation].value(&us).as_deref()).unwrap();
    assert_eq!(sent, frames(spec, Some("1.8,a=0.5,w=0.5,0xf0=0.5")).unwrap());

    set(&mut plate, &mut inputs, &us, &["A"], "Actuation point (mm)", "1.8");
    assert_eq!(text(&inputs[actuation]), "1.8,0xf0=0.5,w=0.5");
    set(&mut plate, &mut inputs, &us, &[], "Actuation point (mm)", "2.0");
    assert_eq!(text(&inputs[actuation]), "2.0");
}

#[test]
fn a_colour_for_some_keys_leaves_the_others_as_the_picture_shows_them() {
    let us = Legend::default();
    let (family, mut inputs, mut plate) = open("1612", &us);
    let color = set(&mut plate, &mut inputs, &us, &[";"], "Colour", "ff0000");
    assert_eq!(text(&inputs[color]), "000000,semicolon=ff0000");
    assert_eq!(plate.board.cap(";").color.as_deref(), Some("ff0000"));
    assert_eq!(plate.board.cap("L").color.as_deref(), Some("000000"));
    assert!(frames(at(at(&family, "settings"), "color"), inputs[color].value(&us).as_deref()).is_ok());
}

#[test]
fn a_german_keyboard_sets_the_key_that_was_clicked() {
    let german = Legend::new(&support::layouts::keymap("de"));
    let (_, mut inputs, mut plate) = open("1642", &german);
    assert_eq!(plate.board.cap("Y").title, "Z");
    let actuation = set(&mut plate, &mut inputs, &german, &["Y"], "Actuation point (mm)", "0.3");
    assert_eq!(text(&inputs[actuation]), "1.8,z=0.3");
    assert_eq!(inputs[actuation].value(&german).as_deref(), Some("1.8,y=0.3"));
}

#[test]
fn an_iso_keyboard_has_its_two_keys() {
    let us = Legend::default();
    let (_, mut inputs, mut plate) = open("1642", &us);
    assert!(!plate.board.names().contains(&"ISO\\".to_owned()));
    plate.iso = true;
    plate.lay_out(&inputs, &us);
    let actuation = set(&mut plate, &mut inputs, &us, &["ISO\\", "#"], "Actuation point (mm)", "0.4");
    assert_eq!(text(&inputs[actuation]), "1.8,nonusbackslash=0.4,nonushash=0.4");
}

#[test]
fn every_keyboard_with_settings_per_key_has_a_picture_of_all_its_keys() {
    let definitions = Definitions::load();
    let mut pictures = 0;
    for (pid, covered) in definitions.covered() {
        let inputs = settings(covered.family, &Json::obj::<String>([]));
        let Some(plate) = KeysPlate::of(covered.family, &inputs, false, &Legend::default()) else { continue };
        pictures += 1;
        let live = plate.board.caps.iter().filter(|(_, cap)| !cap.inert).count();
        assert!(live >= 61, "{pid}: {live} keys");
        assert!(plate.board.absent.is_disjoint(&plate.board.picked));
    }
    assert!(pictures > 15, "{pictures}");
}
