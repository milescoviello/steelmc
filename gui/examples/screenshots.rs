#[path = "../tests/support/layouts.rs"]
mod layouts;

use eframe::egui::{self, Context, UserData, ViewportCommand};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use steelmc_app::headset::{self, HeadsetDevice};
use steelmc_app::keyboard::device::{Call as KeyCall, KeyboardDevice, KeyboardError, Reading};
use steelmc_app::keyboard::screen::Screen;
use steelmc_app::mouse::{Call, MouseDevice};
use steelmc_app::mouse_setups::Setups;
use steelmc_app::other::guided::Stage;
use steelmc_app::other::input::at;
use steelmc_app::other::tab::{Picks, Shows};
use steelmc_app::other::{GearDevices, Scan};
use steelmc_app::sound::{Heard, SoundDevice};
use steelmc_app::tray::BatteryTray;
use steelmc_app::{App, Devices, Tab};
use steelmc_audio::cli::Change;
use steelmc_audio::control::{Endpoint, Running};
use steelmc_audio::settings::Settings;
use steelmc_common::Json;
use steelmc_devices::definitions::Definitions;
use steelmc_focus::Window;
use steelmc_setups::Store;

struct SampleMouse(Value);

impl MouseDevice for SampleMouse {
    fn read(&mut self) -> Result<Value, aerox::Error> {
        Ok(self.0.clone())
    }

    fn battery(&mut self) -> Result<Value, aerox::Error> {
        Ok(self.0["battery"].clone())
    }

    fn call(&mut self, call: &Call) -> Result<Value, aerox::Error> {
        Ok(if *call == Call::Buttons { self.0["buttons"].clone() } else { Value::Null })
    }

    fn undo(&mut self, _backup: &Value) -> Result<(), aerox::Error> {
        Ok(())
    }
}

struct SampleHeadset(Value);

impl HeadsetDevice for SampleHeadset {
    fn read(&mut self) -> Result<Value, arctis::Error> {
        Ok(self.0.clone())
    }

    fn status(&mut self) -> Result<Value, arctis::Error> {
        Ok(self.0["status"].clone())
    }

    fn call(&mut self, _call: &headset::Call) -> Result<(), arctis::Error> {
        Ok(())
    }
}

struct SampleSound;

impl SoundDevice for SampleSound {
    fn hear(&mut self) -> Result<Heard, String> {
        let endpoint = |name: &str, description: &str| Endpoint { name: name.into(), description: description.into() };
        let state = serde_json::json!({
            "running": true, "output": "Arctis Nova 7", "mix": "dial", "game": 100, "chat": 65, "note": ""
        });
        Ok(Heard {
            settings: Settings {
                on: true,
                eq: Some(steelmc_audio::eq::OUTPUT_PRESETS[1].1),
                mic_eq: Some(steelmc_audio::eq::MIC_PRESETS[1].1),
                ..Settings::default()
            },
            running: Some(Running { pid: 1, state: Some(state) }),
            outputs: vec![endpoint("nova", "Arctis Nova 7"), endpoint("speakers", "Speakers")],
            mics: vec![endpoint("nova_mic", "Arctis Nova 7 microphone")],
            at_login: true,
        })
    }

    fn turn(&mut self, _on: bool) -> Result<(), String> {
        Ok(())
    }

    fn change(&mut self, _change: Change) -> Result<(), String> {
        Ok(())
    }

    fn start_at_login(&mut self, _on: bool) -> Result<(), String> {
        Ok(())
    }
}

static TWO_MICE: AtomicBool = AtomicBool::new(false);
static ALSO_THERE: Mutex<Vec<&str>> = Mutex::new(Vec::new());

struct TabGear(SampleGear);

