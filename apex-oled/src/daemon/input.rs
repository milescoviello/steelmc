//! Raw input from evdev: hotkeys on the keyboard (right Meta, or another modifier, plus a key) and whether anyone is
//! at the machine. Both only watch: grabbing a device would swallow its input.

use super::config::setting;
use super::sensors::Host;
use crate::text::is_space;
use rustix::fd::OwnedFd;
use rustix::fs::{Mode, OFlags};
use std::path::{Path, PathBuf};
use steelmc_common::Json;

/// `struct input_event` on 64-bit: a timeval, then type, code and value.
const EVENT_SIZE: usize = 24;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const EV_ABS: u16 = 3;
pub const SYSFS_INPUT: &str = "/sys/class/input";
pub const DEV_INPUT: &str = "/dev/input";

/// The events in a read: (type, code, value); a cut-off one at the end is left out.
fn events(data: &[u8]) -> impl Iterator<Item = (u16, u16, i32)> + '_ {
    data.chunks_exact(EVENT_SIZE).map(|e| {
        let half = |i: usize| u16::from_ne_bytes([e[i], e[i + 1]]);
        (half(16), half(18), i32::from_ne_bytes([e[20], e[21], e[22], e[23]]))
    })
}

/// An evdev node's sysfs bitmap, where bit n is code n. The kernel prints 64-bit hex words, most significant first,
/// without zero padding ("30000 0 0 0 0"); a missing or unreadable one has no bits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caps(Vec<u64>);

impl Caps {
    /// `what` under the node's `device` folder: `capabilities/key`, `capabilities/rel`, `properties`.
    pub fn read(host: &dyn Host, sysdir: &str, what: &str) -> Caps {
        let Some(text) = host.read(&format!("{sysdir}/device/{what}")) else { return Caps::default() };
        let word =
            |w: &str| w.bytes().all(|b| b.is_ascii_hexdigit()).then(|| u64::from_str_radix(w, 16).ok()).flatten();
        let words: Option<Vec<u64>> = text.split_whitespace().rev().map(word).collect();
        Caps(words.unwrap_or_default())
    }

    pub fn has(&self, code: usize) -> bool {
        self.0.get(code / 64).is_some_and(|word| word >> (code % 64) & 1 == 1)
    }
}

