//! The model view: a local LLM server's prefill progress, decode rate, GPU and context window. It's read from Strata
//! (`/health` and `/metrics`) or llama-server (`qwen-status --json` and `/slots`), and claims the panel only while
//! something is happening, a turn has just finished, or the server is down under a program that needs it.

use super::config::{flag, font_size, setting};
use super::draw::draw_bar;
use super::layout::{Fonts, draw_centered, draw_right, draw_text, line_height, row_steps};
use super::sensors::Host;
use crate::panel::{HEIGHT, WIDTH};
use crate::text::Canvas;
use steelmc_common::Json;
use steelmc_hid::freetype::FontError;

/// States in which the server is working on a request.
const BUSY: [&str; 3] = ["loading", "reading", "generating"];

/// A prompt being read.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefill {
    pub frac: f64,
    pub done: f64,
    /// This prefill's own tokens (with prompt caching, only the uncached tail).
    pub total: Option<f64>,
    pub rate: Option<f64>,
    pub eta: Option<f64>,
    pub elapsed: Option<f64>,
}

/// What the view draws, whichever server it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub backend: Option<&'static str>,
    pub up: bool,
    pub broken: bool,
    /// off (no server), unloaded (no weights in memory), idle, loading (a request waits on the weights), reading,
    /// generating.
    pub state: &'static str,
    pub prefill: Option<Prefill>,
    /// The turn in flight's decode rate.
    pub live_tps: Option<f64>,
    /// The previous turn's average.
    pub last_tps: Option<f64>,
    /// `util_pct`, `power_w` and `temp_c`, as the server gave them.
    pub gpu: Option<Json>,
    /// (tokens resident, window).
    pub ctx: Option<(f64, f64)>,
}

impl View {
    fn off(backend: &'static str) -> View {
        View {
            backend: Some(backend),
            up: false,
            broken: false,
            state: "off",
            prefill: None,
            live_tps: None,
            last_tps: None,
            gpu: None,
            ctx: None,
        }
    }
}

fn number(value: Option<&Json>) -> Option<f64> {
    value.and_then(Json::as_f64)
}

/// A number that Python would count as true.
fn nonzero(value: Option<&Json>) -> Option<f64> {
    number(value).filter(|n| *n != 0.0)
}

fn object(value: Option<&Json>) -> Json {
    value.filter(|v| v.as_obj().is_some()).cloned().unwrap_or(Json::Obj(Vec::new()))
}

/// A live decode rate from a turn's running token count, sampled once a poll and smoothed: raw samples swing 18-25
/// tok/s on llama.cpp and 40-100 on Strata, whose speculative decoding lands tokens in bursts.
#[derive(Debug, Default)]
struct DecodeRate {
    last: Option<(f64, f64)>,
    tps: Option<f64>,
}

impl DecodeRate {
    /// `tokens` generated so far this turn, None when nothing is.
    fn update(&mut self, tokens: Option<f64>, now: f64) {
        let previous = self.last.take();
        let Some(tokens) = tokens else {
            self.tps = None;
            return;
        };
        self.last = Some((now, tokens));
        let Some((then, before)) = previous.filter(|(then, _)| now > *then) else { return };
        if tokens < before {
            self.tps = None; // a new turn
        } else if tokens > before {
            let rate = (tokens - before) / (now - then);
            self.tps = Some(self.tps.map_or(rate, |tps| 0.6 * tps + 0.4 * rate));
        }
    }
}

/// llama-server, read through `qwen-status --json` and its own `/slots`.
#[derive(Debug, Default)]
pub struct Llama {
    /// (tokens resident, window) from `/slots`.
    ctx_used: Option<(f64, f64)>,
    processing: bool,
    rate: DecodeRate,
}

