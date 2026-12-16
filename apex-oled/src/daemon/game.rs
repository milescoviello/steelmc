//! The game view: frame rate, GPU and CPU, and whether the machine is paging, on a screen a fullscreen game doesn't
//! cover. A game counts as running while gamemode is active or MangoHud is writing its log.

use super::config::{flag, font_size, setting};
use super::draw::draw_bar;
use super::layout::{Fonts, draw_centered, draw_right, draw_text, line_height, row_steps, text_width};
use super::sensors::Sensors;
use crate::panel::{HEIGHT, WIDTH};
use crate::text::{Canvas, py_float};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use steelmc_common::Json;
use steelmc_hid::freetype::FontError;

/// The folder MangoHud logs to: `[game] mangohud_logs`, or `$XDG_RUNTIME_DIR/mangohud`.
pub fn mangohud_dir(config: &Json, uid: u32) -> PathBuf {
    let Some(dir) = setting(config, "game", "mangohud_logs").map(Json::py_str).filter(|d| !d.is_empty()) else {
        let run = std::env::var("XDG_RUNTIME_DIR").ok().filter(|r| !r.is_empty());
        return PathBuf::from(run.unwrap_or_else(|| format!("/run/user/{uid}"))).join("mangohud");
    };
    match dir.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            PathBuf::from(format!("{}{rest}", std::env::var("HOME").unwrap_or_default()))
        }
        _ => PathBuf::from(dir),
    }
}

/// Seconds since the epoch, negative before it.
fn seconds(time: SystemTime) -> f64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    }
}

/// The live frame rate, from the last whole row of the newest MangoHud log (it flushes a row per interval). A log
/// that has stopped growing is a game that has closed.
#[derive(Debug)]
pub struct MangoHud {
    dir: PathBuf,
    log: Option<PathBuf>,
    scanned: f64,
}

impl MangoHud {
    /// Not written for this long: the game has exited.
    const STALE: f64 = 3.0;
    /// How often to look for a newer log.
    const RESCAN: f64 = 2.0;
    /// Logs older than this are removed.
    const PRUNE_AGE: f64 = 2.0 * 86400.0;

    /// Makes the folder too: MangoHud doesn't, and writes no log without it.
    pub fn new(dir: PathBuf) -> MangoHud {
        let _ = std::fs::create_dir_all(&dir);
        MangoHud { dir, log: None, scanned: 0.0 }
    }

    // a name ending in ".csv", as MangoHud names them; not an extension test, which would miss a bare ".csv"
    #[allow(clippy::case_sensitive_file_extension_comparisons)]
    fn scan(&self, now: f64) -> Option<PathBuf> {
        let (mut newest, mut best) = (None, 0.0);
        for entry in std::fs::read_dir(&self.dir).ok()?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".csv") {
                continue;
            }
            let Ok(modified) = std::fs::metadata(entry.path()).and_then(|m| m.modified()) else { continue };
            let modified = seconds(modified);
            if now - modified > Self::PRUNE_AGE {
                let _ = std::fs::remove_file(entry.path());
            } else if !name.ends_with("_summary.csv") && modified > best {
                (newest, best) = (Some(entry.path()), modified);
            }
        }
        newest
    }

    pub fn read(&mut self, now: f64) -> Option<f64> {
        if now - self.scanned >= Self::RESCAN {
            self.scanned = now;
            self.log = self.scan(now);
        }
        let tail = Self::tail(self.log.as_deref()?, now)?;
        // after the last newline is nothing, or a row caught half-written; the one before is the newest whole row
        let rows: Vec<&str> = tail.split('\n').collect();
        let row = rows.len().checked_sub(2).map(|i| rows[i])?;
        py_float(row.split(',').next().unwrap_or_default()).filter(|fps| *fps >= 0.0)
    }

    /// The log's last 512 bytes (and anything written since), non-ASCII bytes as U+FFFD; None once it's stale.
    fn tail(log: &Path, now: f64) -> Option<String> {
        let meta = std::fs::metadata(log).ok()?;
        if now - seconds(meta.modified().ok()?) > Self::STALE {
            return None;
        }
        let mut file = std::fs::File::open(log).ok()?;
        file.seek(SeekFrom::Start(meta.len().saturating_sub(512))).ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(bytes.iter().map(|b| if b.is_ascii() { char::from(*b) } else { '\u{FFFD}' }).collect())
    }
}

/// The game view's own state: when paging was last seen, and its peak since.
#[derive(Debug)]
pub struct Game {
    pub mangohud: MangoHud,
    swap_until: f64,
    swap_peak: f64,
}

/// "x%" and "yc", or "--" without a reading.
fn reading<T: std::fmt::Display>(value: Option<T>, unit: &str) -> String {
    value.map_or_else(|| "--".to_owned(), |v| format!("{v}{unit}"))
}