/// The `event*` folders under `sysfs`, sorted.
fn nodes(host: &dyn Host, sysfs: &str) -> Vec<String> {
    let mut found: Vec<String> =
        host.children(sysfs).into_iter().filter(|n| n.starts_with("event")).map(|n| format!("{sysfs}/{n}")).collect();
    found.sort();
    found
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn open_node(path: &Path) -> Option<OwnedFd> {
    rustix::fs::open(path, OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).ok()
}

/// Up to 4096 bytes waiting on a node: Some(empty) at its end or on an error (gone), None when nothing is waiting.
fn read_node(fd: &OwnedFd) -> Option<Vec<u8>> {
    let mut buffer = [0u8; 4096];
    match rustix::io::read(fd, &mut buffer) {
        Ok(n) => Some(buffer[..n].to_vec()),
        Err(rustix::io::Errno::AGAIN) => None,
        Err(_) => Some(Vec::new()),
    }
}

/// The modifier and key names a binding can use, as evdev codes.
const MODIFIERS: [(&str, u16); 5] =
    [("rightmeta", 126), ("leftmeta", 125), ("rightalt", 100), ("rightctrl", 97), ("rightshift", 54)];

fn key_code(name: &str) -> Option<u16> {
    let rows: [(&str, u16); 4] = [("1234567890", 2), ("qwertyuiop", 16), ("asdfghjkl", 30), ("zxcvbnm", 44)];
    let mut letters = name.chars();
    if let (Some(c), None) = (letters.next(), letters.next()) {
        return rows.iter().find_map(|(row, first)| row.find(c).map(|i| first + i as u16));
    }
    let function = ["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10"].iter().position(|f| *f == name);
    if let Some(i) = function {
        return Some(59 + i as u16);
    }
    let named = [("f11", 87), ("f12", 88), ("space", 57), ("enter", 28), ("tab", 15), ("esc", 1), ("up", 103)];
    named.into_iter().chain([("down", 108), ("left", 105), ("right", 106)]).find(|(n, _)| *n == name).map(|(_, c)| c)
}

/// The keyboard's hotkeys: which modifier, and what each key does with it held.
#[derive(Debug)]
pub struct Hotkeys {
    pub modifier: Option<u16>,
    /// (key code, action), each key once, in the order the config gave them.
    pub bindings: Vec<(u16, String)>,
    held: bool,
}

impl Hotkeys {
    pub fn new(config: &Json) -> Hotkeys {
        let modifier = setting(config, "hotkeys", "modifier").map_or_else(|| "rightmeta".to_owned(), Json::py_str);
        let modifier = MODIFIERS.iter().find(|(n, _)| *n == modifier.to_lowercase()).map(|(_, code)| *code);
        let mut bindings: Vec<(u16, String)> = Vec::new();
        let given = setting(config, "hotkeys", "bindings").and_then(Json::as_obj).unwrap_or_default();
        for (key, action) in given {
            let Some(code) = key_code(&key.to_lowercase()) else { continue };
            match bindings.iter_mut().find(|(c, _)| *c == code) {
                Some(bound) => bound.1 = action.py_str(),
                None => bindings.push((code, action.py_str())),
            }
        }
        Hotkeys { modifier, bindings, held: false }
    }

    /// The log line at start: the keyboard node, the modifier and the keys as configured.
    pub fn describe(&self, host: &dyn Host, config: &Json) -> String {
        if self.modifier.is_none() || self.bindings.is_empty() {
            return "hotkeys: nothing bound".to_owned();
        }
        let modifier = setting(config, "hotkeys", "modifier").map_or_else(String::new, Json::py_str);
        let mut keys: Vec<&str> = setting(config, "hotkeys", "bindings")
            .and_then(Json::as_obj)
            .unwrap_or_default()
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        keys.sort_unstable();
        let node = Hotkeys::find_keyboard(host).unwrap_or_else(|| "None".to_owned());
        format!("hotkeys: {node} {modifier}+{}", keys.join(","))
    }

    /// The Apex's evdev node with ordinary keys: of its nodes (keys, consumer control, mouse), the one that reports
    /// KEY_A, else the first.
    pub fn find_keyboard(host: &dyn Host) -> Option<String> {
        let mut first = None;
        for sysdir in nodes(host, SYSFS_INPUT) {
            if !host.read(&format!("{sysdir}/device/name")).is_some_and(|n| n.contains("Apex Pro Gen 3")) {
                continue;
            }
            let node = format!("{DEV_INPUT}/{}", basename(&sysdir));
            if Caps::read(host, &sysdir, "capabilities/key").has(30) {
                return Some(node);
            }
            first.get_or_insert(node);
        }
        first
    }

    /// The actions a read of key events fires: a bound key going down while the modifier is held.
    pub fn feed(&mut self, data: &[u8]) -> Vec<String> {
        let mut fired = Vec::new();
        for (kind, code, value) in events(data) {
            if kind != EV_KEY {
                continue;
            }
            if Some(code) == self.modifier {
                self.held = value != 0;
            } else if self.held && value == 1 {
                fired.extend(self.bindings.iter().filter(|(c, _)| *c == code).map(|(_, action)| action.clone()));
            }
        }
        fired
    }

    /// Watches the keyboard until `stopped`, handing each fired action to `fire`; finds it again after an unplug.
    pub fn watch(&mut self, host: &dyn Host, stopped: &dyn Fn() -> bool, fire: &dyn Fn(String)) {
        if self.modifier.is_none() || self.bindings.is_empty() {
            return;
        }
        let mut fd: Option<OwnedFd> = None;
        while !stopped() {
            let Some(open) = &fd else {
                fd = Hotkeys::find_keyboard(host).and_then(|node| open_node(Path::new(&node)));
                if fd.is_none() {
                    pause(stopped, 5.0);
                }
                continue;
            };
            if !ready(open, 0.5) {
                continue;
            }
            match read_node(open) {
                Some(data) if data.is_empty() => fd = None,
                Some(data) => self.feed(&data).into_iter().for_each(fire),
                None => {}
            }
        }
    }
}

/// Waits up to `secs` for something to read on `fd`.
fn ready(fd: &OwnedFd, secs: f64) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let timeout = Timespec { tv_sec: secs.trunc() as i64, tv_nsec: (secs.fract() * 1e9) as i64 };
    let mut fds = [PollFd::new(fd, PollFlags::IN)];
    poll(&mut fds, Some(&timeout)).is_ok_and(|n| n > 0)
}

/// Sleeps `secs` in short steps, ending early once `stopped`.
fn pause(stopped: &dyn Fn() -> bool, secs: f64) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs_f64(secs);
    while !stopped() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Codes only a device a person works reports: KEY_A, BTN_LEFT, BTN_JOYSTICK, BTN_GAMEPAD, BTN_TOOL_PEN, BTN_TOUCH.
