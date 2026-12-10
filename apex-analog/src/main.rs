use apex_analog::cli::{Context, main_with};
use apex_analog::config::Paths;
use apex_analog::remote::Remote;
use apex_analog::{Keyboard, in_job};
use std::io;
use std::process::{Command, ExitCode, Stdio};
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

fn main() -> ExitCode {
    let paths = Paths::from_env();
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    let mut input = io::stdin().lock();
    let program = on_path("apex-analog")
        .or_else(|| std::env::current_exe().ok())
        .map_or_else(|| "apex-analog".to_owned(), |p| p.to_string_lossy().into_owned());
    let uinput = std::fs::OpenOptions::new().write(true).open("/dev/uinput").is_ok();
    let daemon_paths = paths.clone();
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
        sleep: std::thread::sleep,
    };
    let status = main_with(std::env::args_os(), &mut ctx);
    let _ = ctx.out.flush();
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}
