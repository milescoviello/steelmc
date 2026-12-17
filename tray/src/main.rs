//! `steelmc-tray`: the battery of each SteelSeries wireless device in the tray, a look every minute, and a desktop
//! notification when one runs low. Without a tray on the desktop, the notifications still come.

use clap::{Parser, Subcommand};
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use ksni::{MenuItem, ToolTip};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;
use steelmc_devices::System;
use steelmc_devices::definitions::Definitions;
use steelmc_tray::alerts::Alerts;
use steelmc_tray::batteries::{Aerox9, Arctis9, Covered, Reading, Source};
use steelmc_tray::view::{icon, lines};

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
    /// start it at login, or stop doing so
    Autostart {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
}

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

/// A desktop notification, or the message on stderr where none can be shown.
fn notify(message: &str) {
    let shown = Command::new("notify-send")
        .args(["--app-name=SteelMC", "--icon=battery-low", "SteelMC", message])
        .status()
        .is_ok_and(|s| s.success());
    if !shown {
        eprintln!("steelmc-tray: {message} (notify-send couldn't show it)");
    }
}

fn autostart(state: &str) -> ExitCode {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"), PathBuf::from);
    let path = config.join("autostart/steelmc-tray.desktop");
    let done = if state == "on" {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("steelmc-tray"));
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=SteelMC tray\nComment=Battery of SteelSeries wireless devices\n\
             Exec={}\nIcon=input-mouse\nTerminal=false\n",
            exe.display()
        );
        path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, entry))
    } else {
        std::fs::remove_file(&path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    };
    match done {
        Ok(()) if state == "on" => println!("It will start at your next login."),
        Ok(()) => println!("It won't start at login any more."),
        Err(e) => {
            eprintln!("steelmc-tray: {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args = Args::parse();
    if let Some(Action::Autostart { state }) = &args.command {
        return autostart(state);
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
