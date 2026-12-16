use apex_oled::cli::{Fonts, SystemClock, World, main_with};
use apex_oled::client::socket_path;
use apex_oled::process::run;
use apex_oled::text::FONT_DIRS;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use steelmc_hid::{Hidraw, SYSFS_HIDRAW};

/// A program whose output is being read; done with, it's waited for.
struct Running(Child);

impl Read for Running {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.stdout.as_mut().map_or(Ok(0), |out| out.read(buffer))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        drop(self.0.stdout.take()); // so a program still writing stops instead of waiting on us
        let _ = self.0.wait();
    }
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
        piped: Box::new(|argv| {
            let (program, rest) = argv.split_first().expect("a program");
            let child = Command::new(program).args(rest).stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
            Ok(Box::new(Running(child)))
        }),
    };
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    let status = main_with(std::env::args_os(), &mut world, &mut out, &mut err);
    let _ = out.flush();
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}
