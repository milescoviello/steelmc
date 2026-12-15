//! The daemon's shared state, and what its socket answers: notifications, releasing the panel, actions, and status.

use super::layout::{Align, Fonts, render_lines};
use crate::panel::{FB_LEN, pack, unpack};
use crate::picture::{Picture, Pixels};
use crate::text::Canvas;
use steelmc_common::{Json, base64};
use steelmc_hid::freetype::FontError;

/// A frame for the panel: drawn here, or a picture as it came, fitted to the panel when it's shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Canvas(Canvas),
    Picture(Picture),
    /// Packed already (a video's frames are, on disk); shown as it is, since full-motion video needs no burn-in shift.
    Packed(Box<[u8; FB_LEN]>),
}

/// Frames pushed over the socket, each held for a while.
#[derive(Debug, Default)]
pub struct Notify {
    frame: Option<Frame>,
    expires: f64,
}

impl Notify {
    pub fn push(&mut self, frame: Frame, now: f64, secs: f64) {
        self.frame = Some(frame);
        self.expires = now + secs.max(0.1);
    }

    pub fn clear(&mut self) {
        (self.frame, self.expires) = (None, 0.0);
    }

    /// Whether a frame is up; one that has run out is dropped.
    pub fn active(&mut self, now: f64) -> bool {
        if self.frame.is_some() && now >= self.expires {
            self.frame = None;
        }
        self.frame.is_some()
    }

    pub fn frame(&self) -> Option<Frame> {
        self.frame.clone()
    }
}

/// What absence detection reports for `status`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Afk {
    pub idle_for: f64,
    pub after: f64,
    pub watching: usize,
}

/// The order the `cycle` action steps through; auto is normal arbitration.
pub const CYCLE_MODES: [&str; 5] = ["auto", "idle", "lyrics", "qwen", "game"];

#[derive(Debug, Default)]
pub struct State {
    pub notify: Notify,
    pub current_source: Option<String>,
    pub blanked: bool,
    /// While blanked: why.
    pub blank_reason: Option<String>,
    /// Set while the panel can't be opened.
    pub device_error: Option<String>,
    /// A source pinned by a hotkey or `apex-oled mode`.
    pub forced_mode: Option<String>,
    pub blank_override: bool,
    /// The panel is handed to another process until then.
    pub released_until: f64,
    /// The last frame that reached the panel.
    pub last_fb: Option<[u8; FB_LEN]>,
    /// Set when something should be shown at once rather than at the next tick.
    pub wake: bool,
    /// The names of the sources there are, highest priority first.
    pub sources: Vec<String>,
}

/// The source names active now, as `status` lists them; asking may drop an expired notification.
pub type Actives<'a> = dyn FnMut(&mut State, f64) -> Vec<String> + 'a;

/// What the socket and the hotkeys need beyond the state: the fonts for text frames, and the config.
pub struct Tools<'a, 'f, 't> {
    pub fonts: &'a Fonts<'t, 'f>,
    pub config: &'a Json,
}

impl Tools<'_, '_, '_> {
    fn size(&self, key: &str) -> u32 {
        self.config.get("fonts").and_then(|f| f.get(key)).and_then(Json::as_i64).map_or(10, |n| n as u32)
    }

    /// A notification frame: up to four lines, vertically centred.
    pub fn lines(&self, lines: &[String], align: Align, size: Option<u32>) -> Result<Canvas, FontError> {
        let font = self.fonts.get(size.unwrap_or_else(|| self.size("ui_size")))?;
        render_lines(lines, align, &font)
    }
}

