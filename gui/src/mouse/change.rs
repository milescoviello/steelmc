//! Changing the mouse: each control sends its change as soon as it's made (a drag or a run of edits as one).

use super::{Call, MousePage, Then, button_label};
use crate::ask::Question;
use aerox::Error;

impl MousePage {
    fn apply(&mut self, call: Call, then: Then, marks_dirty: bool) {
        self.submit(move |mouse| {
            let done = mouse.call(&call);
            Box::new(move |page: &mut MousePage| match done {
                Ok(_) => page.applied(then, marks_dirty),
                Err(e) => page.failed(&e),
            })
        });
    }

    fn applied(&mut self, then: Then, marks_dirty: bool) {
        if marks_dirty {
            self.dirty = true;
        }
        self.say_state();
        self.update_save_state();
        if then == Then::ReloadButtons {
            self.reload_buttons();
        }
    }

    fn failed(&mut self, error: &Error) {
        if matches!(error, Error::Unreachable(_)) {
            self.lost(error);
        } else {
            self.status.say(error.to_string(), "bad");
        }
    }

    fn current_dpi(&self) -> Vec<i64> {
        let count = self.stage_count.value().copied().unwrap_or(0).clamp(0, 5) as usize;
        self.stages[..count].iter().map(|v| v / 100 * 100).collect()
    }

    /// A DPI value was edited: sent once the edits stop.
    pub fn dpi_changed(&mut self) {
        self.dpi_timer.start();
    }

    pub fn count_changed(&mut self) {
        let count = self.stage_count.value().copied().unwrap_or(0);
        for (i, used) in self.stage_used.iter_mut().enumerate() {
            *used = (i as i64) < count;
        }
        if self.stage_checked.is_some_and(|i| i as i64 >= count) {
            self.stage_checked = Some(0);
        }
        self.dpi_timer.start();
    }

    pub fn stage_picked(&mut self, stage: usize) {
        self.stage_checked = Some(stage);
        self.apply(Call::SetStage(stage as i64), Then::Nothing, true);
    }

    pub(super) fn apply_dpi(&mut self) {
        let current = self.stage_checked.map_or(0, |i| i as i64);
        self.apply(Call::SetDpi(self.current_dpi(), current), Then::Nothing, true);
    }

    pub fn polling_changed(&mut self) {
        if let Some(hz) = self.polling.value().copied() {
            self.apply(Call::SetPolling(hz), Then::Nothing, true);
        }
    }

    pub fn sleep_changed(&mut self) {
        if let Some(ms) = self.sleep.value().copied() {
            self.apply(Call::SetSleepMs(ms), Then::Nothing, true);
        }
    }

    pub fn low_power_changed(&mut self) {
        self.apply(Call::SetLowPower(self.low_power), Then::Nothing, true);
    }

    /// Brightness, dimming or smart lighting changed: sent once a drag stops.
    pub fn lighting_changed(&mut self) {
        self.light_timer.start();
    }

    pub(super) fn apply_lighting(&mut self) {
        let call = Call::SetLighting {
            brightness: self.brightness,
            idle_brightness: self.idle_brightness,
            smart: self.smart,
            idle_timeout_ms: self.idle_timeout.value().copied().unwrap_or(0),
        };
        self.apply(call, Then::Nothing, true);
    }

    pub fn reactive_changed(&mut self) {
        let call = Call::SetReactive {
            enabled: self.reactive,
            random: self.reactive_random,
            color: self.reactive_color.clone(),
        };
        self.apply(call, Then::Nothing, true);
    }

    /// Zone colours can't be saved, so they don't ask to be.
    pub fn zone_picked(&mut self, zone: usize, color: &str) {
        color.clone_into(&mut self.zones[zone]);
        self.apply(Call::SetZoneColors(zone, color.to_owned()), Then::Nothing, false);
    }

    pub fn clear_zone_colors(&mut self) {
        self.apply(Call::ClearZoneColors, Then::Nothing, false);
    }

    pub fn select_button(&mut self, name: &str) {
        self.selected = Some(name.to_owned());
        let label = button_label(name);
        self.bind_text = format!("Bind to {label}");
        self.editing = label;
        self.bind_enabled = true;
        self.default_enabled = true;
        let action = self.buttons.get(name).and_then(|b| b["action"].as_str()).unwrap_or("none").to_owned();
        self.picker.set_action(&action);
    }

    pub fn bind(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        match aerox::protocol::parse_action(&self.picker.action_text()) {
            Ok(record) => self.apply(Call::Bind(name, record), Then::ReloadButtons, true),
            Err(e) => self.status.say(e.to_string(), "bad"),
        }
    }

    pub fn reset_button(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        let Ok(index) = aerox::protocol::record_index(&name) else { return };
        let record = aerox::protocol::defaults()[index];
        self.apply(Call::Bind(name, record), Then::ReloadButtons, true);
    }

    fn reload_buttons(&mut self) {
        self.submit(|mouse| {
            let read = mouse.call(&Call::Buttons);
            Box::new(move |page: &mut MousePage| match read {
                Ok(buttons) => page.show_buttons(&buttons),
                Err(e) => page.failed(&e),
            })
        });
    }

    pub fn save(&mut self) {
        let question = Question {
            title: "Save to mouse",
            text: "Write your changes to the mouse's flash, so they stay after it powers off?".to_owned(),
            yes: "Save to mouse",
            then: (),
        };
        if self.confirm.ask(&mut self.asking, question).is_some() {
            self.save_now();
        }
    }

    /// Save, once asked and answered yes.
    pub fn save_now(&mut self) {
        self.submit(|mouse| {
            let done = mouse.call(&Call::Save);
            Box::new(move |page: &mut MousePage| match done {
                Ok(_) => {
                    page.dirty = false;
                    page.status.say("Saved to the mouse.", "");
                    page.refresh();
                }
                Err(e) => page.failed(&e),
            })
        });
    }

    pub fn undo(&mut self) {
        let Some(backup) = self.backup.clone() else { return };
        self.submit(move |mouse| {
            let done = mouse.undo(&backup);
            Box::new(move |page: &mut MousePage| match done {
                Ok(()) => {
                    page.dirty = false;
                    page.refresh();
                    page.status.say("Changes undone.", "");
                }
                Err(e) => page.failed(&e),
            })
        });
    }
}
