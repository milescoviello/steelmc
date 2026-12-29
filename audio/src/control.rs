use crate::cli::{self, Change};
use crate::pw::{Graph, SINK, SOURCE};
use crate::settings::{self, Settings};
use crate::system;
use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Control {
    pub program: PathBuf,
    pub settings: PathBuf,
    pub runtime: Result<PathBuf, String>,
    pub autostart: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub pid: u32,
    pub state: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub name: String,
    pub description: String,
}

impl Control {
    pub fn here(program: PathBuf) -> Control {
        let settings = settings::path();
        let config = settings.parent().and_then(|steelmc| steelmc.parent()).map(PathBuf::from).unwrap_or_default();
        Control {
            program,
            settings,
            runtime: system::runtime_dir(),
            autostart: config.join("autostart/steelmc-audio.desktop"),
        }
    }

    pub fn load(&self) -> Result<Settings, String> {
        Settings::load(&self.settings)
    }

    pub fn running(&self) -> Option<Running> {
        let dir = self.runtime.as_ref().ok()?;
        let pid = system::runner_pid(dir)?;
        let state = std::fs::read_to_string(dir.join("state.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
        Some(Running { pid, state })
    }

    pub fn change(&self, change: Change) -> Result<String, String> {
        let (new, said) = cli::change(&self.load()?, change);
        new.save(&self.settings)?;
        Ok(said)
    }

    pub fn turn_on(&self) -> Result<(), String> {
        self.keep_on(true)?;
        let dir = self.runtime.clone()?;
        if self.running().is_none() {
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let log = std::fs::File::create(dir.join("log")).map_err(|e| format!("{}: {e}", dir.display()))?;
            let mut command = Command::new(&self.program);
            command.arg("run").stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
            // its own process group, so closing the terminal or the app doesn't end it
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            let mut child = command.spawn().map_err(|e| format!("couldn't start {}: {e}", self.program.display()))?;
            // the app outlives it, and would otherwise keep it as a zombie
            std::thread::spawn(move || child.wait());
        }
        // give it a moment to find the headset, so what's shown next says where it plays
        wait_until(Duration::from_secs(3), || self.running().is_some_and(|r| r.has_reported()));
        Ok(())
    }

    pub fn turn_off(&self) -> Result<(), String> {
        self.keep_on(false)?;
        self.runtime.clone()?;
        if wait_until(Duration::from_secs(5), || self.running().is_none()) {
            Ok(())
        } else {
            Err("it's still running after 5 s; `steelmc-audio status` shows its process".to_owned())
        }
    }

    fn keep_on(&self, on: bool) -> Result<(), String> {
        Settings { on, ..self.load()? }.save(&self.settings)
    }

    pub fn starts_at_login(&self) -> bool {
        self.autostart.exists()
    }

    pub fn start_at_login(&self, on: bool) -> Result<(), String> {
        let done = if on {
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=SteelMC audio\nComment=Game and Chat outputs and EQ\n\
                 Exec={} run\nIcon=audio-headset\nTerminal=false\nNoDisplay=true\n",
                self.program.display()
            );
            self.autostart
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&self.autostart, entry))
        } else {
            match std::fs::remove_file(&self.autostart) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        };
        done.map_err(|e| format!("{}: {e}", self.autostart.display()))
    }
}

impl Running {
    fn has_reported(&self) -> bool {
        self.state.as_ref().is_some_and(|s| {
            s.get("running") == Some(&Value::Bool(true)) || s.get("note").is_some_and(|note| note != "")
        })
    }
}

pub fn graph() -> Result<Graph, String> {
    Graph::parse(&system::output("pw-dump", &[], Duration::from_secs(5))?)
}

pub fn outputs_and_mics(graph: &Graph) -> (Vec<Endpoint>, Vec<Endpoint>) {
    let of = |class| {
        graph
            .of_class(class)
            .map(|node| Endpoint { name: node.name.clone(), description: node.description.clone() })
            .collect()
    };
    (of(SINK), of(SOURCE))
}

fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while !done() {
        if started.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(name: &str) -> (Control, PathBuf) {
        let base = std::env::temp_dir().join(format!("steelmc-audio-control-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let control = Control {
            program: "/usr/bin/steelmc-audio".into(),
            settings: base.join("config/steelmc/audio.json"),
            runtime: Ok(base.join("run")),
            autostart: base.join("config/autostart/steelmc-audio.desktop"),
        };
        (control, base)
    }

    #[test]
    fn a_change_is_kept_and_leaves_the_rest_alone() {
        let (control, base) = control("change");
        assert_eq!(control.change(Change::Balance(-30)).unwrap().split(',').next(), Some("Balance: Game 100%"));
        control.change(Change::Mix(false)).unwrap();
        let kept = control.load().unwrap();
        assert_eq!((kept.balance, kept.mix, kept.on), (-30, false, false));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn starting_at_login_is_an_entry_that_comes_and_goes() {
        let (control, base) = control("login");
        control.start_at_login(false).unwrap();
        assert!(!control.starts_at_login());
        control.start_at_login(true).unwrap();
        assert!(std::fs::read_to_string(&control.autostart).unwrap().contains("Exec=/usr/bin/steelmc-audio run\n"));
        assert!(control.starts_at_login());
        control.start_at_login(false).unwrap();
        assert!(!control.starts_at_login());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_program_that_isnt_there_is_an_error() {
        let (mut control, base) = control("missing");
        control.program = base.join("steelmc-audio");
        assert!(control.turn_on().unwrap_err().starts_with("couldn't start"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn turning_it_off_while_it_isnt_running_keeps_it_off() {
        let (control, base) = control("off");
        Settings { on: true, ..Settings::default() }.save(&control.settings).unwrap();
        control.turn_off().unwrap();
        assert!(!control.load().unwrap().on);
        std::fs::remove_dir_all(base).unwrap();
    }
}