/// Carries out an action from a hotkey or the socket: blank, cycle, or mode:NAME. Each change is confirmed on the
/// panel itself (the keys are silent otherwise), as a notification so it shows over a pinned mode. Returns the log line.
pub fn act(state: &mut State, tools: &Tools<'_, '_, '_>, action: &str, now: f64) -> Result<String, FontError> {
    let feedback = |state: &mut State, text: &str| -> Result<(), FontError> {
        let frame = tools.lines(&[text.to_owned()], Align::Center, Some(tools.size("lyric_size")))?;
        state.notify.push(Frame::Canvas(frame), now, 1.2);
        state.wake = true;
        Ok(())
    };
    if action == "blank" {
        state.blank_override = !state.blank_override;
        if !state.blank_override {
            feedback(state, "PANEL ON")?;
        }
        return Ok(format!("hotkey: panel {}", if state.blank_override { "off" } else { "on" }));
    }
    let next = if action == "cycle" {
        let have: Vec<&str> =
            CYCLE_MODES.into_iter().filter(|m| *m == "auto" || state.sources.iter().any(|s| s == m)).collect();
        let current = state.forced_mode.as_deref().unwrap_or("auto");
        match have.iter().position(|m| *m == current) {
            Some(i) => have[(i + 1) % have.len()].to_owned(),
            None => "auto".to_owned(),
        }
    } else if let Some(name) = action.strip_prefix("mode:") {
        if name.is_empty() { "auto".to_owned() } else { name.to_owned() }
    } else {
        return Ok(format!("hotkey: unknown action {}", steelmc_common::py_repr(action)));
    };
    state.forced_mode = (next != "auto").then(|| next.clone());
    state.blank_override = false;
    feedback(state, &if next == "auto" { "AUTO".to_owned() } else { next.to_uppercase() })?;
    Ok(format!("hotkey: mode -> {next}"))
}

fn error(message: &str) -> Json {
    Json::obj([("ok", Json::Bool(false)), ("error", message.into())])
}

fn ok() -> Json {
    Json::obj([("ok", Json::Bool(true))])
}

/// A number as Python's float() takes one from JSON: a number, or a string holding one.
fn seconds(value: Option<&Json>, default: f64) -> Result<f64, String> {
    match value {
        None => Ok(default),
        Some(Json::Int(n)) => Ok(*n as f64),
        Some(Json::Float(f)) => Ok(*f),
        Some(Json::Bool(b)) => Ok(f64::from(u8::from(*b))),
        Some(Json::Str(s)) => crate::text::py_float(s)
            .ok_or_else(|| format!("could not convert string to float: {}", steelmc_common::py_repr(s))),
        Some(other) => Err(format!("float() argument must be a string or a real number, not '{}'", type_name(other))),
    }
}

fn type_name(value: &Json) -> &'static str {
    match value {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Int(_) => "int",
        Json::Float(_) => "float",
        Json::Str(_) => "str",
        Json::List(_) => "list",
        Json::Obj(_) => "dict",
    }
}

/// The frame a `notify` command carries: packed pixels, a picture file, or lines to draw; inverted when asked.
fn notify_frame(message: &Json, tools: &Tools<'_, '_, '_>) -> Result<Frame, String> {
    let truthy = |key: &str| message.get(key).is_some_and(Json::truthy);
    let mut frame = if truthy("fb") {
        let data = steelmc_common::base64_decode(&message.get("fb").map(Json::py_str).unwrap_or_default())
            .ok_or("Incorrect padding")?;
        let packed: [u8; FB_LEN] = data
            .as_slice()
            .try_into()
            .map_err(|_| format!("framebuffer must be {FB_LEN} bytes, got {}", data.len()))?;
        Frame::Canvas(Canvas { width: crate::panel::WIDTH, height: crate::panel::HEIGHT, pixels: unpack(&packed) })
    } else if truthy("image") {
        let path = message.get("image").map(Json::py_str).unwrap_or_default();
        let data = std::fs::read(&path).map_err(|e| {
            format!("[Errno {}] {e}: {}", e.raw_os_error().unwrap_or(0), steelmc_common::py_repr(&path))
        })?;
        Frame::Picture(
            Picture::decode(&data)
                .map_err(|_| format!("cannot identify image file {}", steelmc_common::py_repr(&path)))?,
        )
    } else {
        let lines: Vec<String> = message
            .get("lines")
            .filter(|l| l.truthy())
            .and_then(Json::as_list)
            .unwrap_or_default()
            .iter()
            .map(Json::py_str)
            .collect();
        let align = match message.get("align").and_then(Json::as_str) {
            Some("center") => Align::Center,
            Some("right") => Align::Right,
            _ => Align::Left,
        };
        let size = message.get("size").and_then(Json::as_i64).map(|n| n as u32);
        Frame::Canvas(tools.lines(&lines, align, size).map_err(|e| e.to_string())?)
    };
    if truthy("invert") {
        // grey, inverted, and back to 1 bit at its own size
        let picture = match frame {
            Frame::Canvas(c) => {
                let pixels = Pixels::One(c.pixels.iter().map(|p| u8::from(*p) * 255).collect());
                Picture { width: c.width, height: c.height, pixels }
            }
            Frame::Picture(p) => p,
            Frame::Packed(fb) => {
                let pixels = Pixels::One(unpack(&fb).iter().map(|p| u8::from(*p) * 255).collect());
                Picture { width: crate::panel::WIDTH, height: crate::panel::HEIGHT, pixels }
            }
        };
        let inverted = picture.inverted();
        let bits = inverted.to_bitmap().iter().map(|p| u8::from(*p) * 255).collect();
        frame = Frame::Picture(Picture { width: inverted.width, height: inverted.height, pixels: Pixels::One(bits) });
    }
    Ok(frame)
}

