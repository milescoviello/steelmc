use super::input::at;
use super::{Detail, DevicesPage};
use steelmc_devices::check::{self, Look, Outcome, Restored, SKIPPED, Trial};
use steelmc_devices::definitions::Covered;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Offer(usize),
    Sending,
    Asking(usize),
    Measuring(usize),
    Done,
}

pub struct Guided {
    pub pid: String,
    pub saves: bool,
    pub experimental: bool,
    pub plan: Vec<(String, Result<Trial, String>)>,
    pub outcomes: Vec<(String, Outcome)>,
    pub stage: Stage,
}

impl Guided {
    fn advance(&mut self) {
        self.stage = check::next(&self.plan, &mut self.outcomes).map_or(Stage::Done, Stage::Offer);
    }

    pub fn trial(&self, index: usize) -> Option<&Trial> {
        self.plan.get(index).and_then(|(_, trial)| trial.as_ref().ok())
    }
}

impl DevicesPage {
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

    pub fn try_setting(&mut self) {
        let Some(guided) = self.guided.as_mut() else { return };
        let Stage::Offer(index) = guided.stage else { return };
        let Some(trial) = guided.trial(index).cloned() else { return };
        guided.stage = Stage::Sending;
        let pid = guided.pid.clone();
        self.submit(move |gear| {
            let sent = gear.apply(&pid, &trial.setting, trial.value.as_deref());
            Box::new(move |page: &mut DevicesPage| {
                let Some(guided) = page.guided.as_mut().filter(|g| g.stage == Stage::Sending) else {
                    if sent.is_ok() {
                        page.put_back_unasked(pid, &trial);
                    }
                    return;
                };
                match sent {
                    Ok(()) if trial.look == Look::NothingToSee => page.put_back(trial, None, None),
                    Ok(()) => guided.stage = Stage::Asking(index),
                    Err(e) => {
                        guided.outcomes.push((trial.setting, Outcome::Failed(e.to_string())));
                        guided.advance();
                    }
                }
            })
        });
    }

    pub fn skip_setting(&mut self) {
        let Some(guided) = self.guided.as_mut() else { return };
        let Stage::Offer(index) = guided.stage else { return };
        guided.outcomes.push((guided.plan[index].0.clone(), Outcome::NotTried(SKIPPED.to_owned())));
        guided.advance();
    }

    pub fn answer(&mut self, seen: Option<bool>) {
        let Some(guided) = self.guided.as_mut() else { return };
        let Stage::Asking(index) = guided.stage else { return };
        let Some(trial) = guided.trial(index).cloned() else { return };
        guided.stage = Stage::Sending;
        self.put_back(trial, seen, None);
    }

    pub fn measure(&mut self) {
        let Some(guided) = self.guided.as_mut() else { return };
        let Stage::Asking(index) = guided.stage else { return };
        let Some(trial) = guided.trial(index).cloned() else { return };
        let Look::PollingRate(wanted) = trial.look else { return };
        guided.stage = Stage::Measuring(index);
        let pid = guided.pid.clone();
        self.status.say("", "");
        self.submit(move |gear| {
            let measured = gear.measure_polling(&pid);
            Box::new(move |page: &mut DevicesPage| {
                let Some(guided) = page.guided.as_mut().filter(|g| g.stage == Stage::Measuring(index)) else { return };
                match measured {
                    Ok(hertz) => {
                        guided.stage = Stage::Sending;
                        page.put_back(trial, Some(check::rate_took(wanted, hertz)), Some(hertz));
                    }
                    Err(e) => {
                        guided.stage = Stage::Asking(index);
                        page.say_failed(&e);
                    }
                }
            })
        });
    }

    fn put_back(&mut self, trial: Trial, seen: Option<bool>, measured: Option<u32>) {
        let Some(guided) = self.guided.as_mut() else { return };
        let (setting, value) = match check::back_command(&trial) {
            Ok(command) => command,
            Err(back) => {
                guided.outcomes.push((trial.setting, Outcome::Sent { seen, back, measured }));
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
                guided.outcomes.push((trial.setting, Outcome::Sent { seen, back, measured }));
                guided.advance();
            })
        });
    }

    pub fn stop_check(&mut self) {
        let Some(guided) = self.guided.as_mut() else { return };
        if let Stage::Offer(_) = guided.stage {
            check::stop(&guided.plan, &mut guided.outcomes);
            guided.stage = Stage::Done;
        }
    }

    pub fn report_check(&mut self) {
        let (Some(guided), Some(found)) = (self.guided.as_ref(), self.current.clone()) else { return };
        let tried = check::tried_text(&guided.plan, &guided.outcomes);
        self.submit(move |gear| {
            let url = gear.check_report_url(&found, &tried);
            Box::new(move |page: &mut DevicesPage| page.opened_report(url))
        });
    }

    pub fn end_check(&mut self) {
        let Some(guided) = self.guided.take() else { return };
        let (Stage::Asking(index) | Stage::Measuring(index)) = guided.stage else { return };
        if let Some(trial) = guided.trial(index) {
            self.put_back_unasked(guided.pid.clone(), trial);
        }
    }

    fn put_back_unasked(&mut self, pid: String, trial: &Trial) {
        let Ok((setting, value)) = check::back_command(trial) else { return };
        self.submit(move |gear| {
            let back = gear.apply(&pid, &setting, value.as_deref());
            Box::new(move |page: &mut DevicesPage| {
                if let Err(e) = back {
                    page.say_failed(&e);
                }
            })
        });
    }
}