impl GearDevices for TabGear {
    fn scan(&mut self) -> Result<Scan, steelmc_devices::Error> {
        let (found, mut covered) = self.0.scan()?;
        let own = |f: &Json| ["1038:1858", "1038:1640"].contains(&at(f, "id").as_str().unwrap_or_default());
        let rival = |f: &Json| TWO_MICE.load(Ordering::Relaxed) && at(f, "id").as_str() == Some("1038:1824");
        let mut found: Vec<Json> = found.into_iter().filter(|f| own(f) || rival(f)).collect();
        let headset = [("id", "1038:12c2"), ("product", "Arctis 9 Wireless"), ("kind", "headset"), ("support", "full")];
        found.push(Json::obj(headset.map(|(key, value)| (key, Json::from(value)))));
        let definitions = Definitions::load();
        for pid in ALSO_THERE.lock().expect("the list").iter() {
            let device = definitions.find(pid).expect("a definition");
            let (id, name) = (format!("1038:{pid}"), at(device.product, "name").clone());
            found.push(Json::obj([
                ("id", Json::from(id.as_str())),
                ("name", name),
                ("kind", at(device.family, "kind").clone()),
            ]));
            covered.retain(|(known, ..)| known != pid);
            covered.push(((*pid).to_owned(), device.family.clone(), device.product.clone()));
        }
        Ok((found, covered))
    }

    fn status(&mut self, pid: &str) -> Result<Json, steelmc_devices::Error> {
        self.0.status(pid)
    }

    fn set(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), steelmc_devices::Error> {
        self.0.set(pid, name, value)
    }

    fn save(&mut self, pid: &str) -> Result<(), steelmc_devices::Error> {
        self.0.save(pid)
    }

    fn keeps(&mut self) -> Result<bool, steelmc_devices::Error> {
        self.0.keeps()
    }

    fn keep(&mut self, on: bool) -> Result<(), steelmc_devices::Error> {
        self.0.keep(on)
    }

    fn apply(&mut self, pid: &str, name: &str, value: Option<&str>) -> Result<(), steelmc_devices::Error> {
        self.0.apply(pid, name, value)
    }

    fn check_report_url(&mut self, found: &Json, tried: &str) -> Result<String, steelmc_devices::Error> {
        self.0.check_report_url(found, tried)
    }

    fn report_url(&mut self, found: &Json) -> Result<String, steelmc_devices::Error> {
        self.0.report_url(found)
    }

    fn measure_polling(&mut self, pid: &str) -> Result<u32, steelmc_devices::Error> {
        self.0.measure_polling(pid)
    }
}

fn wait_for(app: &mut App, ready: fn(&App) -> bool) {
    while !ready(app) {
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.pump_tabs();
        app.mouse.pump();
        app.keyboard.pump();
        app.headset.pump();
    }
}

struct SampleGear(Json);

impl GearDevices for SampleGear {
    fn scan(&mut self) -> Result<Scan, steelmc_devices::Error> {
        let found = at(&self.0, "found").as_list().unwrap_or_default().to_vec();
        let covered = at(&self.0, "covered").as_obj().unwrap_or_default().iter().map(|(pid, pair)| {
            let part = |i: usize| pair.as_list().and_then(|p| p.get(i)).cloned().unwrap_or(Json::Null);
            (pid.clone(), part(0), part(1))
        });
        Ok((found, covered.collect()))
    }

    fn status(&mut self, _pid: &str) -> Result<Json, steelmc_devices::Error> {
        Ok(at(&self.0, "report").clone())
    }

    fn set(&mut self, _pid: &str, _name: &str, _value: Option<&str>) -> Result<(), steelmc_devices::Error> {
        Ok(())
    }

    fn save(&mut self, _pid: &str) -> Result<(), steelmc_devices::Error> {
        Ok(())
    }

    fn keeps(&mut self) -> Result<bool, steelmc_devices::Error> {
        Ok(true)
    }

    fn keep(&mut self, _on: bool) -> Result<(), steelmc_devices::Error> {
        Ok(())
    }

    fn apply(&mut self, _pid: &str, _name: &str, _value: Option<&str>) -> Result<(), steelmc_devices::Error> {
        Ok(())
    }

    fn check_report_url(&mut self, _found: &Json, _tried: &str) -> Result<String, steelmc_devices::Error> {
        Ok(String::new())
    }

    fn report_url(&mut self, _found: &Json) -> Result<String, steelmc_devices::Error> {
        Ok(String::new())
    }

    fn measure_polling(&mut self, _pid: &str) -> Result<u32, steelmc_devices::Error> {
        std::thread::sleep(std::time::Duration::from_secs(1));
        Ok(250)
    }
}

