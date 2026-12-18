//! The `apex-oled` command line.

mod text;
mod video;

use crate::client;
use crate::panel::{Display, FB_LEN, NoPanel};
use crate::picture::Picture;
use clap::{Parser, Subcommand};
use std::ffi::OsString;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use steelmc_common::{Json, base64, float_repr};
use steelmc_hid::{OpenError, Transport};
pub use text::Fonts;

/// The options every command takes, before or after its name.
#[derive(Debug, clap::Args)]
pub(crate) struct Common {
    /// hidraw node to use (default: autodetect)
    #[arg(long, global = true)]
    pub(crate) device: Option<PathBuf>,
    /// white background
    #[arg(long, global = true)]
    pub(crate) invert: bool,
    /// font size (needs Pillow truetype)
    #[arg(long, global = true, default_value_t = 13)]
    pub(crate) size: i64,
    #[arg(long, global = true, default_value = "left", value_parser = ["left", "center", "right"])]
    pub(crate) align: String,
    #[arg(long, global = true, default_value_t = 3, value_name = "N")]
    pub(crate) lines_per_frame: i64,
    /// how long a frame holds the screen when the daemon is running (default 5)
    #[arg(long, global = true, default_value_t = 5.0, value_name = "SECS")]
    pub(crate) notify: f64,
    /// write straight to the panel, bypassing the daemon (they will fight over it)
    #[arg(long, global = true)]
    pub(crate) direct: bool,
}

#[derive(Debug, Parser)]
#[command(name = "apex-oled", about = "Drive the OLED on a SteelSeries Apex Pro Gen 3.")]
struct Args {
    #[command(flatten)]
    common: Common,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// show one or more lines
    Text {
        #[arg(required = true)]
        lines: Vec<String>,
    },
    /// show an image file (dithered)
    Image { file: PathBuf },
    /// blank the screen
    Clear,
    /// stream stdin to the screen
    Pipe {
        #[arg(long, default_value = "lines", value_parser = ["lines", "frames"])]
        mode: String,
    },
    /// scroll long text
    Marquee {
        text: String,
        #[arg(long, default_value_t = 0.03)]
        delay: f64,
        #[arg(long, default_value_t = 2, allow_negative_numbers = true)]
        step: i64,
        #[arg(long)]
        once: bool,
    },
    /// repeatedly run a command and show its output
    Watch {
        command: String,
        #[arg(long, default_value_t = 2.0)]
        interval: f64,
    },
    /// switch which view the daemon shows
    Mode {
        /// idle | lyrics | qwen | game | auto
        name: Option<String>,
        /// step to the next mode
        #[arg(long)]
        cycle: bool,
    },
    /// toggle the panel off/on
    Blank,
    /// turn a video into packed frames for play and the daemon's video view (needs ffmpeg)
    Video2fb {
        input: OsString,
        output: PathBuf,
        #[arg(long, default_value_t = 30.0)]
        fps: f64,
        #[arg(long, value_enum, default_value_t = video::Fit::Height)]
        fit: video::Fit,
        /// grey level above which a pixel is lit (0-255; with --invert, at or below)
        #[arg(long, default_value_t = 110)]
        threshold: i64,
    },
    /// have the daemon let go of the panel for SECS seconds, for a program that draws on it itself
    Release {
        #[arg(default_value_t = 30.0)]
        secs: f64,
    },
    /// give the panel back to the daemon
    Resume,
    /// play packed 640-byte frames (see video2fb)
    Play {
        file: OsString,
        #[arg(long, default_value_t = 30.0)]
        fps: f64,
        #[arg(long = "loop")]
        repeat: bool,
    },
    /// report device and capabilities
    Info,
}

/// Time, which tests replace with their own.
pub trait Clock {
    /// Seconds on a clock that only goes forward.
    fn now(&mut self) -> f64;
    fn sleep(&mut self, seconds: f64);
}

/// The system's monotonic clock.
pub struct SystemClock(std::time::Instant);

impl Default for SystemClock {
    fn default() -> SystemClock {
        SystemClock(std::time::Instant::now())
    }
}

impl Clock for SystemClock {
    fn now(&mut self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
    fn sleep(&mut self, seconds: f64) {
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
    }
}

/// Opens a hidraw node.
pub type Opener<'a, T> = Box<dyn FnMut(&Path) -> Result<T, OpenError> + 'a>;

/// What the commands reach outside themselves: the panel, the daemon, the clock, and Ctrl-C.
pub struct World<'a, T: Transport> {
    /// The hidraw class folder, normally /sys/class/hidraw.
    pub hidraw: PathBuf,
    /// The daemon's socket.
    pub socket: PathBuf,
    pub open: Opener<'a, T>,
    pub clock: Box<dyn Clock + 'a>,
    /// Whether Ctrl-C or SIGTERM came.
    pub interrupted: Box<dyn Fn() -> bool + 'a>,
    /// Catches Ctrl-C and SIGTERM from here on, for the commands that run until they come.
    pub catch_signals: Box<dyn FnMut() + 'a>,
    /// Fonts, and fontconfig, for drawing text.
    pub fonts: Fonts<'a>,
    /// What `pipe` reads.
    pub input: Box<dyn BufRead + 'a>,
    /// Runs a shell command for `watch` and returns what it printed.
    pub shell: Box<dyn FnMut(&str) -> String + 'a>,
    /// Starts a program for `video2fb` and reads what it prints; dropping the reader waits for it.
    pub piped: Box<Piped<'a>>,
}