/// Power buttons, lid and jack switches, brightness keys and headphone media buttons have none of them.
const PERSON_CODES: [usize; 6] = [30, 272, 288, 304, 320, 330];
/// Motion sensors stream while a pad lies untouched.
const PROP_ACCELEROMETER: usize = 6;

/// The device's name, when a person works it and it isn't on the ignore list (by any part of its name).
pub fn wanted(host: &dyn Host, sysdir: &str, ignore: &[String]) -> Option<String> {
    let name = host.read(&format!("{sysdir}/device/name"))?.trim_matches(is_space).to_owned();
    let lower = name.to_lowercase();
    if ignore.iter().any(|s| lower.contains(s.as_str()))
        || Caps::read(host, sysdir, "properties").has(PROP_ACCELEROMETER)
    {
        return None;
    }
    let keys = Caps::read(host, sysdir, "capabilities/key");
    let person = PERSON_CODES.iter().any(|c| keys.has(*c)) || Caps::read(host, sysdir, "capabilities/rel").has(0);
    person.then_some(name)
}

/// Whether a read holds something a person did: a key going down or up, or any motion. Autorepeat is the kernel's
/// doing (a book on the keyboard isn't typing), and sync and scan-code events only come with real ones.
pub fn is_input(data: &[u8]) -> bool {
    events(data).any(|(kind, _, value)| kind == EV_REL || kind == EV_ABS || (kind == EV_KEY && value != 2))
}

/// Whether anyone is at the machine, from every keyboard, pointer, touchpad, tablet and gamepad.
#[derive(Debug)]
pub struct Presence {
    /// Seconds without input that count as away.
    pub timeout: f64,
    ignore: Vec<String>,
    sysfs: String,
    dev: PathBuf,
    /// Each watched node and its descriptor, in the order they were found.
    fds: Vec<(String, OwnedFd)>,
    /// Monotonic seconds.
    pub last_input: f64,
}

impl Presence {
    /// Nodes are looked for again this often, for hotplug.
    pub const RESCAN: f64 = 5.0;
    /// After input, wait this long before looking again: a 1000 Hz mouse would otherwise wake the thread a thousand
    /// times a second to learn nothing new.
    pub const SETTLE: f64 = 0.5;

    /// `minutes` without input counts as away; devices whose names hold an `ignore` entry don't count.
    pub fn new(minutes: f64, ignore: &[String], now: f64, sysfs: &str, dev: &Path) -> Presence {
        let ignore = ignore.iter().map(|s| s.to_lowercase()).filter(|s| !s.is_empty()).collect();
        Presence {
            timeout: minutes * 60.0,
            ignore,
            sysfs: sysfs.to_owned(),
            dev: dev.to_owned(),
            fds: Vec::new(),
            last_input: now,
        }
    }

    pub fn watching(&self) -> usize {
        self.fds.len()
    }

    /// The watched nodes, in the order they were found.
    pub fn nodes(&self) -> Vec<String> {
        self.fds.iter().map(|(node, _)| node.clone()).collect()
    }

    /// Nothing touched for the timeout; never while nothing is watched (no device is no evidence of absence).
    pub fn away(&self, now: f64) -> bool {
        !self.fds.is_empty() && now - self.last_input >= self.timeout
    }

    /// Opens every wanted node not watched yet.
    pub fn scan(&mut self, host: &dyn Host, now: f64, log: &mut Vec<String>) {
        let had = !self.fds.is_empty();
        for sysdir in nodes(host, &self.sysfs) {
            let node = self.dev.join(basename(&sysdir)).to_string_lossy().into_owned();
            if self.fds.iter().any(|(n, _)| *n == node) {
                continue;
            }
            let Some(name) = wanted(host, &sysdir, &self.ignore) else { continue };
            // not in `input`, or unplugged mid-scan
            let Some(fd) = open_node(Path::new(&node)) else { continue };
            log.push(format!("afk: watching {node} ({name})"));
            self.fds.push((node, fd));
        }
        if had || self.fds.is_empty() {
            return;
        }
        // nothing to judge by until now, so the clock starts here
        self.last_input = now;
    }

