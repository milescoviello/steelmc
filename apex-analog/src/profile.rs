//! How someone types: per-key totals only, never the order of keys, so it can't be read back as text. And how healthy
//! each switch looks.

use crate::config::{load_json, to_json, write_private};
use crate::press::{Press, PressLog};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

const BINS: usize = 41;

/// Which tenth of a millimetre a depth falls in, 0 to 40.
fn bin(mm: f64) -> usize {
    ((mm * 10.0) as i64).clamp(0, 40) as usize
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(0.0)
}

fn count(value: &Value) -> i64 {
    value.as_i64().unwrap_or(0)
}

/// Per-key totals: for keys with a sensor, presses, how deep (in tenth-of-a-mm bins), how fast and how long; for the
/// keys without one, only how often.
#[derive(Clone, Debug, Default)]
pub struct TypingProfile {
    pub keys: Map<String, Value>,
    pub other: Map<String, Value>,
}

impl TypingProfile {
    pub fn from_json(data: &Value) -> TypingProfile {
        let part = |name: &str| data.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
        TypingProfile { keys: part("keys"), other: part("other") }
    }

    pub fn to_json(&self) -> Value {
        json!({"keys": Value::Object(self.keys.clone()), "other": Value::Object(self.other.clone())})
    }

    /// Presses per key, sensor or not.
    pub fn counts(&self) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = self.other.iter().map(|(k, v)| (k.clone(), count(v))).collect();
        for (key, stats) in &self.keys {
            let n = count(&stats["count"]);
            match out.iter_mut().find(|(k, _)| k == key) {
                Some(entry) => entry.1 = n,
                None => out.push((key.clone(), n)),
            }
        }
        out
    }

    pub fn add(&mut self, press: &Press, actuates_at: Option<f64>) {
        let stats = self
            .keys
            .entry(press.key.to_owned())
            .or_insert_with(|| json!({"count": 0, "bins": vec![0; BINS], "speed": 0.0, "held": 0.0, "near_misses": 0}));
        stats["count"] = json!(count(&stats["count"]) + 1);
        let slot = &mut stats["bins"][bin(press.peak)];
        *slot = json!(count(slot) + 1);
        stats["speed"] = json!(number(&stats["speed"]) + press.speed);
        stats["held"] = json!(number(&stats["held"]) + (press.up - press.down));
        if actuates_at.is_some_and(|at| press.peak < at) {
            stats["near_misses"] = json!(count(&stats["near_misses"]) + 1);
        }
    }

    /// One more press of a key with no sensor.
    pub fn add_other(&mut self, key: &str) {
        let n = self.other.get(key).map_or(0, count);
        self.other.insert(key.to_owned(), json!(n + 1));
    }

    fn bins(stats: &Value) -> Vec<i64> {
        stats["bins"].as_array().map(|b| b.iter().map(count).collect()).unwrap_or_default()
    }

    fn percentile(bins: &[i64], fraction: f64) -> f64 {
        let total: i64 = bins.iter().sum();
        let mut seen = 0;
        for (i, &n) in bins.iter().enumerate() {
            seen += n;
            if total != 0 && seen as f64 >= fraction * total as f64 {
                return i as f64 / 10.0;
            }
        }
        0.0
    }

    /// What the totals say, and what they mean for an actuation point at `actuation` mm.
    pub fn report(&self, actuation: Option<f64>) -> Vec<String> {
        if self.keys.is_empty() {
            return vec!["Nothing recorded yet. Run apex-analog profile and type for a while.".to_owned()];
        }
        let mut other: Vec<(&String, i64)> = self.other.iter().map(|(k, v)| (k, count(v))).collect();
        other.sort_by_key(|(_, n)| -n);
        let per_key: Vec<Vec<i64>> = self.keys.values().map(Self::bins).collect();
        let bins: Vec<i64> = (0..BINS).map(|i| per_key.iter().map(|b| b.get(i).copied().unwrap_or(0)).sum()).collect();
        let total: i64 = bins.iter().sum();
        let near: i64 = self.keys.values().map(|s| count(&s["near_misses"])).sum();
        let (light, typical) = (Self::percentile(&bins, 0.05), Self::percentile(&bins, 0.5));
        let bottom = bins[37..].iter().sum::<i64>() as f64 / total as f64;
        let mut lines = vec![
            format!("{total} presses on {} keys.", self.keys.len()),
            format!(
                "Typical press reaches {typical:.1} mm. {:.0}% bottom out. Your lightest 5% stop by {light:.1} mm.",
                bottom * 100.0
            ),
        ];
        if let Some(actuation) = actuation.filter(|a| *a != 0.0) {
            let share = near as f64 / total as f64;
            lines.push(format!(
                "{near} presses ({:.1}%) stopped short of your {actuation:.2} mm actuation point, so the keyboard ignored \
                 them.",
                share * 100.0
            ));
            lines.push(if share > 0.02 {
                format!(
                    "That's a lot of missed presses: an actuation point near {:.1} mm would catch them.",
                    (light * 0.8).max(0.2)
                )
            } else if light > actuation + 0.5 {
                format!(
                    "Your presses comfortably clear it, so you have room to raise actuation toward {:.1} mm for fewer \
                     accidental presses.",
                    light * 0.8
                )
            } else {
                "Your actuation point suits how you type.".to_owned()
            });
        }
        lines.push(String::new());
        lines.push(format!("{:8}{:>8}{:>12}{:>8}{:>9}", "key", "presses", "typical mm", "mm/s", "held ms"));
        let mut keys: Vec<(&String, &Value)> = self.keys.iter().collect();
        keys.sort_by_key(|(_, s)| -count(&s["count"]));
        for (key, s) in keys.into_iter().take(20) {
            let n = count(&s["count"]);
            lines.push(format!(
                "{key:8}{n:8}{:12.1}{:8.0}{:9.0}",
                Self::percentile(&Self::bins(s), 0.5),
                number(&s["speed"]) / n as f64,
                1000.0 * number(&s["held"]) / n as f64
            ));
        }
        if !other.is_empty() {
            let listed: Vec<String> = other.iter().take(12).map(|(k, n)| format!("{k} {n}")).collect();
            lines.push(String::new());
            lines.push(format!("Keys with no sensor, so presses only: {}", listed.join(", ")));
        }
        lines
    }
}

