//! The commands that read the keys as they move: bars, stream, lights, paint, the typing profile and health.

use super::Context;
use super::screen::Screen;
use crate::Error;
use crate::curve::TRAVEL_MM;
use crate::effects::EffectOptions;
use crate::holder::Holder;
use crate::keys::{Keys, key_names};
use crate::lights::{Board, Lighting, Rgb};
use crate::net::{OscSink, ServeSink, Sink, UdpSink, host_port, is_loopback};
use crate::press::Tracker;
use crate::profile::{TypingProfile, TypingRecorder, key_health};
use crate::remote::{JOB, OFF};
use serde_json::Value;
use std::fmt::Write as _;
use steelmc_common::{Json, py_round};

type Depths = Vec<(&'static str, f64)>;
/// A key's health: name, rest offset, noise, range, and what looks wrong.
type Row<'a> = (&'a str, f64, f64, i64, Vec<String>);

/// A key-driven mode, and what its screen shows.
pub struct Driven<'h> {
    pub holder: &'h mut dyn Holder,
    screen: Option<Screen>,
    scans: u32,
    rate: f64,
    last: f64,
    drawn: f64,
}

impl<'h> Driven<'h> {
    /// Shows the mode's own lines while it runs in a terminal.
    pub fn new(ctx: &mut Context, holder: &'h mut dyn Holder) -> Result<Driven<'h>, Error> {
        let screen = ctx.terminal.then(Screen::open).transpose()?;
        let last = (ctx.clock)();
        Ok(Driven { holder, screen, scans: 0, rate: 0.0, last, drawn: 0.0 })
    }

    /// Puts the terminal back and hands the mode back, to be closed.
    pub fn finish(self) -> &'h mut dyn Holder {
        drop(self.screen);
        self.holder
    }

    fn frame(&mut self, now: f64) {
        self.scans += 1;
        if now - self.last >= 1.0 {
            (self.rate, self.scans, self.last) = (f64::from(self.scans) / (now - self.last), 0, now);
        }
        if let Some(screen) = &self.screen {
            if now - self.drawn >= 0.05 {
                self.drawn = now;
                screen.draw(&self.holder.lines(self.rate));
            }
        }
    }
}

/// Read, act, repeat at `hz` until stopped. Comes back after an unplug or a suspend, and lets go of the lights, and of
/// every output a mode holds, while the keyboard is away.
pub fn run_loop<'l>(
    ctx: &mut Context,
    hz: f64,
    keys: &Keys,
    mut on_frame: impl FnMut(&mut Context, &Depths, f64) -> Result<(), Error>,
    mut lights: Option<&mut (dyn Lighting + 'l)>,
    mut driven: Option<&mut Driven>,
) -> Result<(), Error> {
    if !crate::in_job() {
        drop(ctx.keyboard()?); // a problem at the start is reported; a job has no one to report to, so it waits
    }
    let mut waiting = false;
    loop {
        match session(ctx, hz, keys, &mut on_frame, lights.as_deref_mut(), driven.as_deref_mut(), &mut waiting) {
            Ok(()) => return Ok(()),
            Err(Error::AccessDenied(m)) if !waiting && !crate::in_job() => return Err(Error::AccessDenied(m)),
            Err(Error::Disconnected(_) | Error::NotFound(_) | Error::AccessDenied(_)) => {
                if let Some(driven) = driven.as_deref_mut() {
                    driven.holder.release(ctx.err)?;
                }
                if !waiting {
                    let _ = writeln!(ctx.err, "Keyboard went away. Waiting for it.");
                    waiting = true;
                }
                (ctx.sleep)(std::time::Duration::from_secs(1));
                if (ctx.stopped)() {
                    return Ok(());
                }
            }
            Err(e) => return Err(e),
        }
    }
}