impl Llama {
    /// The real context occupancy and the live decode count, from `/slots`; left as they were when it can't be read.
    fn poll_slots(&mut self, host: &dyn Host, config: &Json, now: f64) {
        let Some(url) = setting(config, "qwen", "slots_url").filter(|u| u.truthy()).map(Json::py_str) else { return };
        let Some(slots) = host.get(&url).and_then(|body| Json::parse(&body).ok()) else { return };
        let slot = match &slots {
            Json::List(items) => match items.first() {
                Some(first) => first.clone(),
                None => return,
            },
            other => other.clone(),
        };
        if slot.as_obj().is_none() {
            return;
        }
        if let (Some(used), Some(total)) = (number(slot.get("n_prompt_tokens")), nonzero(slot.get("n_ctx"))) {
            self.ctx_used = Some((used, total));
        }
        self.processing = slot.get("is_processing").is_some_and(Json::truthy);
        let first = match slot.get("next_token").filter(|t| t.truthy()) {
            None => Json::Obj(Vec::new()),
            Some(Json::List(tokens)) => tokens[0].clone(),
            Some(_) => return,
        };
        let first = if first.truthy() { first } else { Json::Obj(Vec::new()) };
        if first.as_obj().is_none() {
            return;
        }
        let decoded = number(first.get("n_decoded"));
        self.rate.update(if self.processing { decoded } else { None }, now);
    }

    /// A view, or None when `qwen-status` couldn't be read at all.
    fn poll(&mut self, host: &dyn Host, config: &Json) -> Option<View> {
        let now = host.now();
        self.poll_slots(host, config, now);
        let command = setting(config, "qwen", "command").map_or_else(|| "qwen-status".to_owned(), Json::py_str);
        let status = Json::parse(&host.run(&[&command, "--json"], 10.0)?).ok()?;
        status.as_obj()?;
        Some(self.view(&status))
    }

    fn view(&self, status: &Json) -> View {
        if !status.get("model_up").is_some_and(Json::truthy) {
            // the proxy only fronts llama-server: proxy up and model down means something died
            return View { broken: status.get("proxy_up").is_some_and(Json::truthy), ..View::off("llama") };
        }
        let prefill = object(status.get("prefill"));
        let ctx_size = nonzero(status.get("ctx_size")).unwrap_or(0.0);
        // a prefill interrupted mid-way stays in qwen-status's log; believe it only when the server is busy
        let reading = prefill.truthy()
            && !prefill.get("complete").is_some_and(Json::truthy)
            && (self.processing || self.ctx_used.is_none());
        let tokens_done = nonzero(prefill.get("tokens_done"));
        View {
            backend: Some("llama"),
            up: true,
            broken: false,
            state: if reading {
                "reading"
            } else if self.processing {
                "generating"
            } else {
                "idle"
            },
            prefill: reading.then(|| Prefill {
                frac: nonzero(prefill.get("fraction")).unwrap_or(0.0),
                done: tokens_done.unwrap_or(0.0),
                total: nonzero(prefill.get("tokens_total")).or(Some(ctx_size)),
                rate: number(prefill.get("tok_per_s")),
                eta: number(prefill.get("eta_s")),
                elapsed: number(prefill.get("elapsed_s")),
            }),
            live_tps: self.rate.tps,
            last_tps: number(status.get("gen_tok_s")),
            gpu: status.get("gpu").filter(|g| g.truthy()).cloned(),
            ctx: self.ctx_used.or_else(|| tokens_done.filter(|_| ctx_size != 0.0).map(|done| (done, ctx_size))),
        }
    }
}

/// Strata, read from `/health` (are the weights in memory) and `/metrics` (what it's doing, how far, the GPU).
#[derive(Debug, Default)]
pub struct Strata {
    rate: DecodeRate,
}

impl Strata {
    fn fetch(host: &dyn Host, url: &str) -> Option<Json> {
        let value = Json::parse(&host.get(url)?).ok()?;
        Some(if value.as_obj().is_some() { value } else { Json::Obj(Vec::new()) })
    }

