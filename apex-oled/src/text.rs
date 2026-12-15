//! Text in any script, drawn exactly as the Python tool draws it with Pillow.
//!
//! DejaVu has no CJK, Thai, Devanagari or emoji, so a font chain picks a face per character: the primary, then the
//! preferred fallbacks, then whatever fontconfig ranks next, and draws the runs on the primary's baseline. raqm lays
//! each run out and FreeType rasterizes it, as in Pillow; the arithmetic that places the glyphs is Pillow's.

use crate::panel::{HEIGHT, WIDTH};
use crate::unicode::{LEFT_TO_RIGHT, MARKS, RIGHT_TO_LEFT, SPACE};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use steelmc_hid::freetype::{Face, FontError, Glyph, Text};

/// Fallback families, in order. The first CJK face listed decides how Han characters, shared by Japanese, Chinese
/// and Korean, are drawn.
pub const FALLBACK_FAMILIES: [&str; 2] = ["Noto Sans CJK JP", "Noto Emoji"];
/// What fontconfig is asked to print for each face.
pub const FC_FORMAT: &str = "%{file}\t%{index}\t%{scalable}\t%{color}\t%{charset}\n";

/// Runs a fontconfig command and returns what it printed, or nothing when it can't run.
pub type FontConfig<'a> = dyn Fn(&[&str]) -> Option<String> + 'a;

/// Whether a sorted table of ranges holds a character.
pub fn holds(table: &[(u32, u32)], c: char) -> bool {
    let c = u32::from(c);
    let i = table.partition_point(|(first, _)| *first <= c);
    i > 0 && c <= table[i - 1].1
}

/// Whitespace as Python's `str.strip()` and `str.split()` see it.
pub fn is_space(c: char) -> bool {
    holds(&SPACE, c)
}

/// Python's `float()` of a string: whitespace around it, underscores between digits, inf and nan allowed.
pub fn py_float(text: &str) -> Option<f64> {
    let t = text.trim_matches(is_space);
    let chars: Vec<char> = t.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(char::is_ascii_digit);
    if chars.iter().enumerate().any(|(i, &c)| c == '_' && !(digit(i.checked_sub(1)) && digit(Some(i + 1)))) {
        return None;
    }
    t.replace('_', "").parse().ok()
}

// ---- faces -----------------------------------------------------------------------------------------------------

/// One font file (and face index), and the characters it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceFile {
    pub path: PathBuf,
    pub index: i64,
    /// Sorted ranges of code points; None covers everything.
    ranges: Option<Vec<(u32, u32)>>,
}

impl FaceFile {
    fn new(path: PathBuf, index: i64, charset: Option<&str>) -> FaceFile {
        let parse = |spec: &str| -> Vec<(u32, u32)> {
            spec.split_whitespace()
                .filter_map(|token| {
                    let (low, high) = token.split_once('-').unwrap_or((token, token));
                    Some((u32::from_str_radix(low, 16).ok()?, u32::from_str_radix(high, 16).ok()?))
                })
                .collect()
        };
        FaceFile { path, index, ranges: charset.map(parse) }
    }

    pub fn has(&self, c: char) -> bool {
        let Some(ranges) = &self.ranges else { return true };
        let c = u32::from(c);
        let i = ranges.partition_point(|(low, _)| *low <= c);
        i > 0 && c <= ranges[i - 1].1
    }

    fn key(&self) -> (PathBuf, i64) {
        (self.path.clone(), self.index)
    }
}

/// The scalable, black-and-white faces a fontconfig command lists.
fn faces_from(fontconfig: &FontConfig<'_>, argv: &[&str]) -> Vec<FaceFile> {
    let Some(out) = fontconfig(argv) else { return Vec::new() };
    out.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            let [path, index, scalable, color, charset] = parts[..] else { return None };
            // Bitmap-only faces and colour emoji come in fixed strikes that won't scale to a 10px line.
            if scalable == "False" || color == "True" {
                return None;
            }
            Some(FaceFile::new(path.into(), index.trim().parse().ok()?, Some(charset)))
        })
        .collect()
}