static ISO: AtomicBool = AtomicBool::new(false);
static LAYOUT: Mutex<&str> = Mutex::new("us");

fn use_layout(app: &mut App, layout: &'static str) {
    *LAYOUT.lock().expect("the layout") = layout;
    app.lettering.look();
    while app.lettering.heard.is_none() {
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.lettering.pump();
    }
}

struct SampleKeyboard(Json);

impl KeyboardDevice for SampleKeyboard {
    fn read(&mut self) -> Result<Reading, KeyboardError> {
        let mut data: Value = serde_json::from_str(&self.0.dumps()).expect("JSON");
        data.as_object_mut().expect("an object").remove("bindings");
        if ISO.load(Ordering::Relaxed) {
            let keys = data["info"]["keys"].as_object_mut().expect("the keys");
            let key = keys.remove("\\").expect("an ANSI board");
            keys.extend(["#", "ISO\\"].map(|name| (name.to_owned(), key.clone())));
        }
        let keys = data["info"]["keys"].as_object().expect("the keys").keys();
        let protection = keys.map(|k| {
            let on = ["Q", "W", "CAPS", "LSHIFT"].contains(&k.as_str());
            (k.clone(), serde_json::json!({"on": on, "deeper": 2.0}))
        });
        data["protection"] = serde_json::json!({"ms": 500, "keys": protection.collect::<serde_json::Map<_, _>>()});
        data["app_rules"] = serde_json::json!({
            "rules": [
                {"app": "steam_app_284160", "name": "BeamNG.drive", "preset": "gaming", "lights": "ripple"},
                {"app": "org.mozilla.firefox", "name": "Firefox", "preset": "typing", "lights": "glow-keep"},
                {"window": "YouTube", "lights": "off"},
            ],
            "default": {"preset": "typing", "lights": "glow-keep"},
        });
        Ok((data, at(&self.0, "bindings").clone().into()))
    }

    fn call(&mut self, call: &KeyCall) -> Result<String, KeyboardError> {
        Ok(match call {
            KeyCall::OpenWindows => serde_json::json!([{"app": "org.kde.dolphin", "title": "Home"}]).to_string(),
            _ => String::new(),
        })
    }

    fn stream_command(&self) -> Option<Vec<String>> {
        None
    }
}

struct SampleScreen;

impl Screen for SampleScreen {
    fn frame(&mut self) -> Result<Value, KeyboardError> {
        let frame = include_str!("stats-screen.b64").replace('\n', "");
        Ok(serde_json::json!({"ok": true, "fb": frame, "source": "idle", "blanked": false,
                              "blank_reason": null, "released": false, "forced_mode": null}))
    }

    fn set_mode(&mut self, _mode: &str) -> Result<(), KeyboardError> {
        Ok(())
    }

    fn toggle_power(&mut self) -> Result<(), KeyboardError> {
        Ok(())
    }

    fn show_message(&mut self, _text: &str) -> Result<(), KeyboardError> {
        Ok(())
    }
}

fn key_center(app: &App, name: &str) -> (i32, i32) {
    let i = app.keyboard.board.caps.iter().position(|(n, _)| n == name).expect("a key");
    app.keyboard.board.geometry[i].center()
}

struct SampleSetups;

impl Setups for SampleSetups {
    fn load(&mut self) -> Result<Store, String> {
        let app = |app: &str, name: &str, setup: &str| steelmc_setups::App {
            app: app.to_owned(),
            name: name.to_owned(),
            setup: Some(setup.to_owned()),
            ..steelmc_setups::App::default()
        };
        let mouse = steelmc_setups::Mouse {
            setups: ["Desk", "Gaming", "Photo editing"].map(|name| (name.to_owned(), Value::Null)).into(),
            apps: vec![
                app("steam_app_284160", "BeamNG.drive", "Gaming"),
                app("org.kde.krita", "Krita", "Photo editing"),
            ],
            otherwise: Some("Desk".to_owned()),
        };
        Ok(Store { mice: [(steelmc_setups::mice::AEROX_9.to_owned(), mouse)].into() })
    }

    fn keep(&mut self, _store: &Store) -> Result<(), String> {
        Ok(())
    }

    fn current(&mut self, _id: &str) -> Result<Value, String> {
        Ok(Value::Null)
    }