/// Answers one command from the socket.
pub fn handle(
    state: &mut State,
    message: &Json,
    tools: &Tools<'_, '_, '_>,
    now: f64,
    afk: Option<Afk>,
    actives: &mut Actives<'_>,
) -> Result<(Json, Option<String>), FontError> {
    let command = message.get("cmd").cloned().unwrap_or(Json::Null);
    let reply = match command.as_str() {
        Some("notify") => {
            match seconds(message.get("secs"), 5.0).and_then(|secs| Ok((secs, notify_frame(message, tools)?))) {
                Ok((secs, frame)) => {
                    state.notify.push(frame, now, secs);
                    state.wake = true;
                    ok()
                }
                Err(e) => error(&e),
            }
        }
        Some("clear") => {
            state.notify.clear();
            ok()
        }
        Some("release") => match seconds(message.get("secs"), 30.0) {
            // the panel goes to another process (an animation player), for a while, so a crashed one can't keep it
            Ok(secs) => {
                state.released_until = now + secs.clamp(0.0, 1800.0);
                Json::obj([("ok", Json::Bool(true)), ("released_for", Json::Float(secs))])
            }
            Err(e) => error(&e),
        },
        Some("resume") => {
            state.released_until = 0.0;
            ok()
        }
        Some("action") => {
            let Some(action) = message.get("action").filter(|a| a.truthy()) else {
                return Ok((error("no action given"), None));
            };
            let line = act(state, tools, &action.py_str(), now)?;
            let reply = Json::obj([
                ("ok", Json::Bool(true)),
                ("mode", state.forced_mode.clone().unwrap_or_else(|| "auto".to_owned()).into()),
                ("blanked", Json::Bool(state.blank_override)),
            ]);
            return Ok((reply, Some(line)));
        }
        Some("frame") => Json::obj([
            ("ok", Json::Bool(true)),
            ("fb", state.last_fb.map(|fb| base64(&fb)).into()),
            ("source", state.current_source.clone().into()),
            ("blanked", Json::Bool(state.blanked)),
            ("blank_reason", state.blank_reason.clone().into()),
            ("released", Json::Bool(now < state.released_until)),
            ("forced_mode", state.forced_mode.clone().into()),
        ]),
        Some("status") => {
            let names = actives(state, now);
            let afk = afk.map_or(Json::Null, |a| {
                Json::obj([
                    ("idle_for", Json::Float(steelmc_common::py_round(a.idle_for, 1))),
                    ("afk_after", Json::Float(a.after)),
                    ("watching", Json::Int(a.watching as i64)),
                ])
            });
            Json::obj([
                ("ok", Json::Bool(true)),
                ("source", state.current_source.clone().into()),
                ("sources", Json::List(names.into_iter().map(Json::from).collect())),
                ("blanked", Json::Bool(state.blanked)),
                ("blank_reason", state.blank_reason.clone().into()),
                ("afk", afk),
                ("device_error", state.device_error.clone().into()),
                ("forced_mode", state.forced_mode.clone().into()),
            ])
        }
        _ => error(&format!("unknown command: {}", command.py_repr())),
    };
    Ok((reply, None))
}

/// A frame as the panel takes it: shifted against burn-in and packed, or a picture fitted and packed.
pub fn packed(frame: &Frame, shift: impl Fn(&Canvas) -> Canvas, radius: f64) -> [u8; FB_LEN] {
    match frame {
        Frame::Canvas(c) => pack(&shift(c).pixels),
        Frame::Packed(fb) => **fb,
        Frame::Picture(p) if radius <= 0.0 => p.frame(),
        // pasted onto the panel's 1-bit frame: made 1-bit at its own size first, then shifted and cut to the panel
        Frame::Picture(p) => {
            let bitmap = p.to_bitmap();
            pack(&shift(&Canvas { width: p.width, height: p.height, pixels: bitmap }).pixels)
        }
    }
}