/// Every face a chain may use: the primary, the preferred fallbacks, and (fetched only when needed) the rest of what
/// fontconfig ranks for sans-serif, the per-script Noto Sans faces first.
pub struct Faces<'f> {
    fontconfig: &'f FontConfig<'f>,
    pub primary: FaceFile,
    chain: Vec<FaceFile>,
    rest: RefCell<Option<Vec<FaceFile>>>,
}

fn noto_sans(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    name.starts_with("NotoSans") && !name.contains("Mono")
}

impl<'f> Faces<'f> {
    pub fn new(primary: &Path, fallbacks: &[&str], fontconfig: &'f FontConfig<'f>) -> Faces<'f> {
        let path = primary.to_string_lossy();
        let found = faces_from(fontconfig, &["fc-query", "--index", "0", "--format", FC_FORMAT, &path]);
        // without fontconfig, trust the primary for everything
        let primary = found.into_iter().next().unwrap_or_else(|| FaceFile::new(primary.to_owned(), 0, None));
        let mut chain = vec![primary.clone()];
        for family in fallbacks {
            for face in faces_from(fontconfig, &["fc-match", "--format", FC_FORMAT, family]) {
                if !chain.iter().any(|f| f.key() == face.key()) {
                    chain.push(face);
                }
            }
        }
        Faces { fontconfig, primary, chain, rest: RefCell::new(None) }
    }

    /// The face to draw a character with; the primary, drawing a box, when nothing has it.
    pub fn face_of(&self, c: char) -> FaceFile {
        if let Some(face) = self.chain.iter().find(|f| f.has(c)) {
            return face.clone();
        }
        let mut rest = self.rest.borrow_mut();
        let rest = rest.get_or_insert_with(|| {
            let mut all: Vec<FaceFile> =
                faces_from(self.fontconfig, &["fc-match", "-a", "--format", FC_FORMAT, "sans-serif"])
                    .into_iter()
                    .filter(|f| !self.chain.iter().any(|c| c.key() == f.key()))
                    .collect();
            all.sort_by_key(|f| !noto_sans(&f.path)); // stable: fontconfig's order holds within each group
            all
        });
        rest.iter().find(|f| f.has(c)).cloned().unwrap_or_else(|| self.primary.clone())
    }
}

// ---- clusters and direction --------------------------------------------------------------------------------------

