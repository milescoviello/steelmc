//! A guided check of a device the definitions cover, for its owner: read everything it reports, then try each
//! setting it can change, one at a time and only when they say so, and put each back. Nothing is saved to the device.

use crate::definitions::Covered;
use crate::encode::frames;
use crate::gear::Gear;
use steelmc_common::Json;
use steelmc_hid::Transport;

/// The owner's side: what they're told and what they answer.
pub trait Owner {
    fn say(&mut self, text: &str);
    /// The line they type, or None when there's nothing more to read.
    fn ask(&mut self, question: &str) -> Option<String>;
}

/// What a setting is put back to after it's tried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Back {
    /// This value, and where it comes from: "last set here" or "its default".
    Value(String, &'static str),
    /// The device's own action that brings its saved lighting back.
    Lighting(String),
    /// An action that changes nothing to put back.
    Nothing,
    /// Nothing known to put back.
    Unknown,
}

/// One setting to try: what to send, and what to put back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    pub setting: String,
    pub label: String,
    /// None for an action, which takes no value.
    pub value: Option<String>,
    pub back: Back,
}

/// How putting a setting back went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restored {
    Done,
    Failed(String),
    NotNeeded,
    Unknown,
}

/// How one setting went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Sent; whether the owner saw it take (None when they couldn't tell), and how it was put back.
    Sent {
        seen: Option<bool>,
        back: Restored,
    },
    Failed(String),
    NotTried(String),
}

/// Kinds of setting that change the lighting, which the device's own lighting action can put back.
const LIGHTING: [&str; 6] = ["color", "zones", "gradient", "gradient2", "reactive_color", "color_split"];

/// Each setting of the device in its definition's order: a trial, or why it isn't tried.
pub fn plan(covered: Covered<'_>, last_set: &Json) -> Vec<(String, Result<Trial, String>)> {
    let settings = covered.family.get("settings").and_then(Json::as_obj).unwrap_or_default();
    let reset = lighting_reset(settings);
    settings.iter().map(|(name, spec)| (name.clone(), trial(name, spec, last_set, reset.as_deref()))).collect()
}

/// The action that brings the device's saved lighting back, if it has one.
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
    let label = spec.get("label").map(Json::py_str).unwrap_or_default().to_lowercase();
    LIGHTING.contains(&kind(spec).as_str())
        || (kind(spec) == "per_key" && spec.get("value").and_then(Json::as_str) == Some("color"))
        || (kind(spec) == "action" && label.contains("rainbow"))
}

fn trial(name: &str, spec: &Json, last_set: &Json, reset: Option<&str>) -> Result<Trial, String> {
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
    Ok(Trial { setting: name.to_owned(), label, value, back })
}

