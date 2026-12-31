use clap::{Parser, Subcommand};
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use ksni::{MenuItem, ToolTip};
use std::process::{Command, ExitCode};
use std::time::Duration;
use steelmc_devices::System;
use steelmc_devices::definitions::Definitions;
use steelmc_tray::alerts::Alerts;
use steelmc_tray::batteries::{Aerox9, Arctis9, Covered, Reading, Source};
use steelmc_tray::login::AtLogin;
use steelmc_tray::view::{icon, lines};
use steelmc_tray::{instance, keep, login, mouse_apps};

#[derive(Parser)]
#[command(
    name = "steelmc-tray",
    version,
    about = "The battery of SteelSeries wireless devices in the tray, and a notification when one runs low."
)]
struct Args {
    /// print each device's battery once and quit
    #[arg(long)]
    once: bool,
    /// seconds between looks
    #[arg(long, default_value_t = 60)]
    interval: u64,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// start it at login, stop doing so, or say whether it does
    Autostart {
        #[arg(value_parser = ["on", "off", "status"])]
        state: String,
    },
    /// stop the one that's running
    Stop,
    /// give each mouse the setup its app has in SteelMC, whenever another app comes to the front
    MouseApps {
        /// on: now and at every login. off: neither. Without either it runs here
        #[arg(value_parser = ["on", "off", "status"])]
        state: Option<String>,
    },
    /// set again what a keyboard forgets when it loses power and can't save, like the first Apex's extra keys
    Keep {
        /// on: now and at every login. off: neither. Without either it runs here
        #[arg(value_parser = ["on", "off", "status"])]
        state: Option<String>,
    },
}

const TRAY: AtLogin = AtLogin {
    file: "steelmc-tray",
    name: "SteelMC tray",
    comment: "Battery of SteelSeries wireless devices",
    arguments: "",
};

struct Tray {
    lines: Vec<String>,
    icon: &'static str,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "steelmc-tray".to_owned()
    }

    fn title(&self) -> String {
        "SteelMC".to_owned()
    }

    fn icon_name(&self) -> String {
        self.icon.to_owned()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: "SteelMC".to_owned(), description: self.lines.join("\n"), ..ToolTip::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        open_app();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = self
            .lines
            .iter()
            .map(|line| StandardItem { label: line.clone(), enabled: false, ..StandardItem::default() }.into())
            .collect();
        items.push(MenuItem::Separator);
        let open = StandardItem {
            label: "Open SteelMC".to_owned(),
            activate: Box::new(|_| open_app()),
            ..StandardItem::default()
        };
        let quit = StandardItem {
            label: "Quit".to_owned(),
            activate: Box::new(|_| std::process::exit(0)),
            ..StandardItem::default()
        };
        items.extend([open.into(), quit.into()]);
        items
    }
}

fn open_app() {
    if let Err(e) = Command::new("steelmc").spawn() {
        eprintln!("steelmc-tray: couldn't open SteelMC: {e}");
    }
}

fn notify(message: &str) {
    let shown = Command::new("notify-send")
        .args(["--app-name=SteelMC", "--icon=battery-low", "SteelMC", message])
        .status()
        .is_ok_and(|s| s.success());
    if !shown {
        eprintln!("steelmc-tray: {message} (notify-send couldn't show it)");
    }
}

fn finish(done: std::io::Result<String>) -> ExitCode {
    match done {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("steelmc-tray: {e}");
            ExitCode::FAILURE
        }
    }
}

fn autostart(state: &str) -> std::io::Result<String> {
    let entry = login::entry_path(&TRAY);
    let named = |e: std::io::Error| std::io::Error::new(e.kind(), format!("{}: {e}", entry.display()));
    match state {
        "on" => {
            login::turn_on(&TRAY, &entry, &std::env::current_exe()?).map_err(named)?;
            Ok("It will start at your next login.".to_owned())
        }
        "off" => {
            login::turn_off(&entry).map_err(named)?;
            Ok("It won't start at login any more.".to_owned())
        }
        _ => Ok(if entry.exists() { "on" } else { "off" }.to_owned()),
    }
}

fn stop() -> std::io::Result<String> {
    let stopped = instance::stop_the_running_one(&instance::socket_path(TRAY.file))?;
    Ok(if stopped { "Stopped." } else { "It isn't running." }.to_owned())
}

fn main() -> ExitCode {
    let args = Args::parse();
    match &args.command {
        Some(Action::Autostart { state }) => return finish(autostart(state)),
        Some(Action::Stop) => return finish(stop()),
        Some(Action::MouseApps { state: None }) => return finish(mouse_apps::run()),
        Some(Action::MouseApps { state: Some(state) }) => return finish(mouse_apps::turn(state)),
        Some(Action::Keep { state: None }) => return finish(keep::run()),
        Some(Action::Keep { state: Some(state) }) => return finish(keep::turn(state)),
        None => {}
    }
    let mut sources: Vec<Box<dyn Source>> = vec![
        Box::new(Aerox9),
        Box::new(Arctis9),
        Box::new(Covered { system: System::here(), definitions: Definitions::load() }),
    ];
    let mut read = || -> Vec<Reading> { sources.iter_mut().flat_map(|s| s.read()).collect() };
    if args.once {
        for line in lines(&read()) {
            println!("{line}");
        }
        return ExitCode::SUCCESS;
    }
    let socket = instance::socket_path(TRAY.file);
    match instance::become_the_only_one(&socket) {
        Ok(Some(listener)) => {
            std::thread::spawn(move || {
                instance::wait_for_stop(&listener, &socket);
                std::process::exit(0);
            });
        }
        Ok(None) => return finish(Ok("It's already running.".to_owned())),
        Err(e) => return finish(Err(e)),
    }
    let handle = match (Tray { lines: Vec::new(), icon: "input-mouse" }).spawn() {
        Ok(handle) => Some(handle),
        Err(e) => {
            eprintln!("steelmc-tray: no tray to show it in ({e}); low battery notifications still come.");
            None
        }
    };
    let mut alerts = Alerts::default();
    loop {
        let readings = read();
        if let Some(handle) = &handle {
            handle.update(|tray| {
                tray.lines = lines(&readings);
                tray.icon = icon(&readings);
            });
        }
        for message in alerts.check(&readings) {
            notify(&message);
        }
        std::thread::sleep(Duration::from_secs(args.interval.max(5)));
    }
}
