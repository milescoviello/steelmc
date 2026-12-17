//! A guided check from the Other devices page: each setting the device's definition has is tried with its owner
//! watching, one at a time, and put back; then the results go into a report. Nothing is saved to the device.

use super::input::at;
use super::{Detail, DevicesPage};
use steelmc_devices::check::{self, Outcome, Restored, SKIPPED, Trial};
use steelmc_devices::definitions::Covered;

/// Where a check is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Showing the setting it would try next, for Try it, Skip or Stop.
    Offer(usize),
    /// Waiting for the device.
    Sending,
    /// Sent: waiting for the owner to say whether it took.
    Asking(usize),
    Done,
}

pub struct Guided {
    pub pid: String,
    /// The device has a save command, so whatever is left changed comes back when it loses power.
    pub saves: bool,
    /// Nobody has reported its settings working on a real one yet.
    pub experimental: bool,
    pub plan: Vec<(String, Result<Trial, String>)>,
    pub outcomes: Vec<(String, Outcome)>,
    pub stage: Stage,
}

impl Guided {
    fn advance(&mut self) {
        self.stage = check::next(&self.plan, &mut self.outcomes).map_or(Stage::Done, Stage::Offer);
    }

    /// The setting a stage is about.
    pub fn trial(&self, index: usize) -> Option<&Trial> {
        self.plan.get(index).and_then(|(_, trial)| trial.as_ref().ok())
    }
}

impl DevicesPage {
    /// Starts a check of the device on the right.
    pub fn start_check(&mut self) {
        let Detail::Settings { pid, can_save, .. } = &self.detail else { return };
        let Some((_, family, product)) = self.covering(pid) else { return };
        let plan = check::plan(Covered { family, product }, &(self.remembered)(pid));
        let experimental = !at(product, "tested_in").truthy();
        let mut guided =
            Guided { pid: pid.clone(), saves: *can_save, experimental, plan, outcomes: Vec::new(), stage: Stage::Done };
        guided.advance();
        self.guided = Some(guided);
    }

    /// Sends the setting on offer.
    pub fn try_setting(&mut self) {
        let Some(guided) = self.guided.as_mut() else { return };
        let Stage::Offer(index) = guided.stage else { return };
        let Some(trial) = guided.trial(index).cloned() else { return };
        guided.stage = Stage::Sending;
        let pid = guided.pid.clone();
        self.submit(move |gear| {
            let sent = gear.apply(&pid, &trial.setting, trial.value.as_deref());
            Box::new(move |page: &mut DevicesPage| {
                let Some(guided) = page.guided.as_mut() else { return };
                match sent {
                    Ok(()) => guided.stage = Stage::Asking(index),
                    Err(e) => {
                        guided.outcomes.push((trial.setting, Outcome::Failed(e.to_string())));
                        guided.advance();
                    }
                }
            })
        });
    }

    /// Leaves the setting on offer as it is.
    pub fn skip_setting(&mut self) {
        let Some(guided) = self.guided.as_mut() else { return };
        let Stage::Offer(index) = guided.stage else { return };
        guided.outcomes.push((guided.plan[index].0.clone(), Outcome::NotTried(SKIPPED.to_owned())));
        guided.advance();
    }

    /// What the owner saw (None when they couldn't tell), then the setting goes back.
    pub fn answer(&mut self, seen: Option<bool>) {
        let Some(guided) = self.guided.as_mut() else { return };
        let Stage::Asking(index) = guided.stage else { return };
        let Some(trial) = guided.trial(index).cloned() else { return };
        guided.stage = Stage::Sending;
        self.put_back(trial, seen);
    }

    fn put_back(&mut self, trial: Trial, seen: Option<bool>) {
        let Some(guided) = self.guided.as_mut() else { return };
        let (setting, value) = match check::back_command(&trial) {
            Ok(command) => command,
            Err(back) => {
                guided.outcomes.push((trial.setting, Outcome::Sent { seen, back }));
                guided.advance();
                return;
            }
        };
        let pid = guided.pid.clone();
        self.submit(move |gear| {
            let back = gear.apply(&pid, &setting, value.as_deref());
            let back = back.map_or_else(|e| Restored::Failed(e.to_string()), |()| Restored::Done);
            Box::new(move |page: &mut DevicesPage| {
                let Some(guided) = page.guided.as_mut() else { return };
                guided.outcomes.push((trial.setting, Outcome::Sent { seen, back }));
                guided.advance();
            })
        });
    }

    /// Stops trying: everything left is marked as not tried.
    pub fn stop_check(&mut self) {
        let Some(guided) = self.guided.as_mut() else { return };
        if let Stage::Offer(_) = guided.stage {
            check::stop(&guided.plan, &mut guided.outcomes);
            guided.stage = Stage::Done;
        }
    }

    /// Opens a new issue in the browser with the results and the device report filled in.
    pub fn report_check(&mut self) {
        let (Some(guided), Some(found)) = (self.guided.as_ref(), self.current.clone()) else { return };
        let tried = check::tried_text(&guided.plan, &guided.outcomes);
        self.submit(move |gear| {
            let url = gear.check_report_url(&found, &tried);
            Box::new(move |page: &mut DevicesPage| page.opened_report(url))
        });
    }

    /// Back to the device's settings. A setting still waiting for an answer goes back first.
    pub fn end_check(&mut self) {
        if let Some(Guided { stage: Stage::Asking(index), .. }) = self.guided {
            if let Some(trial) = self.guided.as_ref().and_then(|g| g.trial(index)).cloned() {
                self.put_back(trial, None);
            }
        }
        self.guided = None;
    }
}
