use crate::runner::Runner;
use crate::theme::{BAD, body_font};
use crate::widgets::check::checkbox;
use eframe::egui::{Align, Label, Layout, Rect, RichText, Ui, UiBuilder};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

const TIP: &str = "Each wireless device's battery in the desktop's tray, from now on and after every login, and a \
                   notification when one gets low. GNOME shows tray icons with its AppIndicator extension; the \
                   notifications need nothing.";

pub trait BatteryTray: Send {
    fn is_on(&mut self) -> Result<bool, String>;
    fn turn(&mut self, on: bool) -> Result<(), String>;
}

pub struct TraySwitch {
    runner: Runner<Box<dyn BatteryTray>, TraySwitch>,
    pub on: bool,
    pub known: bool,
    pub problem: String,
}

impl TraySwitch {
    pub fn new(runner: Runner<Box<dyn BatteryTray>, TraySwitch>) -> TraySwitch {
        TraySwitch { runner, on: false, known: false, problem: String::new() }
    }

    pub fn look(&mut self) {
        self.runner.submit(|tray| {
            let on = tray.is_on();
            Box::new(move |switch: &mut TraySwitch| switch.heard(on))
        });
    }

    pub fn turn(&mut self, on: bool) {
        self.on = on;
        self.problem.clear();
        self.runner.submit(move |tray| {
            let turned = tray.turn(on);
            let now = tray.is_on();
            Box::new(move |switch: &mut TraySwitch| {
                switch.heard(now);
                if let Err(why) = turned {
                    switch.problem = why;
                }
            })
        });
    }

    fn heard(&mut self, on: Result<bool, String>) {
        self.known = on.is_ok();
        match on {
            Ok(on) => self.on = on,
            Err(why) => self.problem = why,
        }
    }

    pub fn pump(&mut self) {
        for apply in self.runner.finished() {
            apply(self);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, place: Rect) {
        let right = UiBuilder::new().max_rect(place).layout(Layout::right_to_left(Align::Center));
        ui.scope_builder(right, |ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let mut on = self.on;
            let known = self.known;
            let shown = ui.add_enabled_ui(known, |ui| checkbox(ui, &mut on, "Batteries in the tray"));
            shown.response.on_hover_text(TIP);
            if shown.inner {
                self.turn(on);
            }
            ui.add(Label::new(RichText::new(&self.problem).font(body_font()).color(BAD)).truncate());
        });
    }
}

pub struct SteelmcTray;

pub fn steelmc_tray(args: &[&str]) -> Result<String, String> {
    let out = Command::new(crate::installed("steelmc-tray"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("steelmc-tray couldn't start: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let last = said.trim().lines().last().unwrap_or("steelmc-tray failed.");
    Err(last.strip_prefix("steelmc-tray: ").unwrap_or(last).to_owned())
}

impl BatteryTray for SteelmcTray {
    fn is_on(&mut self) -> Result<bool, String> {
        Ok(steelmc_tray(&["autostart", "status"])? == "on")
    }

    fn turn(&mut self, on: bool) -> Result<(), String> {
        steelmc_tray(&["autostart", if on { "on" } else { "off" }])?;
        if !on {
            return steelmc_tray(&["stop"]).map(drop);
        }
        // a group of its own, so it outlives a terminal the app was started from
        let mut started = Command::new(crate::installed("steelmc-tray"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("steelmc-tray couldn't start: {e}"))?;
        std::thread::spawn(move || started.wait());
        Ok(())
    }
}