/// Starts a program, and gives what it prints to read.
pub type Piped<'a> = dyn FnMut(&[OsString]) -> std::io::Result<Box<dyn Read + 'a>> + 'a;

/// Why a command stopped: the message the tool exits with.
pub(crate) struct Fail(pub(crate) String);

impl From<NoPanel> for Fail {
    fn from(e: NoPanel) -> Fail {
        Fail(format!("apex-oled: {e}"))
    }
}

pub(crate) fn lost(e: &std::io::Error) -> Fail {
    Fail(format!("apex-oled: lost the keyboard, was it unplugged? ({e})"))
}

/// Where frames go: through apex-oledd when it's running, as an expiring top-priority notification (it owns the
/// panel and redraws every tick), or else straight to the panel.
pub(crate) struct Sink<T: Transport> {
    pub(crate) panel: Option<Display<T>>,
}

impl<T: Transport> Sink<T> {
    fn new(common: &Common, world: &mut World<'_, T>) -> Result<Sink<T>, Fail> {
        let through_daemon = !common.direct && ask(world, &[("cmd", "status".into())]).is_some();
        if through_daemon {
            return Ok(Sink { panel: None });
        }
        let device = common.device.as_deref();
        Ok(Sink { panel: Some(Display::open(device, &world.hidraw, &mut world.open)?) })
    }

    /// Shows a picture; through the daemon, it holds the screen for `secs`.
    pub(crate) fn show(
        &mut self,
        picture: &Picture,
        secs: f64,
        common: &Common,
        world: &mut World<'_, T>,
    ) -> Result<(), Fail> {
        if let Some(panel) = &mut self.panel {
            let picture = if common.invert { picture.inverted() } else { picture.clone() };
            return panel.send(&picture.frame()).map_err(|e| lost(&e));
        }
        let message = [
            ("cmd", "notify".into()),
            ("secs", Json::Float(if secs == 0.0 { common.notify } else { secs })),
            ("invert", Json::Bool(common.invert)),
            ("fb", base64(&picture.frame()).into()),
        ];
        ask(world, &message);
        Ok(())
    }
}

pub(crate) fn ask<T: Transport>(world: &World<'_, T>, message: &[(&str, Json)]) -> Option<Json> {
    client::send(&world.socket, &Json::obj(message.iter().cloned()))
}

/// The daemon's reply to an action, or the tool's exit when there's no daemon.
fn action<T: Transport>(world: &World<'_, T>, action: &str) -> Result<Json, Fail> {
    ask(world, &[("cmd", "action".into()), ("action", action.into())])
        .ok_or_else(|| Fail("apex-oled: daemon not running".to_owned()))
}

fn image<T: Transport>(file: &Path, common: &Common, sink: &mut Sink<T>, world: &mut World<'_, T>) -> Result<(), Fail> {
    let data = std::fs::read(file).map_err(|e| Fail(format!("apex-oled: {}: {e}", file.display())))?;
    let picture =
        Picture::decode(&data).map_err(|e| Fail(format!("apex-oled: cannot read {}: {e}", file.display())))?;
    sink.show(&picture, common.notify, common, world)
}

/// Plays a file of packed frames straight to the panel, on an absolute schedule so a long video doesn't drift. A
/// running daemon is asked to stand down for the length of it, and to resume after, Ctrl-C included.
fn play<T: Transport>(
    file: &OsString,
    fps: f64,
    repeat: bool,
    common: &Common,
    world: &mut World<'_, T>,
    out: &mut dyn Write,
) -> Result<(), Fail> {
    let shown = file.to_string_lossy();
    let data = std::fs::read(file).map_err(|e| Fail(format!("apex-oled: {shown}: {e}")))?;
    if data.len() % FB_LEN != 0 {
        return Err(Fail(format!("apex-oled: {shown} is not a whole number of {FB_LEN}-byte frames")));
    }
    let frames: Vec<[u8; FB_LEN]> = data.chunks_exact(FB_LEN).map(|f| f.try_into().expect("whole frames")).collect();
    if frames.is_empty() {
        return Err(Fail("apex-oled: no frames".to_owned()));
    }
    if fps.is_nan() || fps <= 0.0 {
        return Err(Fail("apex-oled: --fps has to be above 0".to_owned()));
    }
    let period = 1.0 / fps;
    let total = frames.len() as f64 * period;
    let looping = if repeat { " (looping)" } else { "" };
    let _ = writeln!(out, "{} frames, {} fps, {total:.1}s{looping}", frames.len(), float_repr(fps));
    let running = ask(world, &[("cmd", "status".into())]).is_some();
    let release = |world: &World<'_, T>, secs: Json| {
        if running {
            ask(world, &[("cmd", "release".into()), ("secs", secs)]);
        }
    };
    let resume = |world: &World<'_, T>| {
        if running {
            ask(world, &[("cmd", "resume".into())]);
        }
    };
    release(world, if repeat { Json::Int(1800) } else { Json::Float(total + 5.0) });
    (world.catch_signals)();
    let mut panel = Display::open(common.device.as_deref(), &world.hidraw, &mut world.open)?;
    let mut late = 0;
    loop {
        let start = world.clock.now();
        for (i, frame) in frames.iter().enumerate() {
            if let Err(e) = panel.send(frame) {
                resume(world);
                return Err(lost(&e));
            }
            let delay = start + (i + 1) as f64 * period - world.clock.now();
            if delay > 0.0 {
                world.clock.sleep(delay);
            } else {
                late += 1;
            }
            if (world.interrupted)() {
                resume(world); // given back on the signal, and again on the way out, as the Python tool does
                resume(world);
                return Ok(());
            }
        }
        if !repeat {
            break;
        }
        release(world, Json::Int(1800));
    }
    let blanked = panel.blank();
    resume(world);
    blanked.map_err(|e| lost(&e))?;
    if late > 0 {
        let share = f64::from(late) / frames.len() as f64 * 100.0;
        let _ = writeln!(out, "{late} frame(s) ran late ({share:.1}%)");
    }
    Ok(())
}

