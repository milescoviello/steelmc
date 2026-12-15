//! The idle view, shown when nothing else claims the panel: capacity bars over CPU and GPU rows.

use super::draw::draw_bar;
use super::layout::{Fonts, draw_right, draw_text, row_steps, text_width};
use super::sensors::Sensors;
use crate::panel::{HEIGHT, WIDTH};
use crate::text::Canvas;
use steelmc_common::Json;
use steelmc_hid::freetype::FontError;

/// Right edges of the value columns: values are right-aligned so 99W to 118W doesn't shove the row sideways, and
/// the margins leave room for the burn-in shift.
const COL_TEMP: i64 = 57;
const COL_UTIL: i64 = 91;
const COL_WATT: i64 = 125;

fn bar_label(kind: &str) -> String {
    match kind {
        "ram" => "RAM".to_owned(),
        "vram" => "VRM".to_owned(),
        "swap" => "SWP".to_owned(),
        "disk" => "DSK".to_owned(),
        other => other.chars().take(3).collect::<String>().to_uppercase(),
    }
}

fn bar_fraction(sensors: &Sensors<'_>, kind: &str) -> Option<f64> {
    match kind {
        "ram" => sensors.mem().map(|(used, total)| used / total),
        "vram" => sensors.gpu().filter(|g| g.vram_total != 0.0).map(|g| g.vram_used / g.vram_total),
        "swap" => sensors.swap().filter(|(_, total)| *total != 0.0).map(|(used, total)| used / total),
        "disk" => sensors
            .home_disk()
            .filter(|(_, blocks)| *blocks != 0)
            .map(|(free, blocks)| 1.0 - free as f64 / blocks as f64),
        _ => None,
    }
}

/// A whole number with a unit, or "--" without one.
fn value(v: Option<f64>, unit: &str) -> String {
    v.map_or_else(|| "--".to_owned(), |v| format!("{v:.0}{unit}"))
}

pub fn render(sensors: &mut Sensors<'_>, config: &Json, fonts: &Fonts<'_, '_>) -> Result<Canvas, FontError> {
    let size = config.get("fonts").and_then(|f| f.get("ui_size")).and_then(Json::as_i64).unwrap_or(10);
    let ui = fonts.get(size as u32)?;
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    let gpu = sensors.gpu();
    let rows = row_steps(&ui, 3, HEIGHT as i64)?;
    let default = [Json::from("ram"), Json::from("vram")];
    let bars = config.get("idle").and_then(|i| i.get("bars")).and_then(Json::as_list).unwrap_or(&default);
    let half = (WIDTH / 2) as i64;
    for (i, kind) in bars.iter().take(2).enumerate() {
        let kind = kind.py_str();
        let label = bar_label(&kind);
        let x = 3 + i as i64 * half;
        draw_text(&mut canvas, x, rows[0], &label, &ui)?;
        let lw = text_width(&label, &ui)?;
        draw_bar(&mut canvas, (x + lw + 3, 2, x + half - 6, 8), bar_fraction(sensors, &kind))
            .expect("a bar inside its half");
    }
    let row = |canvas: &mut Canvas, y: i64, label: &str, temp: Option<f64>, util: Option<f64>, watts: Option<f64>| {
        draw_text(canvas, 3, y, label, &ui)?;
        draw_right(canvas, COL_TEMP, y, &value(temp, "c"), &ui)?;
        draw_right(canvas, COL_UTIL, y, &value(util, "%"), &ui)?;
        draw_right(canvas, COL_WATT, y, &value(watts, "W"), &ui)
    };
    let (temp, util, watts) = (sensors.cpu_temp().map(|t| t as f64), sensors.cpu_util(), sensors.cpu_watts());
    row(&mut canvas, rows[1], "CPU", temp, util, watts)?;
    // an asleep dGPU reports nothing, rather than being woken up for a readout
    row(&mut canvas, rows[2], "GPU", gpu.map(|g| g.temp as f64), gpu.map(|g| g.util as f64), gpu.map(|g| g.watts))?;
    Ok(canvas)
}
