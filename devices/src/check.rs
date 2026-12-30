use crate::definitions::{Covered, saves_itself};
use crate::encode::{frames, parse_color};
use crate::gear::Gear;
use crate::polling::nearest;
use crate::{Error, VERSION};
use steelmc_common::Json;
use steelmc_hid::Transport;

pub trait Owner {
    fn say(&mut self, text: &str);
    fn ask(&mut self, question: &str) -> Option<String>;
    fn measure_polling(&mut self) -> Result<u32, Error>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Back {
    Value(String, &'static str),
    Lighting(String),
    Nothing,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    pub setting: String,
    pub label: String,
    pub value: Option<String>,
    pub back: Back,
    pub look: Look,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Ask(String),
    PollingRate(u32),
    NothingToSee,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restored {
    Done,
    Failed(String),
    NotNeeded,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent { seen: Option<bool>, back: Restored, measured: Option<u32> },
    Failed(String),
    NotTried(String),
}

const RAINBOW: &str = "rainbow effect";
const DEFAULT_LIGHTING: &str = "default lighting";
const LIGHTING: [&str; 6] = ["color", "zones", "gradient", "gradient2", "reactive_color", "color_split"];

pub fn plan(covered: Covered<'_>, last_set: &Json) -> Vec<(String, Result<Trial, String>)> {
    let settings = covered.family.get("settings").and_then(Json::as_obj).unwrap_or_default();
    let reset = lighting_reset(settings);
    let mouse = covered.family.get("kind").and_then(Json::as_str) == Some("mouse");
    let trial = |(name, spec): &(String, Json)| {
        let trial = trial(name, spec, last_set, reset.as_deref());
        (name.clone(), trial.map(|t| if mouse { measured_when_a_rate(t) } else { t }))
    };
    let mut settings: Vec<_> = settings.iter().collect();
    if mouse {
        settings.sort_by_key(|(_, spec)| turn(spec));
    }
    settings.into_iter().map(trial).collect()
}

/// The default lighting shows only on lights with no colour sent to them, and the rainbow effect takes the colours off
/// (#127). Both come before the colours, whose own steps put the last ones back.
fn turn(spec: &Json) -> u8 {
    match lower_label(spec).as_str() {
        RAINBOW => 0,
        DEFAULT_LIGHTING => 1,
        _ => 2,
    }
}

fn lower_label(spec: &Json) -> String {
    spec.get("label").map(Json::py_str).unwrap_or_default().to_lowercase()
}

fn lighting_reset(settings: &[(String, Json)]) -> Option<String> {
    settings.iter().find_map(|(name, spec)| {
        let label = spec.get("label").map(Json::py_str).unwrap_or_default();
        (kind(spec) == "action" && label.starts_with("Back to the")).then(|| name.clone())
    })
}

fn kind(spec: &Json) -> String {
    spec.get("type").map(Json::py_str).unwrap_or_default()
}

fn is_lighting(spec: &Json) -> bool {
    let label = lower_label(spec);
    LIGHTING.contains(&kind(spec).as_str())
        || (kind(spec) == "per_key" && spec.get("value").and_then(Json::as_str) == Some("color"))
        || (kind(spec) == "action" && label.contains("rainbow"))
}

fn trial(name: &str, spec: &Json, last_set: &Json, reset: Option<&str>) -> Result<Trial, String> {
    if saves_itself(spec) {
        return Err(SAVES_ITSELF.to_owned());
    }
    let label = spec.get("label").map_or_else(|| name.to_owned(), Json::py_str);
    let set_here = last_set.get(name).filter(|v| v.truthy()).map(|v| (v.py_str(), "last set here"));
    let known = set_here.clone().or_else(|| spec.get("default").map(|v| (v.py_str(), "its default")));
    let value = try_value(spec, known.as_ref().map(|(v, _)| v.as_str()))?;
    if let Err(e) = frames(spec, value.as_deref()) {
        return Err(format!("not tried: the value it would try doesn't fit ({e})"));
    }
    let lighting_back = reset.filter(|r| *r != name && is_lighting(spec)).map(|r| Back::Lighting(r.to_owned()));
    let back = if kind(spec) == "action" {
        lighting_back.unwrap_or(if is_lighting(spec) && reset != Some(name) { Back::Unknown } else { Back::Nothing })
    } else if set_here.is_none() && lighting_back.is_some() {
        // the saved lighting is what was showing, more likely than the definition's default
        lighting_back.unwrap_or(Back::Unknown)
    } else {
        known.map_or(Back::Unknown, |(v, why)| Back::Value(v, why))
    };
    let look = look(spec, &label, value.as_deref());
    Ok(Trial { setting: name.to_owned(), label, value, back, look })
}

fn look(spec: &Json, label: &str, value: Option<&str>) -> Look {
    let label = label.to_lowercase();
    let Some(value) = value else {
        let question = if label == RAINBOW { "Do the lights show the rainbow?" } else { "Did that happen?" };
        return Look::Ask(question.to_owned());
    };
    if label.contains("polling rate") || label.contains("timer") || label.contains("minutes") {
        return Look::NothingToSee;
    }
    Look::Ask(if kind(spec) == "reactive_color" {
        format!("Click its buttons: do the lights react in {value}?")
    } else if label == RAINBOW {
        format!("Do these lights show the rainbow: {value}?")
    } else if label == DEFAULT_LIGHTING {
        let change = if value == "off" { "go dark".to_owned() } else { format!("change to {value}") };
        format!(
            "This shows only on lights that got no colour since the mouse was turned on or the rainbow effect ran. Did \
             those {change}?"
        )
    } else {
        format!("Did it change to {value}?")
    })
}

fn measured_when_a_rate(trial: Trial) -> Trial {
    let rate = trial.value.as_deref().and_then(|v| v.parse().ok());
    match rate {
        Some(hertz) if trial.label.to_lowercase().contains("polling rate") => {
            Trial { look: Look::PollingRate(hertz), ..trial }
        }
        _ => trial,
    }
}

const RATES: [u32; 6] = [125, 250, 500, 1000, 2000, 4000];

pub fn rate_took(wanted: u32, measured: u32) -> bool {
    nearest(measured, &RATES) == Some(wanted)
}

pub const KEEP_MOVING: &str = "keep moving the mouse in quick circles for a few seconds";

fn colour_unlike(now: Option<&str>) -> &'static str {
    let Ok(now) = parse_color(now) else { return "ff0000" };
    let distance = |colour: &str| {
        let colour = parse_color(Some(colour)).expect("a colour written here");
        now.iter().zip(colour).map(|(a, b)| i32::from(a.abs_diff(b)).pow(2)).sum::<i32>()
    };
    ["ff0000", "00ff00", "0000ff"].into_iter().rev().max_by_key(|c| distance(c)).expect("three colours")
}

fn try_value(spec: &Json, now: Option<&str>) -> Result<Option<String>, String> {
    let colour = || colour_unlike(now);
    match kind(spec).as_str() {
        "choice" if lower_label(spec) == DEFAULT_LIGHTING && now != Some("off") => Ok(Some("off".to_owned())),
        "choice" => other_name(spec.get("choices"), now).map(Some),
        "number" | "number_choice" => nudge(spec, now).map(Some),
        "color" | "zones" | "reactive_color" | "color_split" => Ok(Some(colour().to_owned())),
        "per_key" if spec.get("value").and_then(Json::as_str) == Some("color") => Ok(Some(colour().to_owned())),
        "per_key" => other_name(spec.get("values"), now).map(Some),
        "gradient" | "gradient2" => Ok(Some("1000ms:ff0000@0,0000ff@50".to_owned())),
        "dpi_stages" => nudge_first_stage(spec, now).map(Some),
        "eq" => {
            let bands = spec.get("bands").and_then(Json::as_i64).unwrap_or(0).max(1);
            let rest = vec!["0"; usize::try_from(bands - 1).unwrap_or(0)];
            Ok(Some(std::iter::once("2").chain(rest).collect::<Vec<_>>().join(",")))
        }
        "action" => Ok(None),
        "buttons" => Err("not tried: a test mapping could leave a button doing nothing".to_owned()),
        other => Err(format!("not tried: the guided check can't try a {other} setting yet")),
    }
}

fn other_name(names: Option<&Json>, now: Option<&str>) -> Result<String, String> {
    let names: Vec<&str> = names.and_then(Json::as_obj).unwrap_or_default().iter().map(|(n, _)| n.as_str()).collect();
    let at = now.and_then(|now| names.iter().position(|n| n.eq_ignore_ascii_case(now)));
    let pick = match at {
        Some(i) => names.get(i + 1).or_else(|| names.first()),
        None => names.first(),
    };
    pick.filter(|p| Some(**p) != now).map(|p| (*p).to_owned()).ok_or_else(|| "not tried: it has one value".to_owned())
}

fn nudge(spec: &Json, now: Option<&str>) -> Result<String, String> {
    let (low, high, step) = range(spec).ok_or_else(|| "not tried: its range isn't in the definition".to_owned())?;
    let now = now.and_then(|n| n.trim().parse::<f64>().ok());
    let next = match now {
        Some(now) if now + step <= high => now + step,
        Some(now) => now - step,
        None => low + (((high - low) / step) / 2.0).floor() * step,
    };
    Ok(whole(next))
}

fn nudge_first_stage(spec: &Json, now: Option<&str>) -> Result<String, String> {
    let (_, high, step) = range(spec).ok_or_else(|| "not tried: its range isn't in the definition".to_owned())?;
    let now = now.ok_or_else(|| "not tried: nothing to start from".to_owned())?;
    let mut stages: Vec<f64> = now.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let first = stages.first_mut().ok_or_else(|| "not tried: nothing to start from".to_owned())?;
    *first = if *first + step <= high { *first + step } else { *first - step };
    Ok(stages.into_iter().map(whole).collect::<Vec<_>>().join(", "))
}

fn range(spec: &Json) -> Option<(f64, f64, f64)> {
    let input = spec.get("input")?.as_list()?;
    let number = |i: usize| input.get(i).and_then(Json::as_f64);
    Some((number(0)?, number(1)?, number(2).filter(|s| *s > 0.0)?))
}

fn whole(n: f64) -> String {
    if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n}") }
}

pub fn read_all<T: Transport>(gear: &mut Gear<'_, T>, product: &Json) -> Vec<(&'static str, Result<Json, String>)> {
    vec![
        ("firmware", gear.firmware().map_err(|e| e.to_string())),
        ("battery", gear.battery().map_err(|e| e.to_string())),
        ("status", gear.status(product).map_err(|e| e.to_string())),
    ]
}

pub fn run<T: Transport>(
    gear: &mut Gear<'_, T>,
    plan: &[(String, Result<Trial, String>)],
    owner: &mut dyn Owner,
) -> Vec<(String, Outcome)> {
    let mut stopped = false;
    let mut outcomes = Vec::new();
    for (i, (name, trial)) in plan.iter().enumerate() {
        let outcome = match trial {
            Err(why) => Outcome::NotTried(why.clone()),
            Ok(_) if stopped => Outcome::NotTried(STOPPED.to_owned()),
            Ok(trial) => {
                owner.say(&format!("\n{}/{} {}", i + 1, plan.len(), describe(trial, gear.has_save())));
                try_one(gear, trial, owner).unwrap_or_else(|| {
                    stopped = true;
                    Outcome::NotTried(STOPPED.to_owned())
                })
            }
        };
        outcomes.push((name.clone(), outcome));
    }
    outcomes
}

pub const STOPPED: &str = "not tried: the check was stopped";
pub const SKIPPED: &str = "not tried: skipped";
pub const SAVES_ITSELF: &str = "not tried: the device saves this one at once, and the check saves nothing";

pub fn next(plan: &[(String, Result<Trial, String>)], outcomes: &mut Vec<(String, Outcome)>) -> Option<usize> {
    while let Some((name, trial)) = plan.get(outcomes.len()) {
        match trial {
            Ok(_) => return Some(outcomes.len()),
            Err(why) => outcomes.push((name.clone(), Outcome::NotTried(why.clone()))),
        }
    }
    None
}

pub fn stop(plan: &[(String, Result<Trial, String>)], outcomes: &mut Vec<(String, Outcome)>) {
    for (name, trial) in &plan[outcomes.len().min(plan.len())..] {
        let why = trial.as_ref().err().cloned().unwrap_or_else(|| STOPPED.to_owned());
        outcomes.push((name.clone(), Outcome::NotTried(why)));
    }
}

pub fn describe(trial: &Trial, saves: bool) -> String {
    let what = match &trial.value {
        Some(value) => format!("sets it to {value}"),
        None => "runs it".to_owned(),
    };
    let after = match &trial.back {
        Back::Value(value, why) => format!(", then puts it back to {value} ({why})"),
        Back::Lighting(_) => ", then puts the saved lighting back".to_owned(),
        Back::Nothing => String::new(),
        Back::Unknown if saves => {
            ". There's nothing known to put back: it stays until the device loses power".to_owned()
        }
        Back::Unknown => ". There's nothing known to put back: it stays until you set it again".to_owned(),
    };
    format!("{} ({}): {what}{after}.", trial.label, trial.setting)
}

fn measured_with(owner: &mut dyn Owner) -> Option<u32> {
    loop {
        let answer = owner.ask(&format!("Press Enter to measure it, and {KEEP_MOVING}. [Y/n] "))?;
        if answer.trim().to_lowercase().starts_with('n') {
            return None;
        }
        match owner.measure_polling() {
            Ok(hertz) => {
                owner.say(&format!("Measured {hertz} Hz."));
                return Some(hertz);
            }
            Err(e) => owner.say(&e.to_string()),
        }
    }
}

fn try_one<T: Transport>(gear: &mut Gear<'_, T>, trial: &Trial, owner: &mut dyn Owner) -> Option<Outcome> {
    let answer = owner.ask("Try it? [Y/n/q] ")?.trim().to_lowercase();
    if answer.starts_with('q') {
        return None;
    }
    if answer.starts_with('n') {
        return Some(Outcome::NotTried(SKIPPED.to_owned()));
    }
    if let Err(e) = gear.apply(&trial.setting, trial.value.as_deref()) {
        return Some(Outcome::Failed(e.to_string()));
    }
    let mut measured = None;
    let seen = match &trial.look {
        Look::Ask(question) => owner.ask(&format!("{question} [y/n/?] ")).and_then(|a| {
            let answer = a.trim().to_lowercase();
            (answer.starts_with(['y', 'n'])).then(|| answer.starts_with('y'))
        }),
        Look::PollingRate(wanted) => {
            measured = measured_with(owner);
            measured.map(|hertz| rate_took(*wanted, hertz))
        }
        Look::NothingToSee => {
            owner.say("Sent. There's nothing to see of this one.");
            None
        }
    };
    Some(Outcome::Sent { seen, back: put_back(gear, trial), measured })
}

pub fn back_command(trial: &Trial) -> Result<(String, Option<String>), Restored> {
    match &trial.back {
        Back::Value(value, _) => Ok((trial.setting.clone(), Some(value.clone()))),
        Back::Lighting(action) => Ok((action.clone(), None)),
        Back::Nothing => Err(Restored::NotNeeded),
        Back::Unknown => Err(Restored::Unknown),
    }
}

fn put_back<T: Transport>(gear: &mut Gear<'_, T>, trial: &Trial) -> Restored {
    match back_command(trial) {
        Ok((setting, value)) => {
            gear.apply(&setting, value.as_deref()).map_or_else(|e| Restored::Failed(e.to_string()), |_| Restored::Done)
        }
        Err(restored) => restored,
    }
}

pub fn tried_text(plan: &[(String, Result<Trial, String>)], outcomes: &[(String, Outcome)]) -> String {
    format!("Guided check with steelmc {VERSION}:\n\n{}", results_table(plan, outcomes))
}

pub fn result_rows(plan: &[(String, Result<Trial, String>)], outcomes: &[(String, Outcome)]) -> Vec<[String; 4]> {
    let mut rows = Vec::new();
    for ((name, trial), (_, outcome)) in plan.iter().zip(outcomes) {
        let tried =
            trial.as_ref().ok().map_or_else(String::new, |t| t.value.clone().unwrap_or_else(|| "ran it".into()));
        let (took, back) = match outcome {
            Outcome::Sent { seen, back, measured } => {
                let took = seen_word(*seen, trial);
                let took = measured.map_or_else(|| took.to_owned(), |hertz| format!("{took}, measured {hertz} Hz"));
                (took, restored_word(back, trial))
            }
            Outcome::Failed(e) => (format!("failed: {e}"), String::new()),
            Outcome::NotTried(why) => (why.clone(), String::new()),
        };
        rows.push([name.clone(), tried, took, back]);
    }
    rows
}

pub fn results_table(plan: &[(String, Result<Trial, String>)], outcomes: &[(String, Outcome)]) -> String {
    let mut lines = vec!["| Setting | Tried | Took? | Put back |".to_owned(), "|---|---|---|---|".to_owned()];
    lines.extend(result_rows(plan, outcomes).iter().map(|[a, b, c, d]| format!("| {a} | {b} | {c} | {d} |")));
    lines.join("\n")
}

fn seen_word(seen: Option<bool>, trial: &Result<Trial, String>) -> &'static str {
    match seen {
        None => match trial.as_ref().map(|t| &t.look) {
            Ok(Look::NothingToSee) => "sent, nothing to see",
            Ok(Look::PollingRate(_)) => "sent, not measured",
            _ => "couldn't tell",
        },
        Some(true) => "yes",
        Some(false) => "no",
    }
}

fn restored_word(restored: &Restored, trial: &Result<Trial, String>) -> String {
    match (restored, trial.as_ref().map(|t| &t.back)) {
        (Restored::Done, Ok(Back::Value(value, why))) => format!("{value} ({why})"),
        (Restored::Done, _) => "the saved lighting".to_owned(),
        (Restored::Failed(e), _) => format!("failed: {e}"),
        (Restored::NotNeeded, _) => "nothing to put back".to_owned(),
        (Restored::Unknown, _) => "nothing known to put back".to_owned(),
    }
}
