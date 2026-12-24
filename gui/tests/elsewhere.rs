use serde_json::Value;
use std::sync::Arc;
use steelmc_app::ask::Confirm;
use steelmc_app::headset::{self, HeadsetDevice, HeadsetPage};
use steelmc_app::keyboard::KeyboardPage;
use steelmc_app::keyboard::device::{self, KeyboardDevice, KeyboardError, Reading};
use steelmc_app::keyboard::screen::Screen;
use steelmc_app::mouse::{self, MouseDevice, MousePage};
use steelmc_app::runner::Runner;

struct NotHere(Option<&'static str>);

impl NotHere {
    fn other(&self) -> Option<String> {
        self.0.map(str::to_owned)
    }
}

impl MouseDevice for NotHere {
    fn read(&mut self) -> Result<Value, aerox::Error> {
        Err(aerox::Error::Unreachable("No Aerox 9 Wireless found.".to_owned()))
    }
    fn battery(&mut self) -> Result<Value, aerox::Error> {
        MouseDevice::read(self)
    }
    fn call(&mut self, _: &mouse::Call) -> Result<Value, aerox::Error> {
        MouseDevice::read(self)
    }
    fn undo(&mut self, _: &Value) -> Result<(), aerox::Error> {
        MouseDevice::read(self).map(|_| ())
    }
    fn elsewhere(&mut self) -> Option<String> {
        self.other()
    }
}

impl HeadsetDevice for NotHere {
    fn read(&mut self) -> Result<Value, arctis::Error> {
        Err(arctis::Error("No Arctis 9 transmitter found.".to_owned()))
    }
    fn status(&mut self) -> Result<Value, arctis::Error> {
        HeadsetDevice::read(self)
    }
    fn call(&mut self, _: &headset::Call) -> Result<(), arctis::Error> {
        HeadsetDevice::read(self).map(|_| ())
    }
    fn elsewhere(&mut self) -> Option<String> {
        self.other()
    }
}

impl KeyboardDevice for NotHere {
    fn read(&mut self) -> Result<Reading, KeyboardError> {
        Err(KeyboardError("No Apex Pro found.".to_owned()))
    }
    fn call(&mut self, _: &device::Call) -> Result<String, KeyboardError> {
        KeyboardDevice::read(self).map(|_| String::new())
    }
    fn stream_command(&self) -> Option<Vec<String>> {
        None
    }
    fn elsewhere(&mut self) -> Option<String> {
        self.other()
    }
}

impl Screen for NotHere {
    fn frame(&mut self) -> Result<Value, KeyboardError> {
        Err(KeyboardError(String::new()))
    }
    fn set_mode(&mut self, _: &str) -> Result<(), KeyboardError> {
        Ok(())
    }
    fn toggle_power(&mut self) -> Result<(), KeyboardError> {
        Ok(())
    }
    fn show_message(&mut self, _: &str) -> Result<(), KeyboardError> {
        Ok(())
    }
}

type Shown = (String, String, String);

fn tabs(other: Option<&'static str>) -> [Shown; 3] {
    let mut mouse = MousePage::new(Runner::inline(Box::new(NotHere(other))), Confirm::Ask);
    mouse.refresh();
    mouse.pump();
    let mut headset = HeadsetPage::new(Runner::inline(Box::new(NotHere(other))), Confirm::Ask);
    headset.refresh();
    headset.pump();
    let (keys, screen) = (Runner::inline(Box::new(NotHere(other)) as _), Runner::inline(Box::new(NotHere(None)) as _));
    let mut keyboard = KeyboardPage::new(keys, screen, Confirm::Ask, None, Arc::new(|| {}));
    keyboard.refresh();
    keyboard.pump();
    assert!(!mouse.content && !headset.content && !keyboard.content, "nothing to change on these pages");
    [
        (mouse.connection, mouse.status.text, mouse.status.kind),
        (headset.connection, headset.status.text, headset.status.kind),
        (keyboard.connection, keyboard.status.text, keyboard.status.kind),
    ]
}

#[test]
fn a_device_set_on_the_other_devices_tab_is_named_not_called_unreachable() {
    for (connection, status, kind) in tabs(Some("SteelSeries Aerox 5 Wireless")) {
        assert_eq!((connection.as_str(), kind.as_str()), ("SteelSeries Aerox 5 Wireless", ""));
        assert!(status.starts_with("Its settings are on the Other devices tab. This page is for the "), "{status}");
    }
}

#[test]
fn with_nothing_else_plugged_in_the_tabs_say_what_is_missing() {
    let said = tabs(None).map(|(connection, status, kind)| format!("{connection}: {status} ({kind})"));
    assert_eq!(
        said,
        [
            "Mouse not reachable: No Aerox 9 Wireless found. (bad)",
            "Headset not reachable: No Arctis 9 transmitter found. (bad)",
            "Keyboard not reachable: No Apex Pro found. (bad)",
        ]
    );
}
