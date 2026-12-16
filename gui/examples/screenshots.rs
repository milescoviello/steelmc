//! Render the app to PNG files with sample data and no devices touched, for the docs and for checking the look:
//! `cargo run -p steelmc-app --example screenshots -- OUTDIR` (on a desktop, or under Xvfb).

use eframe::egui::{self, Context, UserData, ViewportCommand};
use serde_json::Value;
use std::path::PathBuf;
use steelmc_app::headset::{self, HeadsetDevice};
use steelmc_app::mouse::{Call, MouseDevice};
use steelmc_app::other::input::at;
use steelmc_app::other::{GearDevices, Scan};
use steelmc_app::{App, Devices, Tab};
use steelmc_common::Json;

/// The mouse the recordings start from (gui.py's sample data), which takes every change.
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

/// The headset the recordings start from, which takes every change.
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

/// The devices the recordings start from, which take every change.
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

    fn report_url(&mut self, _found: &Json) -> Result<String, steelmc_devices::Error> {
        Ok(String::new())
    }
}

/// A check that finds nothing new, so no screenshot looks online.
struct NoUpdate;

impl steelmc_app::update::Updates for NoUpdate {
    fn check(&mut self) -> Option<String> {
        None
    }
}

/// A recording's device data, its key order kept.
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

/// Each shot: its file name, and what to set up before taking it.
type Shot = (&'static str, fn(&mut App));

const SHOTS: [Shot; 6] = [
    ("sample-mouse.png", |_| {}),
    ("sample-mouse-editing.png", |app| app.mouse.select_button("side 12")),
    ("sample-mouse-asleep.png", |app| {
        app.mouse.show_lost("The mouse isn't connected. It's off, asleep or out of range: move it and retry.");
    }),
    ("sample-headset.png", |app| app.tab = Tab::Headset),
    ("sample-devices.png", |app| app.tab = Tab::Other),
    ("sample-devices-rival.png", |app| {
        let rival = app.other.found.first().cloned();
        app.other.show_device(rival);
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
        self.app.update(ctx, frame);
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
        let path = self.out.join(SHOTS[self.shot].0);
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
            let devices = Devices {
                mouse: Box::new(SampleMouse(recorded_device("mouse.json"))),
                headset: Box::new(SampleHeadset(recorded_device("headset.json"))),
                gear: Box::new(SampleGear(ordered_device("devices.json"))),
                updates: Box::new(NoUpdate),
                remembered: Box::new(|pid| {
                    if pid == "1824" {
                        Json::obj([("polling_rate", Json::from("500"))])
                    } else {
                        Json::obj::<String>([])
                    }
                }),
            };
            let app = App::new(&cc.egui_ctx, devices);
            Ok(Box::new(Shooter { app, out, shot: 0, frames: 0 }))
        }),
    )
}
