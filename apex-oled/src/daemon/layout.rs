//! Laying text out on the panel, as apex-oledd does: fonts by size, balanced wrapping that follows Japanese
//! line-breaking rules, truncation with an ellipsis, and evenly spaced rows.

use crate::panel::{HEIGHT, WIDTH};
use crate::text::{Canvas, Faces, FontChain, FontConfig, clusters, holds, is_space};
use crate::unicode::WIDE;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use steelmc_hid::freetype::{FontError, Text};

/// The faces the config's font family names.
pub fn font_file(family: &str) -> &'static str {
    match family {
        "condensed-bold" => "DejaVuSansCondensed-Bold.ttf",
        "sans" => "DejaVuSans.ttf",
        "mono" => "DejaVuSansMono.ttf",
        _ => "DejaVuSansCondensed.ttf",
    }
}

/// The daemon's fonts: one family, every size it asks for, sharing one look at fontconfig.
pub struct Fonts<'t, 'f> {
    text: &'t Text,
    faces: Rc<Faces<'f>>,
    sizes: RefCell<HashMap<u32, Rc<FontChain<'t, 'f>>>>,
}

impl<'t, 'f> Fonts<'t, 'f> {
    /// The family's file in the first font folder that has it, falling back to `fallbacks` per character.
    pub fn new(
        text: &'t Text,
        dirs: &[PathBuf],
        family: &str,
        fallbacks: &[String],
        fontconfig: &'f FontConfig<'f>,
    ) -> Option<Fonts<'t, 'f>> {
        let name = font_file(family);
        let path = dirs.iter().map(|d| d.join(name)).find(|p| p.exists())?;
        let fallbacks: Vec<&str> = fallbacks.iter().map(String::as_str).collect();
        Some(Fonts {
            text,
            faces: Rc::new(Faces::new(&path, &fallbacks, fontconfig)),
            sizes: RefCell::new(HashMap::new()),
        })
    }

    pub fn get(&self, size: u32) -> Result<Rc<FontChain<'t, 'f>>, FontError> {
        if let Some(font) = self.sizes.borrow().get(&size) {
            return Ok(font.clone());
        }
        let font = Rc::new(FontChain::new(self.text, self.faces.clone(), size)?);
        self.sizes.borrow_mut().insert(size, font.clone());
        Ok(font)
    }
}

/// A string's width in whole pixels.
pub fn text_width(s: &str, font: &FontChain<'_, '_>) -> Result<i64, FontError> {
    Ok(font.length(s)?.trunc() as i64)
}

pub fn line_height(font: &FontChain<'_, '_>) -> Result<i64, FontError> {
    let (ascent, descent) = font.metrics()?;
    Ok(ascent + descent)
}

pub fn draw_text(canvas: &mut Canvas, x: i64, y: i64, s: &str, font: &FontChain<'_, '_>) -> Result<(), FontError> {
    font.draw(canvas, x as f64, y, s)
}

/// Centred between x0 and x1.
pub fn draw_centered(
    canvas: &mut Canvas,
    y: i64,
    s: &str,
    font: &FontChain<'_, '_>,
    x0: i64,
    x1: i64,
) -> Result<(), FontError> {
    let x = x0 + (x1 - x0 - text_width(s, font)?).div_euclid(2);
    draw_text(canvas, x, y, s, font)
}

/// Right-aligned at `right`, so numbers don't jitter as their digit counts change.
pub fn draw_right(canvas: &mut Canvas, right: i64, y: i64, s: &str, font: &FontChain<'_, '_>) -> Result<(), FontError> {
    draw_text(canvas, right - text_width(s, font)?, y, s, font)
}

/// Japanese line-breaking rules (kinsoku): these never start a line...
const NO_BREAK_BEFORE: &str = "、。，．,.・：；？！?!)）]］｝〕〉》」』】〙〗〟’”ゝゞ々〻ー゠〜～…‥\
                               ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ";
/// ...and these never end one.
const NO_BREAK_AFTER: &str = "([（［｛〔〈《「『【〘〖〝‘“";

/// Scripts written without spaces, so a line may break between letters: Chinese, Japanese and other full-width
/// text, Thai, Lao, Myanmar, Khmer. Not Hangul: Korean puts spaces between words.
fn unspaced(c: char) -> bool {
    let cp = u32::from(c);
    if (0xAC00..=0xD7AF).contains(&cp) || (0x1100..=0x11FF).contains(&cp) || (0x3130..=0x318F).contains(&cp) {
        return false;
    }
    holds(&WIDE, c)
        || (0x0E00..=0x0EFF).contains(&cp)
        || (0x1000..=0x109F).contains(&cp)
        || (0x1780..=0x17FF).contains(&cp)
}

