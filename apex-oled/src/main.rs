use apex_oled::cli::{Fonts, SystemClock, World, main_with};
use apex_oled::client::socket_path;
use apex_oled::process::run;
use apex_oled::text::FONT_DIRS;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use steelmc_hid::{Hidraw, SYSFS_HIDRAW};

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
