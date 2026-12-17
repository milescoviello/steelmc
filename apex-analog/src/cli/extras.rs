//! The overlay, key depth on the keyboard's screen, switching by the focused window, the magnet view and the typing
//! print.

use super::Context;
use super::live::{run_loop, selected};
use super::screen::Screen;
use super::settings::apply_preset;
use crate::Error;
use crate::effects::{EffectOptions, SharedInputs, make_effect};
use crate::keys::{Keys, SENSORS, sensor};
use crate::lights::{Board, Lighting};
use crate::net::{ServeSink, Sink};
use crate::oled::{depth_frame, map_frame, send, socket_path};
use crate::press::{Press, PressLog};
use serde_json::Value;
use std::fmt::Write as _;
use steelmc_common::{Json, py_repr, py_round};

pub fn overlay(ctx: &mut Context, port: u16, keys: &str, hz: Option<f64>) -> Result<i32, Error> {
    let every = keys == "all";
    if every {
        let _ = writeln!(
            ctx.err,
            "Warning: --keys all shows everything you type, passwords included, to anyone watching your stream."
        );
    }
    let explicit = selected(Some(keys))?;
    let mut sink = ServeSink::new(port)?;
    let _ = writeln!(ctx.err, "Overlay ready. Add this as an OBS browser source: http://127.0.0.1:{port}/overlay");
    let hz = hz.filter(|h| *h != 0.0).unwrap_or(60.0);
    let names = explicit.map_or(Keys::All, |n| Keys::List(n.iter().map(|&k| k.to_owned()).collect()));
    run_loop(
        ctx,
        hz,
        &names,
        |_, depths, _| {
            sink.send(&Json::obj(depths.iter().map(|&(k, mm)| (k, Json::Float(py_round(mm, 2))))));
            Ok(())
        },
        None,
        None,
    )?;
    Ok(0)
}

pub fn oled(ctx: &mut Context, map: bool, hz: Option<f64>) -> Result<i32, Error> {
    let path = socket_path(&ctx.paths.runtime);
    if !path.exists() {
        return Err(Error::Apex(
            "apex-oledd isn't running. This hands its frames to that daemon so the two never fight over the panel."
                .to_owned(),
        ));
    }
    let mut kb = ctx.keyboard()?;
    let settings = kb.actuation(&Keys::All)?;
    let _ = writeln!(
        ctx.err,
        "Press a key and watch the OLED. It goes back to its normal view when you let go. Ctrl-C quits."
    );
    let hz = hz.filter(|h| *h != 0.0).unwrap_or(30.0);
    let (mut last, mut sent): (Option<Vec<u8>>, f64) = (None, 0.0);
    let mut due = (ctx.clock)();
    while !(ctx.stopped)() {
        let depths = kb.read(&Keys::All)?;
        let now = (ctx.clock)();
        let deepest = depths
            .iter()
            .filter(|(_, mm)| *mm > 0.0)
            .map(|&(name, mm)| (mm, name))
            .max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        let frame = if map {
            Some(map_frame(&depths))
        } else {
            deepest.map(|(mm, name)| {
                let at = settings.iter().find(|(k, _)| *k == name).map(|(_, (p, _))| p.press);
                depth_frame(name, mm, at)
            })
        };
        if let Some(frame) = frame {
            if last.as_ref() != Some(&frame.data) || now - sent >= 0.3 {
                send(&frame, 0.6, &path).map_err(|e| Error::Apex(format!("Lost apex-oledd: {e}")))?;
                (last, sent) = (Some(frame.data), now);
            }
        }
        due += 1.0 / hz;
        let delay = due - (ctx.clock)();
        if delay > 0.0 {
            (ctx.sleep)(std::time::Duration::from_secs_f64(delay));
        } else {
            due = (ctx.clock)();
        }
    }
    Ok(0)
}

const AUTO_EXAMPLE: &str = r#"{"rules": [{"window": "BeamNG", "preset": "gaming", "lights": "ripple"}, {"window": "Firefox", "lights": "glow-keep"}], "default": {"preset": "typing", "lights": "glow-keep"}}"#;

