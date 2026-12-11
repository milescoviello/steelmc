//! What every key-driven mode shares: holding its keys back from typing, the virtual keyboard, and the pause key.

use crate::Error;
use crate::codes::keycode;
use crate::effects::SharedInputs;
use crate::keys::sensor;
use crate::vdev::{SharedKeys, VirtualKeys};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use steelmc_common::py_repr;
use steelmc_hid::uinput::{EV_KEY, any_key_held, grab, key_bits};

pub type Depths = [(&'static str, f64)];

/// Keeps chosen keys from typing while every other key types as normal, by taking the keyboard's input devices and
/// passing the rest through the virtual keyboard. Letting go of it gives them back; so does this process ending for
/// any reason, so a crash can't leave the keyboard dead.
pub trait KeyGrab {
    /// Every key code the keyboard's input devices have.
    fn capabilities(&mut self) -> BTreeSet<u16>;
    /// Takes the keyboard, once no key is held. False if one stayed held or something else holds the keyboard.
    fn grab(&mut self, output: Option<SharedKeys>, paused: Arc<AtomicBool>) -> bool;
}

/// Something running beside the key loop: a command a rule started, or a macro playing.
pub trait Process {
    fn done(&mut self) -> bool;
    /// Waits for it to finish, for a macro that has to end before its keyboard goes.
    fn wait(&mut self) {}
}

/// A mode the key loop drives.
pub trait Holder {
    /// Every key it reads.
    fn keys(&self) -> &[&'static str];
    /// Whether to read every key next time instead of its own.
    fn wants_every_key(&self) -> bool {
        false
    }
    /// Makes the virtual keyboard and holds back its keys, once the keyboard is there.
    fn attach(&mut self, err: &mut dyn Write) -> Result<(), Error>;
    fn update(&mut self, depths: &Depths, dt: f64, err: &mut dyn Write) -> Result<(), Error>;
    /// Lets go of everything: nothing may stay pressed once the keyboard is gone.
    fn release(&mut self, err: &mut dyn Write) -> Result<(), Error>;
    /// Releases, then closes every device it made.
    fn close(&mut self, err: &mut dyn Write) -> Result<(), Error>;
    /// What it shows in a terminal.
    fn lines(&self, rate: f64) -> Vec<String>;
}

/// The holding part every mode has.
pub struct KeyHolder {
    pub want_grab: bool,
    pause_code: Option<u16>,
    pub keys: Vec<&'static str>,
    pub key_outputs: BTreeSet<u16>,
    pub virtual_keys: Option<SharedKeys>,
    grab: Option<Box<dyn KeyGrab>>,
    blocked: BTreeSet<u16>,
    warned: bool,
    /// Whether the mode is paused, shared with the key grab, whose pause key flips it.
    pub paused: Arc<AtomicBool>,
    pub inputs: SharedInputs,
    pub sleep: fn(Duration),
}

/// Keys in the keyboard's own channel order.
pub fn in_channel_order(names: impl IntoIterator<Item = &'static str>) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = names.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
    names.sort_by_key(|n| sensor(n).map_or(0, |s| s.channel));
    names
}

impl KeyHolder {
    pub fn new(
        grab: bool,
        pause_key: Option<&str>,
        inputs: SharedInputs,
        sleep: fn(Duration),
    ) -> Result<KeyHolder, Error> {
        Ok(KeyHolder {
            want_grab: grab,
            pause_code: pause_key.filter(|k| !k.is_empty()).map(keycode).transpose()?,
            keys: Vec::new(),
            key_outputs: BTreeSet::new(),
            virtual_keys: None,
            grab: None,
            blocked: BTreeSet::new(),
            warned: false,
            paused: Arc::new(AtomicBool::new(false)),
            inputs,
            sleep,
        })
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn holding(&self) -> bool {
        self.grab.is_some()
    }

    /// Pauses or resumes, as the pause key does: while paused, held-back keys type again and nothing is sent.
    pub fn set_paused(&mut self, paused: bool) {
        let was = self.paused.swap(paused, Ordering::Relaxed);
        if self.grab.is_some() && was && !paused {
            if let Some(keys) = &self.virtual_keys {
                release_held(keys, &self.blocked); // a key typed during the pause must not stay down
            }
        }
    }

    /// Holds back `held` and passes the rest through. Without access this still works; the keys also keep typing.
    pub fn attach(&mut self, held: &[&'static str], err: &mut dyn Write) -> Result<(), Error> {
        self.blocked = held.iter().filter_map(|k| sensor(k).and_then(|s| s.code)).collect();
        let mut taken = None;
        if self.want_grab {
            let opened = self.inputs.borrow_mut().key_grab(&self.blocked, self.pause_code);
            match opened {
                Ok(g) => taken = Some(g),
                Err(e) => self.warn(
                    err,
                    &format!(
                        "These keys will keep typing: no access to the keyboard's input devices ({e}). Run ./install.sh \
                         once."
                    ),
                ),
            }
        }
        let mut codes = self.key_outputs.clone();
        if let Some(g) = taken.as_mut() {
            codes.extend(g.capabilities());
        }
        if !codes.is_empty() && self.virtual_keys.is_none() {
            let keys = VirtualKeys::new(&mut *self.inputs.borrow_mut(), Some(&codes))?;
            self.virtual_keys = Some(Arc::new(Mutex::new(keys)));
            (self.sleep)(Duration::from_millis(200)); // let the desktop notice the new keyboard before anything goes to it
        }
        if let Some(mut g) = taken {
            if g.grab(self.virtual_keys.clone(), Arc::clone(&self.paused)) {
                self.grab = Some(g);
            } else {
                self.warn(
                    err,
                    "These keys will keep typing: a key stayed held down, or something else is holding the keyboard.",
                );
            }
        }
        Ok(())
    }

    fn warn(&mut self, err: &mut dyn Write, message: &str) {
        if !self.warned {
            let _ = writeln!(err, "{message}");
            self.warned = true;
        }
    }

    pub fn stop_holding(&mut self) {
        self.grab = None;
    }

    /// Sends a key on the virtual keyboard, if there is one.
    pub fn send(&self, code: u16, value: i32) {
        if let Some(keys) = &self.virtual_keys {
            lock(keys).send(code, value);
        }
    }

    /// Lets go of every key the virtual keyboard holds, then removes it.
    pub fn close_keys(&mut self) {
        self.virtual_keys = None;
    }

    /// The lines every mode ends its screen with.
    pub fn lines(&self) -> Vec<String> {
        let last = if self.paused() {
            "PAUSED: your keys type normally. Press Pause to resume."
        } else if self.holding() {
            "These keys won't type while this runs. Pause key pauses. Ctrl-C quits."
        } else {
            "Ctrl-C quits."
        };
        vec![String::new(), last.to_owned()]
    }
}

pub fn lock(keys: &SharedKeys) -> std::sync::MutexGuard<'_, VirtualKeys> {
    keys.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn release_held(keys: &SharedKeys, blocked: &BTreeSet<u16>) {
    let mut keys = lock(keys);
    let held: Vec<u16> = keys.down.intersection(blocked).copied().collect();
    for code in held {
        keys.send(code, 0);
    }
}

/// What a held-back keyboard does with one key event: the pause key flips pausing, held-back keys go nowhere unless
/// paused, and everything else types through the virtual keyboard.
pub fn pass_key(
    code: u16,
    value: i32,
    blocked: &BTreeSet<u16>,
    pause_code: Option<u16>,
    paused: &AtomicBool,
    output: Option<&SharedKeys>,
) {
    if Some(code) == pause_code {
        if value == 1 {
            let now_paused = !paused.load(Ordering::Relaxed);
            paused.store(now_paused, Ordering::Relaxed);
            if !now_paused {
                if let Some(keys) = output {
                    release_held(keys, blocked);
                }
            }
        }
        return;
    }
    if blocked.contains(&code) && !paused.load(Ordering::Relaxed) {
        return;
    }
    if let Some(keys) = output {
        lock(keys).send(code, value);
    }
}

/// struct input_event on 64-bit Linux: two longs of time, type, code, value.
const EVENT_SIZE: usize = 24;
/// The W key's Linux code: an input device with it types letters.
const W_CODE: u16 = 17;

/// An OS error the way Python words it: `[Errno 13] Permission denied: '/dev/input/event3'`.
fn os_error(e: &std::io::Error, path: Option<&std::path::Path>) -> String {
    let text = e.to_string();
    let text = text.split(" (os error").next().unwrap_or(&text).to_owned();
    let errno = e.raw_os_error().map_or_else(String::new, |n| format!("[Errno {n}] "));
    match path {
        Some(path) => format!("{errno}{text}: {}", py_repr(&path.to_string_lossy())),
        None => format!("{errno}{text}"),
    }
}

/// The keyboard's input devices that type letters, open to read without blocking.
pub fn open_key_devices() -> Result<Vec<File>, String> {
    let mut files = Vec::new();
    for node in crate::keyevents::physical_key_nodes() {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
            .open(&node)
            .map_err(|e| os_error(&e, Some(&node)))?;
        if key_bits(&file).map_err(|e| os_error(&e, None))?.contains(&W_CODE) {
            files.push(file);
        }
    }
    Ok(files)
}

/// Each key event (code, value) waiting on these devices, or an error once one is gone.
fn key_events(files: &mut [File], timeout: Duration) -> std::io::Result<Vec<(u16, i32)>> {
    let mut wanted: Vec<rustix::event::PollFd> =
        files.iter().map(|f| rustix::event::PollFd::new(f, rustix::event::PollFlags::IN)).collect();
    let timeout = rustix::event::Timespec { tv_sec: 0, tv_nsec: i64::from(timeout.subsec_nanos()) };
    rustix::event::poll(&mut wanted, Some(&timeout))?;
    let ready: Vec<bool> = wanted.iter().map(|w| !w.revents().is_empty()).collect();
    let mut events = Vec::new();
    for (file, ready) in files.iter_mut().zip(ready) {
        if !ready {
            continue;
        }
        let mut buf = [0u8; EVENT_SIZE * 64];
        let n = match file.read(&mut buf) {
            Ok(0) => return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        };
        for event in buf[..n].chunks_exact(EVENT_SIZE) {
            let kind = u16::from_ne_bytes([event[16], event[17]]);
            if kind == EV_KEY {
                let code = u16::from_ne_bytes([event[18], event[19]]);
                let value = i32::from_ne_bytes([event[20], event[21], event[22], event[23]]);
                events.push((code, value));
            }
        }
    }
    Ok(events)
}

/// The real key grab, on the keyboard's own input devices.
pub struct Swallow {
    files: Vec<File>,
    blocked: BTreeSet<u16>,
    pause_code: Option<u16>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Swallow {
    /// On the keyboard's own input devices that type letters.
    pub fn open(blocked: &BTreeSet<u16>, pause_code: Option<u16>) -> Result<Swallow, String> {
        Ok(Swallow::on(open_key_devices()?, blocked, pause_code))
    }

    /// On these input devices, open to read without blocking.
    pub fn on(files: Vec<File>, blocked: &BTreeSet<u16>, pause_code: Option<u16>) -> Swallow {
        Swallow { files, blocked: blocked.clone(), pause_code, stop: Arc::new(AtomicBool::new(false)), thread: None }
    }
}

impl KeyGrab for Swallow {
    fn capabilities(&mut self) -> BTreeSet<u16> {
        self.files.iter().filter_map(|f| key_bits(f).ok()).flatten().collect()
    }

    fn grab(&mut self, output: Option<SharedKeys>, paused: Arc<AtomicBool>) -> bool {
        // A key held across the grab would look stuck down to the desktop, so wait for every key to come up.
        let deadline = Instant::now() + Duration::from_secs(3);
        while self.files.iter().any(|f| any_key_held(f).unwrap_or(false)) {
            if Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if self.files.iter().any(|f| grab(f).is_err()) {
            return false; // something else is already holding it
        }
        let mut files = std::mem::take(&mut self.files);
        let (blocked, pause_code, stop) = (self.blocked.clone(), self.pause_code, Arc::clone(&self.stop));
        self.thread = Some(std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let Ok(events) = key_events(&mut files, Duration::from_millis(200)) else { break }; // unplugged
                for (code, value) in events {
                    pass_key(code, value, &blocked, pause_code, &paused, output.as_ref());
                }
            }
        })); // the files close as the thread ends, which also lets go of the keyboard
        true
    }
}

impl Drop for Swallow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// One recorded key event: code, down (1) or up (0), and the milliseconds since the one before.
pub type Recorded = (u16, i32, u64);

/// Listens to the keyboard without taking it over, until the Pause key: each key down or up, with the milliseconds
/// since the one before. `None` if asked to stop first.
pub fn record_macro(mut files: Vec<File>, stopped: &mut dyn FnMut() -> bool) -> Result<Option<Vec<Recorded>>, Error> {
    if files.is_empty() {
        return Err(Error::Apex("Couldn't find the keyboard's input devices.".to_owned()));
    }
    while files.iter().any(|f| any_key_held(f).unwrap_or(false)) {
        if stopped() {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let pause = keycode("PAUSE")?;
    let (mut events, mut last): (Vec<Recorded>, Option<Instant>) = (Vec::new(), None);
    while !stopped() {
        let got = key_events(&mut files, Duration::from_millis(200))
            .map_err(|e| Error::Disconnected(format!("Lost the keyboard: {e}")))?;
        for (code, value) in got {
            if value == 2 {
                continue;
            }
            if code == pause {
                return Ok(Some(events));
            }
            let now = Instant::now();
            events.push((code, value, last.map_or(0, |t| (now - t).as_millis() as u64)));
            last = Some(now);
        }
    }
    Ok(None)
}

/// A command started by a rule, run by the shell with nothing to read or print to.
pub struct Command(std::process::Child);

impl Command {
    pub fn start(command: &str) -> Option<Command> {
        std::process::Command::new("/bin/sh")
            .args(["-c", command])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()
            .map(Command)
    }
}

impl Process for Command {
    fn done(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }
}

/// A macro playing on its own thread, so it never holds up the key loop.
pub struct Playing(Option<JoinHandle<()>>);

impl Playing {
    pub fn start(keys: SharedKeys, events: Vec<crate::mapping::MacroEvent>) -> Playing {
        Playing(Some(std::thread::spawn(move || {
            crate::mapping::play_macro(&keys, &events, std::thread::sleep, &mut || false);
        })))
    }
}

impl Process for Playing {
    fn done(&mut self) -> bool {
        self.0.as_ref().is_none_or(JoinHandle::is_finished)
    }
    /// Up to ten seconds; a longer macro is left to finish on its own.
    fn wait(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some(thread) = self.0.take().filter(JoinHandle::is_finished) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::record_macro;
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;

    /// A stand-in input device: what's written to the second end reads as key events from the first.
    fn device() -> (File, UnixStream) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        (File::from(OwnedFd::from(ours)), theirs)
    }

    fn event(kind: u16, code: u16, value: i32) -> [u8; 24] {
        let mut bytes = [0u8; 24];
        bytes[16..18].copy_from_slice(&kind.to_ne_bytes());
        bytes[18..20].copy_from_slice(&code.to_ne_bytes());
        bytes[20..].copy_from_slice(&value.to_ne_bytes());
        bytes
    }

    #[test]
    fn records_until_pause() {
        let (file, mut keyboard) = device();
        for (kind, code, value) in [(1, 30, 1), (0, 0, 0), (1, 30, 2), (1, 30, 0), (1, 119, 1), (1, 31, 1)] {
            keyboard.write_all(&event(kind, code, value)).unwrap();
        }
        let events = record_macro(vec![file], &mut || false).unwrap().unwrap();
        assert_eq!(events.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(), [(30, 1), (30, 0)]);
        assert_eq!(events[0].2, 0);
    }

    #[test]
    fn stops_when_asked() {
        let (file, _keyboard) = device();
        assert_eq!(record_macro(vec![file], &mut || true).unwrap(), None);
        assert!(record_macro(Vec::new(), &mut || false).is_err());
    }
}
