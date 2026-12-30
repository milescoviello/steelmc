use crate::login::AtLogin;
use crate::{instance, login};
use std::io::{Error, Result};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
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
    let socket = instance::socket_path(MOUSE_APPS.file);
    let Some(listener) = instance::become_the_only_one(&socket)? else {
        return Ok("It's already running.".to_owned());
    };
    std::thread::spawn(move || {
        instance::wait_for_stop(&listener, &socket);
        std::process::exit(0);
    });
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
    let (entry, socket) = (login::entry_path(&MOUSE_APPS), instance::socket_path(MOUSE_APPS.file));
    match state {
        "on" => {
            steelmc_focus::focused().map_err(Error::other)?;
            let program = std::env::current_exe()?;
            login::turn_on(&MOUSE_APPS, &entry, &program)?;
            if !instance::is_running(&socket) {
                // a group of its own, so it outlives the terminal or app it was turned on from
                let quiet = || Stdio::null();
                let mut started = Command::new(program);
                started.arg("mouse-apps").stdin(quiet()).stdout(quiet()).stderr(quiet()).process_group(0).spawn()?;
            }
            Ok("On, now and at every login.".to_owned())
        }
        "off" => {
            login::turn_off(&entry)?;
            instance::stop_the_running_one(&socket)?;
            Ok("Off.".to_owned())
        }
        _ => Ok(if instance::is_running(&socket) { "on" } else { "off" }.to_owned()),
    }
}
