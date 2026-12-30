use super::Setups;
use serde_json::Value;
use std::process::{Command, Stdio};
use steelmc_focus::Window;
use steelmc_setups::Store;
use steelmc_setups::mice::{Mice, Real};

pub struct Here(Real);

impl Here {
    pub fn new() -> Here {
        Here(Real::default())
    }
}

impl Default for Here {
    fn default() -> Here {
        Here::new()
    }
}

fn helper(state: &str) -> Result<String, String> {
    let out = Command::new(crate::installed("steelmc-tray"))
        .args(["mouse-apps", state])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("steelmc-tray couldn't start: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let last = said.trim().lines().last().unwrap_or("steelmc-tray failed.");
    Err(last.strip_prefix("steelmc-tray: ").unwrap_or(last).to_owned())
}

impl Setups for Here {
    fn load(&mut self) -> Result<Store, String> {
        Store::load(&steelmc_setups::path())
    }

    fn keep(&mut self, store: &Store) -> Result<(), String> {
        store.save(&steelmc_setups::path())
    }

    fn current(&mut self, id: &str) -> Result<Value, String> {
        self.0.current(id)
    }

    fn apply(&mut self, id: &str, setup: &Value) -> Result<(), String> {
        self.0.apply(id, setup)
    }

    fn open_apps(&mut self) -> Result<Vec<Window>, String> {
        steelmc_focus::open_apps()
    }

    fn follows(&mut self) -> bool {
        helper("status").is_ok_and(|said| said == "on")
    }

    fn follow(&mut self, on: bool) -> Result<(), String> {
        helper(if on { "on" } else { "off" }).map(drop)
    }
}
