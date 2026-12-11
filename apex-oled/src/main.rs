use apex_oled::cli::{Fonts, SystemClock, World, main_with};
use apex_oled::client::socket_path;
use apex_oled::text::FONT_DIRS;
use std::io::{self, Read, Write};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use steelmc_hid::{Hidraw, SYSFS_HIDRAW};

/// What a command printed, or None when it can't run or takes longer than `limit`.
fn run(argv: &[&str], limit: Duration) -> Option<String> {
    let (program, rest) = argv.split_first()?;
    let mut child = Command::new(program)
        .args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let deadline = Instant::now() + limit;
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Some(String::from_utf8_lossy(&reader.join().ok()?).into_owned())
}

fn main() -> ExitCode {
    let stop = Arc::new(AtomicBool::new(false));
    let caught = Arc::clone(&stop);
    let mut world = World {
        hidraw: SYSFS_HIDRAW.into(),
        socket: socket_path(),
        open: Box::new(Hidraw::open),
        clock: Box::new(SystemClock::default()),
        interrupted: Box::new(move || stop.load(Ordering::Relaxed)),
        catch_signals: Box::new(move || {
            for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
                let _ = signal_hook::flag::register(signal, Arc::clone(&caught));
            }
        }),
        fonts: Fonts {
            dirs: FONT_DIRS.iter().map(Into::into).collect(),
            fontconfig: Box::new(|argv| run(argv, Duration::from_secs(15))),
            raqm_version: Box::new(steelmc_hid::freetype::Text::raqm_version),
        },
        input: Box::new(io::stdin().lock()),
        shell: Box::new(|command| run(&["/bin/sh", "-c", command], Duration::MAX).unwrap_or_default()),
    };
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    let status = main_with(std::env::args_os(), &mut world, &mut out, &mut err);
    let _ = out.flush();
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}