/// The pieces a line may break between, each with what joins it to the one before (a space, or nothing).
pub fn break_units(s: &str) -> Vec<(String, &'static str)> {
    let mut units: Vec<(String, &'static str)> = Vec::new();
    for word in s.split(is_space).filter(|w| !w.is_empty()) {
        let mut joiner = if units.is_empty() { "" } else { " " };
        let mut piece = String::new();
        let mut prev: Option<String> = None;
        for c in clusters(word) {
            let first = c.chars().next().expect("a cluster has a character");
            if let Some(prev) = &prev {
                let (prev_first, prev_last) = (prev.chars().next().unwrap(), prev.chars().last().unwrap());
                if (unspaced(prev_first) || unspaced(first))
                    && !NO_BREAK_BEFORE.contains(first)
                    && !NO_BREAK_AFTER.contains(prev_last)
                {
                    units.push((std::mem::take(&mut piece), joiner));
                    joiner = "";
                }
            }
            piece.push_str(&c);
            prev = Some(c);
        }
        units.push((piece, joiner));
    }
    units
}

/// Every way to pick `k` of `0..n` in order, as Python's itertools.combinations lists them.
fn combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    if k > n {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut pick: Vec<usize> = (0..k).collect();
    loop {
        out.push(pick.clone());
        let Some(i) = (0..k).rev().find(|&i| pick[i] != i + n - k) else { return out };
        pick[i] += 1;
        for j in i + 1..k {
            pick[j] = pick[j - 1] + 1;
        }
    }
}

/// A balanced wrap into at most `lines` rows, or None when it won't fit: the split with the evenest rows rather
/// than the greedy one, which leaves a stray word below.
pub fn wrap(s: &str, avail: i64, font: &FontChain<'_, '_>, lines: usize) -> Result<Option<Vec<String>>, FontError> {
    if text_width(s, font)? <= avail {
        return Ok(Some(vec![s.to_owned()]));
    }
    let units = break_units(s);
    if units.len() < lines {
        return Ok(None);
    }
    let space = text_width(" ", font)?;
    let mut cum = vec![0];
    for (piece, joiner) in &units {
        let width = text_width(piece, font)?;
        cum.push(cum.last().unwrap() + width + if joiner.is_empty() { 0 } else { space });
    }
    let estimate = |a: usize, b: usize| cum[b] - cum[a] - if units[a].1.is_empty() { 0 } else { space };
    let join = |a: usize, b: usize| {
        let mut row = units[a].0.clone();
        for (piece, joiner) in &units[a + 1..b] {
            row.push_str(joiner);
            row.push_str(piece);
        }
        row
    };
    let mut candidates: Vec<(i64, Vec<usize>)> = Vec::new();
    for cuts in combinations(units.len().saturating_sub(1), lines.saturating_sub(1)) {
        let bounds: Vec<usize> = std::iter::once(0).chain(cuts.iter().map(|c| c + 1)).chain([units.len()]).collect();
        let widths: Vec<i64> = bounds.windows(2).map(|w| estimate(w[0], w[1])).collect();
        let (most, least) = (*widths.iter().max().unwrap(), *widths.iter().min().unwrap());
        if most <= avail {
            candidates.push((most - least, bounds));
        }
    }
    candidates.sort();
    for (_, bounds) in candidates {
        let rows: Vec<String> = bounds.windows(2).map(|w| join(w[0], w[1])).collect();
        if rows.iter().map(|r| text_width(r, font)).collect::<Result<Vec<_>, _>>()?.iter().all(|w| *w <= avail) {
            return Ok(Some(rows));
        }
    }
    Ok(None)
}

/// Cut to fit `avail`, the cut marked with an ellipsis; never between a base and its marks.
pub fn fit(s: &str, avail: i64, font: &FontChain<'_, '_>) -> Result<String, FontError> {
    if text_width(s, font)? <= avail {
        return Ok(s.to_owned());
    }
    let mut kept = clusters(s);
    while !kept.is_empty() && text_width(&(kept.concat() + ".."), font)? > avail {
        kept.pop();
    }
    Ok(kept.concat().trim_end_matches(is_space).to_owned() + "..")
}

/// Top y for `count` evenly spaced rows that never clip, from the font's line height.
pub fn row_steps(font: &FontChain<'_, '_>, count: i64, height: i64) -> Result<Vec<i64>, FontError> {
    let lh = line_height(font)?;
    let step = (lh + 1).min((height - lh).div_euclid((count - 1).max(1)).max(1));
    Ok((0..count).map(|i| i * step).collect())
}

/// The largest size, and fewest rows, that fit `s` in the box: (rows, size, line height), or None.
pub fn layout_text(
    s: &str,
    width: i64,
    height: i64,
    fonts: &Fonts<'_, '_>,
    sizes: &[u32],
    max_lines: i64,
) -> Result<Option<(Vec<String>, u32, i64)>, FontError> {
    for &size in sizes {
        let font = fonts.get(size)?;
        let lh = line_height(&font)?;
        for lines in 1..=max_lines.min(height.div_euclid(lh)) {
            if let Some(rows) = wrap(s, width, &font, lines as usize)? {
                return Ok(Some((rows, size, lh)));
            }
        }
    }
    Ok(None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A notification frame: up to four lines, vertically centred.
pub fn render_lines(lines: &[String], align: Align, font: &FontChain<'_, '_>) -> Result<Canvas, FontError> {
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    let lines = &lines[..lines.len().min(4)];
    if lines.is_empty() {
        return Ok(canvas);
    }
    let lh = line_height(font)? + 1;
    let mut y = ((HEIGHT as i64 - lh * lines.len() as i64).div_euclid(2)).max(0);
    for line in lines {
        match align {
            Align::Center => draw_centered(&mut canvas, y, line, font, 0, WIDTH as i64)?,
            Align::Right => draw_right(&mut canvas, WIDTH as i64 - 3, y, line, font)?,
            Align::Left => draw_text(&mut canvas, 3, y, line, font)?,
        }
        y += lh;
    }
    Ok(canvas)
}

#[cfg(test)]
mod tests {
    use super::{break_units, combinations};

    #[test]
    fn combinations_in_python_order() {
        assert_eq!(combinations(4, 2), [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]);
        assert_eq!(combinations(3, 0), [Vec::<usize>::new()]);
        assert_eq!(combinations(2, 3), Vec::<Vec<usize>>::new());
    }

    #[test]
    fn japanese_breaks_between_letters_but_not_before_closing_marks() {
        let units: Vec<String> = break_units("あの日、「空」").into_iter().map(|(p, _)| p).collect();
        assert_eq!(units, ["あ", "の", "日、", "「空」"]);
        let words: Vec<(String, &str)> = break_units("two  words");
        assert_eq!(words, [("two".to_owned(), ""), ("words".to_owned(), " ")]);
    }
}