/// The commands that don't draw: they need no panel.
fn without_panel<T: Transport>(args: &Args, world: &mut World<'_, T>, out: &mut dyn Write) -> Option<Result<(), Fail>> {
    let said = |out: &mut dyn Write, line: &str| {
        let _ = writeln!(out, "{line}");
        Ok(())
    };
    Some(match &args.command {
        Command::Video2fb { input, output, fps, fit, threshold } => {
            let options = video::Options { fps: *fps, fit: *fit, threshold: *threshold, invert: args.common.invert };
            video::video2fb(input, output, &options, world, out)
        }
        Command::Release { secs } => match ask(world, &[("cmd", "release".into()), ("secs", Json::Float(*secs))]) {
            Some(_) => said(out, "released"),
            None => said(out, "no daemon is running"),
        },
        Command::Resume => match ask(world, &[("cmd", "resume".into())]) {
            Some(_) => said(out, "resumed"),
            None => said(out, "no daemon is running"),
        },
        _ => return None,
    })
}

fn run<T: Transport>(
    args: &Args,
    world: &mut World<'_, T>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Fail> {
    if let Some(done) = without_panel(args, world, out) {
        return done;
    }
    let common = &args.common;
    let mut sink = Sink::new(common, world)?;
    if let Some(note) = sink.panel.as_ref().and_then(Display::note) {
        let _ = writeln!(err, "apex-oled: {note}");
    }
    match &args.command {
        Command::Image { file } => image(file, common, &mut sink, world),
        Command::Clear => {
            if let Some(panel) = &mut sink.panel {
                return panel.blank().map_err(|e| lost(&e));
            }
            ask(world, &[("cmd", "clear".into())]);
            Ok(())
        }
        Command::Mode { name, cycle } => {
            let wanted =
                if *cycle { "cycle".to_owned() } else { format!("mode:{}", name.as_deref().unwrap_or("auto")) };
            let reply = action(world, &wanted)?;
            let _ = writeln!(out, "mode: {}", reply.get("mode").map_or_else(|| "None".to_owned(), Json::py_str));
            Ok(())
        }
        Command::Blank => {
            let reply = action(world, "blank")?;
            let off = reply.get("blanked").is_some_and(Json::truthy);
            let _ = writeln!(out, "panel: {}", if off { "off" } else { "on" });
            Ok(())
        }
        Command::Play { file, fps, repeat } => play(file, *fps, *repeat, common, world, out),
        Command::Text { lines } => text::lines(&mut sink, lines, common.notify, common, world),
        Command::Pipe { mode } => text::pipe(&mut sink, mode == "frames", common, world),
        Command::Marquee { text, delay, step, once } => {
            text::marquee(&mut sink, text, *delay, *step, *once, common, world)
        }
        Command::Watch { command, interval } => text::watch(&mut sink, command, *interval, common, world),
        Command::Info => {
            text::info(&sink, world, out);
            Ok(())
        }
        Command::Video2fb { .. } | Command::Release { .. } | Command::Resume => unreachable!("done above"),
    }
}

/// Runs a command line.
pub fn main_with<T: Transport>(
    command_line: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    world: &mut World<'_, T>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let args = match Args::try_parse_from(command_line) {
        Ok(args) => args,
        Err(e) => {
            let usage = e.render().to_string();
            let _ = if e.use_stderr() { write!(err, "{usage}") } else { write!(out, "{usage}") };
            return e.exit_code();
        }
    };
    match run(&args, world, out, err) {
        Ok(()) => 0,
        Err(Fail(message)) => {
            let _ = writeln!(err, "{message}");
            1
        }
    }
}