impl Game {
    /// MiB/s of paging that counts as paging.
    const SWAP_ON: f64 = 0.05;
    /// How long the swap row stays after the last burst.
    const SWAP_HOLD: f64 = 10.0;
    /// The big number's column.
    const FPS_COL: i64 = 40;
    const FPS_SIZES: [u32; 4] = [26, 22, 18, 15];

    pub fn new(mangohud: MangoHud) -> Game {
        Game { mangohud, swap_until: 0.0, swap_peak: 0.0 }
    }

    pub fn active(&mut self, now: f64, config: &Json, sensors: &Sensors<'_>) -> bool {
        flag(config, "game", "enabled", true) && (sensors.gamemode() || self.mangohud.read(now).is_some())
    }

    /// The peak paging rate (MiB/s) while paging, held a while after the last burst: paging is bursty, and the live
    /// rate redrawn twice a second can't be read.
    fn swapping(&mut self, now: f64, sensors: &mut Sensors<'_>) -> Option<f64> {
        if let Some((pages_in, pages_out)) = sensors.swap_rate() {
            if pages_in > Self::SWAP_ON || pages_out > Self::SWAP_ON {
                self.swap_until = now + Self::SWAP_HOLD;
                self.swap_peak = self.swap_peak.max(pages_in).max(pages_out);
            }
        }
        if now >= self.swap_until {
            self.swap_peak = 0.0;
            return None;
        }
        Some(self.swap_peak)
    }

    pub fn render(
        &mut self,
        now: f64,
        config: &Json,
        fonts: &Fonts<'_, '_>,
        sensors: &mut Sensors<'_>,
    ) -> Result<Canvas, FontError> {
        let fps = self.mangohud.read(now);
        let ui = fonts.get(font_size(config, "ui_size"))?;
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let rows = row_steps(&ui, 3, HEIGHT as i64)?;
        // with a frame rate, it takes a column on the left and the rows squeeze right
        let (x, numbers) = match fps {
            Some(fps) => {
                Self::draw_fps(&mut canvas, fps, &rows, fonts, &ui)?;
                (Self::FPS_COL + 4, 100)
            }
            None => (3, 78),
        };
        let gpu = sensors.gpu();
        draw_text(&mut canvas, x, rows[0], "GPU", &ui)?;
        draw_right(&mut canvas, numbers, rows[0], &reading(gpu.map(|g| g.util), "%"), &ui)?;
        draw_right(&mut canvas, 125, rows[0], &reading(gpu.map(|g| g.temp), "c"), &ui)?;
        draw_text(&mut canvas, x, rows[1], "CPU", &ui)?;
        let util = sensors.cpu_util().map(|u| format!("{u:.0}"));
        draw_right(&mut canvas, numbers, rows[1], &reading(util, "%"), &ui)?;
        draw_right(&mut canvas, 125, rows[1], &reading(sensors.cpu_temp(), "c"), &ui)?;
        // sustained paging is the stutter nothing else shows, so it takes the row while it lasts
        if let Some(peak) = self.swapping(now, sensors) {
            draw_text(&mut canvas, x, rows[2], "SWAP", &ui)?;
            let rate = if fps.is_some() { format!("{peak:.0}M/s") } else { format!("peak {peak:.0} MB/s") };
            draw_right(&mut canvas, 125, rows[2], &rate, &ui)?;
        } else if let Some((used, total)) = sensors.mem() {
            draw_text(&mut canvas, x, rows[2], "RAM", &ui)?;
            let left = if fps.is_some() { x + 26 } else { 34 };
            draw_bar(&mut canvas, (left, rows[2] + 2, 125, rows[2] + 8), Some(used / total)).expect("a bar on the row");
        }
        Ok(canvas)
    }

    /// The frame rate, as big as fits the column, placed by its ink so digits without descenders don't float high.
    fn draw_fps(
        canvas: &mut Canvas,
        fps: f64,
        rows: &[i64],
        fonts: &Fonts<'_, '_>,
        ui: &crate::text::FontChain<'_, '_>,
    ) -> Result<(), FontError> {
        let number = format!("{fps:.0}");
        let mut big = fonts.get(Self::FPS_SIZES[3])?;
        for size in Self::FPS_SIZES {
            let font = fonts.get(size)?;
            if text_width(&number, &font)? <= Self::FPS_COL - 2 {
                big = font;
                break;
            }
        }
        let [x0, _, x1, y1] = big.bbox(&number)?;
        let x = (Self::FPS_COL - (x1 - x0)).div_euclid(2) - x0;
        draw_text(canvas, x, rows[1] + line_height(ui)? - y1, &number, &big)?;
        draw_centered(canvas, rows[2], "fps", ui, 0, Self::FPS_COL)
    }
}
