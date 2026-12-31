use eframe::egui;
use std::rc::Rc;
use steelmc_app::ask::Confirm;
use steelmc_app::other::input::at;
use steelmc_app::other::tab::{GearTab, Picks};
use steelmc_app::other::values::{self, AS_USUAL, Control};
use steelmc_app::other::{DevicesPage, GearDevices, Scan};
use steelmc_app::runner::Runner;
use steelmc_common::Json;
use steelmc_devices::Error;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::encode::frames;

struct Everything;

impl GearDevices for Everything {
    fn scan(&mut self) -> Result<Scan, Error> {
        let definitions = Definitions::load();
        let covered: Vec<_> =
            definitions.covered().map(|(pid, c)| (pid.to_owned(), c.family.clone(), c.product.clone())).collect();
        let found = covered.iter().map(|(pid, family, product)| {
            let id = format!("1038:{pid}");
            Json::obj([
                ("id", Json::from(id.as_str())),
                ("name", at(product, "name").clone()),
                ("kind", at(family, "kind").clone()),
            ])
        });
        Ok((found.collect(), covered))
    }
    fn status(&mut self, _: &str) -> Result<Json, Error> {
        Ok(Json::Null)
    }
    fn set(&mut self, _: &str, _: &str, _: Option<&str>) -> Result<(), Error> {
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
    fn save(&mut self, _: &str) -> Result<(), Error> {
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

fn settings() -> Vec<(String, Json)> {
    let definitions = Definitions::load();
    let mut all = Vec::new();
    for (pid, covered) in definitions.covered() {
        for (name, spec) in at(covered.family, "settings").as_obj().unwrap() {
            all.push((format!("{pid} {name}"), spec.clone()));
        }
    }
    all
}

fn rewritten(control: &Control, text: &str) -> Option<String> {
    Some(match control {
        Control::Field => text.to_owned(),
        Control::ColorOrOff if values::is_off(text) => "off".to_owned(),
        Control::Color | Control::ColorOrOff => values::color(text)?,
        Control::Zones(count) => values::zones_text(&values::zones(text, *count)?),
        Control::Stages { most, .. } => values::stages_text(&values::stages(text, *most)?),
        Control::Buttons { buttons, .. } => values::actions_text(&values::actions(text, buttons)?, buttons),
        Control::Bands { names, presets, .. } => values::gains_text(&values::gains(text, presets, names.len())?),
        Control::Gradient { .. } => values::gradient_text(&values::gradient(text)?),
    })
}

#[test]
fn every_control_sends_what_the_text_did() {
    let mut tried = 0;
    for (name, spec) in settings() {
        let control = Control::of(&spec);
        let mut texts: Vec<String> = vec![at(&spec, "default").py_str(), control.starts_with(&spec)];
        texts.extend(match &control {
            Control::Color => vec!["ff8000".to_owned(), "red".to_owned()],
            Control::ColorOrOff => vec!["off".to_owned(), "#fff".to_owned()],
            Control::Zones(count) => vec!["red".to_owned(), vec!["blue"; count - 1].join(",") + ",lime"],
            Control::Bands { presets, .. } => presets.iter().map(|(name, _)| name.clone()).collect(),
            Control::Buttons { buttons, does, .. } => {
                does.iter().map(|(_, action)| format!("{}={action}", buttons[0].name)).collect()
            }
            _ => Vec::new(),
        });
        for text in texts.iter().filter(|t| !t.is_empty() && *t != "None") {
            let Ok(sent) = frames(&spec, Some(text)) else { continue };
            let again = rewritten(&control, text).unwrap_or_else(|| panic!("{name}: no control for {text}"));
            assert_eq!(frames(&spec, Some(&again)).unwrap(), sent, "{name}: {text} written as {again}");
            tried += 1;
        }
    }
    assert!(tried > 2000, "only {tried}");
}

#[test]
fn what_a_control_starts_with_can_be_sent() {
    for (name, spec) in settings() {
        let start = Control::of(&spec).starts_with(&spec);
        if !start.is_empty() && !at(&spec, "type").py_str().starts_with("unsupported") {
            assert!(frames(&spec, Some(&start)).is_ok(), "{name}: {start}");
        }
    }
}

#[test]
fn a_button_does_as_usual_until_it_is_told_otherwise() {
    let rival = Definitions::load();
    let spec = at(at(rival.find("1824").unwrap().family, "settings"), "buttons_mapping");
    let Control::Buttons { buttons, does, types_keys } = Control::of(spec) else { panic!("its buttons") };
    let labels: Vec<&str> = buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Left", "Right", "Wheel click", "Button 4", "Button 5", "Button 6", "Scroll up", "Scroll down"]
    );
    assert_eq!(buttons[5].usually, "Next DPI");
    assert!(types_keys && does.contains(&("Play or pause".to_owned(), "playpause".to_owned())));
    let mut actions = values::actions("default", &buttons).unwrap();
    assert!(actions.iter().all(|a| a == AS_USUAL));
    "f13".clone_into(&mut actions[3]);
    "disable".clone_into(&mut actions[4]);
    assert_eq!(values::actions_text(&actions, &buttons), "button4=f13,button5=disable");
}

#[test]
fn text_no_control_can_show_stays_text() {
    assert_eq!(values::stages("800 or so", 5), None);
    assert_eq!(values::stages("1,2,3,4,5,6", 5), None);
    assert_eq!(values::gains("1,2,3", &[], 10), None);
    assert_eq!(values::zones("red,blue,lime", 2), None);
    assert_eq!(values::gradient("sideways"), None);
    assert_eq!(values::color("sort of green"), None);
}

fn draw(ctx: &egui::Context, mut add: impl FnMut(&mut egui::Ui)) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1285.0, 906.0));
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| add(ui));
        });
    }
}

#[test]
fn drawing_a_page_changes_nothing_on_it() {
    let ctx = egui::Context::default();
    steelmc_app::theme::apply(&ctx);
    let runner = Runner::inline(Box::new(Everything) as Box<dyn GearDevices>);
    let nothing_set = Rc::new(|_: &str| Json::obj::<String>([]));
    let mut page = DevicesPage::new(runner, Confirm::Ask, Box::new(|_| true), nothing_set);
    page.refresh();
    page.pump();
    assert!(page.found.len() > 200);
    let mut seen = std::collections::HashSet::new();
    for found in page.found.clone() {
        page.show_device(Some(found));
        let names: Vec<String> = page.inputs.iter().map(|s| format!("{} {:?}", s.name, s.control)).collect();
        if !seen.insert(names) {
            continue;
        }
        let before = page.inputs.clone();
        draw(&ctx, |ui| page.show(ui));
        assert_eq!(page.inputs, before);
    }
    for kind in ["mouse", "keyboard", "headset"] {
        let runner = Runner::inline(Box::new(Everything) as Box<dyn GearDevices>);
        let nothing_set = Rc::new(|_: &str| Json::obj::<String>([]));
        let page = DevicesPage::new(runner, Confirm::Ask, Box::new(|_| true), nothing_set);
        let mut tab = GearTab::new(kind, page, Picks(None));
        tab.look();
        tab.changed();
        for i in 0..tab.pick.items.len() {
            tab.pick.index = Some(i);
            tab.changed();
            let before = tab.gear.inputs.clone();
            draw(&ctx, |ui| tab.show(ui));
            assert_eq!(tab.gear.inputs, before, "{}", tab.pick.text());
        }
    }
}
