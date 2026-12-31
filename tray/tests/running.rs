use std::path::PathBuf;
use std::time::Duration;
use steelmc_tray::instance::{become_the_only_one, stop_the_running_one, wait_for_stop};
use steelmc_tray::keep::was_suspended;
use steelmc_tray::login::{self, AtLogin};

const TRAY: AtLogin = AtLogin { file: "steelmc-tray", name: "SteelMC tray", comment: "Batteries", arguments: " stop" };

fn empty_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("steelmc-tray-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_second_one_stands_down_until_the_first_is_stopped() {
    let folder = empty_folder("second");
    let socket = folder.join("tray.sock");
    assert!(!stop_the_running_one(&socket).unwrap(), "nothing to stop yet");

    let first = become_the_only_one(&socket).unwrap().expect("nothing else runs");
    let waiting = std::thread::spawn({
        let socket = socket.clone();
        move || wait_for_stop(&first, &socket)
    });
    assert!(become_the_only_one(&socket).unwrap().is_none());
    assert!(!waiting.is_finished(), "a second one starting doesn't stop the first");

    assert!(stop_the_running_one(&socket).unwrap());
    waiting.join().unwrap();
    assert!(become_the_only_one(&socket).unwrap().is_some());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn one_that_was_killed_leaves_nothing_in_the_way() {
    let folder = empty_folder("killed");
    let socket = folder.join("tray.sock");
    drop(become_the_only_one(&socket).unwrap());
    assert!(socket.exists());
    assert!(!stop_the_running_one(&socket).unwrap());
    assert!(become_the_only_one(&socket).unwrap().is_some());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn starting_at_login_is_one_file_that_comes_and_goes() {
    let folder = empty_folder("login");
    let entry = folder.join("autostart/steelmc-tray.desktop");
    login::turn_off(&entry).unwrap();
    login::turn_on(&TRAY, &entry, &PathBuf::from("/usr/bin/steelmc-tray")).unwrap();
    assert!(std::fs::read_to_string(&entry).unwrap().contains("\nExec=/usr/bin/steelmc-tray stop\n"));
    login::turn_off(&entry).unwrap();
    assert!(!entry.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_suspend_is_told_from_a_slow_look_and_a_clock_that_was_set() {
    let seconds = Duration::from_secs;
    assert!(was_suspended(seconds(3600), seconds(2)));
    assert!(!was_suspended(seconds(30), seconds(30)));
    assert!(!was_suspended(seconds(3), seconds(2)));
    assert!(!was_suspended(seconds(0), seconds(2)), "set back");
}
