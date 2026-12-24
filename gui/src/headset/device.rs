//! The real transmitter, through the arctis crate: opened for each call, so `arctis` in a terminal can use it too.

use super::{Call, HeadsetDevice};
use arctis::{Arctis, Error};
use serde_json::{Map, Value, json};

pub struct Arctis9;

fn value(json: &steelmc_common::Json) -> Value {
    serde_json::from_str(&json.dumps()).expect("arctis writes valid JSON")
}

impl HeadsetDevice for Arctis9 {
    fn elsewhere(&mut self) -> Option<String> {
        crate::other::device::elsewhere("headset")
    }

    fn read(&mut self) -> Result<Value, Error> {
        let mut h = Arctis::open()?;
        h.ready()?;
        let versions: Map<String, Value> =
            h.versions()?.into_iter().map(|(part, version)| (part.to_owned(), Value::from(version))).collect();
        Ok(json!({
            "status": value(&h.status()?.to_json()),
            "versions": versions,
            "sidetone": h.sidetone()?,
            "mic": h.mic()?,
            "surround": h.surround()?,
            "preset": h.eq_preset()?,
            "bands": h.eq_bands()?,
            "sleep": h.sleep_seconds()?,
        }))
    }

    fn status(&mut self) -> Result<Value, Error> {
        Ok(value(&Arctis::open()?.status()?.to_json()))
    }

    fn call(&mut self, call: &Call) -> Result<(), Error> {
        let mut h = Arctis::open()?;
        h.ready()?;
        match call {
            Call::SetSidetone(db) => h.set_sidetone(*db),
            Call::SetMic(db) => h.set_mic(i8::try_from(*db).map_err(|_| Error(format!("No mic gain of {db} dB.")))?),
            Call::SetSurround(on) => h.set_surround(*on),
            Call::SetSleep(seconds) => {
                h.set_sleep(u16::try_from(*seconds).map_err(|_| Error(format!("No sleep time of {seconds} s.")))?)
            }
            Call::SetEqPreset(preset) => h.set_eq_preset(*preset),
            Call::SetEqBands(dbs) => h.set_eq_bands(dbs),
            Call::Save => h.save(),
        }
    }
}
