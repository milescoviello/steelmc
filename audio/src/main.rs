use clap::{Parser, Subcommand};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use steelmc_audio::cli::{self, Change};
use steelmc_audio::control::{self, Control};
use steelmc_audio::eq::{self, MIC_PRESETS, OUTPUT_PRESETS};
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

fn control() -> Result<Control, String> {
    std::env::current_exe().map(Control::here).map_err(|e| format!("can't find this program: {e}"))
}

fn set(change: Result<Change, String>) -> Result<(), String> {
    let control = control()?;
    let said = control.change(change?)?;
    println!("{said}{}", if control.running().is_some() { "" } else { " It takes effect with `steelmc-audio on`." });
    Ok(())
}

fn status() -> Result<(), String> {
    let control = control()?;
    let settings = control.load()?;
    control.runtime.clone()?;
    let running = control.running();
    let state = running.as_ref().and_then(|r| r.state.as_ref());
    print!("{}", cli::status(&settings, running.as_ref().map(|r| r.pid), state));
    Ok(())
}

fn on() -> Result<(), String> {
    control()?.turn_on()?;
    status()
}

fn off() -> Result<(), String> {
    control()?.turn_off()?;
    println!("Off: the Game, Chat and EQ outputs are gone.");
    Ok(())
}

fn list() -> Result<(), String> {
    print!("{}", cli::list(&control::graph()?));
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
    let on = state == "on";
    control()?.start_at_login(on)?;
    println!(
        "{}",
        if on { "It will start at your next login, while it's on." } else { "It won't start at login any more." }
    );
    Ok(())
}
