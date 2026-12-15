//! The views that follow the music: the current synced lyric (or a now-playing card with the cover between lines),
//! and a video played in step with a track. Both read the state file the nowplaying daemon keeps. It carries an
//! anchor (a wall-clock time and the track position then), so the position moves on smoothly here without asking.

use super::art;
use super::config::{flag, font_size, number, setting};
use super::draw::rectangle;
use super::layout::{Fonts, draw_centered, draw_text, fit, layout_text, line_height, text_width};
use crate::panel::{FB_LEN, HEIGHT, WIDTH};
use crate::picture::Picture;
use crate::text::Canvas;
use std::collections::HashMap;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use steelmc_common::Json;
use steelmc_hid::freetype::FontError;

/// A state file not rewritten for this long means its daemon has stopped.
const STALE_AFTER: f64 = 20.0;

/// The state file, read again when it changes, at most every quarter second.
#[derive(Debug)]
pub struct StateFile {
    path: PathBuf,
    state: Json,
    modified: Option<SystemTime>,
    checked: f64,
}

impl StateFile {
    pub fn new(path: PathBuf) -> StateFile {
        StateFile { path, state: Json::Obj(Vec::new()), modified: None, checked: 0.0 }
    }

    fn load(&mut self, now: f64) -> &Json {
        if now - self.checked < 0.25 {
            return &self.state;
        }
        self.checked = now;
        let empty = Json::Obj(Vec::new());
        match std::fs::metadata(&self.path).and_then(|m| m.modified()) {
            Ok(modified) if Some(modified) != self.modified => {
                // a file that can't be read now is tried again next time
                match std::fs::read_to_string(&self.path).ok().and_then(|t| Json::parse(&t).ok()) {
                    Some(state) => (self.state, self.modified) = (state, Some(modified)),
                    None => self.state = empty,
                }
            }
            Ok(_) => {}
            Err(_) => self.state = empty,
        }
        &self.state
    }
}

fn field<'a>(state: &'a Json, key: &str) -> Option<&'a Json> {
    state.get(key)
}

fn truthy(state: &Json, key: &str) -> bool {
    field(state, key).is_some_and(Json::truthy)
}

fn text<'a>(state: &'a Json, key: &str) -> &'a str {
    field(state, key).and_then(Json::as_str).unwrap_or("")
}

/// Whether the state's own daemon stopped writing it.
fn stale(state: &Json, now: f64) -> bool {
    let written = field(state, "written_at").and_then(Json::as_f64).unwrap_or(0.0);
    written != 0.0 && now - written > STALE_AFTER
}

/// The track position now: the anchor, moved on by the time since it while playing.
fn position(state: &Json, now: f64) -> f64 {
    let mut pos = field(state, "anchor_pos").and_then(Json::as_f64).unwrap_or(0.0);
    if truthy(state, "playing") {
        pos += now - field(state, "anchor_wall").and_then(Json::as_f64).unwrap_or(now);
    }
    pos
}

/// The timed lines: (start, text), in order.
fn lines(state: &Json) -> Vec<(f64, String)> {
    let Some(items) = field(state, "lyrics").and_then(Json::as_list) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| match item.as_list()? {
            [start, line] => Some((start.as_f64()?, line.as_str()?.to_owned())),
            _ => None,
        })
        .collect()
}

/// The line at `pos`, when it started (None before the first) and when the next starts (None after the last).
pub fn line_at(lyrics: &[(f64, String)], pos: f64) -> (&str, Option<f64>, Option<f64>) {
    let (mut line, mut start) = ("", None);
    for (at, text) in lyrics {
        if *at > pos {
            return (line, start, Some(*at));
        }
        (line, start) = (text, Some(*at));
    }
    (line, start, None)
}

/// Nothing worth reading now: a blank line, or far from the lines on both sides (an intro, a break, the outro).
pub fn in_gap(lyrics: &[(f64, String)], pos: f64, threshold: f64) -> bool {
    let (line, start, next) = line_at(lyrics, pos);
    if line.is_empty() {
        return true;
    }
    let since = start.map_or(f64::INFINITY, |s| pos - s);
    let until = next.map_or(f64::INFINITY, |n| n - pos);
    since > threshold && until > threshold
}

/// A cover as a 1-bit tile of `side` pixels, or None when it can't be read (or the tile has no size).
pub fn thumbnail(path: &Path, side: usize, mode: &str) -> Option<Canvas> {
    if side == 0 {
        return None;
    }
    let picture = Picture::decode(&std::fs::read(path).ok()?).ok()?;
    Some(art::tile(&art::prepared(&picture, side, side), mode))
}