    /// A view; stack off when it doesn't answer.
    fn poll(&mut self, host: &dyn Host, config: &Json) -> Option<View> {
        let base = setting(config, "qwen", "strata_url").filter(|u| u.truthy()).map(Json::py_str)?;
        let base = base.trim_end_matches('/');
        if base.is_empty() {
            return None;
        }
        let Some(health) = Strata::fetch(host, &format!("{base}/health")) else {
            self.rate.update(None, host.now());
            return Some(View::off("strata"));
        };
        // up but saying no more (behind an API key, say)
        let metrics = Strata::fetch(host, &format!("{base}/metrics")).unwrap_or(Json::Obj(Vec::new()));
        Some(self.view(&health, &metrics, host.now()))
    }

    fn view(&mut self, health: &Json, metrics: &Json, now: f64) -> View {
        let live = object(metrics.get("live"));
        let hardware = object(metrics.get("hardware"));
        let last = match metrics.get("requests").and_then(Json::as_list) {
            Some([first, ..]) if first.as_obj().is_some() => first.clone(),
            _ => Json::Obj(Vec::new()),
        };
        let loaded = health.get("loaded") != Some(&Json::Bool(false));
        let window =
            nonzero(health.get("max_context")).or_else(|| nonzero(object(metrics.get("engine")).get("max_context")));
        let state = match live.get("state").and_then(Json::as_str) {
            Some("reading") if !loaded => "loading", // a request woke the unloaded model
            Some("reading") => "reading",
            Some("generating") => "generating",
            Some("unloaded") => "unloaded",
            _ if loaded => "idle",
            _ => "unloaded",
        };
        let field = |key: &str| live.get(key);
        let prefill = (state == "reading").then(|| {
            // prompt_read counts the cached prefix too; the rate only fresh tokens, so the ETA holds either way
            let total = nonzero(field("prompt_total")).or_else(|| nonzero(field("prompt_tokens")));
            let done = nonzero(field("prompt_read")).unwrap_or(0.0);
            let rate = nonzero(field("prefill_tok_s_mean"));
            Prefill {
                frac: total.map_or(0.0, |t| (done / t).min(1.0)),
                done,
                total,
                rate,
                eta: rate.zip(total).map(|(r, t)| (t - done) / r),
                elapsed: number(field("elapsed_s")),
            }
        });
        let used = if state == "generating" {
            let generated = nonzero(field("generated")).unwrap_or(0.0);
            self.rate.update(Some(generated), now);
            Some(nonzero(field("prompt_tokens")).unwrap_or(0.0) + generated)
        } else {
            self.rate.update(None, now);
            if state == "reading" {
                number(field("prompt_read"))
            } else {
                Some(
                    nonzero(last.get("prompt_tokens")).unwrap_or(0.0)
                        + nonzero(last.get("output_tokens")).unwrap_or(0.0),
                )
            }
        };
        let gpu = hardware.get("gpu_util").filter(|u| **u != Json::Null).map(|util| {
            let at = |key: &str| hardware.get(key).cloned().unwrap_or(Json::Null);
            Json::obj([("util_pct", util.clone()), ("power_w", at("gpu_power")), ("temp_c", at("gpu_temp"))])
        });
        View {
            backend: Some("strata"),
            up: true,
            broken: false,
            state,
            prefill,
            live_tps: self.rate.tps,
            last_tps: number(last.get("decode_tok_s")),
            gpu,
            ctx: used.filter(|u| *u != 0.0).zip(window),
        }
    }
}

/// Whether a program runs as one of `names`, by the base name of its first or second argument (so `bun /path/to/omp`
/// counts as omp).
pub fn process_running(host: &dyn Host, names: &[String]) -> bool {
    if names.is_empty() {
        return false;
    }
    host.children("/proc").iter().filter(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit())).any(|pid| {
        let Some(cmdline) = host.read(&format!("/proc/{pid}/cmdline")) else { return false };
        cmdline.split('\0').take(2).any(|arg| names.iter().any(|n| n == arg.rsplit('/').next().unwrap_or(arg)))
    })
}

/// The servers, as the polling thread keeps them.
#[derive(Debug, Default)]
pub struct Servers {
    strata: Strata,
    llama: Llama,
}