/// Follows the focused window: applies a saved preset and a lighting effect for each app, from a small JSON file.
struct AutoProfiles {
    rules: Vec<Value>,
    default: Value,
    presets: serde_json::Map<String, Value>,
    inputs: SharedInputs,
    profile: std::path::PathBuf,
    window: String,
    polled: f64,
    /// The rule in force, once one has been applied.
    current: Option<Rule>,
    effect: Option<Box<dyn Lighting>>,
    warned: Vec<String>,
    err: Vec<String>,
}

/// Which rule applies: one of the rules, or the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    Default,
    Index(usize),
}

impl AutoProfiles {
    /// How often the focused window is looked up.
    const POLL: f64 = 1.5;

    fn choose(&self) -> Rule {
        let window = self.window.to_lowercase();
        self.rules
            .iter()
            .position(|rule| window.contains(&rule["window"].as_str().unwrap_or("").to_lowercase()))
            .map_or(Rule::Default, Rule::Index)
    }

    fn poll(&mut self, now: f64) {
        if let Ok(title) = self.inputs.borrow_mut().window_title() {
            self.window = title;
        }
        self.polled = now;
    }

    fn apply(&mut self, kb: &mut Board, chosen: Rule) -> Result<(), Error> {
        self.current = Some(chosen);
        let rule = match chosen {
            Rule::Default => self.default.clone(),
            Rule::Index(i) => self.rules[i].clone(),
        };
        if let Some(name) = rule["preset"].as_str() {
            match self.presets.get(name).and_then(Value::as_object) {
                Some(keys) => apply_preset(kb, keys)?,
                None if !self.warned.iter().any(|w| w == name) => {
                    self.warned.push(name.to_owned());
                    self.err.push(format!(
                        "No preset called {}. Save one with: apex-analog preset save {name}",
                        py_repr(name)
                    ));
                }
                None => {}
            }
        }
        self.run_device_settings(&rule);
        if let Some(mut effect) = self.effect.take() {
            effect.stop(kb)?;
        }
        let lights = rule["lights"].as_str().unwrap_or("off");
        if lights != "off" {
            let (name, flag) = lights.split_once('-').unwrap_or((lights, ""));
            let totals = (name == "heatmap")
                .then(|| {
                    crate::config::load_json(&self.profile)
                        .ok()
                        .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
                })
                .flatten()
                .map(|data| crate::profile::TypingProfile::from_json(&data).counts());
            let options = EffectOptions {
                name: name.to_owned(),
                color: None,
                base: [0, 0, 0],
                fade: None,
                keep: flag == "keep",
                stats: vec!["cpu".to_owned(), "ram".to_owned()],
                port: 4444,
                redline: None,
                totals,
            };
            let mut effect = make_effect(options, &self.inputs)?;
            effect.start(kb)?;
            self.effect = Some(effect);
        }
        Ok(())
    }
}

impl AutoProfiles {
    /// The mouse's and the headset's settings for an app, through their own tools: `"mouse": "dpi 800"` runs
    /// `aerox dpi 800`, and `"headset"` runs `arctis`. Each takes one command or a list of them.
    fn run_device_settings(&mut self, rule: &Value) {
        for (key, program) in [("mouse", "aerox"), ("headset", "arctis")] {
            let commands: Vec<&str> = match &rule[key] {
                Value::String(one) => vec![one.as_str()],
                Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            for args in commands.into_iter().map(str::trim).filter(|a| !a.is_empty()) {
                let command = format!("{program} {args}");
                if self.inputs.borrow_mut().run(&command).is_none() {
                    self.err.push(format!("Couldn't run: {command}"));
                }
            }
        }
    }
}

impl Lighting for AutoProfiles {
    fn start(&mut self, _kb: &mut Board) -> Result<(), Error> {
        self.current = None;
        self.poll(f64::NEG_INFINITY);
        Ok(())
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        if now - self.polled >= Self::POLL {
            self.poll(now);
        }
        let chosen = self.choose();
        if self.current != Some(chosen) {
            self.apply(kb, chosen)?;
        }
        if let Some(effect) = self.effect.as_mut() {
            effect.update(kb, depths, now)?;
        }
        Ok(())
    }

