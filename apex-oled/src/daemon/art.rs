//! Cover art as a 1-bit tile, the way the lyrics view's Python makes it with Pillow: cropped to the tile's shape,
//! shrunk, sharpened, stretched to full contrast, then made 1 bit by Otsu's cutoff, a fixed one, equalizing or
//! dithering, or by whichever of those scores best.

use super::draw::{otsu_threshold, tile_score};
use crate::picture::{Picture, Pixels};
use crate::text::Canvas;

/// A grey picture, a byte per pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grey {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Grey {
    fn crop(&self, left: usize, top: usize, right: usize, bottom: usize) -> Grey {
        let pixels = (top..bottom).flat_map(|y| self.pixels[y * self.width + left..y * self.width + right].to_vec());
        Grey { width: right - left, height: bottom - top, pixels: pixels.collect() }
    }

    fn histogram(&self) -> [u64; 256] {
        let mut counts = [0; 256];
        for p in &self.pixels {
            counts[usize::from(*p)] += 1;
        }
        counts
    }

    #[must_use]
    fn point(&self, lut: &[u8; 256]) -> Grey {
        Grey { pixels: self.pixels.iter().map(|p| lut[usize::from(*p)]).collect(), ..*self }
    }

    fn transposed(&self) -> Grey {
        let pixels = (0..self.width).flat_map(|x| (0..self.height).map(move |y| (x, y)));
        Grey {
            width: self.height,
            height: self.width,
            pixels: pixels.map(|(x, y)| self.pixels[y * self.width + x]).collect(),
        }
    }

    fn bits(&self, lit: impl Fn(u8) -> bool) -> Canvas {
        Canvas { width: self.width, height: self.height, pixels: self.pixels.iter().map(|p| lit(*p)).collect() }
    }

    /// Floyd-Steinberg, as `convert("1")` makes it.
    fn dithered(&self) -> Canvas {
        let picture = Picture { width: self.width, height: self.height, pixels: Pixels::L(self.pixels.clone()) };
        Canvas { width: self.width, height: self.height, pixels: picture.to_bitmap() }
    }
}

/// The box blur radius that three passes of make a Gaussian blur of `radius`, in single-precision floats as Pillow's C
/// works it out.
fn gaussian_radius(radius: f32, passes: u8) -> f32 {
    let sigma2 = radius * radius / f32::from(passes);
    let big_l = (12.0 * f64::from(sigma2) + 1.0).sqrt() as f32;
    let l = ((f64::from(big_l) - 1.0) / 2.0).floor() as f32;
    let a = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * sigma2);
    l + a / (6.0 * (sigma2 - (l + 1.0) * (l + 1.0)))
}

/// One row through Pillow's box blur, with its 8.24 fixed-point weights and wrapping unsigned sums.
fn blur_line(line: &[u8], radius: f32) -> Vec<u8> {
    let whole = radius as i64;
    let ww = (16_777_216f32 / (radius * 2.0 + 1.0)) as u32;
    let fw = 16_777_216u32.wrapping_sub(((whole * 2 + 1) as u32).wrapping_mul(ww)) / 2;
    let size = line.len() as i64;
    let last = size - 1;
    let (edge_a, edge_b) = ((whole + 1).min(size), (size - whole - 1).max(0));
    let at = |i: i64| u32::from(line[i as usize]);
    let mut acc = at(0).wrapping_mul((whole + 1) as u32);
    for x in 0..edge_a - 1 {
        acc = acc.wrapping_add(at(x));
    }
    acc = acc.wrapping_add(at(last).wrapping_mul((whole - edge_a + 1) as u32));
    let mut out = vec![0; line.len()];
    let mut step = |x: i64, subtract: i64, add: i64, left: i64, right: i64| {
        acc = acc.wrapping_add(at(add).wrapping_sub(at(subtract)));
        let bulk = acc.wrapping_mul(ww).wrapping_add(at(left).wrapping_add(at(right)).wrapping_mul(fw));
        out[x as usize] = (bulk.wrapping_add(1 << 23) >> 24) as u8;
    };
    if edge_a <= edge_b {
        (0..edge_a).for_each(|x| step(x, 0, x + whole, 0, x + whole + 1));
        (edge_a..edge_b).for_each(|x| step(x, x - whole - 1, x + whole, x - whole - 1, x + whole + 1));
        (edge_b..=last).for_each(|x| step(x, x - whole - 1, last, x - whole - 1, last));
    } else {
        (0..edge_b).for_each(|x| step(x, 0, x + whole, 0, x + whole + 1));
        (edge_b..edge_a).for_each(|x| step(x, 0, last, 0, last));
        (edge_a..=last).for_each(|x| step(x, x - whole - 1, last, x - whole - 1, last));
    }
    out
}