/// One stretch with the keyboard connected: the mode attached, lights on, read until stopped, lights off.
fn session<'l>(
    ctx: &mut Context,
    hz: f64,
    keys: &Keys,
    on_frame: &mut impl FnMut(&mut Context, &Depths, f64) -> Result<(), Error>,
    mut lights: Option<&mut (dyn Lighting + 'l)>,
    mut driven: Option<&mut Driven>,
    waiting: &mut bool,
) -> Result<(), Error> {
    let mut kb = ctx.keyboard()?;
    if *waiting {
        let _ = writeln!(ctx.err, "Keyboard is back.");
        *waiting = false;
    }
    if let Some(driven) = driven.as_deref_mut() {
        let missing: Vec<&str> = driven.holder.keys().iter().copied().filter(|k| !kb.keys.contains(k)).collect();
        if !missing.is_empty() {
            return Err(Error::Apex(format!("No sensor fitted on this keyboard for: {}", missing.join(" "))));
        }
        driven.holder.attach(ctx.err)?;
    }
    if let Some(lights) = lights.as_deref_mut() {
        lights.start(&mut kb)?;
    }
    let result = stream(ctx, &mut kb, hz, keys, on_frame, lights.as_deref_mut(), driven);
    if let Some(lights) = lights {
        lights.stop(&mut kb)?;
    }
    result
}

/// Reads until stopped, at up to `hz`. Returns once asked to stop.
fn stream<'l>(
    ctx: &mut Context,
    kb: &mut Board,
    hz: f64,
    keys: &Keys,
    on_frame: &mut impl FnMut(&mut Context, &Depths, f64) -> Result<(), Error>,
    mut lights: Option<&mut (dyn Lighting + 'l)>,
    mut driven: Option<&mut Driven>,
) -> Result<(), Error> {
    kb.stream_at(hz);
    let period = 1.0 / hz;
    let mut due = (ctx.clock)();
    let mut last = due;
    loop {
        if (ctx.stopped)() {
            return Ok(());
        }
        let every = driven.as_deref().is_some_and(|d| d.holder.wants_every_key());
        let depths = kb.read(if every { &Keys::All } else { keys })?;
        let now = (ctx.clock)();
        if let Some(driven) = driven.as_deref_mut() {
            driven.holder.update(&depths, now - last, ctx.err)?;
        }
        last = now;
        if let Some(lights) = lights.as_deref_mut() {
            lights.update(kb, &depths, now)?;
        }
        on_frame(ctx, &depths, now)?;
        if let Some(driven) = driven.as_deref_mut() {
            driven.frame(now);
        }
        due += period;
        let delay = due - (ctx.clock)();
        if delay > 0.0 {
            (ctx.sleep)(std::time::Duration::from_secs_f64(delay));
        } else {
            due = (ctx.clock)();
        }
    }
}

/// The keys a command names, or `None` for every key (`all` or nothing given).
pub(super) fn selected(keys: Option<&str>) -> Result<Option<Vec<&'static str>>, Error> {
    match keys {
        None | Some("all") => Ok(None),
        Some(text) => key_names(&Keys::Text(text.to_owned())),
    }
}

fn as_keys(names: Option<&Vec<&'static str>>) -> Keys {
    names.map_or(Keys::All, |n| Keys::List(n.iter().map(|&k| k.to_owned()).collect()))
}

fn bar(mm: f64, mark: Option<f64>, width: usize) -> String {
    let filled = (width as f64 * mm / TRAVEL_MM) as usize;
    let mut cells: Vec<char> = (0..width).map(|i| if i < filled { '#' } else { ' ' }).collect();
    if let Some(mark) = mark {
        let at = ((width as f64 * mark / TRAVEL_MM) as usize).min(width - 1);
        cells[at] = if mm < mark { '|' } else { '#' };
    }
    cells.into_iter().collect()
}

