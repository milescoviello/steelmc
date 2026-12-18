//! The daemon's loop: which source wins the panel, blanking, releasing the panel to another program, and riding out a
//! keyboard that's unplugged.

use super::draw::compose;
use super::game::{Game, MangoHud};
use super::idle;
use super::layout::Fonts;
use super::nowplaying::{Lyrics, Video};
use super::qwen::Qwen;
use super::sensors::Sensors;
use super::state::{Frame, State, packed};
use crate::panel::{Display, FB_LEN, NoPanel};
use std::path::Path;
use steelmc_common::Json;
use steelmc_hid::{OpenError, Transport};

/// A source of frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Frames pushed over the socket; above everything.
    Notify,
    /// Frame rate, GPU, CPU and paging while a game runs.
    Game,
    /// A local model server's prefill, decode rate and GPU.
    Qwen,
    /// A video in step with the track playing.
    Video,
    /// The current synced lyric, or the now-playing card.
    Lyrics,
    /// Capacity bars and CPU and GPU rows; always there.
    Idle,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Notify => "notify",
            Kind::Game => "game",
            Kind::Qwen => "qwen",
            Kind::Video => "video",
            Kind::Lyrics => "lyrics",
            Kind::Idle => "idle",
        }
    }

    pub fn fps(self) -> f64 {
        match self {
            Kind::Notify => 10.0,
            Kind::Game | Kind::Qwen => 2.0,
            Kind::Video => 30.0,
            Kind::Lyrics => 15.0,
            Kind::Idle => 1.0,
        }
    }
}

/// Every source there is, highest priority first (the config can reorder them).
pub fn sources(config: &Json, only: Option<&str>) -> Result<Vec<Kind>, String> {
    let priority = |k: Kind| config.get("sources").and_then(|s| s.get(k.name())).and_then(Json::as_f64).unwrap_or(0.0);
    let mut kinds = vec![Kind::Notify, Kind::Game, Kind::Qwen, Kind::Video, Kind::Lyrics, Kind::Idle];
    kinds.sort_by(|a, b| priority(*b).total_cmp(&priority(*a)));
    if let Some(only) = only {
        let wanted: Vec<&str> = only.split(',').collect();
        kinds.retain(|k| wanted.contains(&k.name()));
        if kinds.is_empty() {
            return Err(format!("apex-oledd: no such source: {only}"));
        }
    }
    Ok(kinds)
}

/// How the loop waits before its next step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wait {
    /// For this long, unless the daemon is stopping.
    Ticks(f64),
    /// For this long, or until something wakes it (a keypress, a notification), and then it clears the wake.
    Woken(f64),
}

/// What reasons there are to keep the panel dark, from outside the daemon's own state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Absence {
    /// The session is locked.
    pub locked: bool,
    /// logind says the session is idle.
    pub idle: bool,
    /// No input for a while, by evdev.
    pub away: bool,
}

/// Why the panel should be dark (manual, locked, idle or away), or None to draw. A notification pushed over the
/// socket lights it through idle and away, but not through manual or locked.
pub fn should_blank(state: &mut State, config: &Json, absence: Absence, now: f64) -> Option<&'static str> {
    if state.blank_override {
        return Some("manual");
    }
    let display =
        |key: &str, default: bool| config.get("display").and_then(|d| d.get(key)).map_or(default, Json::truthy);
    if display("blank_on_lock", true) && absence.locked {
        return Some("locked");
    }
    let why = if display("blank_on_idle", false) && absence.idle {
        Some("idle")
    } else if absence.away {
        Some("away")
    } else {
        None
    };
    if why.is_some() && state.notify.active(now) {
        return None;
    }
    why
}

/// The panel, while the loop has it open, and how long it's been missing.
pub struct Panel<T: Transport> {
    display: Option<Display<T>>,
    last_fb: Option<[u8; FB_LEN]>,
    fails: u32,
    since: f64,
}

impl<T: Transport> Default for Panel<T> {
    fn default() -> Panel<T> {
        Panel { display: None, last_fb: None, fails: 0, since: 0.0 }
    }
}

/// Python's text for an OSError, "[Errno 19] No such device".
fn os_error(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => {
            let text = e.to_string();
            let reason = text.split(" (os error").next().unwrap_or(&text);
            format!("[Errno {code}] {reason}")
        }
        None => e.to_string(),
    }
}