fn blur_rows(grey: &Grey, radius: f32, passes: u8) -> Grey {
    let mut pixels = grey.pixels.clone();
    for _ in 0..passes {
        pixels = pixels.chunks(grey.width).flat_map(|row| blur_line(row, radius)).collect();
    }
    Grey { pixels, ..*grey }
}

/// Pillow's `GaussianBlur`: three box blurs across, then three down.
fn gaussian_blur(grey: &Grey, radius: f32) -> Grey {
    let radius = gaussian_radius(radius, 3);
    if radius == 0.0 || grey.pixels.is_empty() {
        return grey.clone();
    }
    blur_rows(&blur_rows(grey, radius, 3).transposed(), radius, 3).transposed()
}

/// Pillow's `UnsharpMask(radius, percent, threshold=0)`.
pub fn unsharp_mask(grey: &Grey, radius: f32, percent: i32) -> Grey {
    let blurred = gaussian_blur(grey, radius);
    let pixels = grey.pixels.iter().zip(&blurred.pixels).map(|(&original, &soft)| {
        let diff = i32::from(original) - i32::from(soft);
        (i32::from(original) + diff * percent / 100).clamp(0, 255) as u8
    });
    Grey { pixels: pixels.collect(), ..*grey }
}

/// `ImageOps.autocontrast`: the darkest grey to black and the lightest to white.
pub fn autocontrast(grey: &Grey) -> Grey {
    let counts = grey.histogram();
    let lo = (0..256).find(|i| counts[*i] != 0).unwrap_or(255);
    let hi = (0..256).rev().find(|i| counts[*i] != 0).unwrap_or(0);
    let mut lut = [0u8; 256];
    for (i, entry) in lut.iter_mut().enumerate() {
        *entry = if hi <= lo {
            i as u8
        } else {
            let scale = 255.0 / (hi - lo) as f64;
            (i as f64 * scale + -(lo as f64) * scale).trunc().clamp(0.0, 255.0) as u8
        };
    }
    grey.point(&lut)
}

/// `ImageOps.equalize`: greys spread so each is about as common as the next.
pub fn equalize(grey: &Grey) -> Grey {
    let counts = grey.histogram();
    let used: Vec<u64> = counts.iter().copied().filter(|c| *c != 0).collect();
    let step = if used.len() <= 1 { 0 } else { (used.iter().sum::<u64>() - used[used.len() - 1]) / 255 };
    let mut lut = [0u8; 256];
    let mut n = step / 2;
    for (i, entry) in lut.iter_mut().enumerate() {
        *entry = n.checked_div(step).map_or(i as u8, |q| q.min(255) as u8);
        n += counts[i];
    }
    grey.point(&lut)
}

/// The picture shrunk to `width` x `height` as the view does before any 1-bit step: centre-cropped to that shape,
/// Lanczos, sharpened, then stretched to full contrast.
pub fn prepared(picture: &Picture, width: usize, height: usize) -> Grey {
    let source = Grey { width: picture.width, height: picture.height, pixels: picture.to_l() };
    let want = width as f64 / height as f64;
    let have = source.width as f64 / source.height as f64;
    let cropped = if have > want {
        let nw = (source.height as f64 * want) as usize;
        source.crop((source.width - nw) / 2, 0, source.width.midpoint(nw), source.height)
    } else {
        let nh = (source.width as f64 / want) as usize;
        source.crop(0, (source.height - nh) / 2, source.width, source.height.midpoint(nh))
    };
    let shrunk = if (cropped.width, cropped.height) == (width, height) {
        cropped
    } else {
        let picture = Picture { width: cropped.width, height: cropped.height, pixels: Pixels::L(cropped.pixels) };
        match picture.resized(width, height).pixels {
            Pixels::L(pixels) => Grey { width, height, pixels },
            _ => unreachable!("a grey picture stays grey"),
        }
    };
    autocontrast(&unsharp_mask(&shrunk, 1.0, 150))
}

/// One way to 1 bit: otsu, threshold, equalize, or anything else dithers.
pub fn render(grey: &Grey, mode: &str) -> Canvas {
    match mode {
        "otsu" => {
            let cut = otsu_threshold(&grey.histogram());
            grey.bits(|p| usize::from(p) > cut)
        }
        "threshold" => grey.bits(|p| p > 128),
        "equalize" => equalize(grey).dithered(),
        _ => grey.dithered(),
    }
}

/// The tile: by `mode`, or for auto the best scoring of otsu, threshold and dither (ties go to the name first in
/// the alphabet, as Python sorts the pairs).
pub fn tile(grey: &Grey, mode: &str) -> Canvas {
    if mode != "auto" {
        return render(grey, mode);
    }
    let mut scored: Vec<(f64, &str)> =
        ["otsu", "threshold", "dither"].into_iter().map(|m| (tile_score(&render(grey, m)), m)).collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
    render(grey, scored[0].1)
}
