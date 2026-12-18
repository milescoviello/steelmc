//! The `apex-analog` command line.

mod admin;
mod binds;
mod extras;
mod gamesense;
mod info;
mod live;
mod modes;
mod screen;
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
    /// Where a job handed to the daemon should start.
    pub cwd: String,
    /// Whether this runs in a terminal a person is looking at, for full-screen views.
    pub terminal: bool,
    pub sleep: fn(Duration),
    /// Seconds on the monotonic clock.
    pub clock: Box<dyn FnMut() -> f64 + 'a>,
    /// Whether to stop reading the keys: Ctrl-C, or the daemon ending the job.
    pub stopped: Box<dyn FnMut() -> bool + 'a>,
    /// Whether Ctrl-C or SIGTERM came, for the commands that wait on something other than the keys moving.
    pub interrupted: Box<dyn FnMut() -> bool + 'a>,
    /// What some commands read from the rest of the computer.
    pub inputs: crate::effects::SharedInputs,
}

impl Context<'_> {
    fn keyboard(&mut self) -> Result<Keyboard<Box<dyn Link>>, Error> {
        (self.open)()
    }

    fn say(&mut self, line: &str) {
        let _ = writeln!(self.out, "{line}");
    }

    /// A note about what's going on, on stderr, so it never mixes with output meant for a pipe.
    fn tell(&mut self, line: &str) {
        let _ = writeln!(self.err, "{line}");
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
    /// read the keys less often while none is pressed: less power, but the first press after a pause can be seen up
    /// to 0.1 s late
    #[command(name = "idle-rate")]
    IdleRate { action: admin::Setting },
    /// start the daemon at login, which brings back your lights and recording
    Autostart {
        action: admin::Autostart,
        /// start it with a systemd user unit instead, which restarts it if it fails and logs to the journal
        #[arg(long)]
        systemd: bool,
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
    /// turn keys into a virtual controller; with no rules, W S A D drive
    Gamepad {
        #[command(flatten)]
        args: modes::MapArgs,
    },
    /// send keys to controllers, pedals, the mouse, keystrokes, or commands
    #[command(
        after_help = "Rules look like KEY=OUTPUT, or KEY=OUTPUT@mm for on/off outputs. Sticks: lx- lx+ ly- ly+ rx- rx+ \
                      ry- ry+. Triggers: lt rt. Buttons: a b x y lb rb back start guide ls rs dpad-up dpad-down \
                      dpad-left dpad-right. Add p2: for a second controller. Pedals: clutch handbrake pedal3 pedal4 \
                      pedal5 pedal6. Plain axes, eight to a device: axis:1 to axis:64. Two keys can share one, resting \
                      in the middle: J=axis:1+ K=axis:1-. Mouse: mouse-x- mouse-x+ mouse-y- mouse-y+ wheel- wheel+ \
                      hwheel- hwheel+ mouse-left mouse-right mouse-middle. Keystroke: key:F13. Repeating keystroke, \
                      faster the deeper you press: tap:RIGHT. Desktop: volume+ volume- brightness+ brightness-. Any \
                      command: run:your-command. A saved macro: macro:NAME. Presets: drive, stick, mouse, drive2, \
                      stick2, manual. Keep rules in a file, one per line, and pass @file."
    )]
    Map {
        #[command(flatten)]
        args: modes::MapArgs,
    },
    /// play the keyboard as a MIDI instrument
    Midi {
        #[command(flatten)]
        args: modes::MidiArgs,
    },
    /// press deep for capitals or key combos, with no Shift
    Type {
        #[command(flatten)]
        args: modes::TypeArgs,
    },
    /// save, record and run keystroke sequences, and fire them from any key with macro:NAME
    Macro {
        action: modes::MacroAction,
        name: Option<String>,
        /// for add: a combo like LCTRL+C, a wait in ms like 100, or text:"hello there"
        #[arg(value_name = "STEP")]
        steps: Vec<String>,
    },
    /// hold the SteelSeries key and press another to fire something
    Shortcut {
        action: modes::ShortcutAction,
        key: Option<String>,
        /// key:F13, macro:NAME, run:your-command, volume+, or anything else map takes
        output: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// run your saved shortcuts. shortcut add starts this for you
    Shortcuts {
        /// updates per second
        #[arg(long)]
        hz: Option<f64>,
        /// stay in this terminal, showing what it's doing, instead of running in the background
        #[arg(long)]
        watch: bool,
    },
    /// live bars in the terminal (the default)
    Bars {
        /// only these keys, like WASD
        #[arg(long)]
        keys: Option<String>,
        #[arg(long)]
        hz: Option<f64>,
    },
    /// one JSON line per update
    Stream {
        /// send key presses and releases with their speed instead of depths
        #[arg(long)]
        events: bool,
        /// --events: counts as pressed at this depth (default 0.5)
        #[arg(long, default_value_t = 0.5, value_name = "MM")]
        down: f64,
        /// --events: counts as released at this depth (default 0.3)
        #[arg(long, default_value_t = 0.3, value_name = "MM")]
        up: f64,
        /// which keys to send, like WASD or W,A,SPACE. Required for network outputs; 'all' sends every key on this
        /// machine only
        #[arg(long)]
        keys: Option<String>,
        /// send each update as a JSON datagram
        #[arg(long, value_name = "HOST:PORT")]
        udp: Option<String>,
        /// send OSC: /apex/W <mm>
        #[arg(long, value_name = "HOST:PORT")]
        osc: Option<String>,
        /// WebSocket and HTTP on 127.0.0.1:PORT
        #[arg(long, value_name = "PORT")]
        serve: Option<u16>,
        /// updates per second
        #[arg(long)]
        hz: Option<f64>,
        /// stay in this terminal, showing what it's doing, instead of running in the background
        #[arg(long)]
        watch: bool,
    },
    /// show key pressure in OBS or any browser
    Overlay {
        #[arg(long, default_value_t = 8765)]
        port: u16,
        /// keys to show (default W,A,S,D,SPACE,LSHIFT,LCTRL). 'all' shows your typing to viewers
        #[arg(long, default_value = "W,A,S,D,SPACE,LSHIFT,LCTRL")]
        keys: String,
        /// updates per second
        #[arg(long)]
        hz: Option<f64>,
        /// stay in this terminal, showing what it's doing, instead of running in the background
        #[arg(long)]
        watch: bool,
    },
    /// show key depth on the keyboard's own screen, through apex-oledd
    Oled {
        /// a live pressure map of every key, instead of the deepest key's depth
        #[arg(long)]
        map: bool,
        /// updates per second
        #[arg(long)]
        hz: Option<f64>,
        /// stay in this terminal, showing what it's doing, instead of running in the background
        #[arg(long)]
        watch: bool,
    },
    /// light the keys from games that send GameSense events, on 127.0.0.1. It takes the lights' place
    Gamesense {
        /// the port to listen on; a free one if left out. Games under Wine and Proton are told which
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// stay in this terminal instead of running in the background
        #[arg(long)]
        watch: bool,
    },
    /// switch presets and lighting by the focused window (KDE, Hyprland, Sway or X11)
    Auto {
        /// rules file (default ~/.config/apex-analog/auto.json)
        #[arg(long)]
        config: Option<String>,
        /// print an example rules file
        #[arg(long)]
        example: bool,
        /// updates per second
        #[arg(long)]
        hz: Option<f64>,
        /// stay in this terminal, showing what it's doing, instead of running in the background
        #[arg(long)]
        watch: bool,
    },
    /// watch every sensor react to a magnet, including the ones with no switch
    Magnet,
    /// experiment: recognise you by how you press keys. Not security
    Typeprint {
        /// enroll: type a set phrase 8 times. check: try to pass. forget: delete it
        action: extras::TypeprintAction,
    },
    /// make keys glow with how far they are pressed
    Lights {
        /// only these keys respond, like WASD
        #[arg(long)]
        keys: Option<String>,
        /// go back to your normal lighting, if something quit without restoring it
        #[arg(long)]
        off: bool,
        #[command(flatten)]
        light: LightArgs,
        /// the Aerox 9 Wireless too: its three zones take the colours of the keyboard's left, middle and right
        #[arg(long)]
        mouse: bool,
        /// updates per second
        #[arg(long)]
        hz: Option<f64>,
        /// stay in this terminal, showing what it's doing, instead of running in the background
        #[arg(long)]
        watch: bool,
    },
    /// set key colours from any program, one JSON line at a time on stdin
    Paint {
        /// leave the colours on at the end instead of restoring your normal lighting
        #[arg(long)]
        stay: bool,
    },
    /// the job behind profile
    Record {
        #[arg(long)]
        hz: Option<f64>,
    },
    /// how you type, as per-key totals only, and what that means for actuation. Records all the time
    Profile {
        /// stop recording
        #[arg(long)]
        off: bool,
        /// start recording again
        #[arg(long)]
        on: bool,
        /// delete what's recorded and start over
        #[arg(long)]
        reset: bool,
    },
    /// check every switch for drift, noise and short range
    Health {
        /// also watch you press each key and report any that don't reach the bottom
        #[arg(long, value_name = "SEC")]
        press: Option<f64>,
        /// list every key
        #[arg(long)]
        all: bool,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Effect {
    Glow,
    Ripple,
    Music,
    Stats,
    Rev,
    Heatmap,
}

impl Effect {
    fn name(self) -> &'static str {
        match self {
            Effect::Glow => "glow",
            Effect::Ripple => "ripple",
            Effect::Music => "music",
            Effect::Stats => "stats",
            Effect::Rev => "rev",
            Effect::Heatmap => "heatmap",
        }
    }
}

/// How keys light up.
#[derive(Debug, clap::Args)]
pub struct LightArgs {
    /// glow (default), ripple, music, stats, rev or heatmap
    #[arg(long, value_enum, default_value = "glow")]
    effect: Effect,
    /// for --effect stats: up to 4 of cpu,ram,temp,battery,gpu, starting from the F row (default cpu,ram)
    #[arg(long, default_value = "cpu,ram")]
    stats: String,
    /// for --effect rev: the UDP port set in BeamNG's OutGauge options (default 4444)
    #[arg(long, default_value_t = 4444)]
    port: u16,
    /// for --effect rev: the bar's full scale. Otherwise it learns the highest RPM it sees
    #[arg(long, value_name = "RPM")]
    redline: Option<f64>,
    /// keep your normal lighting: pressed keys glow white, then go back to normal
    #[arg(long)]
    keep: bool,
    /// colour of a key at full depth (default FF5A00, or FFFFFF with --keep)
    #[arg(long, value_name = "RRGGBB")]
    color: Option<String>,
    /// colour of everything else (default 000000, dark)
    #[arg(long, default_value = "000000", value_name = "RRGGBB")]
    base: String,
    /// how long a key takes to fade after you let go (default 0.25, or 0.1 with --keep)
    #[arg(long, value_name = "SEC")]
    fade: Option<f64>,
}

impl LightArgs {
    fn options(&self) -> live::LightOptions<'_> {
        live::LightOptions {
            effect: self.effect.name(),
            keep: self.keep,
            color: self.color.as_deref(),
            base: &self.base,
            fade: self.fade,
            stats: &self.stats,
            port: self.port,
            redline: self.redline,
        }
    }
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
            | Command::IdleRate { .. }
            | Command::Help { .. }
            | Command::Macro { .. }
    )
}