/// The current synced lyric, with the track above it, or the now-playing card with the cover when there's no line
/// to show; a progress bar under either.
#[derive(Debug)]
pub struct Lyrics {
    file: StateFile,
    /// The current cover's tile, by (file, side, mode).
    art: Option<((String, usize, String), Option<Canvas>)>,
    paused_since: Option<f64>,
}

impl Lyrics {
    pub fn new(path: PathBuf) -> Lyrics {
        Lyrics { file: StateFile::new(path), art: None, paused_since: None }
    }

    /// A track is playing, or was paused only a moment ago (the card stays up a while, then the monitoring view
    /// takes over; the pause is timed here, because the file keeps being rewritten while paused).
    pub fn active(&mut self, now: f64, config: &Json) -> bool {
        let state = self.file.load(now);
        if !truthy(state, "title") || stale(state, now) {
            self.paused_since = None;
            return false;
        }
        if truthy(state, "playing") {
            self.paused_since = None;
            return true;
        }
        let since = *self.paused_since.get_or_insert(now);
        now - since < number(config, "lyrics", "pause_hold", 5.0)
    }

    fn thumbnail(&mut self, path: &str, side: usize, mode: &str) -> Option<Canvas> {
        let key = (path.to_owned(), side, mode.to_owned());
        match &self.art {
            Some((cached, tile)) if *cached == key => tile.clone(),
            _ => {
                let tile = thumbnail(Path::new(path), side, mode);
                self.art = Some((key, tile.clone()));
                tile
            }
        }
    }

    pub fn render(&mut self, now: f64, config: &Json, fonts: &Fonts<'_, '_>) -> Result<Option<Canvas>, FontError> {
        let state = self.file.load(now).clone();
        if !state.truthy() {
            return Ok(None);
        }
        let small = fonts.get(font_size(config, "small_size"))?;
        let base = font_size(config, "lyric_size");
        let lyric_font = fonts.get(base)?;
        let sizes = [0, 1, 2, 3].map(|smaller| base.saturating_sub(smaller));
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let avail = WIDTH as i64 - 4;
        let pos = position(&state, now).max(0.0);
        let lyrics = lines(&state);
        let synced = truthy(&state, "lyrics_synced") && !lyrics.is_empty();
        let line = if synced { line_at(&lyrics, pos).0 } else { "" };
        let (artist, title) = (text(&state, "artist"), text(&state, "title"));
        let card =
            !synced || !truthy(&state, "playing") || in_gap(&lyrics, pos, number(config, "lyrics", "gap_seconds", 8.0));
        if card {
            // the cover takes the space; a live lyric gets the full width instead
            let mut x0 = 3;
            let cover = text(&state, "cover_file");
            if flag(config, "lyrics", "album_art", true) && !cover.is_empty() {
                let side = number(config, "lyrics", "art_size", 34.0).trunc() as usize;
                let mode = setting(config, "lyrics", "art_mode").and_then(Json::as_str).unwrap_or("auto");
                if let Some(tile) = self.thumbnail(cover, side, mode) {
                    for y in 0..tile.height {
                        for x in 0..tile.width {
                            canvas.set(x as i64 + 3, y as i64 + 3, tile.get(x, y));
                        }
                    }
                    x0 = 41;
                }
            }
            let width = WIDTH as i64 - x0 - 3;
            let small_h = if artist.is_empty() { 0 } else { line_height(&small)? };
            let mut y = 2;
            if let Some((rows, size, lh)) = layout_text(title, width, 36 - small_h, fonts, &sizes, 2)? {
                let font = fonts.get(size)?;
                y += (36 - small_h - lh * rows.len() as i64).div_euclid(2).max(0);
                for row in rows {
                    draw_text(&mut canvas, x0, y, &row, &font)?;
                    y += lh;
                }
            } else {
                draw_text(&mut canvas, x0, y, &fit(title, width, &lyric_font)?, &lyric_font)?;
                y += line_height(&lyric_font)?;
            }
            if !artist.is_empty() {
                draw_text(&mut canvas, x0, y.min(36 - small_h), &fit(artist, width, &small)?, &small)?;
            }
        } else {
            // wrapped beats scaled up: the largest size and fewest rows that fit, taking the header's row too when
            // the lyric needs it (it's the point, the title isn't); 36 rows sit above the progress bar
            let bottom = 36;
            let header_h = line_height(&small)?;
            let mut placed = layout_text(line, avail, bottom - header_h, fonts, &sizes, 3)?;
            let header = placed.is_some();
            if placed.is_none() {
                placed = layout_text(line, avail, bottom, fonts, &sizes, 3)?;
            }
            if header {
                let both = if !artist.is_empty() && !title.is_empty() {
                    format!("{artist} - {title}")
                } else if title.is_empty() {
                    artist.to_owned()
                } else {
                    title.to_owned()
                };
                let shown = if text_width(&both, &small)? <= avail {
                    both
                } else {
                    fit(if title.is_empty() { artist } else { title }, avail, &small)?
                };
                draw_centered(&mut canvas, 0, &shown, &small, 0, WIDTH as i64)?;
            }
            if let Some((rows, size, lh)) = placed {
                let font = fonts.get(size)?;
                let mut top = if header { header_h } else { 0 };
                top += ((bottom - top) - lh * rows.len() as i64).div_euclid(2).max(0);
                for (i, row) in rows.iter().enumerate() {
                    draw_centered(&mut canvas, top + i as i64 * lh, row, &font, 0, WIDTH as i64)?;
                }
            } else {
                draw_centered(&mut canvas, 14, &fit(line, avail, &lyric_font)?, &lyric_font, 0, WIDTH as i64)?;
            }
        }
        let duration = field(&state, "duration").and_then(Json::as_f64).unwrap_or(0.0);
        if duration > 0.0 {
            let frac = (pos / duration).clamp(0.0, 1.0);
            let right = WIDTH as i64 - 3;
            rectangle(&mut canvas, (2, 38, right, 38), true, true).expect("the track line");
            if frac > 0.0 {
                let end = 2 + ((WIDTH as f64 - 5.0) * frac) as i64;
                rectangle(&mut canvas, (2, 36, end, 38), true, true).expect("the elapsed part");
            }
        }
        debug_assert_eq!(canvas.height, HEIGHT);
        Ok(Some(canvas))
    }
}

