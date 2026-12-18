//! The daemon owns the keyboard, hands out access to it, runs long-lived commands as its own jobs, and brings the
//! right ones back at login. Any number of programs talk to it at once; each call gets its own answer.

use crate::config::{self, load_json, write_private};
use crate::remote::{ASK, FRAME, JOB, OFF, OPEN, QUIT, STATUS, WRITE};
use crate::{Error, commands};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};
use steelmc_common::{Json, py_bytes_repr};

/// What the daemon needs from the keyboard.
pub trait Device: Send {
    /// One command and whatever comes back first; empty when nothing did.
    fn exchange_once(&mut self, payload: &[u8]) -> Result<Vec<u8>, Error>;
    /// A command that gets no reply, once it passes its check.
    fn write_command(&mut self, payload: &[u8]) -> Result<(), Error>;
    /// Its node, firmware and product.
    fn identity(&self) -> (&str, &str, &str);
}

type Opener = Box<dyn Fn() -> Result<Box<dyn Device>, Error> + Send + Sync>;
type Spawner = Box<dyn Fn(&[String]) -> Vec<String> + Send + Sync>;

const STATUS_OK: u8 = 0;
const STATUS_LOST: u8 = 1;
const STATUS_NOT_FOUND: u8 = 2;
const STATUS_DENIED: u8 = 3;
const STATUS_ERROR: u8 = 4;
/// Readers asking for the same bank this close together share one read.
const READ_CACHE: Duration = Duration::from_millis(3);
/// A program that streams counts as streaming until this long after its last request.
const STREAM_FOR: Duration = Duration::from_secs(1);
/// How long a request waits for its frame before the keyboard counts as not answering.
const FRAME_WAIT: Duration = Duration::from_secs(1);
/// How often the frame reader looks at the settings again.
const SETTINGS_EVERY: Duration = Duration::from_secs(2);
/// Reads of one bank before the keyboard counts as not answering, as a program asking on its own tries.
const BANK_TRIES: usize = 10;
/// Most mistakes in a job show up straight away.
const JOB_SETTLE: Duration = Duration::from_millis(800);
const DEFAULT_LIGHTS: [&str; 2] = ["lights", "--keep"];

struct Job {
    child: Child,
    argv: Vec<String>,
    started: SystemTime,
    log: PathBuf,
}

struct Keyboard {
    device: Option<Box<dyn Device>>,
    cache: HashMap<Vec<u8>, (Instant, Vec<u8>)>,
}

/// The keys every streaming program reads, read once a frame for all of them.
#[derive(Default)]
struct Frames {
    seq: u64,
    banks: BTreeMap<u8, Vec<u8>>,
    failed: Option<Error>,
    /// When each request came, the rate it asked for, and its banks.
    asks: Vec<(Instant, f64, Vec<u8>)>,
    reading: bool,
}

pub struct Daemon {
    path: PathBuf,
    state_path: PathBuf,
    open: Opener,
    spawn: Spawner,
    keyboard: Mutex<Keyboard>,
    jobs: Mutex<BTreeMap<String, Job>>,
    done: (Mutex<bool>, Condvar),
    listening: AtomicBool,
    read_cache: Duration,
    frames: (Mutex<Frames>, Condvar),
}

fn read_text(path: &Path) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_owned()).unwrap_or_default()
}

impl Daemon {
    /// A daemon on `path` that opens the keyboard with `open`, starts jobs as `spawn(argv)`, and remembers which jobs
    /// to bring back in `state_path`.
    pub fn new(path: PathBuf, open: Opener, spawn: Spawner, state_path: PathBuf) -> Arc<Daemon> {
        Arc::new(Daemon {
            path,
            state_path,
            open,
            spawn,
            keyboard: Mutex::new(Keyboard { device: None, cache: HashMap::new() }),
            jobs: Mutex::new(BTreeMap::new()),
            done: (Mutex::new(false), Condvar::new()),
            listening: AtomicBool::new(false),
            read_cache: READ_CACHE,
            frames: (Mutex::new(Frames::default()), Condvar::new()),
        })
    }

    /// The same daemon with a different read cache, for tests that need to see it.
    pub fn with_read_cache(mut self: Arc<Daemon>, cache: Duration) -> Arc<Daemon> {
        Arc::get_mut(&mut self).expect("not shared yet").read_cache = cache;
        self
    }

