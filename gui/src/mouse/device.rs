//! The real mouse, through the aerox crate: opened for each call, so `aerox` in a terminal can use it in between.

use super::{Call, MouseDevice};
use aerox::device::{LightingChange, dpi_json, lighting_json, reactive_json};
use aerox::{Aerox, Error, cli};
use serde_json::{Value, json};
use steelmc_hid::Hidraw;

pub struct Aerox9;

fn open() -> Result<Aerox<Hidraw>, Error> {
    let mut mouse = Aerox::open()?;
    mouse.ready()?;
    Ok(mouse)
}

fn value(json: &steelmc_common::Json) -> Value {
    serde_json::from_str(&json.dumps()).expect("aerox writes valid JSON")
}

impl MouseDevice for Aerox9 {
    fn elsewhere(&mut self) -> Option<String> {
        crate::other::device::elsewhere("mouse")
    }

    fn read(&mut self) -> Result<Value, Error> {
        let mut m = open()?;
        let (index, hz) = m.polling()?;
        Ok(json!({
            "connection": m.kind,
            "firmware": m.string(0xD0, 0)?,
            "battery": value(&cli::battery_json(m.battery()?)),
            "polling": value(&cli::polling_json(index, hz)),
            "dpi": value(&dpi_json(&m.dpi()?)),
            "sleep_ms": m.sleep_ms()?,
            "low_power": m.low_power()?,
            "lighting": value(&lighting_json(&m.lighting()?)),
            "reactive": value(&reactive_json(&m.reactive()?)),
            "buttons": value(&cli::buttons_json(&m.button_records()?)),
            "backup": value(&m.backup()?),
        }))
    }

    fn battery(&mut self) -> Result<Value, Error> {
        Ok(value(&cli::battery_json(open()?.battery()?)))
    }

    fn call(&mut self, call: &Call) -> Result<Value, Error> {
        let mut m = open()?;
        match call {
            Call::SetStage(stage) => m.set_stage(*stage)?,
            Call::SetDpi(dpis, current) => m.set_dpi(dpis, *current)?,
            Call::SetPolling(hz) => m.set_polling(u32::try_from(*hz).unwrap_or(0))?,
            Call::SetSleepMs(ms) => m.set_sleep_ms(*ms)?,
            Call::SetLowPower(on) => m.set_low_power(*on)?,
            Call::SetLighting { brightness, idle_brightness, smart, idle_timeout_ms } => {
                m.set_lighting(LightingChange {
                    brightness: Some(*brightness),
                    idle_brightness: Some(*idle_brightness),
                    smart: Some(*smart),
                    idle_timeout_ms: Some(*idle_timeout_ms),
                })?;
            }
            Call::SetReactive { enabled, random, color } => {
                m.set_reactive(Some(*enabled), Some(*random), Some(color))?;
            }
            Call::SetZoneColors(zone, color) => {
                m.set_zone_colors(&[(*zone as u8, aerox::protocol::parse_color(color)?)])?;
            }
            Call::ClearZoneColors => m.clear_zone_colors()?,
            Call::Bind(name, record) => {
                let index = aerox::protocol::record_index(name)?;
                let mut records = m.button_records()?;
                records[index * 5..index * 5 + 5].copy_from_slice(record);
                m.set_records(&records)?;
            }
            Call::Buttons => return Ok(value(&cli::buttons_json(&m.button_records()?))),
            Call::Save => m.save("all")?,
        }
        Ok(Value::Null)
    }

    fn undo(&mut self, backup: &Value) -> Result<(), Error> {
        let mut m = open()?;
        m.restore(backup)?;
        m.clear_zone_colors()
    }
}
