use apex_analog::cli::{Context, main_with};
use apex_analog::config::Paths;
use apex_analog::inputs::System;
use apex_analog::remote::Remote;
use apex_analog::{Keyboard, in_job};
use std::io;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Connects to the daemon, starting it first when asked to and it isn't running.
fn daemon(paths: &Paths, start: bool) -> Option<Remote> {
    if let Ok(remote) = Remote::connect(&paths.socket()) {
        return Some(remote);
    }
    if !start {
        return None;
    }
    let program = std::env::current_exe().ok()?;
    Command::new(program)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(remote) = Remote::connect(&paths.socket()) {
            return Some(remote);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

use std::os::unix::process::CommandExt;

/// The keyboard's own input devices that type letters.
fn key_nodes_readable() -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/class/input") else { return true };
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_owned()).unwrap_or_default();
    entries
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .filter(|e| {
            read(e.path().join("device/id/vendor")) == "1038"
                && ["1640", "1610", "1614"].contains(&read(e.path().join("device/id/product")).as_str())
        })
        .all(|e| std::fs::File::open(std::path::Path::new("/dev/input").join(e.file_name())).is_ok())
}

/// Where a command is found on PATH, as a shell would find it.
fn on_path(name: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// stdin that gives up once the program is asked to stop, so a command waiting on input can still clean up.
struct Stdin {
    stop: Arc<AtomicBool>,
}

impl io::Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let fd = rustix::stdio::stdin();
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            let mut wanted = [rustix::event::PollFd::new(&fd, rustix::event::PollFlags::IN)];
            let timeout = rustix::event::Timespec { tv_sec: 0, tv_nsec: 200_000_000 };
            if rustix::event::poll(&mut wanted, Some(&timeout)).unwrap_or(0) > 0 {
                return rustix::io::read(fd, buf).map_err(io::Error::from);
            }
        }
    }
}

/// Seconds on the same clock Python's time.monotonic reads.
fn monotonic() -> f64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

/// Stop on Ctrl-C and SIGTERM, and, in a job, when the daemon that started it goes away.
fn stop_flag() -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        let _ = signal_hook::flag::register(signal, Arc::clone(&stop));
    }
    if in_job() {
        let (watched, parent) = (Arc::clone(&stop), rustix::process::getppid());
        std::thread::spawn(move || {
            while rustix::process::getppid() == parent {
                std::thread::sleep(Duration::from_secs(2));
            }
            watched.store(true, Ordering::Relaxed);
        });
    }
    stop
}

fn main() -> ExitCode {
    let paths = Paths::from_env();
    let stop = stop_flag();
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    let mut input = io::BufReader::new(Stdin { stop: Arc::clone(&stop) });
    let terminal = rustix::termios::isatty(rustix::stdio::stdin()) && rustix::termios::isatty(rustix::stdio::stdout());
    let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let program = on_path("apex-analog")
        .or_else(|| std::env::current_exe().ok())
        .map_or_else(|| "apex-analog".to_owned(), |p| p.to_string_lossy().into_owned());
    let uinput = std::fs::OpenOptions::new().write(true).open("/dev/uinput").is_ok();
    let daemon_paths = paths.clone();
    let interrupt = Arc::clone(&stop);
    let mut ctx = Context {
        out: &mut out,
        err: &mut err,
        input: &mut input,
        paths,
        open: Box::new(Keyboard::open),
        daemon: Box::new(move |start| daemon(&daemon_paths, start && !in_job())),
        uinput,
        key_nodes: key_nodes_readable(),
        program,
        cwd,
        terminal,
        sleep: std::thread::sleep,
        clock: Box::new(monotonic),
        stopped: Box::new(move || stop.load(Ordering::Relaxed)),
        interrupted: Box::new(move || interrupt.load(Ordering::Relaxed)),
        inputs: std::rc::Rc::new(std::cell::RefCell::new(System)),
    };
    let status = main_with(std::env::args_os(), &mut ctx);
    let _ = ctx.out.flush();
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}
