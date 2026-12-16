//! Render the app to PNG files with sample data and no devices touched, for the docs and for checking the look:
//! `cargo run -p steelmc-app --example screenshots -- OUTDIR` (on a desktop, or under Xvfb).

use eframe::egui::{self, Context, UserData, ViewportCommand};
use serde_json::Value;
use std::path::PathBuf;
use steelmc_app::mouse::{Call, MouseDevice};
use steelmc_app::{App, Devices};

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

fn recorded_device(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join(name);
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the recording")).expect("JSON");
    all["device"].clone()
}

/// Each shot: its file name, and what to set up before taking it.
type Shot = (&'static str, fn(&mut App));

const SHOTS: [Shot; 3] = [
    ("sample-mouse.png", |_| {}),
    ("sample-mouse-editing.png", |app| app.mouse.select_button("side 12")),
    ("sample-mouse-asleep.png", |app| {
        app.mouse.show_lost("The mouse isn't connected. It's off, asleep or out of range: move it and retry.");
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
            let devices = Devices { mouse: Box::new(SampleMouse(recorded_device("mouse.json"))) };
            let app = App::new(&cc.egui_ctx, devices);
            Ok(Box::new(Shooter { app, out, shot: 0, frames: 0 }))
        }),
    )
}