    fn lock_keyboard(&self) -> std::sync::MutexGuard<'_, Keyboard> {
        self.keyboard.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_jobs(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Job>> {
        self.jobs.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn device<'a>(&self, keyboard: &'a mut Keyboard) -> Result<&'a mut Box<dyn Device>, Error> {
        if keyboard.device.is_none() {
            keyboard.device = Some((self.open)()?);
        }
        Ok(keyboard.device.as_mut().expect("just opened"))
    }

    fn lost(&self) {
        let mut keyboard = self.lock_keyboard();
        keyboard.device = None;
        keyboard.cache.clear();
    }

    fn ask(&self, payload: &[u8]) -> Result<Vec<u8>, Error> {
        if !payload.first().is_some_and(|&c| commands::is_read(c)) {
            let first = &payload[..payload.len().min(1)];
            return Err(Error::Apex(format!("refused to send {}: not a known read command", py_bytes_repr(first))));
        }
        let mut keyboard = self.lock_keyboard();
        let bank = payload[0] == 0xD7;
        if bank {
            if let Some((when, reply)) = keyboard.cache.get(payload) {
                if when.elapsed() < self.read_cache {
                    return Ok(reply.clone());
                }
            }
        }
        let reply = self.device(&mut keyboard)?.exchange_once(payload)?;
        if bank && crate::keyboard::valid_bank(&reply) {
            keyboard.cache.insert(payload.to_vec(), (Instant::now(), reply.clone()));
        }
        Ok(reply)
    }

    /// The first frame newer than `after` with these banks, read at up to `hz` together with every other program's.
    /// Request: rate (f32), the last frame seen (u64), then the banks. Answer: the frame's number (u64), then each bank's
    /// number, length and reply.
    fn frame(self: &Arc<Self>, data: &[u8]) -> Result<Vec<u8>, Error> {
        let bad = || Error::Apex("bad frame request".to_owned());
        let (rate, rest) = data.split_first_chunk::<4>().ok_or_else(bad)?;
        let (after, banks) = rest.split_first_chunk::<8>().ok_or_else(bad)?;
        let (hz, after) = (f64::from(f32::from_le_bytes(*rate)), u64::from_le_bytes(*after));
        if !(hz.is_finite() && hz > 0.0) || banks.is_empty() || !banks.iter().all(|b| (1..=5).contains(b)) {
            return Err(bad());
        }
        let (lock, ready) = &self.frames;
        let mut frames = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        frames.asks.push((Instant::now(), hz.min(1000.0), banks.to_vec()));
        if !frames.reading {
            frames.reading = true;
            let daemon = Arc::clone(self);
            std::thread::spawn(move || daemon.read_frames());
        }
        // A read that failed before this request came answers nothing: the keyboard may be back by the next one.
        let asked_at = frames.seq;
        let has = |f: &Frames| match f.failed {
            Some(_) => f.seq > asked_at,
            None => f.seq > after && banks.iter().all(|b| f.banks.contains_key(b)),
        };
        let (frames, waited) = ready
            .wait_timeout_while(frames, FRAME_WAIT, |f| !has(f))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if waited.timed_out() {
            return Err(Error::Disconnected("The keyboard stopped answering.".to_owned()));
        }
        if let Some(e) = &frames.failed {
            return Err(e.clone());
        }
        let mut reply = frames.seq.to_le_bytes().to_vec();
        for bank in banks {
            let read = &frames.banks[bank];
            reply.extend([*bank, u8::try_from(read.len()).unwrap_or(u8::MAX)]);
            reply.extend(&read[..read.len().min(255)]);
        }
        Ok(reply)
    }

    /// Reads every bank a program streams, once a frame, at the fastest rate any asks for, until none has asked for a
    /// while.
    fn read_frames(&self) {
        let (lock, ready) = &self.frames;
        let mut pace = crate::pace::Pace::default();
        let mut idle_rate = (Instant::now(), self.idle_rate());
        loop {
            let started = Instant::now();
            if started.duration_since(idle_rate.0) >= SETTINGS_EVERY {
                idle_rate = (started, self.idle_rate());
            }
            let (banks, hz) = {
                let mut frames = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                frames.asks.retain(|(when, _, _)| when.elapsed() < STREAM_FOR);
                if frames.asks.is_empty() || self.is_done() {
                    frames.reading = false;
                    return;
                }
                let banks: BTreeSet<u8> = frames.asks.iter().flat_map(|(_, _, b)| b.iter().copied()).collect();
                (banks, frames.asks.iter().map(|(_, hz, _)| *hz).fold(0.0, f64::max))
            };
            let read = self.read_banks(&banks);
            let hz = match &read {
                Ok(frame) => pace.next(frame, started, hz, idle_rate.1),
                Err(_) => hz,
            };
            let lost = matches!(read, Err(Error::Disconnected(_)));
            {
                let mut frames = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                frames.seq += 1;
                (frames.banks, frames.failed) = match read {
                    Ok(banks) => (banks, None),
                    Err(e) => (BTreeMap::new(), Some(e)),
                };
                ready.notify_all();
            }
            if lost {
                self.lost();
            }
            let period = Duration::from_secs_f64(1.0 / hz);
            std::thread::sleep(period.saturating_sub(started.elapsed()));
        }
    }