/// Every pressed key, in as many columns as it takes to fit the terminal.
fn bar_lines(pressed: &[(f64, &str)], marks: &[(&str, f64)], columns: usize, rows: usize) -> Vec<String> {
    if pressed.is_empty() {
        return vec!["Press a key slowly.".to_owned()];
    }
    let rows = rows.max(1);
    let count = pressed.len().div_ceil(rows);
    let width = columns / count;
    let size = width.saturating_sub(17).clamp(6, 40);
    let cells: Vec<String> = pressed
        .iter()
        .map(|&(mm, name)| {
            let mark = marks.iter().find(|(k, _)| *k == name).map(|(_, m)| *m);
            format!("{name:7}|{}| {mm:3.1} mm", bar(mm, mark, size))
        })
        .collect();
    (0..rows.min(cells.len()))
        .map(|row| {
            let line = cells.iter().skip(row).step_by(rows).fold(String::new(), |mut line, cell| {
                let _ = write!(line, "{cell:width$}");
                line
            });
            line.trim_end().to_owned()
        })
        .collect()
}

pub fn bars(ctx: &mut Context, keys: Option<&str>, hz: Option<f64>) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    if !ctx.terminal {
        return Err(Error::Apex("The live bars need a terminal. For piping, use: apex-analog stream".to_owned()));
    }
    let names = key_names(&keys.map_or(Keys::All, |k| Keys::Text(k.to_owned())))?;
    let marks: Vec<(&str, f64)> = kb.actuation(&Keys::All)?.into_iter().map(|(k, (p, _))| (k, p.press)).collect();
    let screen = Screen::open()?;
    let hz = hz.filter(|h| *h != 0.0).unwrap_or(60.0);
    kb.stream_at(hz);
    let (mut scans, mut rate, mut last) = (0u32, 0.0, (ctx.clock)());
    let mut due = last;
    while !(ctx.stopped)() {
        let depths = kb.read(&as_keys(names.as_ref()))?;
        scans += 1;
        let now = (ctx.clock)();
        if now - last >= 1.0 {
            (rate, scans, last) = (f64::from(scans) / (now - last), 0, now);
        }
        let mut pressed: Vec<(f64, &str)> = depths.iter().filter(|(_, mm)| *mm > 0.0).map(|&(k, mm)| (mm, k)).collect();
        pressed.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(a.1)));
        let (columns, rows) = screen.size();
        let mut lines = vec![
            format!(
                "apex-analog  {} keys, {rate:.0} updates/s, | marks where the key actuates. Ctrl-C quits.",
                depths.len()
            ),
            String::new(),
        ];
        lines.extend(bar_lines(&pressed, &marks, columns, rows.saturating_sub(3)));
        screen.draw(&lines);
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

/// Where `stream` sends its updates besides stdout.
pub struct Outputs<'a> {
    pub udp: Option<&'a str>,
    pub osc: Option<&'a str>,
    pub serve: Option<u16>,
}

impl Outputs<'_> {
    /// Whether any is asked for. Port 0 is no server, as it gives no port anyone could know to connect to.
    pub fn any(&self) -> bool {
        self.udp.is_some() || self.osc.is_some() || self.serve.is_some_and(|p| p != 0)
    }

    pub(super) fn sinks(&self, keys: Option<&str>) -> Result<Vec<Box<dyn Sink>>, Error> {
        if self.any() {
            let targets: Vec<&str> = [self.udp, self.osc].into_iter().flatten().collect();
            let Some(keys) = keys.filter(|k| !k.is_empty()) else {
                return Err(Error::Invalid(
                    "Network outputs need --keys, for example --keys WASD, so everything you type isn't sent out. --keys \
                     all sends every key, on this machine only."
                        .to_owned(),
                ));
            };
            if keys == "all" {
                for target in &targets {
                    if !is_loopback(&host_port(target)?.0) {
                        return Err(Error::Invalid(
                            "--keys all would send everything you type off this machine, passwords included. List the keys \
                             you want."
                                .to_owned(),
                        ));
                    }
                }
            }
        }
        let mut sinks: Vec<Box<dyn Sink>> = Vec::new();
        if let Some(udp) = self.udp {
            sinks.push(Box::new(UdpSink::new(udp)?));
        }
        if let Some(osc) = self.osc {
            sinks.push(Box::new(OscSink::new(osc)?));
        }
        if let Some(port) = self.serve.filter(|p| *p != 0) {
            sinks.push(Box::new(ServeSink::new(port)?));
        }
        Ok(sinks)
    }
}

