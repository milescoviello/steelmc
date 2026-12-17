//! Screen handlers: what a game event puts on the keyboard's 128 by 40 screen. Text and progress bars go to
//! apex-oledd as lines it draws in its own fonts; pictures go as frames. Icons, and GoLisp expressions in `arg` other
//! than the plain value, aren't shown.

use super::color::Ranged;
use crate::oled::{Frame, HEIGHT, WIDTH};
use serde_json::Value;

/// One line of a text frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub progress: bool,
    pub prefix: String,
    pub suffix: String,
    /// Where the value comes from: the event's value (None), nothing (`arg` of ""), or a key of its context frame.
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Value,
    Nothing,
    Context(String),
}

/// One frame of what an event shows: lines of text, or a picture, for a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub lines: Vec<Line>,
    /// 1 bit a pixel, rows top to bottom, most significant bit first: 640 bytes.
    pub image: Option<Vec<u8>>,
    /// Seconds; 0 stays until another event writes the screen.
    pub length: f64,
}

/// A screen handler: its frames by value, and how many times they run (0: for as long as nothing replaces them).
#[derive(Clone, Debug, PartialEq)]
pub struct Shows {
    pub frames: Ranged<Vec<Screen>>,
    pub repeats: u32,
}

/// What to put on the screen now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Lines(Vec<String>),
    Picture(Vec<u8>),
}

/// A handler for the keyboard's screen: `screened`, or `screened-128x40`. None for any other device type.
pub fn parse(handler: &Value) -> Result<Option<Shows>, String> {
    match handler.get("device-type").and_then(Value::as_str) {
        Some("screened" | "screened-128x40") => {}
        _ => return Ok(None),
    }
    let datas = handler.get("datas").and_then(Value::as_array).ok_or("a screen handler needs datas")?;
    let ranged = datas.first().is_some_and(|d| d.get("low").is_some());
    let frames = if ranged {
        let range = |d: &Value| -> Result<(f64, f64, Ranged<Vec<Screen>>), String> {
            let bound = |k: &str| d.get(k).and_then(Value::as_f64).ok_or_else(|| format!("a range needs {k}"));
            let inner = d.get("datas").and_then(Value::as_array).ok_or("a range needs datas")?;
            Ok((bound("low")?, bound("high")?, Ranged::Fixed(inner.iter().map(frame).collect())))
        };
        Ranged::Ranges(datas.iter().map(range).collect::<Result<_, _>>()?)
    } else {
        Ranged::Fixed(datas.iter().map(frame).collect())
    };
    let last = datas.last().map(|d| d.get("datas").and_then(Value::as_array).and_then(|f| f.last()).unwrap_or(d));
    let repeats = match last.and_then(|f| f.get("repeats")) {
        Some(Value::Bool(true)) => 0,
        Some(Value::Number(n)) => u32::try_from(n.as_u64().unwrap_or(1)).unwrap_or(1),
        _ => 1,
    };
    Ok(Some(Shows { frames, repeats }))
}

fn frame(data: &Value) -> Screen {
    let length = data.get("length-millis").and_then(Value::as_f64).unwrap_or(0.0).max(0.0) / 1000.0;
    if let Some(image) = data.get("image-data").and_then(Value::as_array) {
        let bytes: Vec<u8> = image.iter().filter_map(Value::as_u64).filter_map(|b| u8::try_from(b).ok()).collect();
        return Screen { lines: Vec::new(), image: Some(bytes), length };
    }
    let lines = match data.get("lines").and_then(Value::as_array) {
        Some(lines) => lines.iter().map(line).collect(),
        None => vec![line(data)],
    };
    Screen { lines, image: None, length }
}

fn line(data: &Value) -> Line {
    let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    // `arg` wins over `context-frame-key`; of its GoLisp only the plain value is understood
    let source = match (data.get("arg").and_then(Value::as_str), data.get("context-frame-key").and_then(Value::as_str))
    {
        (Some("(value: self)"), _) | (None, None) => Source::Value,
        (Some(_), _) => Source::Nothing,
        (None, Some(key)) => Source::Context(key.to_owned()),
    };
    Line {
        progress: data.get("has-progress-bar").and_then(Value::as_bool).unwrap_or(false),
        prefix: text("prefix"),
        suffix: text("suffix"),
        source,
    }
}

impl Shows {
    /// What shows `since` seconds after an event at `value` with `context` came: None once its frames have run
    /// their course.
    pub fn at(&self, value: f64, context: &Value, since: f64) -> Option<Shown> {
        let frames = self.frames.at(value)?;
        let screen = playing(&frames, self.repeats, since)?;
        let Some(bound) = &screen.image else {
            return Some(Shown::Lines(screen.lines.iter().map(|l| l.text(value, context)).collect()));
        };
        // a picture frame shows the picture the event sends with it, if it sends one
        let sent: Option<Vec<u8>> = context
            .get("image-data-128x40")
            .and_then(Value::as_array)
            .map(|image| image.iter().filter_map(Value::as_u64).filter_map(|b| u8::try_from(b).ok()).collect());
        Some(Shown::Picture(picture(sent.as_deref().unwrap_or(bound))))
    }
}

/// The frame showing `since` seconds in: each for its length, the list `repeats` times (0: on and on). A frame with
/// no length stays.
fn playing(frames: &[Screen], repeats: u32, since: f64) -> Option<&Screen> {
    let round: f64 = frames.iter().map(|f| f.length).sum();
    let mut at = since;
    if repeats != 1 && round > 0.0 && frames.iter().all(|f| f.length > 0.0) {
        let rounds = (since / round).floor();
        if repeats != 0 && rounds >= f64::from(repeats) {
            return None;
        }
        at = since - rounds * round;
    }
    for frame in frames {
        if frame.length == 0.0 || at < frame.length {
            return Some(frame);
        }
        at -= frame.length;
    }
    None
}

impl Line {
    fn text(&self, value: f64, context: &Value) -> String {
        let shown = match &self.source {
            Source::Value => Some(number(value)),
            Source::Nothing => None,
            Source::Context(key) => context.get(key).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)),
        };
        if self.progress {
            let filled = (value.clamp(0.0, 100.0) / 10.0).round() as usize;
            return format!("{}{}{}", self.prefix, "\u{2588}".repeat(filled), "\u{2591}".repeat(10 - filled));
        }
        format!("{}{}{}", self.prefix, shown.unwrap_or_default(), self.suffix)
    }
}

fn number(value: f64) -> String {
    if value.fract() == 0.0 { format!("{value:.0}") } else { value.to_string() }
}

/// GameSense's picture (rows, most significant bit first) in the panel's own layout.
fn picture(bytes: &[u8]) -> Vec<u8> {
    let mut frame = Frame::default();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let bit = y * WIDTH + x;
            if bytes.get(bit / 8).is_some_and(|b| b >> (7 - bit % 8) & 1 == 1) {
                frame.pixel(x as i64, y as i64);
            }
        }
    }
    frame.data
}
