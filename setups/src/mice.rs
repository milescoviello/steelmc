use aerox::Aerox;
use serde_json::{Value, json};
use steelmc_devices::System;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::gear::{Gear, remembered};
use steelmc_hid::Hidraw;

pub const AEROX_9: &str = "aerox9";
const AEROX_9_IDS: [&str; 4] = ["1858", "185a", "1874", "1876"];

pub trait Mice {
    fn plugged_in(&mut self) -> Vec<String>;
    /// Only what steelmc set can be known for a mouse that isn't asked for its settings.
    fn current(&mut self, id: &str) -> Result<Value, String>;
    fn apply(&mut self, id: &str, setup: &Value) -> Result<(), String>;
}

pub fn id_of(pid: &str) -> &str {
    if AEROX_9_IDS.contains(&pid) { AEROX_9 } else { pid }
}

pub struct Real {
    system: System,
    definitions: Definitions,
}

impl Default for Real {
    fn default() -> Real {
        Real { system: System::here(), definitions: Definitions::load() }
    }
}

fn aerox_9() -> Result<Aerox<Hidraw>, aerox::Error> {
    let mut mouse = Aerox::open()?;
    mouse.ready()?;
    Ok(mouse)
}

impl Mice for Real {
    fn plugged_in(&mut self) -> Vec<String> {
        let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default().trim().to_owned();
        let devices = std::fs::read_dir(&self.system.usb).into_iter().flatten().flatten().map(|entry| entry.path());
        let steelseries = devices.filter(|device| read(device.join("idVendor")) == "1038");
        steelseries.map(|device| id_of(&read(device.join("idProduct"))).to_owned()).collect()
    }

    fn current(&mut self, id: &str) -> Result<Value, String> {
        if id == AEROX_9 {
            let backup = aerox_9().and_then(|mut mouse| mouse.backup()).map_err(|e| e.to_string())?;
            return serde_json::from_str(&backup.dumps()).map_err(|e| e.to_string());
        }
        let set_here = remembered(&self.system.remembered, id);
        let set_here: Vec<Value> = set_here
            .as_obj()
            .unwrap_or_default()
            .iter()
            .map(|(name, value)| json!([name, value.truthy().then(|| value.py_str())]))
            .collect();
        if set_here.is_empty() {
            return Err("Nothing was set on this mouse here yet, so there's nothing to save.".to_owned());
        }
        Ok(Value::Array(set_here))
    }

    fn apply(&mut self, id: &str, setup: &Value) -> Result<(), String> {
        if id == AEROX_9 {
            return aerox_9().and_then(|mut mouse| mouse.restore(setup)).map_err(|e| e.to_string());
        }
        let covered =
            self.definitions.find(id).ok_or_else(|| format!("No definition here covers the product {id}."))?;
        let mut gear =
            Gear::open(id, covered, &self.system, Hidraw::open, std::thread::sleep).map_err(|e| e.to_string())?;
        for setting in setup.as_array().into_iter().flatten() {
            let Some(name) = setting[0].as_str().filter(|name| !covered.saves(name)) else { continue };
            gear.set(name, setting[1].as_str()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