/// Joins the character before: accents, vowel signs, emoji modifiers.
fn is_mark(c: char) -> bool {
    holds(&MARKS, c) || matches!(u32::from(c), 0x200C | 0x200D | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

fn is_regional(c: char) -> bool {
    matches!(u32::from(c), 0x1F1E6..=0x1F1FF)
}

/// Splits text into user-perceived characters, approximately: a base and its marks stay together, so a line break
/// or a cut never separates them.
pub fn clusters(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut glue = false;
    for c in text.chars() {
        let joins = match out.last() {
            Some(last) => {
                let pair = is_regional(c) && last.chars().count() == 1 && last.chars().next().is_some_and(is_regional);
                glue || is_mark(c) || pair
            }
            None => false,
        };
        match out.last_mut() {
            Some(last) if joins => last.push(c),
            _ => out.push(c.to_string()),
        }
        glue = c == '\u{200d}'; // a ZWJ glues the next character on too
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Left,
    Right,
}

fn strong(cluster: &str) -> Option<Direction> {
    let c = cluster.chars().next()?;
    if holds(&RIGHT_TO_LEFT, c) {
        Some(Direction::Right)
    } else if holds(&LEFT_TO_RIGHT, c) {
        Some(Direction::Left) // numbers read left to right everywhere
    } else {
        None
    }
}

/// A run of text in one face and one direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub face: FaceFile,
    pub rtl: bool,
}

/// Runs in left-to-right display order: a two-level bidi, enough to put right-to-left words in order among
/// left-to-right ones.
pub fn visual_runs(text: &str, faces: &Faces<'_>) -> Vec<Run> {
    let clusters = clusters(text);
    let dirs: Vec<Option<Direction>> = clusters.iter().map(|c| strong(c)).collect();
    let paragraph = dirs.iter().flatten().next().copied().unwrap_or(Direction::Left);
    // neutrals take their neighbours' direction when both agree, else the paragraph's
    let mut resolved = dirs.clone();
    let mut i = 0;
    while i < clusters.len() {
        if dirs[i].is_some() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < clusters.len() && dirs[j].is_none() {
            j += 1;
        }
        let before = if i > 0 { resolved[i - 1] } else { Some(paragraph) };
        let after = if j < clusters.len() { dirs[j] } else { Some(paragraph) };
        for r in &mut resolved[i..j] {
            *r = if before == after { before } else { Some(paragraph) };
        }
        i = j;
    }
    let mut spans: Vec<(Vec<&String>, Option<Direction>)> = Vec::new();
    for (c, d) in clusters.iter().zip(resolved) {
        match spans.last_mut() {
            Some((cs, last)) if *last == d => cs.push(c),
            _ => spans.push((vec![c], d)),
        }
    }
    if paragraph == Direction::Right {
        spans.reverse();
    }
    let mut out = Vec::new();
    for (cs, d) in spans {
        let rtl = d == Some(Direction::Right);
        let mut runs: Vec<Run> = Vec::new();
        for cluster in cs {
            let mut chars = cluster.chars();
            let base = chars.next().expect("a cluster has a character");
            let face = faces.face_of(base);
            // a mark the chosen face lacks would draw as a box after its base; leave it out
            let kept: String = std::iter::once(base).chain(chars.filter(|m| face.has(*m))).collect();
            match runs.last_mut() {
                Some(run) if run.face == face => run.text.push_str(&kept),
                _ => runs.push(Run { text: kept, face, rtl }),
            }
        }
        if rtl {
            runs.reverse(); // raqm orders each run's glyphs itself
        }
        out.extend(runs);
    }
    out
}

// ---- Pillow's placement arithmetic -----------------------------------------------------------------------------

/// 26.6 fixed point to the nearest pixel, as Pillow's PIXEL macro rounds it.
fn pixel(x: i64) -> i64 {
    ((x + 32) & -64) >> 6
}

/// What Pillow's bounding_box_and_anchors works out for anchor "ls": the ink box (which also holds the pen line from
/// 0 to the end of the advance) and where the anchor sits in it.
struct Bounds {
    width: i64,
    height: i64,
    x_offset: i64,
    y_offset: i64,
}

fn bounds(face: &Face<'_>, glyphs: &[Glyph], mono: bool) -> Result<Bounds, FontError> {
    let (mut position, mut x_min, mut x_max, mut y_min, mut y_max) = (0i64, 0i64, 0i64, 0i64, 0i64);
    for g in glyphs {
        let px = pixel(position + i64::from(g.x_offset));
        let py = pixel(i64::from(g.y_offset));
        position += i64::from(g.x_advance);
        x_max = x_max.max(pixel(position));
        let [left, bottom, right, top] = face.cbox(g.index, mono)?;
        x_max = x_max.max(right + px);
        x_min = x_min.min(left + px);
        y_max = y_max.max(top + py);
        y_min = y_min.min(bottom + py);
    }
    Ok(Bounds { width: x_max - x_min, height: y_max - y_min, x_offset: x_min, y_offset: -y_max })
}

/// A 1-bit picture to draw on: true is a lit pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<bool>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Canvas {
        Canvas { width, height, pixels: vec![false; width * height] }
    }

    /// Sets one pixel, when it's on the canvas.
    pub fn set(&mut self, x: i64, y: i64, lit: bool) {
        if (0..self.width as i64).contains(&x) && (0..self.height as i64).contains(&y) {
            self.pixels[y as usize * self.width + x as usize] = lit;
        }
    }

    pub fn get(&self, x: usize, y: usize) -> bool {
        self.pixels[y * self.width + x]
    }

    fn light(&mut self, x: i64, y: i64) {
        if (0..self.width as i64).contains(&x) && (0..self.height as i64).contains(&y) {
            self.pixels[y as usize * self.width + x as usize] = true;
        }
    }

    /// The part from column `x`, `width` wide, blank where it runs past either edge.
    #[must_use]
    pub fn crop(&self, x: i64, width: usize) -> Canvas {
        let mut out = Canvas::new(width, self.height);
        for row in 0..self.height {
            for column in 0..width {
                let from = x + column as i64;
                out.pixels[row * width + column] =
                    (0..self.width as i64).contains(&from) && self.pixels[row * self.width + from as usize];
            }
        }
        out
    }
}