/// `map` and `gamepad` read `@file` as the arguments in that file, one per line, as their rules can be long.
fn expand_files(argv: Vec<std::ffi::OsString>) -> Result<Vec<std::ffi::OsString>, String> {
    fn expand(arg: std::ffi::OsString, out: &mut Vec<std::ffi::OsString>, depth: usize) -> Result<(), String> {
        let text = arg.to_string_lossy();
        let Some(path) = text.strip_prefix('@').filter(|_| depth < 32) else {
            out.push(arg);
            return Ok(());
        };
        let contents = std::fs::read_to_string(path).map_err(|e| format!("{e}: {}", steelmc_common::py_repr(path)))?;
        for line in contents.lines() {
            expand(line.into(), out, depth + 1)?;
        }
        Ok(())
    }
    if !argv.get(1).is_some_and(|c| c == "map" || c == "gamepad") {
        return Ok(argv);
    }
    let mut out = Vec::new();
    for (i, arg) in argv.into_iter().enumerate() {
        if i < 2 {
            out.push(arg);
        } else {
            expand(arg, &mut out, 0)?;
        }
    }
    Ok(out)
}

/// Parses the command line and runs it. Returns the exit status.
pub fn main_with(argv: impl IntoIterator<Item = impl Into<std::ffi::OsString> + Clone>, ctx: &mut Context) -> i32 {
    let original: Vec<std::ffi::OsString> = argv.into_iter().map(Into::into).collect();
    let argv_copy = match expand_files(original.clone()) {
        Ok(argv) => argv,
        Err(e) => {
            let _ = writeln!(ctx.err, "apex-analog: error: {e}");
            return 2;
        }
    };
    let parsed = match Args::try_parse_from(&argv_copy) {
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
    let command = parsed.command.unwrap_or(Command::Bars { keys: None, hz: None });
    if let Some(name) = job_name(&command) {
        let raw: Vec<String> = original.iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        let result = live::detach(ctx, name, &raw);
        return finish(ctx, result);
    }
    if needs_daemon(&command) && !crate::in_job() {
        drop((ctx.daemon)(true)); // started if needed, so this and everything after it go through one owner
    }
    let result = run(command, ctx);
    finish(ctx, result)
}

fn finish(ctx: &mut Context, result: Result<i32, Error>) -> i32 {
    match result {
        Ok(status) => status,
        Err(Error::Closed) => 0,
        Err(e) => {
            let _ = writeln!(ctx.err, "apex-analog: {e}");
            1
        }
    }
}

/// The command's name when it runs as one of the daemon's jobs rather than in this terminal.
fn job_name(command: &Command) -> Option<&'static str> {
    if crate::in_job() {
        return None;
    }
    match command {
        Command::Lights { off: false, watch: false, .. } => Some("lights"),
        Command::Stream { udp, osc, serve, watch: false, .. }
            if udp.is_some() || osc.is_some() || serve.is_some_and(|p| p != 0) =>
        {
            Some("stream")
        }
        Command::Overlay { watch: false, .. } => Some("overlay"),
        Command::Oled { watch: false, .. } => Some("oled"),
        Command::Auto { watch: false, example: false, .. } => Some("auto"),
        Command::Gamesense { watch: false, .. } => Some("gamesense"),
        Command::Gamepad { args } if !args.watch => Some("gamepad"),
        Command::Map { args } if !args.watch => Some("map"),
        Command::Midi { args } if !args.watch => Some("midi"),
        Command::Type { args } if !args.watch => Some("type"),
        Command::Shortcuts { watch: false, .. } => Some("shortcuts"),
        _ => None,
    }
}