    fn apply(&mut self, _id: &str, _setup: &Value) -> Result<(), String> {
        Ok(())
    }

    fn open_apps(&mut self) -> Result<Vec<Window>, String> {
        Ok(Vec::new())
    }

    fn follows(&mut self) -> bool {
        true
    }

    fn follow(&mut self, _on: bool) -> Result<(), String> {
        Ok(())
    }
}

struct SampleTray;

impl BatteryTray for SampleTray {
    fn is_on(&mut self) -> Result<bool, String> {
        Ok(true)
    }

    fn turn(&mut self, _on: bool) -> Result<(), String> {
        Ok(())
    }
}

struct NoUpdate;

impl steelmc_app::update::Updates for NoUpdate {
    fn check(&mut self) -> Option<String> {
        None
    }
}

fn ordered_device(name: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join(name);
    let all = Json::parse(&std::fs::read_to_string(path).expect("the recording")).expect("JSON");
    at(&all, "device").clone()
}

fn recorded_device(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join(name);
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the recording")).expect("JSON");
    all["device"].clone()
}

fn sample_headset() -> Value {
    let mut headset = recorded_device("headset.json");
    headset["preset"] = Value::from(arctis::protocol::CUSTOM);
    headset["bands"] = serde_json::json!([4.0, 3.5, 2.5, 1.0, -0.5, -1.0, 0.5, 1.5, 2.5, 3.0]);
    headset
}

