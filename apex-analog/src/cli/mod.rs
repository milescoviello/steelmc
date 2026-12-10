//! The `apex-analog` command line.

mod admin;
mod binds;
mod info;
mod settings;

use crate::config::Paths;
use crate::remote::Remote;
use crate::{Error, Keyboard, Link};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{BufRead, Write};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Opens the keyboard: through the daemon when one runs, directly otherwise.
pub type Opener<'a> = Box<dyn FnMut() -> Result<Keyboard<Box<dyn Link>>, Error> + 'a>;

/// Everything a command reaches outside itself, so tests can stand in for each part.
pub struct Context<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
    pub input: &'a mut dyn BufRead,
    pub paths: Paths,
    pub open: Opener<'a>,
    /// Connects to the daemon, starting it first when asked to.
    pub daemon: Box<dyn FnMut(bool) -> Option<Remote> + 'a>,
    /// Whether virtual input devices can be made, and the keyboard's own input devices read.
    pub uinput: bool,
    pub key_nodes: bool,
    /// How autostart names this program.
    pub program: String,
    pub sleep: fn(Duration),
}

impl Context<'_> {
    fn keyboard(&mut self) -> Result<Keyboard<Box<dyn Link>>, Error> {
        (self.open)()
    }

    fn say(&mut self, line: &str) {
        let _ = writeln!(self.out, "{line}");
    }

    /// Asks a question on the terminal; only "yes" goes ahead.
    fn confirm(&mut self, prompt: &str) -> bool {
        let _ = write!(self.out, "{prompt}");
        let _ = self.out.flush();
        let mut answer = String::new();
        self.input.read_line(&mut answer).is_ok() && answer.trim() == "yes"
    }

    fn settle(&self) {
        (self.sleep)(Duration::from_millis(100));
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "apex-analog",
    about = "See how far every key is pressed on an Apex Pro Gen 3, and wire it to anything.",
    disable_version_flag = true,
    disable_help_subcommand = true
)]
pub struct Args {
    /// print the version
    #[arg(long)]
    version: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Layer {
    Base,
    Ss,
    Deep,
}

impl Layer {
    fn code(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum LayerChoice {
    Base,
    Ss,
    Deep,
    All,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// the background process every command goes through. It starts by itself
    Daemon,
    /// see what's on
    Status,
    /// turn one thing off: gamepad, lights, overlay, oled, stream, recording, or all
    Off { name: String },
    /// stop the daemon and everything it runs
    Stop,
    /// everything it can do, or the details of one command
    Help { topic: Option<String> },
    /// start the daemon at login, which brings back your lights and recording
    Autostart {
        action: admin::Autostart,
        /// what to run, like: lights --effect ripple
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        command_args: Vec<String>,
    },
    /// the keyboard, your access, and every key's actuation settings
    Info {
        #[arg(long)]
        json: bool,
    },
    /// see or set where keys actuate, no GG needed
    Actuation {
        /// W, WASD, W,A,SPACE, or all. Leave out to just see the current settings
        keys: Option<String>,
        /// depth from 0.1 to 4.0; uses the nearest of the firmware's 20 levels
        mm: Option<f64>,
        /// set where a deeper press starts instead, for bindings with --layer deep. 0 puts it back at the bottom
        #[arg(long)]
        deep: bool,
    },
    /// rapid trigger per key: fire and let go on every change of direction
    Rapid {
        /// W, WASD, W,A,SPACE, or all. Leave out to just see which keys have it on
        keys: Option<String>,
        state: Option<OnOff>,
        /// how far a key moves before it fires or lets go again, 0.1 to 4.0 mm
        #[arg(long, value_name = "MM")]
        distance: Option<f64>,
        #[arg(long)]
        json: bool,
    },
    /// rapid tap: of two keys held together, the last one pressed wins
    #[command(name = "rapid-tap")]
    RapidTap {
        state: Option<OnOff>,
        /// A/D W/S, which replace the pairs it has. A/D:first, :second or :neither picks who wins instead
        pairs: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// what every key does, set on the keyboard itself
    Bindings {
        /// base: normally, ss: while the SteelSeries key is held, deep: on a deeper press, all (default)
        #[arg(long, value_enum, default_value = "all")]
        layer: LayerChoice,
        /// list every key, not just the ones that do something special
        #[arg(long)]
        full: bool,
        #[arg(long)]
        json: bool,
    },
    /// change what a key does, on the keyboard itself, so it works anywhere
    Bind {
        /// CAPS, F1, KP_ENTER, WHEEL_PRESS, MEDIA_BUTTON, WHEEL_UP, WHEEL_DOWN, or any other key
        key: String,
        /// esc, ctrl+c, media:mute, mouse4, none, default...
        action: String,
        /// base: normally (default), ss: while the SteelSeries key is held, deep: on a deeper press
        #[arg(long, value_enum, default_value = "base")]
        layer: Layer,
    },
    /// put a key back to what it does out of the box, on one layer
    Unbind {
        /// CAPS, F1, COMMA, WHEEL_UP...
        key: String,
        /// only this layer. Leave out to undo every layer where the key was changed
        #[arg(long, value_enum)]
        layer: Option<Layer>,
    },
    /// which keys light up while the SteelSeries layer is on
    #[command(name = "ss-lights")]
    SsLights {
        /// sync: light exactly the keys bound on that layer
        action: Option<binds::Sync>,
        /// the colour they glow in, like 00ffff (out of the box ff2000)
        #[arg(long, value_name = "RRGGBB")]
        color: Option<String>,
    },
    /// which key turns on the SteelSeries layer while held, so the SteelSeries key itself can be bound
    #[command(name = "layer-key")]
    LayerKey {
        /// any key, or SS to put it back. Leave out to see which it is
        key: Option<String>,
    },
    /// keep named actuation and rapid trigger setups on this computer
    Preset { action: settings::PresetAction, name: Option<String> },
    /// write the current settings to the keyboard's flash, so they survive a replug
    Save {
        /// saved config 1 to 5 (default: the active one)
        #[arg(long)]
        slot: Option<i64>,
        /// don't ask first
        #[arg(long)]
        yes: bool,
    },
}

/// Commands that work without the daemon running, so they don't start it.
fn needs_daemon(command: &Command) -> bool {
    !matches!(
        command,
        Command::Daemon
            | Command::Stop
            | Command::Status
            | Command::Off { .. }
            | Command::Autostart { .. }
            | Command::Help { .. }
    )
}

/// Parses the command line and runs it. Returns the exit status.
pub fn main_with(argv: impl IntoIterator<Item = impl Into<std::ffi::OsString> + Clone>, ctx: &mut Context) -> i32 {
    let parsed = match Args::try_parse_from(argv) {
        Ok(parsed) => parsed,
        Err(e) => {
            let usage = e.render().to_string();
            let _ = if e.use_stderr() { write!(ctx.err, "{usage}") } else { write!(ctx.out, "{usage}") };
            return e.exit_code();
        }
    };
    if parsed.version {
        ctx.say(VERSION);
        return 0;
    }
    let Some(command) = parsed.command else {
        let _ = writeln!(ctx.err, "apex-analog: the live bars aren't in this build yet");
        return 1;
    };
    if needs_daemon(&command) && !crate::in_job() {
        drop((ctx.daemon)(true)); // started if needed, so this and everything after it go through one owner
    }
    match run(command, ctx) {
        Ok(status) => status,
        Err(e) => {
            let _ = writeln!(ctx.err, "apex-analog: {e}");
            1
        }
    }
}

fn run(command: Command, ctx: &mut Context) -> Result<i32, Error> {
    match command {
        Command::Daemon => admin::daemon(ctx),
        Command::Status => admin::status(ctx),
        Command::Off { name } => admin::off(ctx, &name),
        Command::Stop => admin::stop(ctx),
        Command::Help { topic } => admin::help(ctx, topic.as_deref()),
        Command::Autostart { action, command_args } => admin::autostart(ctx, action, &command_args),
        Command::Info { json } => info::info(ctx, json),
        Command::Actuation { keys, mm, deep } => settings::actuation(ctx, keys.as_deref(), mm, deep),
        Command::Rapid { keys, state, distance, json } => settings::rapid(ctx, keys.as_deref(), state, distance, json),
        Command::RapidTap { state, pairs, json } => settings::rapid_tap(ctx, state, &pairs, json),
        Command::Preset { action, name } => settings::preset(ctx, action, name.as_deref()),
        Command::Save { slot, yes } => settings::save(ctx, slot, yes),
        Command::Bindings { layer, full, json } => binds::bindings(ctx, layer, full, json),
        Command::Bind { key, action, layer } => binds::bind(ctx, &key, &action, layer),
        Command::Unbind { key, layer } => binds::unbind(ctx, &key, layer),
        Command::SsLights { action, color } => binds::ss_lights(ctx, action.is_some(), color.as_deref()),
        Command::LayerKey { key } => binds::layer_key(ctx, key.as_deref()),
    }
}

/// The help for one command, as `apex-analog help COMMAND` prints it; `None` for a command there isn't.
fn command_help(name: &str) -> Option<String> {
    use clap::CommandFactory;
    let mut command = Args::command();
    command.find_subcommand_mut(name).map(|sub| sub.render_help().to_string())
}

/// "1 key" or "4 keys".
fn keys_count(n: usize) -> String {
    format!("{n} key{}", if n == 1 { "" } else { "s" })
}