impl Servers {
    /// A view from the configured server, or for auto Strata then llama-server: the first one up, else the worst
    /// news. Nothing answering while a program that needs a model runs is a broken stack.
    pub fn poll(&mut self, host: &dyn Host, config: &Json) -> Option<View> {
        let want = setting(config, "qwen", "backend").map_or_else(|| "auto".to_owned(), Json::py_str);
        let mut view: Option<View> = None;
        for name in ["strata", "llama"] {
            if want != name && ["strata", "llama"].contains(&want.as_str()) {
                continue;
            }
            let polled = if name == "strata" { self.strata.poll(host, config) } else { self.llama.poll(host, config) };
            let Some(polled) = polled else { continue };
            if polled.up {
                view = Some(polled);
                break;
            }
            if view.is_none() || polled.broken {
                view = Some(polled);
            }
        }
        let clients: Vec<String> = setting(config, "qwen", "clients")
            .and_then(Json::as_list)
            .map(|l| l.iter().map(Json::py_str).collect())
            .unwrap_or_default();
        if let Some(v) = view.as_mut() {
            if !v.up && !v.broken && process_running(host, &clients) {
                v.broken = true;
            }
        }
        view
    }
}

/// What the view shows, between polls.
#[derive(Debug, Default)]
pub struct Qwen {
    view: Option<View>,
    gen_seen: f64,
    was_busy: bool,
    broken_since: Option<f64>,
}

impl Qwen {
    /// Keep showing a finished turn this long.
    const GEN_FRESH: f64 = 10.0;
    /// MODEL DOWN lights nearly every pixel, and can stay true for hours: interrupt this long, then yield (pinned, it
    /// still shows).
    const ALARM_HOLD: f64 = 120.0;

    /// A new view: a turn just finished when the server leaves a busy state (not when its rolling rate wobbles).
    pub fn set(&mut self, view: Option<View>, now: f64) {
        let busy = view.as_ref().is_some_and(|v| BUSY.contains(&v.state));
        if self.was_busy && !busy {
            self.gen_seen = now;
        }
        self.was_busy = busy;
        if !view.as_ref().is_some_and(|v| v.broken) {
            self.broken_since = None;
        } else if self.broken_since.is_none() {
            self.broken_since = Some(now);
        }
        self.view = view;
    }

    /// Seconds until the next poll: soon while busy, seldom with the stack off.
    pub fn next_poll(&self) -> f64 {
        match &self.view {
            Some(v) if v.broken => 5.0,
            Some(v) if BUSY.contains(&v.state) => 1.0,
            Some(v) if v.up && v.backend == Some("strata") => 2.0,
            Some(v) if v.up => 5.0,
            _ => 30.0,
        }
    }

    pub fn active(&self, now: f64, config: &Json) -> bool {
        let Some(v) = self.view.as_ref().filter(|_| flag(config, "qwen", "enabled", true)) else { return false };
        if v.broken {
            return now - self.broken_since.unwrap_or(now) < Self::ALARM_HOLD;
        }
        v.up && (BUSY.contains(&v.state) || now - self.gen_seen < Self::GEN_FRESH)
    }

