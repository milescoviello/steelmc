//! The keyboard's screen on the page: a live copy, why it shows what it does, and the few things it can be asked.

use super::KeyboardPage;
use super::device::KeyboardError;
use super::screen::{describe, image};
use serde_json::Value;

impl KeyboardPage {
    pub fn poll_screen(&mut self) {
        if self.screen_busy {
            return;
        }
        self.screen_busy = true;
        self.submit_screen(|screen| {
            let state = screen.frame();
            Box::new(move |page: &mut KeyboardPage| match state {
                Ok(state) => page.show_screen(&state),
                Err(e) => page.screen_lost(&e),
            })
        });
    }

    fn show_screen(&mut self, state: &Value) {
        self.screen_busy = false;
        self.screen_enabled = true;
        let blanked = state["blanked"].as_bool().unwrap_or(false);
        let fb = if blanked { None } else { state["fb"].as_str().map(str::to_owned) };
        if fb != self.screen_fb {
            let bytes = fb.as_deref().filter(|f| !f.is_empty()).and_then(steelmc_common::base64_decode);
            self.screen_image = bytes.map(|bytes| image(&bytes));
            self.screen_fb = fb;
        }
        let forced = state["forced_mode"].as_str().filter(|f| !f.is_empty()).unwrap_or("auto").to_owned();
        self.screen_mode.index = Some(self.screen_mode.find(&forced).unwrap_or(0));
        let manual = blanked && state["blank_reason"] == "manual";
        (if manual { "Turn screen on" } else { "Turn screen off" }).clone_into(&mut self.screen_power);
        self.screen_state = describe(state, manual);
    }

    fn screen_lost(&mut self, error: &KeyboardError) {
        self.screen_busy = false;
        self.screen_fb = None;
        self.screen_image = None;
        self.screen_enabled = false;
        self.screen_state = error.to_string();
    }

    /// Ask the daemon, then look at the screen again.
    fn screen_command(
        &mut self,
        call: impl FnOnce(&mut dyn super::screen::Screen) -> Result<(), KeyboardError> + Send + 'static,
    ) {
        self.submit_screen(move |screen| {
            let done = call(screen.as_mut());
            Box::new(move |page: &mut KeyboardPage| match done {
                Ok(()) => page.poll_screen(),
                Err(e) => page.screen_lost(&e),
            })
        });
    }

    pub fn mode_picked(&mut self) {
        let mode = self.screen_mode.value().cloned().unwrap_or_default();
        self.screen_command(move |screen| screen.set_mode(&mode));
    }

    pub fn toggle_screen(&mut self) {
        self.screen_command(|screen| screen.toggle_power());
    }

    pub fn send_message(&mut self) {
        let text = self.screen_text.trim().to_owned();
        if !text.is_empty() {
            self.screen_text.clear();
            self.screen_command(move |screen| screen.show_message(&text));
        }
    }
}