    /// Reads every node that has something; whether any of it was a person. A node at its end (unplugged) is dropped.
    pub fn drain(&mut self, log: &mut Vec<String>) -> bool {
        let mut hit = false;
        let mut kept = Vec::with_capacity(self.fds.len());
        for (node, fd) in std::mem::take(&mut self.fds) {
            match read_node(&fd) {
                Some(data) if data.is_empty() => log.push(format!("afk: lost {node}")),
                Some(data) => {
                    hit = is_input(&data) || hit;
                    kept.push((node, fd));
                }
                None => kept.push((node, fd)),
            }
        }
        self.fds = kept;
        hit
    }

    /// Waits up to `secs` for any watched node to have something.
    pub fn wait(&self, secs: f64) -> bool {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let timeout = Timespec { tv_sec: secs.trunc() as i64, tv_nsec: (secs.fract() * 1e9) as i64 };
        let mut fds: Vec<PollFd<'_>> = self.fds.iter().map(|(_, fd)| PollFd::new(fd, PollFlags::IN)).collect();
        poll(&mut fds, Some(&timeout)).is_ok_and(|n| n > 0)
    }
}

/// `[display] afk_minutes`, as a number; the default 5 when it isn't one.
pub fn afk_minutes(config: &Json) -> f64 {
    match setting(config, "display", "afk_minutes") {
        None => 0.0,
        Some(value) if !value.truthy() => 0.0,
        Some(Json::Bool(_)) => 1.0,
        Some(Json::Str(s)) => crate::text::py_float(s).unwrap_or(5.0),
        Some(value) => value.as_f64().unwrap_or(5.0),
    }
}

/// `[display] afk_ignore`: a name or a list of them.
pub fn afk_ignore(config: &Json) -> Vec<String> {
    match setting(config, "display", "afk_ignore") {
        Some(Json::List(items)) => items.iter().map(Json::py_str).collect(),
        Some(value) if value.truthy() => vec![value.py_str()],
        _ => Vec::new(),
    }
}

/// What the presence thread has seen, for the loop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    /// Monotonic seconds.
    pub last_input: f64,
    pub watching: usize,
}

impl Presence {
    pub fn seen(&self) -> Seen {
        Seen { last_input: self.last_input, watching: self.watching() }
    }
}

/// What the daemon starts with: the hotkeys when anything is bound, absence detection when `afk_minutes` is set, and
/// the log lines saying so.
pub struct Start {
    pub hotkeys: Option<Hotkeys>,
    pub presence: Option<Presence>,
    pub lines: Vec<String>,
}

pub fn start(config: &Json, host: &dyn Host) -> Start {
    let mut lines = Vec::new();
    let mut hotkeys = None;
    if super::config::flag(config, "hotkeys", "enabled", true) {
        let keys = Hotkeys::new(config);
        lines.push(keys.describe(host, config));
        hotkeys = (keys.modifier.is_some() && !keys.bindings.is_empty()).then_some(keys);
    }
    let minutes = afk_minutes(config);
    let presence = (minutes > 0.0).then(|| {
        lines.push(format!("afk: blanking after {} min without input", steelmc_common::py_g(minutes)));
        Presence::new(minutes, &afk_ignore(config), host.monotonic(), SYSFS_INPUT, Path::new(DEV_INPUT))
    });
    Start { hotkeys, presence, lines }
}

/// Said when absence detection has nothing to read.
pub const NO_DEVICE: &str =
    "afk: no readable input device, so the panel never blanks for absence - is this user in the `input` group?";

impl Presence {
    /// Watches until `stopped`: rescans for hotplug, and reports what it has seen after each look, and whether that
    /// look found a person (so the loop lights a dark panel at once).
    pub fn watch(
        &mut self,
        host: &dyn Host,
        stopped: &dyn Fn() -> bool,
        report: &dyn Fn(Seen, bool),
        log: &dyn Fn(Vec<String>),
    ) {
        let mut lines = Vec::new();
        self.scan(host, host.monotonic(), &mut lines);
        if self.fds.is_empty() {
            lines.push(NO_DEVICE.to_owned());
        }
        let mut rescan = host.monotonic() + Self::RESCAN;
        while !stopped() {
            if host.monotonic() >= rescan {
                self.scan(host, host.monotonic(), &mut lines);
                rescan = host.monotonic() + Self::RESCAN;
            }
            log(std::mem::take(&mut lines));
            if self.fds.is_empty() {
                report(self.seen(), false);
                pause(stopped, Self::RESCAN);
                continue;
            }
            let input = self.wait(1.0) && self.drain(&mut lines);
            if input {
                self.last_input = host.monotonic();
            }
            report(self.seen(), input);
            if input {
                pause(stopped, Self::SETTLE);
            }
        }
    }
}