pub fn stream_command(
    ctx: &mut Context,
    keys: Option<&str>,
    events: bool,
    down: f64,
    up: f64,
    hz: Option<f64>,
    outputs: &Outputs,
) -> Result<i32, Error> {
    let explicit = selected(keys)?;
    let mut sinks = outputs.sinks(keys)?;
    let mut tracker = events.then(|| Tracker::new(down, up));
    let hz = hz.filter(|h| *h != 0.0).unwrap_or(if events { 200.0 } else { 60.0 });
    let explicit_given = explicit.is_some();
    run_loop(
        ctx,
        hz,
        &as_keys(explicit.as_ref()),
        |ctx, depths, now| {
            let mut send = |message: Json| {
                if sinks.is_empty() {
                    writeln!(ctx.out, "{}", message.dumps()).and_then(|()| ctx.out.flush()).map_err(|e| {
                        if e.kind() == std::io::ErrorKind::BrokenPipe {
                            Error::Closed
                        } else {
                            Error::Apex(format!("Can't write the output: {e}"))
                        }
                    })?;
                }
                for sink in &mut sinks {
                    sink.send(&message);
                }
                Ok(())
            };
            if let Some(tracker) = tracker.as_mut() {
                for e in tracker.update(depths, now) {
                    send(Json::obj([
                        ("key", Json::from(e.key)),
                        ("event", Json::from(if e.down { "down" } else { "up" })),
                        ("mm", Json::Float(e.mm)),
                        ("velocity", Json::Float(e.velocity)),
                        ("t", Json::Float(py_round(e.time, 4))),
                    ]))?;
                }
                Ok(())
            } else {
                send(Json::obj(
                    depths
                        .iter()
                        .filter(|(_, mm)| explicit_given || *mm > 0.0)
                        .map(|&(k, mm)| (k, Json::Float(py_round(mm, 2)))),
                ))
            }
        },
        None,
        None,
    )?;
    Ok(0)
}

/// A colour like `FF5A00`.
pub fn rgb(text: &str) -> Result<Rgb, Error> {
    super::binds::rgb(text)
}

/// The lighting `lights` and the other commands' `--lights` ask for.
pub struct LightOptions<'a> {
    pub effect: &'a str,
    pub keep: bool,
    pub color: Option<&'a str>,
    pub base: &'a str,
    pub fade: Option<f64>,
    pub stats: &'a str,
    pub port: u16,
    pub redline: Option<f64>,
}

/// Effects that follow key depth, so they need every key read.
pub const USES_DEPTH: [&str; 3] = ["glow", "ripple", "heatmap"];

pub fn make_effect(ctx: &Context, o: &LightOptions) -> Result<Box<dyn Lighting>, Error> {
    let color = o.color.map(rgb).transpose()?;
    let base = rgb(o.base)?;
    let totals = if o.effect == "heatmap" {
        let path = ctx.paths.state("typing-profile.json");
        path.exists()
            .then(|| crate::config::load_json(&path).ok())
            .flatten()
            .map(|data| TypingProfile::from_json(&data).counts())
    } else {
        None
    };
    let options = EffectOptions {
        name: o.effect.to_owned(),
        color,
        base,
        fade: o.fade,
        keep: o.keep,
        stats: o.stats.split(',').map(str::to_owned).collect(),
        port: o.port,
        redline: o.redline,
        totals,
    };
    crate::effects::make_effect(options, &ctx.inputs)
}