type Shot = (&'static str, fn(&mut App));

const APPS_WINDOW: egui::Rect = egui::Rect { min: egui::Pos2::ZERO, max: egui::pos2(860.0, 560.0) };

const SHOTS: [Shot; 28] = [
    ("mouse.png", |_| {}),
    ("sample-mouse-editing.png", |app| app.mouse.select_button("side 12")),
    ("sample-mouse-asleep.png", |app| {
        app.mouse.show_lost("The mouse isn't connected. It's off, asleep or out of range: move it and retry.");
    }),
    ("keyboard.png", |app| {
        app.tab = Tab::Keyboard;
        app.keyboard.pick(Some(&["W", "A", "S", "D"]));
        "61 keys checked. Rest offset 10 to 32 counts, noise up to 1.8, typical range 2488.\nNothing looks wrong."
            .clone_into(&mut app.keyboard.report);
        let depths = serde_json::json!({"F": 3.2, "J": 0.7});
        app.keyboard.show_depths(depths.as_object().expect("an object"));
    }),
    ("sample-keyboard-drag.png", |app| {
        app.keyboard.show_depths(&serde_json::Map::new());
        app.keyboard.pick(Some(&[]));
        let (from, to) = (key_center(app, "UP"), key_center(app, "F"));
        app.keyboard.begin_drag(from);
        app.keyboard.continue_drag(to);
    }),
    ("bindings.png", |app| {
        app.keyboard.end_drag();
        app.keyboard.set_mode("bindings");
        app.keyboard.pick(Some(&["CAPS"]));
    }),
    ("controller.png", |app| {
        app.keyboard.set_mode("actuation");
        app.keyboard.open_controller();
        if let Some(pad) = app.keyboard.pad.as_mut() {
            pad.board.pick_only(&["W".to_owned(), "A".to_owned(), "S".to_owned(), "D".to_owned()]);
            pad.selection_changed();
            pad.shown = false;
        }
    }),
    ("apps.png", |app| {
        app.keyboard.open_apps();
        while app.keyboard.apps.as_ref().is_some_and(|apps| apps.open.is_empty()) {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.keyboard.pump();
        }
        if let Some(apps) = app.keyboard.apps.as_mut() {
            apps.shown = false;
        }
    }),
    ("sample-keyboard-iso.png", |app| {
        ISO.store(true, Ordering::Relaxed);
        app.keyboard.refresh();
        while !app.keyboard.settings.contains_key("ISO\\") {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.keyboard.pump();
        }
        app.keyboard.pick(Some(&["ENTER", "ISO\\"]));
        app.keyboard.show_depths(serde_json::json!({"#": 3.2}).as_object().expect("an object"));
    }),
    ("sample-keyboard-german.png", |app| use_layout(app, "de")),
    ("sample-keyboard-russian.png", |app| use_layout(app, "ru")),
    ("sample-keyboard-hebrew.png", |app| use_layout(app, "il")),
    ("sample-keyboard-thai.png", |app| use_layout(app, "th")),
    ("sample-mouse-two.png", |app| {
        use_layout(app, "us");
        app.tab = Tab::Mouse;
        app.mouse.refresh();
        TWO_MICE.store(true, Ordering::Relaxed);
        app.mouse_tab.look();
        wait_for(app, |app| app.mouse_tab.pick.items.len() == 2 && app.mouse.connected);
    }),
    ("sample-mouse-rival.png", |app| {
        let rival = app.mouse_tab.pick.items.iter().position(|(_, id)| id == "1038:1824");
        app.mouse_tab.pick.index = rival;
        wait_for(app, |app| app.mouse_tab.shows() == Shows::TheSettings);
    }),
    ("sample-keyboard-tkl.png", |app| {
        ALSO_THERE.lock().expect("the list").push("1642");
        app.tab = Tab::Keyboard;
        app.keyboard_tab.look();
        wait_for(app, |app| app.keyboard_tab.pick.items.len() == 2);
        app.keyboard_tab.pick.pick(&"1038:1642".to_owned());
        wait_for(app, |app| app.keyboard_tab.shows() == Shows::TheSettings);
        let tab = &mut app.keyboard_tab.gear;
        let plate = tab.plate.as_mut().expect("its picture");
        plate.board.pick_only(&["W", "A", "S", "D"].map(str::to_owned));
        "0.8".clone_into(&mut plate.settings[0].value);
        plate.write(0, &mut tab.inputs, &steelmc_app::legend::Legend::default());
    }),
    ("sample-keyboard-apex.png", |app| {
        ALSO_THERE.lock().expect("the list").push("1202");
        app.keyboard_tab.look();
        wait_for(app, |app| app.keyboard_tab.pick.items.len() == 3);
        app.keyboard_tab.pick.pick(&"1038:1202".to_owned());
        wait_for(app, |app| app.keyboard_tab.gear.kept.is_some());
    }),
    ("sample-headset-nova.png", |app| {
        ALSO_THERE.lock().expect("the list").push("2202");
        app.tab = Tab::Headset;
        app.headset_tab.look();
        wait_for(app, |app| app.headset_tab.pick.items.len() == 2);
        app.headset_tab.pick.pick(&"1038:2202".to_owned());
        wait_for(app, |app| app.headset_tab.shows() == Shows::TheSettings);
    }),
    ("mouse-setups.png", |app| {
        app.mouse_setups.open("1858", "Aerox 9 Wireless");
        while !app.mouse_setups.follows {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.mouse_setups.pump();
        }
        app.mouse_setups.shown = false;
    }),
    ("headset.png", |app| {
        ALSO_THERE.lock().expect("the list").clear();
        app.headset_tab.look();
        wait_for(app, |app| app.headset_tab.pick.items.len() == 1 && app.headset_tab.shows() == Shows::ItsOwnPage);
        app.headset.refresh();
        wait_for(app, |app| app.headset.save_enabled);
        app.tab = Tab::Headset;
    }),
    ("sample-headset-off.png", |app| app.headset.show_status(&serde_json::json!({"ready": false}))),
    ("sound.png", |app| app.tab = Tab::Sound),
    ("sample-devices.png", |app| app.tab = Tab::Other),
    ("devices.png", |app| {
        let rival = app.other.found.first().cloned();
        app.other.show_device(rival);
    }),
    ("sample-devices-check.png", |app| app.other.start_check()),
    ("sample-devices-check-polling.png", |app| {
        app.other.skip_setting();
        app.other.skip_setting();
        app.other.try_setting();
    }),
    ("sample-devices-check-measuring.png", |app| app.other.measure()),
    ("sample-devices-check-done.png", |app| {
        while !app.other.guided.as_ref().is_some_and(|g| matches!(g.stage, Stage::Offer(_))) {
            std::thread::sleep(std::time::Duration::from_millis(50));
            app.other.pump();
        }
        app.other.stop_check();
    }),
];

struct Shooter {
    app: App,
    out: PathBuf,
    shot: usize,
    frames: u32,
}

impl eframe::App for Shooter {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.save_screenshot(ctx);
        if self.shot == SHOTS.len() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let panel = egui::CentralPanel::default().frame(egui::Frame::new().fill(steelmc_app::theme::CHASSIS));
        match SHOTS[self.shot].0 {
            "controller.png" => {
                let pad = self.app.keyboard.pad.as_mut().expect("the window was opened");
                panel.show(ctx, |ui| steelmc_app::keyboard::pad_view::window(ui, pad, &mut Vec::new()));
            }
            "apps.png" => {
                let apps = self.app.keyboard.apps.as_mut().expect("the window was opened");
                panel.show(ctx, |ui| {
                    steelmc_app::layout::at(ui, APPS_WINDOW, |ui| {
                        steelmc_app::keyboard::apps_view::window(ui, apps, &mut Vec::new());
                    });
                });
            }
            "mouse-setups.png" => {
                let setups = &mut self.app.mouse_setups;
                panel.show(ctx, |ui| {
                    steelmc_app::layout::at(ui, APPS_WINDOW, |ui| {
                        steelmc_app::mouse_setups::view::window(ui, setups, &mut Vec::new());
                    });
                });
            }
            _ => self.app.update(ctx, frame),
        }
        self.frames += 1;
        if self.frames == 5 {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::default()));
        }
        ctx.request_repaint();
    }
}