    pub fn render(&self, config: &Json, fonts: &Fonts<'_, '_>) -> Result<Option<Canvas>, FontError> {
        let Some(v) = &self.view else { return Ok(None) };
        let ui = fonts.get(font_size(config, "ui_size"))?;
        let big = fonts.get(font_size(config, "lyric_size"))?;
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let (w, top) = (WIDTH as i64, 4 + line_height(&ui)?);
        if v.broken || !v.up || ["loading", "unloaded"].contains(&v.state) {
            draw_centered(&mut canvas, 4, "QWEN", &ui, 0, w)?;
            let says = if v.broken {
                "MODEL DOWN"
            } else if v.up {
                v.state
            } else {
                "stack off"
            };
            draw_centered(&mut canvas, top, says, &big, 0, w)?;
            if v.broken {
                // inverted, so a dead server can't be missed
                canvas.pixels.iter_mut().for_each(|p| *p = !*p);
            }
            return Ok(Some(canvas));
        }
        let rows = row_steps(&ui, 3, HEIGHT as i64)?;
        if let Some(prefill) = v.prefill.as_ref().filter(|_| v.state == "reading") {
            Self::draw_prefill(&mut canvas, prefill, &rows, &ui)?;
            return Ok(Some(canvas));
        }
        draw_text(&mut canvas, 3, rows[0], "QWEN", &ui)?;
        let rate = match (v.live_tps.filter(|t| *t != 0.0), v.last_tps) {
            (Some(live), _) => format!("{live:.1} t/s"),
            // "last", so a stale average doesn't pass for the current speed
            (None, Some(last)) => format!("{last:.0} t/s last"),
            (None, None) => "idle".to_owned(),
        };
        draw_right(&mut canvas, 125, rows[0], &rate, &ui)?;
        if let Some(gpu) = v.gpu.as_ref().filter(|g| g.truthy()) {
            let shown = |key: &str| gpu.get(key).filter(|x| x.truthy()).map_or_else(|| "0".to_owned(), Json::py_str);
            let watts = nonzero(gpu.get("power_w")).unwrap_or(0.0);
            draw_text(&mut canvas, 3, rows[1], "GPU", &ui)?;
            draw_centered(&mut canvas, rows[1], &format!("{}%", shown("util_pct")), &ui, 30, 70)?;
            draw_centered(&mut canvas, rows[1], &format!("{watts:.0}W"), &ui, 66, 102)?;
            draw_right(&mut canvas, 125, rows[1], &format!("{}c", shown("temp_c")), &ui)?;
        }
        if let Some((used, total)) = v.ctx.filter(|(u, t)| *u != 0.0 && *t != 0.0) {
            draw_text(&mut canvas, 3, rows[2], &format!("ctx {}/{}", si_k(used), si_k(total)), &ui)?;
            draw_bar(&mut canvas, (76, rows[2] + 2, 125, rows[2] + 9), Some(used / total)).expect("a bar on the row");
        }
        Ok(Some(canvas))
    }

    /// The prompt being read: how far, how fast, how long to go (or, before a rate, how long so far).
    fn draw_prefill(
        canvas: &mut Canvas,
        prefill: &Prefill,
        rows: &[i64],
        ui: &crate::text::FontChain<'_, '_>,
    ) -> Result<(), FontError> {
        draw_text(canvas, 3, rows[0], "FILL", ui)?;
        draw_centered(canvas, rows[0], &format!("{:.0}%", prefill.frac * 100.0), ui, 40, 88)?;
        let rate = prefill.rate.filter(|r| *r != 0.0).map_or_else(|| "--".to_owned(), |r| format!("{r:.0}/s"));
        draw_right(canvas, 125, rows[0], &rate, ui)?;
        draw_bar(canvas, (3, rows[1] + 2, 125, rows[1] + 9), Some(prefill.frac)).expect("a bar on the row");
        let done = match prefill.total.filter(|t| *t != 0.0) {
            Some(total) => format!("{}/{}", si_k(prefill.done), si_k(total)),
            None => si_k(prefill.done),
        };
        draw_text(canvas, 3, rows[2], &done, ui)?;
        if let Some(eta) = prefill.eta {
            draw_right(canvas, 125, rows[2], &format!("eta {}", short_secs(eta)), ui)?;
        } else if let Some(elapsed) = prefill.elapsed {
            draw_right(canvas, 125, rows[2], &short_secs(elapsed), ui)?;
        }
        Ok(())
    }
}

/// 201k, 1.4M: the panel has no room for 200759.
pub fn si_k(n: f64) -> String {
    if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1000.0 {
        format!("{:.0}k", n / 1000.0)
    } else {
        format!("{n:.0}")
    }
}

/// 42s, 3m05s, 12m, 1h04m.
pub fn short_secs(secs: f64) -> String {
    let s = (secs.trunc() as i64).max(0);
    if s < 60 {
        format!("{s}s")
    } else if s < 600 {
        format!("{}m{:02}s", s / 60, s % 60)
    } else if s < 3600 {
        format!("{}m", s / 60)
    } else {
        format!("{}h{:02}m", s / 3600, (s % 3600) / 60)
    }
}
