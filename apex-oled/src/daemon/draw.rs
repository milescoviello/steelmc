//! Drawing helpers apex-oledd shares between its views: bars, the burn-in shift, and choosing how to turn a cover
//! picture into 1 bit.

use crate::panel::{HEIGHT, WIDTH};
use crate::text::Canvas;

/// Pillow's `rectangle`: filled, or (when not) a one-pixel outline, corners included, clipped to the canvas.
/// None when the corners are the wrong way round, which Pillow refuses.
pub fn rectangle(canvas: &mut Canvas, (x0, y0, x1, y1): (i64, i64, i64, i64), fill: bool, lit: bool) -> Option<()> {
    if x1 < x0 || y1 < y0 {
        return None;
    }
    let row = |canvas: &mut Canvas, y: i64| (x0..=x1).for_each(|x| canvas.set(x, y, lit));
    if fill {
        (y0..=y1).for_each(|y| row(canvas, y));
    } else {
        row(canvas, y0);
        row(canvas, y1);
        for y in y0 + 1..=y1 {
            canvas.set(x0, y, lit);
            canvas.set(x1, y, lit);
        }
    }
    Some(())
}

/// An outlined capacity bar, filled to `frac`; just the outline when there's no value (an asleep GPU).
pub fn draw_bar(canvas: &mut Canvas, (x0, y0, x1, y1): (i64, i64, i64, i64), frac: Option<f64>) -> Option<()> {
    rectangle(canvas, (x0, y0, x1, y1), true, false)?;
    rectangle(canvas, (x0, y0, x1, y1), false, true)?;
    let Some(frac) = frac else { return Some(()) };
    let inner = x1 - x0 - 2;
    let frac = frac.clamp(0.0, 1.0);
    // a very small fraction rounds to no width: draw nothing rather than a backwards rectangle
    let width = if inner > 0 { (inner as f64 * frac).round_ties_even() as i64 } else { 0 };
    if width > 0 {
        rectangle(canvas, (x0 + 1, y0 + 1, x0 + width, y1 - 1), true, true)?;
    }
    Some(())
}

/// Python's `%` on floats: the remainder takes the divisor's sign.
fn py_mod(x: f64, m: f64) -> f64 {
    let r = x % m;
    if r != 0.0 && (r < 0.0) != (m < 0.0) { r + m } else { r }
}

/// The burn-in shift: the whole frame moved around a small orbit of `radius` pixels, once every `period` seconds.
pub fn compose(frame: &Canvas, now: f64, radius: f64, period: f64) -> Canvas {
    if radius <= 0.0 {
        return frame.clone();
    }
    let angle = 2.0 * std::f64::consts::PI * py_mod(now, period) / period;
    let dx = (radius * angle.cos()).round_ties_even() as i64;
    let dy = ((radius / 2.0) * (2.0 * angle).sin()).round_ties_even() as i64;
    let mut out = Canvas::new(WIDTH, HEIGHT);
    for y in 0..frame.height {
        for x in 0..frame.width {
            if frame.get(x, y) {
                out.set(x as i64 + dx, y as i64 + dy, true);
            }
        }
    }
    out
}

/// Otsu's method: the grey cutoff that best separates dark from light in a histogram.
pub fn otsu_threshold(histogram: &[u64]) -> usize {
    let total: u64 = histogram.iter().sum();
    if total == 0 {
        return 128;
    }
    let sum_all: u64 = histogram.iter().enumerate().map(|(i, h)| i as u64 * h).sum();
    let (mut sum_b, mut w_b) = (0u64, 0u64);
    let (mut best_var, mut best_cut) = (-1.0, 128);
    for (t, &count) in histogram.iter().enumerate() {
        w_b += count;
        if w_b == 0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0 {
            break;
        }
        sum_b += t as u64 * count;
        let mean_b = sum_b as f64 / w_b as f64;
        let mean_f = (sum_all - sum_b) as f64 / w_f as f64;
        let d = mean_b - mean_f;
        let var = (w_b * w_f) as f64 * (d * d);
        if var > best_var {
            (best_var, best_cut) = (var, t);
        }
    }
    best_cut
}

/// Lower is better: speckle (neighbours that differ), plus a penalty for tiles almost all dark or all lit.
pub fn tile_score(tile: &Canvas) -> f64 {
    let (w, h) = (tile.width, tile.height);
    let (mut diff, mut total, mut lit) = (0u64, 0u64, 0u64);
    for y in 0..h {
        for x in 0..w {
            lit += u64::from(tile.get(x, y));
            if x + 1 < w {
                total += 1;
                diff += u64::from(tile.get(x, y) != tile.get(x + 1, y));
            }
            if y + 1 < h {
                total += 1;
                diff += u64::from(tile.get(x, y) != tile.get(x, y + 1));
            }
        }
    }
    let speckle = if total > 0 { diff as f64 / total as f64 } else { 1.0 };
    let ink = lit as f64 / (w * h) as f64;
    speckle + 1.5 * ((ink - 0.5).abs() - 0.25).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::{otsu_threshold, py_mod};

    #[test]
    fn python_float_remainder() {
        assert_eq!(py_mod(7.5, 2.0), 1.5);
        assert_eq!(py_mod(-1.0, 611.0), 610.0);
    }

    #[test]
    fn otsu_splits_two_peaks() {
        let mut histogram = vec![0; 256];
        histogram[20] = 50;
        histogram[200] = 50;
        assert_eq!(otsu_threshold(&histogram), 20);
        assert_eq!(otsu_threshold(&[0; 256]), 128);
    }
}