/// A small, visible change from `now` (what it's put back to), as the setting's value is typed.
fn try_value(spec: &Json, now: Option<&str>) -> Result<Option<String>, String> {
    let colour = || if now.is_some_and(|c| c.eq_ignore_ascii_case("ff0000")) { "00ff00" } else { "ff0000" };
    match kind(spec).as_str() {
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

/// The name after `now` among a setting's named values, or the first one.
fn other_name(names: Option<&Json>, now: Option<&str>) -> Result<String, String> {
    let names: Vec<&str> = names.and_then(Json::as_obj).unwrap_or_default().iter().map(|(n, _)| n.as_str()).collect();
    let at = now.and_then(|now| names.iter().position(|n| n.eq_ignore_ascii_case(now)));
    let pick = match at {
        Some(i) => names.get(i + 1).or_else(|| names.first()),
        None => names.first(),
    };
    pick.filter(|p| Some(**p) != now).map(|p| (*p).to_owned()).ok_or_else(|| "not tried: it has one value".to_owned())
}

/// `now` one step up, or down at the top; the middle of the range when `now` isn't known.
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

/// The first stage of `now` (like "800, 1600") one step up, or down at the top.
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

/// Everything the device reports about itself, each read on its own so one that fails doesn't hide the rest.
pub fn read_all<T: Transport>(gear: &mut Gear<'_, T>, product: &Json) -> Vec<(&'static str, Result<Json, String>)> {
    vec![
        ("firmware", gear.firmware().map_err(|e| e.to_string())),
        ("battery", gear.battery().map_err(|e| e.to_string())),
        ("status", gear.status(product).map_err(|e| e.to_string())),
    ]
}

/// Tries each planned setting with the owner, in order, until they stop.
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

/// Why a setting after a stop wasn't tried.
pub const STOPPED: &str = "not tried: the check was stopped";
/// Why a setting the owner said no to wasn't tried.
pub const SKIPPED: &str = "not tried: skipped";

/// The next setting to try: each one before it that can't be tried goes into `outcomes` with why. None at the end.
pub fn next(plan: &[(String, Result<Trial, String>)], outcomes: &mut Vec<(String, Outcome)>) -> Option<usize> {
    while let Some((name, trial)) = plan.get(outcomes.len()) {
        match trial {
            Ok(_) => return Some(outcomes.len()),
            Err(why) => outcomes.push((name.clone(), Outcome::NotTried(why.clone()))),
        }
    }
    None
}

/// Every setting left, once the owner stops: those it would have tried marked stopped, the rest with why.
pub fn stop(plan: &[(String, Result<Trial, String>)], outcomes: &mut Vec<(String, Outcome)>) {
    for (name, trial) in &plan[outcomes.len().min(plan.len())..] {
        let why = trial.as_ref().err().cloned().unwrap_or_else(|| STOPPED.to_owned());
        outcomes.push((name.clone(), Outcome::NotTried(why)));
    }
}

/// What a trial will do, for the owner to say yes or no to.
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

/// One trial, if the owner says so; None when they stop the check.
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
    let seen = match owner.ask(&format!("{} [y/n/?] ", question(trial))).map(|a| a.trim().to_lowercase()) {
        Some(a) if a.starts_with('y') => Some(true),
        Some(a) if a.starts_with('n') => Some(false),
        _ => None,
    };
    Some(Outcome::Sent { seen, back: put_back(gear, trial) })
}

/// What the owner is asked once a trial is sent.
pub fn question(trial: &Trial) -> String {
    match &trial.value {
        Some(value) => format!("Did it change to {value}?"),
        None => "Did that happen?".to_owned(),
    }
}

/// The setting and value that put a trial back, or how it went without sending anything.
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

/// The results for an issue's "What you tried": a heading and the table.
pub fn tried_text(plan: &[(String, Result<Trial, String>)], outcomes: &[(String, Outcome)]) -> String {
    format!("Guided check:\n\n{}", results_table(plan, outcomes))
}

/// Each setting's results: its name, what was tried, whether it took, and what was put back.
pub fn result_rows(plan: &[(String, Result<Trial, String>)], outcomes: &[(String, Outcome)]) -> Vec<[String; 4]> {
    let mut rows = Vec::new();
    for ((name, trial), (_, outcome)) in plan.iter().zip(outcomes) {
        let tried =
            trial.as_ref().ok().map_or_else(String::new, |t| t.value.clone().unwrap_or_else(|| "ran it".into()));
        let (took, back) = match outcome {
            Outcome::Sent { seen, back } => (seen_word(*seen).to_owned(), restored_word(back, trial)),
            Outcome::Failed(e) => (format!("failed: {e}"), String::new()),
            Outcome::NotTried(why) => (why.clone(), String::new()),
        };
        rows.push([name.clone(), tried, took, back]);
    }
    rows
}

/// The results as a table for an issue's "What you tried".
pub fn results_table(plan: &[(String, Result<Trial, String>)], outcomes: &[(String, Outcome)]) -> String {
    let mut lines = vec!["| Setting | Tried | Took? | Put back |".to_owned(), "|---|---|---|---|".to_owned()];
    lines.extend(result_rows(plan, outcomes).iter().map(|[a, b, c, d]| format!("| {a} | {b} | {c} | {d} |")));
    lines.join("\n")
}

fn seen_word(seen: Option<bool>) -> &'static str {
    match seen {
        Some(true) => "yes",
        Some(false) => "no",
        None => "couldn't tell",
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