fn run(command: Command, ctx: &mut Context) -> Result<i32, Error> {
    match command {
        Command::Daemon => admin::daemon(ctx),
        Command::Status => admin::status(ctx),
        Command::Off { name } => admin::off(ctx, &name),
        Command::Stop => admin::stop(ctx),
        Command::Help { topic } => admin::help(ctx, topic.as_deref()),
        Command::Autostart { action, systemd, command_args } => admin::autostart(ctx, action, systemd, &command_args),
        Command::IdleRate { action } => admin::idle_rate(ctx, action),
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
        Command::Bars { keys, hz } => live::bars(ctx, keys.as_deref(), hz),
        Command::Stream { events, down, up, keys, udp, osc, serve, hz, watch: _ } => {
            let outputs = live::Outputs { udp: udp.as_deref(), osc: osc.as_deref(), serve };
            live::stream_command(ctx, keys.as_deref(), events, down, up, hz, &outputs)
        }
        Command::Overlay { port, keys, hz, watch: _ } => extras::overlay(ctx, port, &keys, hz),
        Command::Oled { map, hz, watch: _ } => extras::oled(ctx, map, hz),
        Command::Auto { config, example, hz, watch: _ } => extras::auto(ctx, config.as_deref(), example, hz),
        Command::Gamesense { port, watch: _ } => gamesense::gamesense(ctx, port),
        Command::Magnet => extras::magnet(ctx),
        Command::Typeprint { action } => extras::typeprint(ctx, action),
        Command::Lights { keys, off, light, mouse, hz, watch: _ } => {
            live::lights(ctx, off, keys.as_deref(), &light.options(), mouse, hz)
        }
        Command::Paint { stay } => live::paint(ctx, stay),
        Command::Record { hz } => live::record(ctx, hz),
        Command::Profile { off, on, reset } => live::profile(ctx, off, on, reset),
        Command::Health { press, all } => live::health(ctx, press, all),
        Command::Gamepad { args } => modes::map(ctx, "gamepad", &args),
        Command::Map { args } => modes::map(ctx, "map", &args),
        Command::Midi { args } => modes::midi(ctx, &args),
        Command::Type { args } => modes::type_command(ctx, &args),
        Command::Macro { action, name, steps } => modes::macro_command(ctx, action, name.as_deref(), &steps),
        Command::Shortcut { action, key, output, json } => {
            modes::shortcut(ctx, action, key.as_deref(), output.as_deref(), json)
        }
        Command::Shortcuts { hz, watch: _ } => modes::shortcuts(ctx, hz),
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

#[cfg(test)]
mod tests {
    use super::expand_files;
    use std::ffi::OsString;

    #[test]
    fn rules_from_files() {
        let dir = std::env::temp_dir().join(format!("apex-analog-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (outer, inner) = (dir.join("outer.txt"), dir.join("inner.txt"));
        std::fs::write(&inner, "J=key:F13\n").unwrap();
        std::fs::write(&outer, format!("W=rt\n@{}\nA=lx-\n", inner.display())).unwrap();
        let argv = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
        let expanded =
            expand_files(argv(&["apex-analog", "map", &format!("@{}", outer.display()), "--hz", "60"])).unwrap();
        assert_eq!(expanded, argv(&["apex-analog", "map", "W=rt", "J=key:F13", "A=lx-", "--hz", "60"]));
        assert_eq!(
            expand_files(argv(&["apex-analog", "lights", "@x"])).unwrap(),
            argv(&["apex-analog", "lights", "@x"])
        );
        assert!(expand_files(argv(&["apex-analog", "gamepad", "@/nonexistent/rules"])).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