    fn stop(&mut self, kb: &mut Board) -> Result<(), Error> {
        match self.effect.take() {
            Some(mut effect) => effect.stop(kb),
            None => crate::lights::clear(kb),
        }
    }
}

pub fn auto(ctx: &mut Context, config: Option<&str>, example: bool, hz: Option<f64>) -> Result<i32, Error> {
    let path = config.map_or_else(|| ctx.paths.config("auto.json"), std::path::PathBuf::from);
    if example {
        let value: Value = serde_json::from_str(AUTO_EXAMPLE).expect("the example parses");
        ctx.say(&crate::config::to_json(&value).dumps_indented(2));
        return Ok(0);
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Err(Error::Apex(format!(
            "No rules yet. Put them in {}. See an example with: apex-analog auto --example",
            path.display()
        )));
    };
    let config: Value = serde_json::from_str(&text).map_err(|e| Error::Invalid(e.to_string()))?;
    let presets = match crate::config::load_json(&ctx.paths.config("presets.json")) {
        Ok(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    let mut auto = AutoProfiles {
        rules: config["rules"].as_array().cloned().unwrap_or_default(),
        default: config.get("default").cloned().unwrap_or_else(|| Value::Object(serde_json::Map::new())),
        presets,
        inputs: std::rc::Rc::clone(&ctx.inputs),
        profile: ctx.paths.state("typing-profile.json"),
        window: String::new(),
        polled: 0.0,
        current: None,
        effect: None,
        warned: Vec::new(),
        err: Vec::new(),
    };
    let count = auto.rules.len();
    let _ = writeln!(
        ctx.err,
        "Following the focused window with {count} rule{}. Ctrl-C quits and restores your normal lighting.",
        if count == 1 { "" } else { "s" }
    );
    let hz = hz.filter(|h| *h != 0.0).unwrap_or(60.0);
    let result = run_loop(ctx, hz, &Keys::All, |_, _, _| Ok(()), Some(&mut auto), None);
    for line in &auto.err {
        let _ = writeln!(ctx.err, "{line}");
    }
    result.map(|()| 0)
}

pub fn magnet(ctx: &mut Context) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    if !ctx.terminal {
        return Err(Error::Apex("The magnet view needs a terminal.".to_owned()));
    }
    let screen = Screen::open()?;
    screen.draw(&["Measuring the resting field. Keep magnets away for a second.".to_owned()]);
    let mut samples: Vec<Vec<(usize, u16)>> = Vec::new();
    let deadline = (ctx.clock)() + 1.0;
    while (ctx.clock)() < deadline {
        samples.push(kb.channels()?);
    }
    let channels = samples[0].len();
    let baseline: Vec<f64> =
        (0..channels).map(|c| samples.iter().map(|s| f64::from(s[c].1)).sum::<f64>() / samples.len() as f64).collect();
    let (mut scans, mut rate, mut last) = (0u32, 0.0, (ctx.clock)());
    while !(ctx.stopped)() {
        let values = kb.channels()?;
        scans += 1;
        let now = (ctx.clock)();
        if now - last >= 1.0 {
            (rate, scans, last) = (f64::from(scans) / (now - last), 0, now);
        }
        let deltas: Vec<f64> = values.iter().map(|(c, v)| f64::from(*v) - baseline[*c]).collect();
        let strongest =
            (0..deltas.len()).fold(0, |best, c| if deltas[c].abs() > deltas[best].abs() { c } else { best });
        let mut lines = vec![
            format!(
                "apex-analog magnet  {rate:.0} updates/s. Change from resting, in sensor counts. * has no switch fitted. \
                 Ctrl-C quits."
            ),
            String::new(),
        ];
        for bank in 0..5 {
            let (mut names, mut numbers) = (String::new(), String::new());
            for i in 0..crate::keyboard::BANK_SIZE {
                let channel = bank * crate::keyboard::BANK_SIZE + i;
                let entry = SENSORS.iter().find(|s| usize::from(s.channel) == channel);
                let bare = if entry.is_some_and(|s| kb.keys.contains(&s.name)) { "" } else { "*" };
                let name: String = entry.map_or("-", |s| s.name).chars().take(4).collect();
                let _ = write!(names, "{:>6}", format!("{name}{bare}"));
                let _ = write!(numbers, "{:+6.0}", deltas[channel]);
            }
            lines.extend([names, numbers, String::new()]);
        }
        let name = SENSORS
            .iter()
            .find(|s| usize::from(s.channel) == strongest)
            .map_or_else(|| format!("channel {strongest}"), |s| s.name.to_owned());
        lines.push(format!(
            "Strongest: {name} {:+.0}. A strong magnet can act like a key press, so keep it away from anything that matters.",
            deltas[strongest]
        ));
        screen.draw(&lines);
        (ctx.sleep)(std::time::Duration::from_millis(30));
    }
    Ok(0)
}

/// Fixed on purpose: this tool must never store a real password.
const PHRASE: &str = "pressure never lies";
const SAMPLES: usize = 8;
/// The least spread any measurement is allowed, so one lucky match can't dominate a score.
const FLOOR: f64 = 0.12;

/// One attempt at the phrase as numbers: for each key its depth, speed, how long it was held, and the gap since the
/// last key.
fn typing_features(presses: &[Press]) -> Vec<f64> {
    let mut sorted = presses.to_vec();
    sorted.sort_by(|a, b| a.down.total_cmp(&b.down));
    let mut out = Vec::new();
    for (i, p) in sorted.iter().enumerate() {
        out.extend([p.peak, (p.speed.max(0.0) + 1.0).ln(), (p.up - p.down + 0.001).ln()]);
        out.push(if i == 0 { 0.0 } else { (p.down - sorted[i - 1].down + 0.001).ln() });
    }
    out
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn template(samples: &[Vec<f64>]) -> (Vec<f64>, Vec<f64>) {
    let columns = samples[0].len();
    let column = |i: usize| samples.iter().map(|s| s[i]).collect::<Vec<f64>>();
    let means: Vec<f64> = (0..columns).map(|i| mean(&column(i))).collect();
    let spreads = (0..columns)
        .map(|i| {
            let c = column(i);
            let m = mean(&c);
            (c.iter().map(|v| (v - m).powi(2)).sum::<f64>() / c.len() as f64).sqrt().max(FLOOR)
        })
        .collect();
    (means, spreads)
}

/// Average distance from usual typing, in spreads. Lower is more alike.
fn score(means: &[f64], spreads: &[f64], sample: &[f64]) -> f64 {
    mean(&sample.iter().zip(means).zip(spreads).map(|((x, m), s)| (x - m).abs() / s).collect::<Vec<_>>())
}

/// One go at typing the phrase.
enum Attempt {
    /// Asked to stop before Enter.
    Stopped,
    /// Enter, but the phrase wasn't typed exactly.
    Missed,
    Typed(Vec<f64>),
}

/// Types the phrase once.
fn capture(ctx: &mut Context, kb: &mut Board, screen: &Screen, heading: &str) -> Result<Attempt, Error> {
    let wanted: Vec<String> =
        PHRASE.chars().map(|c| if c == ' ' { "SPACE".to_owned() } else { c.to_uppercase().to_string() }).collect();
    let mut names: Vec<&str> = wanted.iter().map(String::as_str).chain(["ENTER"]).collect();
    names.sort_by_key(|n| sensor(n).map_or(0, |s| s.channel));
    names.dedup();
    let keys = Keys::List(names.iter().map(|&n| n.to_owned()).collect());
    let (mut log, mut presses) = (PressLog::default(), Vec::<Press>::new());
    let draw = |presses: &[Press]| {
        let mut ordered = presses.to_vec();
        ordered.sort_by(|a, b| a.down.total_cmp(&b.down));
        let typed: String =
            ordered.iter().map(|p| if p.key == "SPACE" { " ".to_owned() } else { p.key.to_lowercase() }).collect();
        screen.draw(&[
            heading.to_owned(),
            String::new(),
            format!("Type:  {PHRASE}"),
            format!("       {typed}"),
            String::new(),
            "Then press Enter. Type the way you normally type. Ctrl-C quits.".to_owned(),
        ]);
    };
    draw(&presses);
    while !(ctx.stopped)() {
        let depths = kb.read(&keys)?;
        let finished = log.update(&depths, (ctx.clock)());
        for press in &finished {
            if press.key == "ENTER" {
                let mut ordered = presses.clone();
                ordered.sort_by(|a, b| a.down.total_cmp(&b.down));
                let typed: Vec<&str> = ordered.iter().map(|p| p.key).collect();
                return Ok(if typed == wanted { Attempt::Typed(typing_features(&ordered)) } else { Attempt::Missed });
            }
            presses.push(press.clone());
        }
        if !finished.is_empty() {
            draw(&presses);
        }
        (ctx.sleep)(std::time::Duration::from_secs_f64(1.0 / 400.0));
    }
    Ok(Attempt::Stopped)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum TypeprintAction {
    Enroll,
    Check,
    Forget,
}

pub fn typeprint(ctx: &mut Context, action: TypeprintAction) -> Result<i32, Error> {
    let path = ctx.paths.config("typeprint.json");
    let failed = |e: std::io::Error| Error::Apex(format!("{}: {e}", path.display()));
    if action == TypeprintAction::Forget {
        if path.exists() {
            std::fs::remove_file(&path).map_err(failed)?;
        }
        ctx.say("Forgotten.");
        return Ok(0);
    }
    if action == TypeprintAction::Check && !path.exists() {
        return Err(Error::Apex("Nothing to compare against yet. Run: apex-analog typeprint enroll".to_owned()));
    }
    let mut kb = ctx.keyboard()?;
    if !ctx.terminal {
        return Err(Error::Apex("typeprint needs a terminal.".to_owned()));
    }
    let screen = Screen::open()?;
    if action == TypeprintAction::Enroll {
        let mut samples = Vec::new();
        while samples.len() < SAMPLES {
            match capture(ctx, &mut kb, &screen, &format!("Attempt {} of {SAMPLES}", samples.len() + 1))? {
                Attempt::Stopped => return Ok(0),
                Attempt::Typed(sample) => samples.push(sample),
                Attempt::Missed => {}
            }
        }
        drop(screen);
        let own: Vec<f64> = (0..samples.len())
            .map(|i| {
                let others: Vec<Vec<f64>> =
                    samples.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s.clone()).collect();
                let (means, spreads) = template(&others);
                score(&means, &spreads, &samples[i])
            })
            .collect();
        let (means, spreads) = template(&samples);
        let limit = own.iter().copied().fold(f64::NEG_INFINITY, f64::max) * 1.25;
        let floats = |v: &[f64]| Json::List(v.iter().map(|&f| Json::Float(f)).collect());
        let result = Json::obj([
            ("means", floats(&means)),
            ("spreads", floats(&spreads)),
            ("limit", Json::Float(limit)),
            ("own_scores", floats(&own)),
        ]);
        crate::config::write_private(&path, &result).map_err(failed)?;
        let low = own.iter().copied().fold(f64::INFINITY, f64::min);
        let high = own.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        ctx.say(&format!(
            "Saved your typing print. Your own attempts scored {low:.2} to {high:.2}, so the limit is {limit:.2}."
        ));
        ctx.say("Now try apex-analog typeprint check, then see whether anyone else can pass it.");
        return Ok(0);
    }
    let sample = loop {
        match capture(ctx, &mut kb, &screen, "Prove it's you")? {
            Attempt::Stopped => return Ok(0),
            Attempt::Typed(sample) => break sample,
            Attempt::Missed => {}
        }
    };
    drop(screen);
    let stored = crate::config::load_json(&path).map_err(failed)?;
    let list = |key: &str| {
        stored[key].as_array().map(|v| v.iter().filter_map(Value::as_f64).collect::<Vec<f64>>()).unwrap_or_default()
    };
    let found = score(&list("means"), &list("spreads"), &sample);
    let limit = stored["limit"].as_f64().unwrap_or(0.0);
    let matched = found <= limit;
    ctx.say(&format!(
        "{}: scored {found:.2}, limit {limit:.2}. Lower is more like you. This is an experiment, not security.",
        if matched { "Match" } else { "No match" }
    ));
    Ok(i32::from(!matched))
}
