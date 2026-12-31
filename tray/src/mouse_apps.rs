use crate::helper;
use crate::login::AtLogin;
use std::io::{Error, Result};
use std::time::{Duration, SystemTime};
use steelmc_setups::Store;
use steelmc_setups::follow::Follower;
use steelmc_setups::mice::Real;

const EVERY: Duration = Duration::from_millis(1500);
const MOUSE_APPS: AtLogin = AtLogin {
    file: "steelmc-mouse-apps",
    name: "SteelMC mouse setups",
    comment: "Switches a mouse's setup by the app in front",
    arguments: " mouse-apps",
};

fn changed_at(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn run() -> Result<String> {
    if !helper::is_the_only_one(&MOUSE_APPS)? {
        return Ok("It's already running.".to_owned());
    }
    steelmc_focus::focused().map_err(Error::other)?;
    let path = steelmc_setups::path();
    let (mut follower, mut mice) = (Follower::default(), Real::default());
    let (mut store, mut read_at) = (Store::default(), None);
    loop {
        let now = changed_at(&path);
        if now != read_at {
            read_at = now;
            match Store::load(&path) {
                Ok(read) => store = read,
                Err(why) => eprintln!("steelmc-tray: {why}"),
            }
            follower.setups_changed();
        }
        if let Ok(window) = steelmc_focus::focused() {
            for problem in follower.look(&window, &store, &mut mice) {
                eprintln!("steelmc-tray: {problem}");
            }
        }
        std::thread::sleep(EVERY);
    }
}

pub fn turn(state: &str) -> Result<String> {
    if state == "on" {
        steelmc_focus::focused().map_err(Error::other)?;
    }
    helper::turn(&MOUSE_APPS, state)
}
