//! The `apex-oled` command line.

use crate::client;
use crate::panel::{Display, FB_LEN, NoPanel};
use crate::picture::Picture;
use clap::{Parser, Subcommand};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use steelmc_common::{Json, base64, float_repr};
use steelmc_hid::{OpenError, Transport};

/// The options every command takes, before or after its name.
#[derive(Debug, clap::Args)]
struct Common {
    /// hidraw node to use (default: autodetect)
    #[arg(long, global = true)]
    device: Option<PathBuf>,
    /// white background
    #[arg(long, global = true)]
    invert: bool,
    /// font size (needs Pillow truetype)
    #[arg(long, global = true, default_value_t = 13)]
    size: i64,
    #[arg(long, global = true, default_value = "left", value_parser = ["left", "center", "right"])]
    align: String,
    #[arg(long, global = true, default_value_t = 3, value_name = "N")]
    lines_per_frame: i64,
    /// how long a frame holds the screen when the daemon is running (default 5)
    #[arg(long, global = true, default_value_t = 5.0, value_name = "SECS")]
    notify: f64,
    /// write straight to the panel, bypassing the daemon (they will fight over it)
    #[arg(long, global = true)]
    direct: bool,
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
    /// show an image file (dithered)
    Image { file: PathBuf },
    /// blank the screen
    Clear,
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
    /// play packed 640-byte frames (see tools/video2fb)
    Play {
        file: OsString,
        #[arg(long, default_value_t = 30.0)]
        fps: f64,
        #[arg(long = "loop")]
        repeat: bool,
    },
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
}

/// Why a command stopped: the message the tool exits with.
struct Fail(String);

impl From<NoPanel> for Fail {
    fn from(e: NoPanel) -> Fail {
        Fail(format!("apex-oled: {e}"))
    }
}

fn lost(e: &std::io::Error) -> Fail {
    Fail(format!("apex-oled: lost the keyboard, was it unplugged? ({e})"))
}

/// Where frames go: through apex-oledd when it's running, as an expiring top-priority notification (it owns the
/// panel and redraws every tick), or else straight to the panel.
struct Sink<T: Transport> {
    panel: Option<Display<T>>,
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

    fn show(&mut self, picture: &Picture, common: &Common, world: &mut World<'_, T>) -> Result<(), Fail> {
        if let Some(panel) = &mut self.panel {
            let picture = if common.invert { picture.inverted() } else { picture.clone() };
            return panel.send(&picture.frame()).map_err(|e| lost(&e));
        }
        let message = [
            ("cmd", "notify".into()),
            ("secs", Json::Float(common.notify)),
            ("invert", Json::Bool(common.invert)),
            ("fb", base64(&picture.frame()).into()),
        ];
        ask(world, &message);
        Ok(())
    }
}

fn ask<T: Transport>(world: &World<'_, T>, message: &[(&str, Json)]) -> Option<Json> {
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
    sink.show(&picture, common, world)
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

fn run<T: Transport>(args: &Args, world: &mut World<'_, T>, out: &mut dyn Write) -> Result<(), Fail> {
    let common = &args.common;
    let mut sink = Sink::new(common, world)?;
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
    match run(&args, world, out) {
        Ok(()) => 0,
        Err(Fail(message)) => {
            let _ = writeln!(err, "{message}");
            1
        }
    }
}