impl Shooter {
    fn save_screenshot(&mut self, ctx: &Context) {
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        let Some(image) = image else { return };
        let name = SHOTS[self.shot].0;
        let image = if ["apps.png", "mouse-setups.png"].contains(&name) {
            Arc::new(image.region(&APPS_WINDOW, None))
        } else {
            image
        };
        let path = self.out.join(name);
        let file = std::io::BufWriter::new(std::fs::File::create(&path).expect("the output folder"));
        let mut png = png::Encoder::new(file, image.size[0] as u32, image.size[1] as u32);
        png.set_color(png::ColorType::Rgba);
        let pixels: Vec<u8> = image.pixels.iter().flat_map(egui::Color32::to_array).collect();
        png.write_header().and_then(|mut w| w.write_image_data(&pixels)).expect("PNG written");
        println!("{} {}x{}", path.display(), image.size[0], image.size[1]);
        self.shot += 1;
        self.frames = 0;
        if let Some((_, setup)) = SHOTS.get(self.shot) {
            setup(&mut self.app);
        }
    }
}

fn main() -> eframe::Result {
    let out = PathBuf::from(std::env::args().nth(1).expect("usage: screenshots OUTDIR"));
    std::fs::create_dir_all(&out).expect("the output folder");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1285.0, 944.0]),
        ..Default::default()
    };
    eframe::run_native(
        "SteelMC",
        options,
        Box::new(move |cc| {
            let for_the_list = std::cell::Cell::new(true);
            let devices = Devices {
                mouse: Box::new(SampleMouse(recorded_device("mouse.json"))),
                keyboard: Box::new(SampleKeyboard(at(&ordered_device("keyboard.json"), "keyboard").clone())),
                screen: Box::new(SampleScreen),
                headset: Box::new(SampleHeadset(sample_headset())),
                sound: Box::new(SampleSound),
                gear: Box::new(move || {
                    let all = SampleGear(ordered_device("devices.json"));
                    if for_the_list.replace(false) { Box::new(all) } else { Box::new(TabGear(all)) }
                }),
                updates: Box::new(NoUpdate),
                tray: Box::new(SampleTray),
                mouse_setups: Box::new(SampleSetups),
                desktop: Box::new(|| Ok(layouts::keymap(*LAYOUT.lock().expect("the layout")))),
                picks: Picks(None),
                remembered: std::rc::Rc::new(|pid| {
                    if pid == "1824" {
                        Json::obj([("polling_rate", Json::from("500"))])
                    } else {
                        Json::obj::<String>([])
                    }
                }),
            };
            let mut app = App::new(&cc.egui_ctx, devices);
            wait_for(&mut app, |app| {
                app.mouse.connected && !app.keyboard.settings.is_empty() && app.headset.save_enabled
            });
            Ok(Box::new(Shooter { app, out, shot: 0, frames: 0 }))
        }),
    )
}