/// The views that keep something between frames.
#[derive(Debug)]
pub struct Views {
    pub game: Game,
    /// Set by the thread that polls the model servers.
    pub qwen: std::sync::Arc<std::sync::Mutex<Qwen>>,
    pub lyrics: Lyrics,
    pub video: Video,
}

impl Views {
    /// The views, reading the nowplaying daemon's state from `nowplaying` and MangoHud's logs from `mangohud`.
    pub fn new(nowplaying: &Path, mangohud: &Path) -> Views {
        Views {
            game: Game::new(MangoHud::new(mangohud.to_owned())),
            qwen: std::sync::Arc::default(),
            lyrics: Lyrics::new(nowplaying.to_owned()),
            video: Video::new(nowplaying.to_owned()),
        }
    }

    /// Whether the source has something to show now.
    pub fn active(&mut self, kind: Kind, state: &mut State, sensors: &Sensors<'_>, config: &Json, now: f64) -> bool {
        match kind {
            Kind::Notify => state.notify.active(now),
            Kind::Game => self.game.active(now, config, sensors),
            Kind::Qwen => self.qwen.lock().expect("the model view").active(now, config),
            Kind::Video => self.video.active(now, config),
            Kind::Lyrics => self.lyrics.active(now, config),
            Kind::Idle => true,
        }
    }
}

/// The source names active now, as `status` lists them.
pub fn actives(
    sources: &[Kind],
    state: &mut State,
    views: &mut Views,
    sensors: &Sensors<'_>,
    config: &Json,
    now: f64,
) -> Vec<String> {
    sources.iter().filter(|k| views.active(**k, state, sensors, config, now)).map(|k| k.name().to_owned()).collect()
}

/// What a step needs from the daemon: its state and config, and what the sources draw with.
pub struct Daemon<'a, 'h, 't, 'f> {
    pub state: &'a mut State,
    pub config: &'a Json,
    pub fonts: &'a Fonts<'t, 'f>,
    pub sensors: &'a mut Sensors<'h>,
    pub sources: &'a [Kind],
    pub views: &'a mut Views,
    pub absence: Absence,
}

impl Daemon<'_, '_, '_, '_> {
    fn active(&mut self, kind: Kind, now: f64) -> bool {
        self.views.active(kind, self.state, self.sensors, self.config, now)
    }

    fn render(&mut self, kind: Kind, now: f64) -> Result<Option<Frame>, String> {
        match kind {
            Kind::Notify => Ok(self.state.notify.frame()),
            Kind::Game => {
                self.views.game.render(now, self.config, self.fonts, self.sensors).map(|c| Some(Frame::Canvas(c)))
            }
            Kind::Qwen => {
                let qwen = self.views.qwen.lock().expect("the model view");
                qwen.render(self.config, self.fonts).map(|c| c.map(Frame::Canvas))
            }
            Kind::Video => Ok(self.views.video.render(now, self.config).map(|fb| Frame::Packed(Box::new(fb)))),
            Kind::Lyrics => self.views.lyrics.render(now, self.config, self.fonts).map(|c| c.map(Frame::Canvas)),
            Kind::Idle => idle::render(self.sensors, self.config, self.fonts).map(|c| Some(Frame::Canvas(c))),
        }
        .map_err(|e| e.to_string())
    }

    /// The first active source and what it draws, as `--preview` shows it; the last source when none is active.
    pub fn first_frame(&mut self, now: f64) -> Result<(Kind, Option<Frame>), String> {
        let sources = self.sources;
        let kind = sources.iter().copied().find(|k| self.active(*k, now)).unwrap_or(*sources.last().expect("a source"));
        Ok((kind, self.render(kind, now)?))
    }

    /// The burn-in shift's radius and period.
    pub fn shift(&self) -> (f64, f64) {
        let display = |key: &str, default: f64| {
            self.config.get("display").and_then(|d| d.get(key)).and_then(Json::as_f64).unwrap_or(default)
        };
        (display("burnin_shift", 2.0), display("burnin_period", 611.0))
    }