pub fn lights(
    ctx: &mut Context,
    off: bool,
    keys: Option<&str>,
    o: &LightOptions,
    mouse: bool,
    hz: Option<f64>,
) -> Result<i32, Error> {
    if off {
        if let Some(mut client) = (ctx.daemon)(false) {
            client.call(OFF, b"lights")?;
        }
        ctx.keyboard()?.clear_colors()?;
        ctx.say("Back to your normal lighting.");
        return Ok(0);
    }
    let effect = make_effect(ctx, o)?;
    let mut lighting: Box<dyn Lighting> = if mouse {
        let sync = crate::mouse_sync::MouseSync::new(Box::new(crate::mouse_sync::Aerox9));
        Box::new(crate::mouse_sync::MouseToo { effect, sync })
    } else {
        effect
    };
    let names: Keys = match keys {
        Some(k) => as_keys(key_names(&Keys::Text(k.to_owned()))?.as_ref()),
        None if USES_DEPTH.contains(&o.effect) => Keys::All,
        None => Keys::List(vec!["W".to_owned()]),
    };
    let screen = ctx.terminal.then(Screen::open).transpose()?;
    if let Some(screen) = &screen {
        let lines = [
            format!("apex-analog lights: {}", o.effect),
            String::new(),
            "Ctrl-C quits and restores your normal lighting.".to_owned(),
        ];
        screen.draw(&lines);
    }
    let hz = hz.filter(|h| *h != 0.0).unwrap_or(60.0);
    run_loop(ctx, hz, &names, |_, _, _| Ok(()), Some(lighting.as_mut()), None)?;
    drop(screen);
    Ok(0)
}

/// A colour from JSON: `"FF5A00"` or `[255, 90, 0]`.
fn rgb_any(value: &Value) -> Result<Rgb, Error> {
    if let Some(text) = value.as_str() {
        return rgb(text);
    }
    let bad = || {
        Error::Invalid(format!(
            "{} should be a colour like \"FF5A00\" or [255, 90, 0]",
            crate::config::value_repr(value)
        ))
    };
    let list = value.as_array().filter(|l| l.len() == 3).ok_or_else(bad)?;
    let mut out = [0; 3];
    for (slot, v) in out.iter_mut().zip(list) {
        *slot = v.as_u64().and_then(|n| u8::try_from(n).ok()).filter(|_| v.is_u64()).ok_or_else(bad)?;
    }
    Ok(out)
}

/// Colours from any program: one JSON object per line on stdin, like `{"W": "FF0000", "ESC": [0, 255, 0]}`,
/// `{"all": "000000"}` or `{"clear": true}`.
pub fn paint(ctx: &mut Context, stay: bool) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    let result = paint_lines(ctx, &mut kb);
    if !stay {
        kb.clear_colors()?;
    }
    result.map(|()| 0)
}

fn paint_lines(ctx: &mut Context, kb: &mut Board) -> Result<(), Error> {
    let mut line = String::new();
    loop {
        line.clear();
        match ctx.input.read_line(&mut line) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return Ok(()),
            Err(e) => return Err(Error::Apex(format!("Can't read the colours: {e}"))),
        }
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        let mut message: serde_json::Map<String, Value> =
            serde_json::from_str(text).map_err(|e| Error::Invalid(e.to_string()))?;
        if message.shift_remove("clear").is_some_and(|v| truthy(&v)) {
            kb.clear_colors()?;
        }
        if let Some(all) = message.shift_remove("all") {
            let [r, g, b] = rgb_any(&all)?;
            kb.set_all_colors(r, g, b)?;
        }
        if !message.is_empty() {
            let colors =
                message.iter().map(|(k, v)| Ok((k.clone(), rgb_any(v)?))).collect::<Result<Vec<_>, Error>>()?;
            kb.set_colors(&colors)?;
        }
    }
}

/// Whether Python would count a JSON value as true.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The always-on job behind `profile`.
pub fn record(ctx: &mut Context, hz: Option<f64>) -> Result<i32, Error> {
    let press_points = loop {
        match ctx.keyboard().and_then(|mut kb| kb.actuation(&Keys::All)) {
            Ok(settings) => break settings.into_iter().map(|(k, (p, _))| (k, p.press)).collect::<Vec<_>>(),
            Err(Error::NotFound(_) | Error::AccessDenied(_) | Error::Disconnected(_)) => {
                (ctx.sleep)(std::time::Duration::from_secs(5));
                if (ctx.stopped)() {
                    return Ok(0);
                }
            }
            Err(e) => return Err(e),
        }
    };
    let events = ctx.inputs.borrow_mut().key_events();
    let now = (ctx.clock)();
    let mut recorder = TypingRecorder::new(ctx.paths.state("typing-profile.json"), press_points, events, now);
    let hz = hz.filter(|h| *h != 0.0).unwrap_or(60.0);
    let failed = |e: std::io::Error| Error::Apex(format!("Can't save the typing profile: {e}"));
    let result =
        run_loop(ctx, hz, &Keys::All, |_, depths, now| recorder.update(depths, now).map_err(failed), None, None);
    recorder.save().map_err(failed)?;
    result.map(|()| 0)
}

