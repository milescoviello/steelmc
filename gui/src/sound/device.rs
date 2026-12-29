use super::{Heard, SoundDevice};
use std::path::PathBuf;
use steelmc_audio::cli::Change;
use steelmc_audio::control::{Control, graph, outputs_and_mics};

pub struct Pipewire(Control);

impl Pipewire {
    pub fn here() -> Pipewire {
        let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("steelmc-audio")));
        let program = beside.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("steelmc-audio"));
        Pipewire(Control::here(program))
    }
}

impl SoundDevice for Pipewire {
    fn hear(&mut self) -> Result<Heard, String> {
        let (outputs, mics) = outputs_and_mics(&graph()?);
        Ok(Heard {
            settings: self.0.load()?,
            running: self.0.running(),
            outputs,
            mics,
            at_login: self.0.starts_at_login(),
        })
    }

    fn turn(&mut self, on: bool) -> Result<(), String> {
        if on { self.0.turn_on() } else { self.0.turn_off() }
    }

    fn change(&mut self, change: Change) -> Result<(), String> {
        self.0.change(change).map(|_| ())
    }

    fn start_at_login(&mut self, on: bool) -> Result<(), String> {
        self.0.start_at_login(on)
    }
}