    /// Whether reading slows down while every key is at rest, as `apex-analog idle-rate` sets it.
    fn idle_rate(&self) -> bool {
        self.state().get("idle_rate").and_then(Value::as_bool).unwrap_or(false)
    }

    fn read_banks(&self, banks: &BTreeSet<u8>) -> Result<BTreeMap<u8, Vec<u8>>, Error> {
        let mut keyboard = self.lock_keyboard();
        let device = self.device(&mut keyboard)?;
        let mut out = BTreeMap::new();
        for &bank in banks {
            let mut reply = None;
            for _ in 0..BANK_TRIES {
                let read = device.exchange_once(&[0xD7, bank])?;
                if crate::keyboard::valid_bank(&read) {
                    reply = Some(read);
                    break;
                }
            }
            let reply = reply.ok_or_else(|| Error::Disconnected("The keyboard stopped answering.".to_owned()))?;
            out.insert(bank, reply);
        }
        Ok(out)
    }

    fn write(&self, payload: &[u8]) -> Result<Vec<u8>, Error> {
        let mut keyboard = self.lock_keyboard();
        keyboard.cache.clear();
        self.device(&mut keyboard)?.write_command(payload)?;
        Ok(Vec::new())
    }

    fn state(&self) -> serde_json::Map<String, Value> {
        match load_json(&self.state_path) {
            Ok(Value::Object(map)) => map,
            _ => serde_json::Map::new(),
        }
    }

    fn remember(&self, key: &str, value: Value) {
        let mut state = self.state();
        state.insert(key.to_owned(), value);
        let _ = write_private(&self.state_path, &config::to_json(&Value::Object(state)));
    }