/// `~` and `~/...` as the home folder.
fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
            PathBuf::from(format!("{}{rest}", home.display()))
        }
        _ => PathBuf::from(path),
    }
}

/// A file of packed frames played in step with a track whose title names it in `[video] tracks`. The frame comes
/// from the track's clock, so it stays in sync through pauses and seeks.
#[derive(Debug)]
pub struct Video {
    file: StateFile,
    /// Each frame file opened, with how many frames it holds (none when it can't be opened).
    frames: HashMap<PathBuf, Option<(File, usize)>>,
    playing: Option<PathBuf>,
}

impl Video {
    pub fn new(path: PathBuf) -> Video {
        Video { file: StateFile::new(path), frames: HashMap::new(), playing: None }
    }

    /// The first configured track whose name is in the title and whose frame file is there.
    fn find(state: &Json, config: &Json) -> Option<PathBuf> {
        let title = text(state, "title").to_lowercase();
        if title.is_empty() {
            return None;
        }
        let tracks = setting(config, "video", "tracks").and_then(Json::as_obj)?;
        tracks
            .iter()
            .filter(|(needle, _)| title.contains(&needle.to_lowercase()))
            .map(|(_, path)| expand_home(&path.py_str()))
            .find(|path| path.exists())
    }

    pub fn active(&mut self, now: f64, config: &Json) -> bool {
        if !flag(config, "video", "enabled", true) {
            return false;
        }
        let state = self.file.load(now);
        if !truthy(state, "playing") || stale(state, now) {
            return false;
        }
        self.playing = Video::find(state, config);
        self.playing.is_some()
    }

    /// The frame for the track's position, or None before the start, past the end or without a file.
    pub fn render(&mut self, now: f64, config: &Json) -> Option<[u8; FB_LEN]> {
        let path = self.playing.clone()?;
        let opened = self.frames.entry(path.clone()).or_insert_with(|| {
            let file = File::open(&path).ok()?;
            let count = usize::try_from(file.metadata().ok()?.len()).ok()? / FB_LEN;
            Some((file, count))
        });
        let (file, count) = opened.as_ref()?;
        let state = &self.file.state;
        // an offset lines a video up with a track whose intro differs from the one it was cut from
        let pos = position(state, now) + number(config, "video", "offset", 0.0);
        let frame = (pos * number(config, "video", "fps", 30.0)) as i64;
        let frame = usize::try_from(frame).ok().filter(|f| f < count)?;
        let mut fb = [0; FB_LEN];
        file.read_exact_at(&mut fb, (frame * FB_LEN) as u64).ok()?;
        Some(fb)
    }
}
