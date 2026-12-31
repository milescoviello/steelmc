use crate::helper;
use crate::login::AtLogin;
use std::io::Result;
use std::time::{Duration, Instant, SystemTime};
use steelmc_devices::System;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::keep::Keeper;
use steelmc_hid::Hidraw;

const EVERY: Duration = Duration::from_secs(2);
const LONGER_THAN_A_LOOK: Duration = Duration::from_secs(10);
const KEEP: AtLogin = AtLogin {
    file: "steelmc-keep",
    name: "SteelMC kept settings",
    comment: "Sets again what a SteelSeries keyboard forgets when it loses power",
    arguments: " keep",
};

/// Only the wall clock goes on in a suspend.
pub fn was_suspended(by_the_wall_clock: Duration, awake: Duration) -> bool {
    by_the_wall_clock > awake + LONGER_THAN_A_LOOK
}

pub fn run() -> Result<String> {
    if !helper::is_the_only_one(&KEEP)? {
        return Ok("It's already running.".to_owned());
    }
    let (system, definitions, mut keeper) = (System::here(), Definitions::load(), Keeper::default());
    let mut looked = (SystemTime::now(), Instant::now());
    loop {
        // a suspend can cut a keyboard's power without giving it a new USB address
        if was_suspended(looked.0.elapsed().unwrap_or_default(), looked.1.elapsed()) {
            keeper.power_may_have_been_lost();
        }
        looked = (SystemTime::now(), Instant::now());
        for problem in keeper.look(&system, &definitions, Hidraw::open, std::thread::sleep) {
            eprintln!("steelmc-tray: {problem}");
        }
        std::thread::sleep(EVERY);
    }
}

pub fn turn(state: &str) -> Result<String> {
    helper::turn(&KEEP, state)
}