    /// Starts `argv` as the job in `slot`, replacing whatever ran there. Says whether it's still running (or finished
    /// cleanly) after a moment, and what it printed.
    pub fn start_job(&self, slot: &str, argv: &[String], cwd: Option<&str>) -> Json {
        let mut jobs = self.lock_jobs();
        stop(jobs.remove(slot));
        let log = config::runtime_dir().join(format!("apex-analog-{slot}.log"));
        let started = std::fs::File::create(&log).and_then(|out| {
            let command = (self.spawn)(argv);
            let mut cmd = Command::new(&command[0]);
            cmd.args(&command[1..])
                .stdin(Stdio::null())
                .stdout(out.try_clone()?)
                .stderr(out)
                .env("APEX_ANALOG_JOB", "1")
                .process_group(0);
            if let Some(dir) = cwd.filter(|d| Path::new(d).is_dir()) {
                cmd.current_dir(dir);
            }
            cmd.spawn()
        });
        let mut child = match started {
            Ok(child) => child,
            Err(e) => return Json::obj([("ok", Json::Bool(false)), ("log", Json::Str(format!("apex-analog: {e}")))]),
        };
        let deadline = Instant::now() + JOB_SETTLE;
        let mut exited = None;
        while Instant::now() < deadline {
            if let Ok(Some(status)) = child.try_wait() {
                exited = Some(status);
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let ok = exited.is_none_or(|status| status.success());
        match slot {
            "lights" if ok => self.remember("lights", serde_json::json!(argv)),
            "recording" => self.remember("recording", Value::Bool(true)),
            "shortcuts" if ok => self.remember("shortcuts", Value::Bool(true)),
            _ => {}
        }
        jobs.insert(slot.to_owned(), Job { child, argv: argv.to_vec(), started: SystemTime::now(), log: log.clone() });
        Json::obj([("ok", Json::Bool(ok)), ("log", Json::Str(read_text(&log)))])
    }

    /// Turns off the job in `slot` and forgets to bring it back. Says whether there was one.
    pub fn turn_off(&self, slot: &str) -> bool {
        let found = stop(self.lock_jobs().remove(slot));
        match slot {
            "lights" => self.remember("lights", Value::Null),
            "recording" => self.remember("recording", Value::Bool(false)),
            "shortcuts" => self.remember("shortcuts", Value::Bool(false)),
            _ => {}
        }
        found
    }

    /// What's running, and whether the keyboard is open.
    pub fn status(&self) -> Json {
        let mut jobs = self.lock_jobs();
        let jobs: Vec<(String, Json)> = jobs
            .iter_mut()
            .map(|(slot, job)| {
                let running = matches!(job.child.try_wait(), Ok(None));
                let seconds = job.started.elapsed().map_or(0, |d| d.as_secs());
                let log = if running {
                    String::new()
                } else {
                    let text = read_text(&job.log);
                    text.chars().rev().take(200).collect::<Vec<_>>().into_iter().rev().collect()
                };
                let fields = [
                    ("label", Json::Str(job.argv.join(" "))),
                    ("running", Json::Bool(running)),
                    ("seconds", Json::Int(i64::try_from(seconds).unwrap_or(i64::MAX))),
                    ("log", Json::Str(log)),
                ];
                (slot.clone(), Json::obj(fields))
            })
            .collect();
        let keyboard = self.lock_keyboard();
        let firmware = keyboard.device.as_ref().map(|d| Json::from(d.identity().1));
        Json::obj([
            ("pid", Json::Int(i64::from(std::process::id()))),
            ("keyboard", Json::Bool(keyboard.device.is_some())),
            ("firmware", firmware.unwrap_or(Json::Null)),
            ("jobs", Json::Obj(jobs)),
        ])
    }

    fn handle(self: &Arc<Self>, op: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        let json = |value: Json| Ok(value.dumps().into_bytes());
        match op {
            ASK => self.ask(data),
            FRAME => self.frame(data),
            WRITE => self.write(data),
            OPEN => {
                let mut keyboard = self.lock_keyboard();
                let (node, firmware, product) = self.device(&mut keyboard)?.identity();
                json(Json::obj([("node", node.into()), ("firmware", firmware.into()), ("product", product.into())]))
            }
            JOB => {
                let request: Value = serde_json::from_slice(data).map_err(|e| Error::Apex(format!("bad job: {e}")))?;
                let slot = request["slot"].as_str().ok_or_else(|| Error::Apex("a job needs a slot".to_owned()))?;
                let argv: Vec<String> = request["argv"]
                    .as_array()
                    .ok_or_else(|| Error::Apex("a job needs its argv".to_owned()))?
                    .iter()
                    .filter_map(|a| a.as_str().map(str::to_owned))
                    .collect();
                json(self.start_job(slot, &argv, request["cwd"].as_str()))
            }
            OFF => json(Json::obj([("found", Json::Bool(self.turn_off(&String::from_utf8_lossy(data))))])),
            STATUS => json(self.status()),
            QUIT => {
                self.finish();
                Ok(b"{}".to_vec())
            }
            _ => Err(Error::Apex(format!("unknown request {op}"))),
        }
    }

    fn serve(self: &Arc<Daemon>, mut connection: UnixStream) {
        loop {
            let mut head = [0; 5];
            if connection.read_exact(&mut head).is_err() {
                return;
            }
            let mut data = vec![0; u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize];
            if connection.read_exact(&mut data).is_err() {
                return;
            }
            let (status, reply) = match self.handle(head[0], &data) {
                Ok(reply) => (STATUS_OK, reply),
                Err(Error::Disconnected(m)) => {
                    self.lost();
                    (STATUS_LOST, m.into_bytes())
                }
                Err(Error::NotFound(m)) => (STATUS_NOT_FOUND, m.into_bytes()),
                Err(Error::AccessDenied(m)) => (STATUS_DENIED, m.into_bytes()),
                Err(Error::Apex(m) | Error::Invalid(m)) => (STATUS_ERROR, m.into_bytes()),
                Err(Error::Closed) => (STATUS_ERROR, Vec::new()),
            };
            let mut frame = vec![status];
            frame.extend(u32::try_from(reply.len()).expect("replies are small").to_le_bytes());
            frame.extend(reply);
            if connection.write_all(&frame).is_err() {
                return;
            }
        }
    }

    /// Starts serving, unless a daemon already answers on the socket: then it returns false.
    pub fn listen(self: &Arc<Daemon>) -> std::io::Result<bool> {
        if self.path.exists() {
            if UnixStream::connect(&self.path).is_ok() {
                return Ok(false);
            }
            std::fs::remove_file(&self.path)?;
        }
        let listener = UnixListener::bind(&self.path)?;
        std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))?;
        self.listening.store(true, Ordering::SeqCst);
        let daemon = Arc::clone(self);
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                if daemon.is_done() {
                    return;
                }
                let Ok(connection) = connection else { continue };
                let daemon = Arc::clone(&daemon);
                std::thread::spawn(move || daemon.serve(connection));
            }
        });
        Ok(true)
    }

    /// Brings back the lights, the recording and the shortcuts, as they were last left.
    pub fn start_saved_jobs(&self) {
        let state = self.state();
        let lights: Option<Vec<String>> = match state.get("lights") {
            None => Some(DEFAULT_LIGHTS.iter().map(|&a| a.to_owned()).collect()),
            Some(Value::Array(argv)) if !argv.is_empty() => {
                Some(argv.iter().filter_map(|a| a.as_str().map(str::to_owned)).collect())
            }
            Some(_) => None,
        };
        if let Some(lights) = lights {
            self.start_job("lights", &lights, None);
        }
        if state.get("recording").is_none_or(|v| v.as_bool().unwrap_or(false)) {
            self.start_job("recording", &["record".to_owned()], None);
        }
        let shortcuts = self.state_path.with_file_name("shortcuts.json");
        let have_shortcuts = load_json(&shortcuts).is_ok_and(|v| v.as_object().is_some_and(|m| !m.is_empty()));
        if state.get("shortcuts").is_none_or(|v| v.as_bool().unwrap_or(false)) && have_shortcuts {
            self.start_job("shortcuts", &["shortcuts".to_owned()], None);
        }
    }

    fn is_done(&self) -> bool {
        *self.done.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn finish(&self) {
        *self.done.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.done.1.notify_all();
    }

    /// Waits until a client asks the daemon to quit.
    pub fn wait(&self) {
        let mut done = self.done.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while !*done {
            done = self.done.1.wait(done).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// Stops every job, closes the socket and lets go of the keyboard.
    pub fn shutdown(&self) {
        self.finish();
        let mut jobs = self.lock_jobs();
        while let Some((_, job)) = jobs.pop_first() {
            stop(Some(job));
        }
        drop(jobs);
        if self.listening.swap(false, Ordering::SeqCst) {
            let _ = UnixStream::connect(&self.path); // wakes the accepting thread so it sees it's done
            let _ = std::fs::remove_file(&self.path);
        }
        self.lost();
    }
}

/// Ends a job: politely first, then for good after three seconds. Says whether there was one.
fn stop(job: Option<Job>) -> bool {
    let Some(mut job) = job else { return false };
    if matches!(job.child.try_wait(), Ok(None)) {
        if let Some(pid) = rustix::process::Pid::from_raw(i32::try_from(job.child.id()).unwrap_or(0)) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while matches!(job.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if matches!(job.child.try_wait(), Ok(None)) {
            let _ = job.child.kill();
        }
        let _ = job.child.wait();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{Daemon, Device};
    use crate::Error;
    use crate::Link;
    use crate::remote::{ASK, FRAME, JOB, OFF, OPEN, QUIT, Remote, STATUS, WRITE};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// Answers banks with their number and everything else with its command byte; logs what it's asked.
    #[derive(Default)]
    struct Log {
        asked: Vec<Vec<u8>>,
        written: Vec<Vec<u8>>,
        opened: usize,
        fail: Option<Error>,
    }

    struct Fake(Arc<Mutex<Log>>);

    impl Device for Fake {
        fn exchange_once(&mut self, payload: &[u8]) -> Result<Vec<u8>, Error> {
            let mut log = self.0.lock().unwrap();
            if let Some(e) = log.fail.clone() {
                return Err(e);
            }
            log.asked.push(payload.to_vec());
            Ok(if payload[0] == 0xD7 {
                (0..28).flat_map(|_| (850 + u16::from(payload[1])).to_le_bytes()).collect()
            } else {
                let mut reply = vec![payload[0]];
                reply.resize(64, 0);
                reply
            })
        }
        fn write_command(&mut self, payload: &[u8]) -> Result<(), Error> {
            self.0.lock().unwrap().written.push(payload.to_vec());
            Ok(())
        }
        fn identity(&self) -> (&str, &str, &str) {
            ("/dev/fake", "0416", "1640")
        }
    }

    struct Setup {
        daemon: Arc<Daemon>,
        log: Arc<Mutex<Log>>,
        folder: PathBuf,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            self.daemon.shutdown();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn setup(name: &str, cache: Duration, missing: bool) -> Setup {
        let folder = std::env::temp_dir().join(format!("apex-analog-daemon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let log = Arc::new(Mutex::new(Log::default()));
        let shared = Arc::clone(&log);
        let open = Box::new(move || {
            if missing {
                return Err(Error::NotFound("No keyboard".to_owned()));
            }
            shared.lock().unwrap().opened += 1;
            Ok(Box::new(Fake(Arc::clone(&shared))) as Box<dyn Device>)
        });
        let spawn = Box::new(|argv: &[String]| {
            let mut command = vec!["sh".to_owned(), "-c".to_owned(), "echo started $0; sleep 30".to_owned()];
            command.push(argv.join(" "));
            command
        });
        let daemon = Daemon::new(folder.join("s"), open, spawn, folder.join("state.json")).with_read_cache(cache);
        assert!(daemon.listen().unwrap());
        Setup { daemon, log, folder }
    }

    fn client(setup: &Setup) -> Remote {
        Remote::connect(&setup.folder.join("s")).unwrap()
    }

    #[test]
    fn each_program_gets_its_own_answer() {
        let s = setup("answers", Duration::from_millis(3), false);
        let (mut a, mut b) = (client(&s), client(&s));
        let bank = |n: u16| (0..28).flat_map(|_| (850 + n).to_le_bytes()).collect::<Vec<u8>>();
        assert_eq!(a.call(ASK, &[0xD7, 1]).unwrap(), bank(1));
        assert_eq!(b.call(ASK, &[0xD7, 2]).unwrap(), bank(2));
        assert_eq!(a.call(OPEN, &[]).unwrap(), br#"{"node": "/dev/fake", "firmware": "0416", "product": "1640"}"#);
    }

    #[test]
    fn close_together_reads_share_one_real_read_and_writes_clear_them() {
        let s = setup("cache", Duration::from_secs(5), false);
        let mut c = client(&s);
        for _ in 0..5 {
            c.call(ASK, &[0xD7, 3]).unwrap();
        }
        assert_eq!(s.log.lock().unwrap().asked.len(), 1);
        c.call(ASK, &[0xDA, 1]).unwrap();
        c.call(ASK, &[0xDA, 1]).unwrap();
        assert_eq!(s.log.lock().unwrap().asked.len(), 3);
        c.call(WRITE, &[0x3B]).unwrap();
        c.call(ASK, &[0xD7, 3]).unwrap();
        assert_eq!(s.log.lock().unwrap().asked.len(), 4);
        assert_eq!(s.log.lock().unwrap().written, [vec![0x3B]]);
    }

    #[test]
    fn unknown_reads_are_refused() {
        let s = setup("refuse", Duration::from_millis(3), false);
        let mut c = client(&s);
        for command in [0x01, 0x81, 0x7F, 0x3B] {
            let Err(Error::Apex(message)) = c.call(ASK, &[command]) else { panic!("{command:#04x} went through") };
            assert!(message.starts_with("refused to send b'"), "{message}");
        }
        assert_eq!(s.log.lock().unwrap().asked, Vec::<Vec<u8>>::new());
    }

    #[test]
    fn a_lost_keyboard_comes_back() {
        let s = setup("lost", Duration::from_millis(3), false);
        let mut c = client(&s);
        c.call(OPEN, &[]).unwrap();
        s.log.lock().unwrap().fail = Some(Error::Disconnected("unplugged".to_owned()));
        assert_eq!(c.call(ASK, &[0xDA]), Err(Error::Disconnected("unplugged".to_owned())));
        s.log.lock().unwrap().fail = None;
        assert_ne!(c.call(ASK, &[0xDA]).unwrap(), Vec::<u8>::new());
        assert_eq!(s.log.lock().unwrap().opened, 2);
    }

    #[test]
    fn streaming_programs_share_each_read() {
        let s = setup("frames", Duration::from_millis(3), false);
        let (mut a, mut b) = (client(&s), client(&s));
        let bank = |n: u16| (0..28).flat_map(|_| (850 + n).to_le_bytes()).collect::<Vec<u8>>();
        assert_eq!(a.frame(&[1, 2], 5.0).unwrap().unwrap(), [bank(1), bank(2)]);
        assert_eq!(b.frame(&[2], 5.0).unwrap().unwrap(), [bank(2)], "the frame a just got");
        assert_eq!(s.log.lock().unwrap().asked.len(), 2);
        assert_eq!(a.frame(&[1, 2], 5.0).unwrap().unwrap(), [bank(1), bank(2)], "a newer frame");
        assert_eq!(s.log.lock().unwrap().asked.len(), 4, "each bank read once a frame, not once per program");
        assert_eq!(a.call(FRAME, &[1, 2, 3]), Err(Error::Apex("bad frame request".to_owned())));
        assert_eq!(a.call(FRAME, &[[0; 4], [0; 4], [0; 4]].concat()), Err(Error::Apex("bad frame request".to_owned())));
    }

    #[test]
    fn a_lost_keyboard_reaches_streaming_programs() {
        let s = setup("frames-lost", Duration::from_millis(3), false);
        let mut c = client(&s);
        s.log.lock().unwrap().fail = Some(Error::Disconnected("unplugged".to_owned()));
        assert_eq!(c.frame(&[1], 50.0), Err(Error::Disconnected("unplugged".to_owned())));
        s.log.lock().unwrap().fail = None;
        assert!(c.frame(&[1], 50.0).unwrap().is_some());
    }

    #[test]
    fn a_missing_keyboard_is_reported() {
        let s = setup("missing", Duration::from_millis(3), true);
        assert_eq!(client(&s).call(OPEN, &[]), Err(Error::NotFound("No keyboard".to_owned())));
    }

    #[test]
    fn jobs_replace_each_other_and_are_remembered() {
        let s = setup("jobs", Duration::from_millis(3), false);
        let mut c = client(&s);
        let job = |c: &mut Remote, argv: &str| {
            let request = format!(r#"{{"slot": "lights", "label": "lights", "argv": {argv}}}"#);
            serde_json::from_slice::<serde_json::Value>(&c.call(JOB, request.as_bytes()).unwrap()).unwrap()
        };
        assert_eq!(job(&mut c, r#"["lights", "--keep"]"#)["ok"], true);
        let reply = job(&mut c, r#"["lights", "--effect", "ripple"]"#);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["log"], "started lights --effect ripple");
        let state: serde_json::Value =
            serde_json::from_slice(&std::fs::read(s.folder.join("state.json")).unwrap()).unwrap();
        assert_eq!(state["lights"], serde_json::json!(["lights", "--effect", "ripple"]));
        let status: serde_json::Value = serde_json::from_slice(&c.call(STATUS, &[]).unwrap()).unwrap();
        assert_eq!(status["jobs"]["lights"]["label"], "lights --effect ripple");
        assert_eq!(status["jobs"]["lights"]["running"], true);
        assert_eq!(c.call(OFF, b"lights").unwrap(), br#"{"found": true}"#);
        assert_eq!(c.call(OFF, b"lights").unwrap(), br#"{"found": false}"#);
        let state: serde_json::Value =
            serde_json::from_slice(&std::fs::read(s.folder.join("state.json")).unwrap()).unwrap();
        assert_eq!(state["lights"], serde_json::Value::Null);
        assert_eq!(c.call(QUIT, &[]).unwrap(), b"{}");
        s.daemon.wait();
    }

    #[test]
    fn saved_jobs_come_back() {
        let s = setup("saved", Duration::from_millis(3), false);
        s.daemon.start_saved_jobs();
        let status: serde_json::Value = serde_json::from_slice(&client(&s).call(STATUS, &[]).unwrap()).unwrap();
        let jobs: Vec<&String> = status["jobs"].as_object().unwrap().keys().collect();
        assert_eq!(jobs, ["lights", "recording"]);
        assert_eq!(status["jobs"]["lights"]["label"], "lights --keep");
    }

    #[test]
    fn a_second_daemon_stands_down() {
        let s = setup("second", Duration::from_millis(3), false);
        let other = Daemon::new(
            s.folder.join("s"),
            Box::new(|| Err(Error::NotFound(String::new()))),
            Box::new(<[String]>::to_vec),
            s.folder.join("other.json"),
        );
        assert!(!other.listen().unwrap());
    }
}
