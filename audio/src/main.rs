//! `steelmc-audio`: Game and Chat outputs balanced by a headset's ChatMix dial, and EQ for the headset's output and
//! microphone, through PipeWire.

use clap::{Parser, Subcommand};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use steelmc_audio::cli::{self, Change};
use steelmc_audio::eq::{self, MIC_PRESETS, OUTPUT_PRESETS};
use steelmc_audio::pw::Graph;
use steelmc_audio::runner::{Next, Runner};
use steelmc_audio::settings::{self, Settings};
use steelmc_audio::system::{self, Real};

#[derive(Parser)]
#[command(
    name = "steelmc-audio",
    version,
    about = "Game and Chat outputs balanced by a headset's ChatMix dial, and output and mic EQ, through PipeWire."
)]
struct Args {
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// what's on, and where it plays (the default)
    Status,
    /// start it, in the background; it stays on until `off`
    On,
    /// stop it: the outputs it made are gone
    Off,
    /// separate Game and Chat outputs, balanced by the headset's ChatMix dial
    Mix {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Game and Chat for a headset with no dial: -100 is all Game, 0 both full, 100 all Chat
    Balance {
        #[arg(allow_hyphen_values = true, value_parser = clap::value_parser!(i8).range(-100..=100))]
        balance: i8,
    },
    /// the headset output's EQ: flat, bass, treble, voices, off, or ten gains in dB from 31 Hz to 16 kHz
    Eq {
        #[arg(required = true, allow_hyphen_values = true, num_args = 1..=10)]
        bands: Vec<String>,
    },
    /// the microphone's EQ: flat, clear, warm, off, or ten gains in dB
    MicEq {
        #[arg(required = true, allow_hyphen_values = true, num_args = 1..=10)]
        bands: Vec<String>,
    },
    /// play to this output (a node name from `list`) instead of the SteelSeries headset, or `auto`
    Output { name: String },
    /// take this microphone (a node name from `list`) instead of the headset's, or `auto`
    Mic { name: String },
    /// the outputs and microphones PipeWire has
    List,
    /// start it at login, or stop doing so
    Autostart {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// run in the foreground: what `on` and login start
    Run,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let done = match args.command.unwrap_or(Action::Status) {
        Action::Status => status(),
        Action::On => on(),
        Action::Off => off(),
        Action::Mix { state } => set(Ok(Change::Mix(state == "on"))),
        Action::Balance { balance } => set(Ok(Change::Balance(balance))),
        Action::Eq { bands } => set(gains(&bands, &OUTPUT_PRESETS).map(Change::Eq)),
        Action::MicEq { bands } => set(gains(&bands, &MIC_PRESETS).map(Change::MicEq)),
        Action::Output { name } => set(Ok(Change::Output(Some(name).filter(|n| n != "auto")))),
        Action::Mic { name } => set(Ok(Change::Mic(Some(name).filter(|n| n != "auto")))),
        Action::List => list(),
        Action::Autostart { state } => autostart(&state),
        Action::Run => run(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("steelmc-audio: {e}");
            ExitCode::FAILURE
        }
    }
}

fn gains(words: &[String], presets: &[(&str, eq::Bands)]) -> Result<Option<eq::Bands>, String> {
    if words == ["off"] { Ok(None) } else { eq::parse(words, presets).map(Some) }
}

fn set(change: Result<Change, String>) -> Result<(), String> {
    let path = settings::path();
    let (new, said) = cli::change(&Settings::load(&path)?, change?);
    new.save(&path)?;
    let running = system::runtime_dir().ok().and_then(|dir| system::runner_pid(&dir)).is_some();
    println!("{said}{}", if running { "" } else { " It takes effect with `steelmc-audio on`." });
    Ok(())
}

fn status() -> Result<(), String> {
    let settings = Settings::load(&settings::path())?;
    let dir = system::runtime_dir()?;
    let pid = system::runner_pid(&dir);
    let state = std::fs::read_to_string(dir.join("state.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
    print!("{}", cli::status(&settings, pid, state.as_ref().filter(|_| pid.is_some())));
    Ok(())
}

fn on() -> Result<(), String> {
    let path = settings::path();
    let mut settings = Settings::load(&path)?;
    settings.on = true;
    settings.save(&path)?;
    let dir = system::runtime_dir()?;
    if system::runner_pid(&dir).is_none() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let log = std::fs::File::create(dir.join("log")).map_err(|e| format!("{}: {e}", dir.display()))?;
        let exe = std::env::current_exe().map_err(|e| format!("can't find this program: {e}"))?;
        // its own process group, so closing the terminal doesn't end it
        std::os::unix::process::CommandExt::process_group(
            Command::new(exe).arg("run").stdin(Stdio::null()).stdout(Stdio::null()).stderr(log),
            0,
        )
        .spawn()
        .map_err(|e| format!("couldn't start: {e}"))?;
    }
    // give it a moment to find the headset, so status says where it plays
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) && !reported(&dir) {
        std::thread::sleep(Duration::from_millis(100));
    }
    status()
}

/// Whether the running process has said where it plays, or why it can't yet.
fn reported(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("state.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|s| {
            s.get("running") == Some(&serde_json::Value::Bool(true)) || s.get("note").is_some_and(|n| n != "")
        })
        && system::runner_pid(dir).is_some()
}

fn off() -> Result<(), String> {
    let path = settings::path();
    let mut settings = Settings::load(&path)?;
    settings.on = false;
    settings.save(&path)?;
    let dir = system::runtime_dir()?;
    let started = Instant::now();
    while system::runner_pid(&dir).is_some() {
        if started.elapsed() > Duration::from_secs(5) {
            return Err("it's still running after 5 s; `steelmc-audio status` shows its process".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("Off: the Game, Chat and EQ outputs are gone.");
    Ok(())
}

fn list() -> Result<(), String> {
    let graph = Graph::parse(&system::output("pw-dump", &[], Duration::from_secs(5))?)?;
    print!("{}", cli::list(&graph));
    Ok(())
}

fn run() -> Result<(), String> {
    let dir = system::runtime_dir()?;
    if let Some(pid) = system::runner_pid(&dir).filter(|p| *p != std::process::id()) {
        return Err(format!("it's running already, as process {pid}"));
    }
    if !Settings::load(&settings::path())?.on {
        return Err("it's off: `steelmc-audio on` turns it on".to_owned());
    }
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join("pid"), std::process::id().to_string()))
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT, signal_hook::consts::SIGHUP] {
        let _ = signal_hook::flag::register(signal, Arc::clone(&stop));
    }
    let mut world = Real::new(dir.clone());
    world.end_leftover();
    let mut runner = Runner::default();
    while !stop.load(Ordering::Relaxed) && runner.tick(&mut world) == Next::Go {
        std::thread::sleep(Duration::from_millis(250));
    }
    runner.end(&mut world);
    let _ = std::fs::remove_file(dir.join("pid"));
    let _ = std::fs::remove_file(dir.join("state.json"));
    Ok(())
}

fn autostart(state: &str) -> Result<(), String> {
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map_or_else(
        || std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"),
        Into::into,
    );
    let path = config.join("autostart/steelmc-audio.desktop");
    let done = if state == "on" {
        let exe = std::env::current_exe().map_err(|e| format!("can't find this program: {e}"))?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=SteelMC audio\nComment=Game and Chat outputs and EQ\n\
             Exec={} run\nIcon=audio-headset\nTerminal=false\nNoDisplay=true\n",
            exe.display()
        );
        path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, entry))
    } else {
        std::fs::remove_file(&path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    };
    done.map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "{}",
        if state == "on" {
            "It will start at your next login, while it's on."
        } else {
            "It won't start at login any more."
        }
    );
    Ok(())
}
