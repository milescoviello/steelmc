//! Starting at login: a desktop autostart entry, or with --systemd a systemd user unit, never both.

use apex_analog::Error;
use apex_analog::cli::{Context, main_with};
use apex_analog::config::Paths;
use apex_analog::inputs::System;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Runs a command line on a made-up home; its status and what it printed.
fn run(home: &Path, argv: &[&str]) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input: &[u8] = b"";
    let mut ctx = Context {
        out: &mut out,
        err: &mut err,
        input: &mut input,
        paths: Paths { config: home.join("config"), state: home.join("state"), runtime: home.join("run") },
        open: Box::new(|| Err(Error::NotFound("no keyboard here".to_owned()))),
        daemon: Box::new(|_| None),
        uinput: false,
        key_nodes: false,
        program: "/usr/bin/apex-analog".to_owned(),
        cwd: "/tmp".to_owned(),
        terminal: false,
        sleep: |_| {},
        clock: Box::new(|| 0.0),
        stopped: Box::new(|| true),
        interrupted: Box::new(|| false),
        inputs: Rc::new(RefCell::new(System)),
    };
    let status = main_with(std::iter::once("apex-analog").chain(argv.iter().copied()), &mut ctx);
    drop(ctx);
    (status, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

fn home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("apex-analog-autostart-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    home
}

fn unit(home: &Path) -> PathBuf {
    home.join("config/systemd/user/apex-analog.service")
}

fn enabled(home: &Path) -> PathBuf {
    home.join("config/systemd/user/default.target.wants/apex-analog.service")
}

fn entry(home: &Path) -> PathBuf {
    home.join("config/autostart/apex-analog.desktop")
}

#[test]
fn systemd_writes_a_unit_and_enables_it_as_systemctl_would() {
    let home = home("on");
    let (status, out, _) = run(&home, &["autostart", "on", "--systemd"]);
    assert_eq!(status, 0, "{out}");
    assert_eq!(
        std::fs::read_to_string(unit(&home)).unwrap(),
        "[Unit]\nDescription=apex-analog: key depth for the Apex Pro keyboards\n\n[Service]\n\
         ExecStart=/usr/bin/apex-analog daemon\nRestart=on-failure\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n"
    );
    assert_eq!(std::fs::read_link(enabled(&home)).unwrap(), Path::new("../apex-analog.service"));
    assert!(out.contains("systemctl --user start apex-analog"), "{out}");
    assert_eq!(run(&home, &["autostart", "status"]).1, "On, through systemd: apex-analog daemon\n");
}

#[test]
fn choosing_one_way_takes_the_other_away() {
    let home = home("switch");
    run(&home, &["autostart", "on"]);
    assert!(entry(&home).exists());
    run(&home, &["autostart", "on", "--systemd"]);
    assert!(!entry(&home).exists(), "the desktop entry would start a second daemon");
    assert!(unit(&home).exists() && enabled(&home).exists());
    run(&home, &["autostart", "on"]);
    assert!(entry(&home).exists());
    assert!(!unit(&home).exists() && enabled(&home).symlink_metadata().is_err());
    assert_eq!(run(&home, &["autostart", "status"]).1, "On: /usr/bin/apex-analog daemon\n");
}

#[test]
fn off_takes_both_away() {
    let home = home("off");
    run(&home, &["autostart", "on", "--systemd"]);
    let (status, _, _) = run(&home, &["autostart", "off"]);
    assert_eq!(status, 0);
    assert!(!unit(&home).exists() && enabled(&home).symlink_metadata().is_err() && !entry(&home).exists());
    assert_eq!(run(&home, &["autostart", "status"]).1, "Off.\n");
}

#[test]
fn systemd_runs_only_the_daemon() {
    let home = home("command");
    let (status, _, err) = run(&home, &["autostart", "on", "--systemd", "lights", "--effect", "ripple"]);
    assert_ne!(status, 0);
    assert!(err.contains("With --systemd it runs the daemon"), "{err}");
    assert!(!unit(&home).exists());
    // the daemon named outright is fine
    assert_eq!(run(&home, &["autostart", "on", "--systemd", "daemon"]).0, 0);
}