/// A run, the face it's in, and its glyphs as raqm laid them out.
type Laid<'t> = (Run, std::rc::Rc<Sized<'t>>, Vec<Glyph>);

/// One face of a chain, open at the chain's size.
struct Sized<'t> {
    face: Face<'t>,
}

/// A font that falls back per character, so any script draws. Metrics are the primary's, so adding a fallback never
/// moves a layout.
pub struct FontChain<'t, 'f> {
    text: &'t Text,
    pub faces: std::rc::Rc<Faces<'f>>,
    size: u32,
    open: RefCell<HashMap<(PathBuf, i64), std::rc::Rc<Sized<'t>>>>,
    ascent: i64,
}

impl<'t, 'f> FontChain<'t, 'f> {
    pub fn new(text: &'t Text, faces: std::rc::Rc<Faces<'f>>, size: u32) -> Result<FontChain<'t, 'f>, FontError> {
        let primary = faces.primary.clone();
        let chain = FontChain { text, faces, size, open: RefCell::new(HashMap::new()), ascent: 0 };
        let ascent = pixel(chain.sized(&primary)?.face.line_metrics().0);
        Ok(FontChain { ascent, ..chain })
    }

    fn sized(&self, file: &FaceFile) -> Result<std::rc::Rc<Sized<'t>>, FontError> {
        if let Some(open) = self.open.borrow().get(&file.key()) {
            return Ok(open.clone());
        }
        let face = self.text.face(&file.path, file.index, self.size)?;
        let open = std::rc::Rc::new(Sized { face });
        self.open.borrow_mut().insert(file.key(), open.clone());
        Ok(open)
    }

    /// The primary's ascent and descent, in pixels.
    pub fn metrics(&self) -> Result<(i64, i64), FontError> {
        let (ascender, descender, _) = self.sized(&self.faces.primary)?.face.line_metrics();
        Ok((pixel(ascender), -pixel(descender)))
    }

    fn runs(&self, text: &str) -> Result<Vec<Laid<'t>>, FontError> {
        visual_runs(text, &self.faces)
            .into_iter()
            .map(|run| {
                let sized = self.sized(&run.face)?;
                let glyphs = sized.face.layout(&run.text, run.rtl)?;
                Ok((run, sized, glyphs))
            })
            .collect()
    }

    /// Pillow's getlength: each run's advance, in pixels as a float.
    pub fn length(&self, text: &str) -> Result<f64, FontError> {
        Ok(self.runs(text)?.iter().map(|(_, _, glyphs)| advance(glyphs)).sum())
    }

    /// The ink box from the top-left draw() origin, like Pillow's getbbox, rounded half to even.
    pub fn bbox(&self, text: &str) -> Result<[i64; 4], FontError> {
        let mut x = 0.0;
        let mut found: Option<[f64; 4]> = None;
        for (_, sized, glyphs) in self.runs(text)? {
            let b = bounds(&sized.face, &glyphs, false)?;
            let ascent = self.ascent as f64;
            let r = [
                x + b.x_offset as f64,
                ascent + b.y_offset as f64,
                x + (b.x_offset + b.width) as f64,
                ascent + (b.y_offset + b.height) as f64,
            ];
            found = Some(match found {
                None => r,
                Some(f) => [f[0].min(r[0]), f[1].min(r[1]), f[2].max(r[2]), f[3].max(r[3])],
            });
            x += advance(&glyphs);
        }
        Ok(found.map_or([0; 4], |b| b.map(|v| v.round_ties_even() as i64)))
    }

    /// Draws a string with its top-left at (x, y): every run on the primary's baseline.
    pub fn draw(&self, canvas: &mut Canvas, x: f64, y: i64, text: &str) -> Result<(), FontError> {
        let base = y + self.ascent;
        let mut x = x;
        for (_, sized, glyphs) in self.runs(text)? {
            draw_run(canvas, &sized.face, &glyphs, x, base)?;
            x += advance(&glyphs);
        }
        Ok(())
    }
}

fn advance(glyphs: &[Glyph]) -> f64 {
    glyphs.iter().map(|g| i64::from(g.x_advance)).sum::<i64>() as f64 / 64.0
}