    /// One turn of the loop: open the panel if it's shut, blank it or pick a source and draw, and say how long to wait.
    /// Lines for the log come back too.
    pub fn step<T: Transport>(
        &mut self,
        panel: &mut Panel<T>,
        now: f64,
        open: &mut dyn FnMut(&Path) -> Result<T, OpenError>,
        device: Option<&Path>,
        hidraw: &Path,
        log: &mut Vec<String>,
    ) -> Wait {
        match self.try_step(panel, now, open, device, hidraw, log) {
            Ok(wait) => wait,
            Err(e) => {
                // log the change, not every retry: an evening unplugged would otherwise fill the log
                if panel.fails == 0 {
                    panel.since = now;
                    log.push(format!("device unavailable ({e}); retrying quietly"));
                } else if [30, 300, 3000].contains(&panel.fails) {
                    log.push(format!(
                        "still no device after {} attempts ({:.0} min)",
                        panel.fails,
                        (now - panel.since) / 60.0
                    ));
                }
                panel.fails += 1;
                self.state.device_error = Some(e);
                panel.display = None;
                // back off from 2 s to 30 s
                Wait::Ticks((2.0 * 2f64.powi(panel.fails.min(5) as i32 - 1)).min(30.0))
            }
        }
    }

    fn healthy<T: Transport>(&mut self, panel: &mut Panel<T>, now: f64, log: &mut Vec<String>) {
        if panel.fails > 0 {
            let path = panel.display.as_ref().map(|d| d.path.display().to_string()).unwrap_or_default();
            log.push(format!(
                "device back after {} attempts ({:.0}s without it): {path}",
                panel.fails,
                now - panel.since
            ));
        }
        panel.fails = 0;
        self.state.device_error = None;
    }

    fn try_step<T: Transport>(
        &mut self,
        panel: &mut Panel<T>,
        now: f64,
        open: &mut dyn FnMut(&Path) -> Result<T, OpenError>,
        device: Option<&Path>,
        hidraw: &Path,
        log: &mut Vec<String>,
    ) -> Result<Wait, String> {
        if now < self.state.released_until {
            // another program has the panel: let go of it, and idle until the lease runs out
            if panel.display.take().is_some() {
                panel.last_fb = None;
                log.push("panel released to another process".to_owned());
            }
            return Ok(Wait::Ticks(0.25));
        }
        if panel.display.is_none() {
            let display = Display::open(device, hidraw, &mut *open).map_err(|NoPanel(e)| e)?;
            if panel.fails == 0 {
                log.push(format!("opened {}", display.path.display()));
                log.extend(display.note());
            }
            panel.display = Some(display);
            panel.last_fb = None;
        }
        if let Some(why) = should_blank(self.state, self.config, self.absence, now) {
            if !self.state.blanked {
                panel.display.as_mut().expect("opened above").blank().map_err(|e| os_error(&e))?;
                self.healthy(panel, now, log);
                (panel.last_fb, self.state.blanked) = (None, true);
                log.push(format!("blanked ({why})"));
            }
            self.state.blank_reason = Some(why.to_owned());
            // sleep until something happens, so a keypress lights the panel as it lands
            return Ok(Wait::Woken(1.0));
        }
        if self.state.blanked {
            log.push("unblanked".to_owned());
        }
        (self.state.blanked, self.state.blank_reason) = (false, None);
        // a notification always wins (it's the hotkeys' own confirmation), then a pinned mode, then priority
        let mut source = self.state.notify.active(now).then_some(Kind::Notify);
        if source.is_none() {
            let mode = self.state.forced_mode.clone();
            source = mode.and_then(|mode| self.sources.iter().copied().find(|k| k.name() == mode));
        }
        let sources = self.sources;
        let auto = sources.iter().copied().find(|k| self.active(*k, now));
        let Some(mut source) = source.or(auto) else { return Ok(Wait::Ticks(0.5)) };
        if self.state.current_source.as_deref() != Some(source.name()) {
            log.push(format!("source -> {}", source.name()));
        }
        self.state.current_source = Some(source.name().to_owned());
        let mut frame = self.render(source, now)?;
        match auto {
            // a pinned source with nothing to draw mustn't leave the panel frozen on a stale frame
            Some(auto) if frame.is_none() && source != auto => (source, frame) = (auto, self.render(auto, now)?),
            _ => {}
        }
        if let Some(frame) = frame {
            let (radius, period) = self.shift();
            let fb = packed(&frame, |c| compose(c, now, radius, period), radius);
            if panel.last_fb != Some(fb) {
                panel.display.as_mut().expect("opened above").send(&fb).map_err(|e| os_error(&e))?;
                panel.last_fb = Some(fb);
                self.state.last_fb = Some(fb);
                self.healthy(panel, now, log);
            }
        }
        Ok(Wait::Ticks(1.0 / source.fps()))
    }

    /// The panel left dark when the daemon stops.
    pub fn finish<T: Transport>(panel: &mut Panel<T>) {
        if let Some(display) = panel.display.as_mut() {
            let _ = display.blank();
        }
        panel.display = None;
    }
}
