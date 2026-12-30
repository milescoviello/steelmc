use super::MousePage;
use crate::legend::Legend;
use crate::other::ON_OTHER_DEVICES;
use crate::text::{pretty_action, timer_label};
use aerox::Error;
use serde_json::Value;

fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or(0)
}

fn flag(v: &Value) -> bool {
    v.as_bool().unwrap_or(false)
}

impl MousePage {
    pub fn refresh(&mut self) {
        self.submit(|mouse| {
            let read = mouse.read();
            let elsewhere = if read.is_err() { mouse.elsewhere() } else { None };
            Box::new(move |page: &mut MousePage| match read {
                Ok(data) => page.loaded(&data),
                Err(e) => page.lost(&e, elsewhere.as_deref()),
            })
        });
    }

    pub fn poll(&mut self) {
        if !self.connected {
            self.refresh();
            return;
        }
        self.submit(|mouse| {
            let read = mouse.battery();
            let elsewhere = if read.is_err() { mouse.elsewhere() } else { None };
            Box::new(move |page: &mut MousePage| match read {
                Ok(battery) => page.set_battery(&battery),
                Err(e) => page.lost(&e, elsewhere.as_deref()),
            })
        });
    }

    fn loaded(&mut self, data: &Value) {
        let was_connected = self.connected;
        self.connected = true;
        self.retry = false;
        self.content = true;
        "Aerox 9 Wireless".clone_into(&mut self.connection);
        let how = if data["connection"] == "dongle" { "through the dongle" } else { "plugged in" };
        self.firmware = format!("{how}, firmware {}", data["firmware"].as_str().unwrap_or(""));
        self.set_battery(&data["battery"]);
        if let Some(hz) = data["polling"]["hz"].as_i64().filter(|hz| *hz != 0) {
            self.polling.show_value(&hz, i64::to_string);
        }
        self.show_dpi(&data["dpi"]);
        self.sleep.show_value(&int(&data["sleep_ms"]), |ms| timer_label(*ms));
        self.low_power = flag(&data["low_power"]);
        let light = &data["lighting"];
        self.brightness = int(&light["brightness"]).clamp(0, 15);
        self.idle_brightness = int(&light["idle_brightness"]).clamp(0, 15);
        self.idle_timeout.show_value(&int(&light["idle_timeout_ms"]), |ms| timer_label(*ms));
        self.smart = flag(&light["smart"]);
        let reactive = &data["reactive"];
        self.reactive = flag(&reactive["enabled"]);
        self.reactive_random = flag(&reactive["random"]);
        reactive["color"].as_str().unwrap_or("").clone_into(&mut self.reactive_color);
        self.show_buttons(&data["buttons"]);
        if self.backup.is_none() || !self.dirty {
            self.backup = Some(data["backup"].clone());
        }
        if !was_connected || self.status.text.is_empty() {
            self.say_state();
        }
        self.update_save_state();
    }

    fn show_dpi(&mut self, dpi: &Value) {
        let count = int(&dpi["count"]);
        self.stage_count.index = usize::try_from(count - 1).ok().filter(|i| *i < 5);
        let top = aerox::protocol::DPI_LEVELS.len() as i64 * 100;
        for i in 0..5 {
            let used = (i as i64) < count;
            self.stage_used[i] = used;
            if let Some(value) = dpi["dpi"][i].as_i64().filter(|v| used && *v != 0) {
                self.stages[i] = value.clamp(100, top);
            }
        }
        if let Some(current) = usize::try_from(int(&dpi["current"])).ok().filter(|c| *c < 5) {
            self.stage_checked = Some(current);
        }
    }

    pub(super) fn show_buttons(&mut self, buttons: &Value) {
        let named = buttons.as_array().into_iter().flatten();
        self.buttons = named.map(|b| (b["name"].as_str().unwrap_or("").to_owned(), b.clone())).collect();
        self.show_actions();
    }

    fn show_actions(&mut self) {
        for (name, b) in self.buttons.clone() {
            let action = pretty_action(b["action"].as_str().unwrap_or(""), &self.picker.legend);
            self.cap_mut(&name).set_detail(action, None, !flag(&b["default"]));
        }
        if let Some(name) = self.selected.clone() {
            self.select_button(&name);
        }
    }

    pub fn relabel(&mut self, legend: &Legend) {
        self.picker.relabel(legend);
        self.show_actions();
    }

    pub(super) fn set_battery(&mut self, battery: &Value) {
        let (level, percent, charging) = (int(&battery["level"]), int(&battery["percent"]), flag(&battery["charging"]));
        let state = if charging { "charging" } else { "not charging" };
        self.meter = (level.clamp(0, 255) as u8, charging, format!("{percent}% (level {level} of 21), {state}"));
        self.battery = format!("{percent}%{}", if charging { ", charging" } else { "" });
        "Aerox 9 Wireless".clone_into(&mut self.connection);
    }

    pub fn show_lost(&mut self, message: &str) {
        self.lost(&Error::Unreachable(message.to_owned()), None);
    }

    pub(super) fn lost(&mut self, error: &Error, elsewhere: Option<&str>) {
        self.connected = false;
        self.content = false;
        elsewhere.unwrap_or("Mouse not reachable").clone_into(&mut self.connection);
        self.firmware.clear();
        self.battery.clear();
        self.meter = (0, false, String::new());
        self.retry = true;
        match elsewhere {
            Some(_) => self.status.say(format!("{ON_OTHER_DEVICES} This page is for the Aerox 9 Wireless."), ""),
            None => self.status.say(error.to_string(), "bad"),
        }
        self.update_save_state();
    }

    pub(super) fn say_state(&mut self) {
        if self.dirty {
            self.status.say("Changes are on the mouse until it powers off. Save to keep them.", "warn");
        } else {
            self.status.say("Changes apply right away. Save to keep them after the mouse powers off.", "");
        }
    }

    pub(super) fn update_save_state(&mut self) {
        self.save_enabled = self.connected && self.dirty;
        self.undo_enabled = self.connected && self.dirty && self.backup.is_some();
    }
}