pub fn profile(ctx: &mut Context, off: bool, on: bool, reset: bool) -> Result<i32, Error> {
    let path = ctx.paths.state("typing-profile.json");
    if off || on || reset {
        let mut client =
            (ctx.daemon)(true).ok_or_else(|| Error::Apex("Couldn't reach the apex-analog daemon.".to_owned()))?;
        client.call(OFF, b"recording")?;
        if reset && path.exists() {
            std::fs::remove_file(&path).map_err(|e| Error::Apex(format!("{}: {e}", path.display())))?;
        }
        if !off {
            client.call(JOB, br#"{"slot": "recording", "label": "recording", "argv": ["record"]}"#)?;
        }
        ctx.say(if reset {
            "Cleared. Recording again."
        } else if on {
            "Recording on."
        } else {
            "Recording off."
        });
        return Ok(0);
    }
    let settings = ctx.keyboard()?.actuation(&Keys::All)?;
    let mut presses: Vec<f64> = settings.iter().map(|(_, (p, _))| p.press).collect();
    presses.sort_by(f64::total_cmp);
    let median = match presses.len() {
        0 => None,
        n if n % 2 == 1 => Some(presses[n / 2]),
        n => Some(f64::midpoint(presses[n / 2 - 1], presses[n / 2])),
    };
    let data = crate::config::load_json(&path).map_err(|e| Error::Apex(format!("{}: {e}", path.display())))?;
    ctx.say(&TypingProfile::from_json(&data).report(median).join("\n"));
    Ok(0)
}

pub fn health(ctx: &mut Context, press: Option<f64>, all: bool) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    let mut samples: Vec<(&'static str, Vec<u16>)> = kb.keys.iter().map(|&k| (k, Vec::new())).collect();
    let deadline = (ctx.clock)() + 2.0;
    while (ctx.clock)() < deadline {
        for (key, value) in kb.raw(&Keys::All)? {
            if let Some((_, list)) = samples.iter_mut().find(|(k, _)| *k == key) {
                list.push(value);
            }
        }
    }
    let spans: Vec<(&str, i64)> =
        kb.calibration().iter().map(|(k, (top, rest))| (*k, i64::from(*top) - i64::from(*rest))).collect();
    let mut sorted: Vec<i64> = spans.iter().map(|(_, s)| *s).collect();
    sorted.sort_unstable();
    let typical = match sorted.len() {
        0 => 0,
        n if n % 2 == 1 => sorted[n / 2],
        n => ((sorted[n / 2 - 1] + sorted[n / 2]) as f64 / 2.0) as i64,
    };
    let rows: Vec<Row> = samples
        .iter()
        .map(|(key, values)| {
            let rest = f64::from(kb.calibration()[key].1);
            let n = values.len() as f64;
            let mean = values.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
            let noise = (values.iter().map(|&v| (f64::from(v) - mean).powi(2)).sum::<f64>() / n).sqrt();
            let span = spans.iter().find(|(k, _)| k == key).map_or(0, |(_, s)| *s);
            let offset = mean - rest;
            (*key, offset, noise, span, key_health(offset, noise, span, typical))
        })
        .collect();
    let mut peaks: Vec<(&'static str, f64)> = Vec::new();
    if let Some(seconds) = press {
        ctx.say(&format!("Press every key all the way down, one at a time. {seconds:.0} seconds."));
        let _ = ctx.out.flush();
        let deadline = (ctx.clock)() + seconds;
        while !(ctx.stopped)() {
            for (key, mm) in kb.read(&Keys::All)? {
                match peaks.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = entry.1.max(mm),
                    None => peaks.push((key, mm)),
                }
            }
            if (ctx.clock)() > deadline {
                break;
            }
            (ctx.sleep)(std::time::Duration::from_secs_f64(1.0 / 150.0));
        }
    }
    drop(kb);
    let fold = |init: f64, f: fn(f64, f64) -> f64, pick: fn(&Row) -> f64| rows.iter().map(pick).fold(init, f);
    ctx.say(&format!(
        "{} keys checked. Rest offset {:.0} to {:.0} counts, noise up to {:.1}, typical range {typical}.",
        rows.len(),
        fold(f64::INFINITY, f64::min, |r| r.1),
        fold(f64::NEG_INFINITY, f64::max, |r| r.1),
        fold(f64::NEG_INFINITY, f64::max, |r| r.2)
    ));
    let bad: Vec<&Row> = rows.iter().filter(|r| !r.4.is_empty()).collect();
    if bad.is_empty() {
        ctx.say("Nothing looks wrong.");
    } else {
        ctx.say(&format!("{} to look at:", bad.len()));
        for (key, _, _, _, problems) in bad {
            ctx.say(&format!("  {key:8}{}", problems.join("; ")));
        }
    }
    if all {
        ctx.say(&format!("\n{:8}{:>8}{:>7}{:>7}", "key", "offset", "noise", "range"));
        for (key, offset, noise, span, _) in &rows {
            ctx.say(&format!("{key:8}{offset:8.0}{noise:7.1}{span:7}"));
        }
    }
    if press.is_some() {
        let peak = |k: &str| peaks.iter().find(|(p, _)| *p == k).map_or(0.0, |(_, v)| *v);
        let untouched: Vec<&str> = samples.iter().map(|(k, _)| *k).filter(|k| peak(k) == 0.0).collect();
        let mut short: Vec<(&str, f64)> = peaks.iter().filter(|(_, v)| *v > 0.0 && *v < 3.5).copied().collect();
        short.sort_by(|a, b| a.1.total_cmp(&b.1));
        ctx.say(&format!("\nPressed {} of {} keys.", samples.len() - untouched.len(), samples.len()));
        if !short.is_empty() {
            let listed: Vec<String> = short.iter().map(|(k, v)| format!("{k} {v:.1} mm")).collect();
            ctx.say(&format!("Didn't reach the bottom: {}", listed.join(", ")));
        }
        if !untouched.is_empty() {
            ctx.say(&format!("Not pressed: {}", untouched.join(" ")));
        }
    }
    Ok(0)
}

/// Hands a long-running command to the daemon, so the terminal comes straight back.
pub fn detach(ctx: &mut Context, command: &str, argv: &[String]) -> Result<i32, Error> {
    let slot = super::admin::slot_of(command).expect("only commands with a slot run as jobs");
    let mut client = (ctx.daemon)(true).ok_or_else(|| {
        Error::Apex(
            "Couldn't start the apex-analog daemon. Run the command with --watch to run it in this terminal."
                .to_owned(),
        )
    })?;
    let request = Json::obj([
        ("slot", Json::from(slot)),
        ("label", Json::from(command)),
        ("argv", Json::List(argv.iter().map(|a| Json::from(a.as_str())).collect())),
        ("cwd", Json::from(ctx.cwd.as_str())),
    ]);
    let reply: Value = serde_json::from_slice(&client.call(JOB, request.dumps().as_bytes())?)
        .map_err(|e| Error::Apex(format!("The apex-analog daemon answered oddly: {e}")))?;
    let log = reply["log"].as_str().unwrap_or("").trim().to_owned();
    if !reply["ok"].as_bool().unwrap_or(false) {
        let said = log.replacen("apex-analog: ", "", 1);
        return Err(Error::Apex(if said.is_empty() { "It stopped straight away.".to_owned() } else { said }));
    }
    if !log.is_empty() {
        ctx.say(&log);
    }
    ctx.say(&format!("Running in the background. Turn it off with: apex-analog off {command}"));
    Ok(0)
}
