use super::Setups;
use crate::tray::steelmc_tray;
use serde_json::Value;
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
        steelmc_tray(&["mouse-apps", "status"]).is_ok_and(|said| said == "on")
    }

    fn follow(&mut self, on: bool) -> Result<(), String> {
        steelmc_tray(&["mouse-apps", if on { "on" } else { "off" }]).map(drop)
    }
}