/// Something that reports presses of the keys with no sensor.
pub trait KeySource {
    /// Names of the keys pressed since the last call, once per press.
    fn presses(&mut self, now: f64) -> Vec<&'static str>;
}

/// Adds finished presses to the saved totals, writing them out every so often.
pub struct TypingRecorder {
    path: PathBuf,
    press_points: Vec<(&'static str, f64)>,
    every: f64,
    pub profile: TypingProfile,
    log: PressLog,
    events: Option<Box<dyn KeySource>>,
    saved: f64,
    unsaved: bool,
}

impl TypingRecorder {
    pub fn new(
        path: PathBuf,
        press_points: Vec<(&'static str, f64)>,
        events: Option<Box<dyn KeySource>>,
        now: f64,
    ) -> TypingRecorder {
        let profile = load_json(&path).map(|v| TypingProfile::from_json(&v)).unwrap_or_default();
        TypingRecorder {
            path,
            press_points,
            every: 30.0,
            profile,
            log: PressLog::default(),
            events,
            saved: now,
            unsaved: false,
        }
    }

    pub fn update(&mut self, depths: &[(&'static str, f64)], now: f64) -> std::io::Result<()> {
        for press in self.log.update(depths, now) {
            let at = self.press_points.iter().find(|(k, _)| *k == press.key).map(|(_, v)| *v);
            self.profile.add(&press, at);
            self.unsaved = true;
        }
        let others = self.events.as_mut().map(|e| e.presses(now)).unwrap_or_default();
        for key in others {
            self.profile.add_other(key);
            self.unsaved = true;
        }
        if self.unsaved && now - self.saved >= self.every {
            self.save()?;
            self.saved = now;
        }
        Ok(())
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        if self.unsaved {
            write_private(&self.path, &to_json(&self.profile.to_json()))?;
            self.unsaved = false;
        }
        Ok(())
    }
}

/// What looks wrong with one key: how far it rests from its calibrated zero, how much its reading jitters, and its
/// range against the others'.
pub fn key_health(offset: f64, noise: f64, span: i64, typical_span: i64) -> Vec<String> {
    let mut problems = Vec::new();
    if offset > 80.0 {
        problems.push(format!("rests {offset:.0} counts high (held down, dirty, or worn)"));
    }
    if offset < -30.0 {
        problems.push(format!("rests {:.0} counts low (needs recalibrating?)", -offset));
    }
    if noise > 6.0 {
        problems.push(format!("noisy reading ({noise:.1} counts)"));
    }
    if (span - typical_span).abs() as f64 > 0.15 * typical_span as f64 {
        problems.push(format!("range {span} counts, others are about {typical_span}"));
    }
    problems
}
