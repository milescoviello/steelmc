use crate::definitions::{Covered, Definitions};
use crate::gear::{Gear, remembered};
use crate::scan::{VENDOR, children, read};
use crate::{Error, System};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use steelmc_common::Json;
use steelmc_hid::{OpenError, Transport};

/// Right after a plug-in its nodes and their permissions come a moment late, so the first failures mean nothing.
const FAILURES_BEFORE_SAYING: u32 = 3;

/// The address is new at every plug-in, so a replug between two looks is seen too.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Plugged {
    pid: String,
    port: PathBuf,
    address: Option<String>,
}

#[derive(Default)]
pub struct Keeper {
    done: HashSet<Plugged>,
    failures: HashMap<Plugged, u32>,
}

fn plugged_in(usb: &Path) -> Vec<Plugged> {
    children(usb, "")
        .into_iter()
        .filter(|port| read(&port.join("idVendor")).as_deref() == Some(VENDOR))
        .filter_map(|port| {
            let pid = read(&port.join("idProduct"))?.to_lowercase();
            Some(Plugged { pid, address: read(&port.join("devnum")), port })
        })
        .collect()
}

fn forgotten(pid: &str, covered: Covered<'_>, system: &System) -> Vec<(String, String)> {
    let last_set = remembered(&system.remembered, pid);
    let last_set = last_set.as_obj().unwrap_or_default().iter();
    last_set
        .filter(|(name, _)| covered.never_saves(name))
        .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
        .filter(|(name, value)| covered.default_of(name).and_then(Json::as_str) != Some(value))
        .collect()
}

impl Keeper {
    pub fn look<T: Transport>(
        &mut self,
        system: &System,
        definitions: &Definitions,
        mut open: impl FnMut(&Path) -> Result<T, OpenError>,
        pause: fn(Duration),
    ) -> Vec<String> {
        let there = plugged_in(&system.usb);
        self.done.retain(|device| there.contains(device));
        self.failures.retain(|device, _| there.contains(device));
        let mut problems = Vec::new();
        for device in there {
            if self.done.contains(&device) {
                continue;
            }
            match set_again(&device.pid, system, definitions, &mut open, pause) {
                Ok(()) => {
                    self.failures.remove(&device);
                    self.done.insert(device);
                }
                Err(why) => {
                    let failures = self.failures.entry(device).or_default();
                    *failures = failures.saturating_add(1);
                    if *failures == FAILURES_BEFORE_SAYING {
                        problems.push(why.to_string());
                    }
                }
            }
        }
        problems
    }

    pub fn power_may_have_been_lost(&mut self) {
        self.done.clear();
    }
}

fn set_again<T: Transport>(
    pid: &str,
    system: &System,
    definitions: &Definitions,
    open: impl FnOnce(&Path) -> Result<T, OpenError>,
    pause: fn(Duration),
) -> Result<(), Error> {
    let Some(covered) = definitions.find(pid) else { return Ok(()) };
    let settings = forgotten(pid, covered, system);
    if settings.is_empty() {
        return Ok(());
    }
    let mut gear = Gear::open(pid, covered, system, open, pause)?;
    for (name, value) in settings {
        gear.apply(&name, Some(&value))?;
    }
    Ok(())
}