/// Pillow's ImageDraw.text with anchor "ls" on a 1-bit picture, for one run: the mask font_render makes, pasted at
/// the whole part of x, its fraction carried into the glyph positions.
fn draw_run(canvas: &mut Canvas, face: &Face<'_>, glyphs: &[Glyph], x: f64, base: i64) -> Result<(), FontError> {
    let b = bounds(face, glyphs, true)?;
    let (whole, start) = (x.trunc(), x - x.trunc());
    // Pillow does this in single precision: the fraction arrives as a C float, and widens the mask to hold it
    let start = start as f32;
    let width = b.width + f64::from(start).ceil() as i64;
    if glyphs.is_empty() || width == 0 || b.height == 0 {
        return Ok(());
    }
    // where the first glyph's bitmap reaches, to put the pen at the mask's corner
    let (mut pen_x, mut pen_y, mut x_min, mut y_max) = (0i64, 0i64, 0i64, 0i64);
    let mut bitmaps = Vec::with_capacity(glyphs.len());
    for g in glyphs {
        let px = pixel(pen_x + i64::from(g.x_offset));
        let py = pixel(pen_y + i64::from(g.y_offset));
        let mono = face.mono(g.index)?;
        y_max = y_max.max(i64::from(mono.top) + py);
        x_min = x_min.min(i64::from(mono.left) + px);
        pen_x += i64::from(g.x_advance);
        pen_y += i64::from(g.y_advance);
        bitmaps.push(mono);
    }
    let mut pen_x = (((-x_min) as f32 + start) * 64.0).round() as i64;
    let mut pen_y = (((-y_max) as f32 - 0.0) * 64.0).round() as i64;
    let mut mask = Canvas::new(width as usize, b.height as usize);
    for (g, mono) in glyphs.iter().zip(bitmaps) {
        let px = pixel(pen_x + i64::from(g.x_offset));
        let py = pixel(pen_y + i64::from(g.y_offset));
        let (xx, yy) = (px + i64::from(mono.left), -(py + i64::from(mono.top)));
        for (row, bits) in mono.rows.iter().enumerate() {
            for (column, lit) in bits.iter().enumerate() {
                if *lit {
                    mask.light(xx + column as i64, yy + row as i64);
                }
            }
        }
        pen_x += i64::from(g.x_advance);
        pen_y += i64::from(g.y_advance);
    }
    let (left, top) = (whole as i64 + b.x_offset, base + b.y_offset);
    for row in 0..mask.height {
        for column in 0..mask.width {
            if mask.pixels[row * mask.width + column] {
                canvas.light(left + column as i64, top + row as i64);
            }
        }
    }
    Ok(())
}

// ---- laying out lines --------------------------------------------------------------------------------------------

/// Folders DejaVu lives in across distros; the first that has it wins.
pub const FONT_DIRS: [&str; 4] = [
    "/usr/share/fonts/dejavu",
    "/usr/share/fonts/truetype/dejavu",
    "/usr/share/fonts/TTF",
    "/usr/share/fonts/dejavu-sans-fonts",
];

/// Where the font chain's primary face is looked for, in order.
pub const FONT_NAMES: [&str; 2] = ["DejaVuSansCondensed-Bold.ttf", "DejaVuSans-Bold.ttf"];

/// The first DejaVu bold face in the font folders.
pub fn primary_font(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().flat_map(|d| FONT_NAMES.iter().map(move |n| d.join(n))).find(|p| p.exists())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A few short lines in a 128x40 frame, vertically centred.
pub fn render_lines(font: &FontChain<'_, '_>, lines: &[String], align: Align) -> Result<Canvas, FontError> {
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    if lines.is_empty() {
        return Ok(canvas);
    }
    let line_height = font.bbox("Ay")?[3] + 2;
    let count = lines.len() as i64;
    let mut y = ((HEIGHT as i64 - line_height * count).div_euclid(2)).max(0);
    for line in lines {
        let w = font.length(line)?;
        let x = match align {
            Align::Left => 2.0,
            Align::Center => ((WIDTH as f64 - w) / 2.0).floor(),
            Align::Right => WIDTH as f64 - w - 2.0,
        };
        font.draw(&mut canvas, x.max(0.0), y, line)?;
        y += line_height;
    }
    Ok(canvas)
}
