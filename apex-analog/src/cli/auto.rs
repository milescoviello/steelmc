use super::Context;
use super::live::run_loop;
use super::settings::apply_preset;
use crate::Error;
use crate::effects::{EffectOptions, SharedInputs, make_effect};
use crate::keys::Keys;
use crate::lights::{Board, Lighting};
use serde_json::Value;
use steelmc_common::{Json, py_repr};
use steelmc_focus::Window;

const EXAMPLE: &str = r#"{"rules": [{"window": "BeamNG", "preset": "gaming", "lights": "ripple"}, {"window": "Firefox", "lights": "glow-keep"}], "default": {"preset": "typing", "lights": "glow-keep"}}"#;

struct AutoProfiles {
    rules: Vec<Value>,
    default: Value,
    presets: serde_json::Map<String, Value>,
    inputs: SharedInputs,
    profile: std::path::PathBuf,
    window: Window,
    polled: f64,
    applied: Option<Rule>,
    effect: Option<Box<dyn Lighting>>,
    warned: Vec<String>,
    err: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    Default,
    Index(usize),
}

impl AutoProfiles {
    const POLL_SECONDS: f64 = 1.5;

    fn choose(&self) -> Rule {
        self.rules.iter().position(|rule| is_for(rule, &self.window)).map_or(Rule::Default, Rule::Index)
    }

    fn apply(&mut self, kb: &mut Board, chosen: Rule) -> Result<(), Error> {
        self.applied = Some(chosen);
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
        self.applied = None;
        Ok(())
    }

    fn update(&mut self, kb: &mut Board, depths: &[(&'static str, f64)], now: f64) -> Result<(), Error> {
        if now - self.polled >= Self::POLL_SECONDS {
            if let Ok(window) = self.inputs.borrow_mut().focused_window() {
                self.window = window;
            }
            self.polled = now;
        }
        let chosen = self.choose();
        if self.applied != Some(chosen) {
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

fn is_for(rule: &Value, window: &Window) -> bool {
    let app = rule["app"].as_str().is_none_or(|app| app.eq_ignore_ascii_case(&window.app));
    let title = rule["window"].as_str().unwrap_or("").to_lowercase();
    app && window.title.to_lowercase().contains(&title)
}

pub fn example(ctx: &mut Context) -> i32 {
    let value: Value = serde_json::from_str(EXAMPLE).expect("the example parses");
    ctx.say(&crate::config::to_json(&value).dumps_indented(2));
    0
}

pub fn open_windows(ctx: &mut Context) -> Result<i32, Error> {
    let windows = ctx.inputs.borrow_mut().open_windows().map_err(Error::Apex)?;
    let listed = windows
        .iter()
        .map(|w| Json::obj([("app", Json::from(w.app.as_str())), ("title", Json::from(w.title.as_str()))]));
    ctx.say(&Json::List(listed.collect()).dumps_indented(2));
    Ok(0)
}

pub fn auto(ctx: &mut Context, config: Option<&str>, hz: Option<f64>) -> Result<i32, Error> {
    let path = config.map_or_else(|| ctx.paths.config("auto.json"), std::path::PathBuf::from);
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
    let window = ctx.inputs.borrow_mut().focused_window().map_err(Error::Apex)?;
    let mut auto = AutoProfiles {
        rules: config["rules"].as_array().cloned().unwrap_or_default(),
        default: config.get("default").cloned().unwrap_or_else(|| Value::Object(serde_json::Map::new())),
        presets,
        inputs: std::rc::Rc::clone(&ctx.inputs),
        profile: ctx.paths.state("typing-profile.json"),
        window,
        polled: f64::NEG_INFINITY,
        applied: None,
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
