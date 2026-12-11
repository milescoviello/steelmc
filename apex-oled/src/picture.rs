//! Pictures for the panel: decoding a file, and fitting it to 128x40 at 1 bit per pixel the way the Python tool
//! (Pillow) does, so both light the same pixels: a Lanczos resize in Pillow's fixed-point arithmetic (nearest
//! neighbour for 1-bit and palette pictures), then Floyd-Steinberg dithering, or a threshold for palette pictures.

use crate::panel::{Bitmap, FB_LEN, HEIGHT, WIDTH, pack};
use std::io::Cursor;
use steelmc_hid::turbojpeg::{JpegError, decode_jpeg};

/// A palette: an RGB colour for each index, black past the end of the file's palette.
pub type Palette = Box<[[u8; 3]; 256]>;

/// Pixels in one of the layouts Pillow opens files as.
#[derive(Clone, Debug, PartialEq)]
pub enum Pixels {
    /// 1 bit per pixel, as 0 or 255.
    One(Vec<u8>),
    L(Vec<u8>),
    /// Grey and alpha, interleaved.
    La(Vec<u8>),
    Rgb(Vec<u8>),
    Rgba(Vec<u8>),
    /// Palette indices.
    P(Vec<u8>, Palette),
    /// 16-bit grey.
    I16(Vec<u16>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Pixels,
}

// ---- decoding ------------------------------------------------------------------------------------------------------

fn palette_from(rgb: &[u8]) -> Palette {
    let mut palette = Box::new([[0; 3]; 256]);
    for (entry, color) in palette.iter_mut().zip(rgb.chunks_exact(3)) {
        entry.copy_from_slice(color);
    }
    palette
}

/// Samples packed `bits` to a byte, MSB first, `count` of them from each row of `stride` bytes.
fn unpack_bits(data: &[u8], bits: usize, count: usize, rows: usize, stride: usize) -> Vec<u8> {
    let mask = (1u8 << bits) - 1;
    (0..rows)
        .flat_map(|row| {
            (0..count).map(move |i| {
                let bit = i * bits;
                data[row * stride + bit / 8] >> (8 - bits - bit % 8) & mask
            })
        })
        .collect()
}

fn png(data: &[u8]) -> Result<Picture, String> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    let (width, height, stride) = (frame.width as usize, frame.height as usize, frame.line_size);
    let (color, depth) = (frame.color_type, frame.bit_depth as usize);
    let rows: Vec<&[u8]> = buffer.chunks(stride).take(height).collect();
    // Pillow reads 16-bit samples by their high byte, except 16-bit grey, which it keeps whole.
    let bytes = |channels: usize| -> Vec<u8> {
        rows.iter().flat_map(|row| row.iter().step_by(depth / 8).take(width * channels).copied()).collect()
    };
    let pixels = match (color, depth) {
        (png::ColorType::Grayscale, 16) => Pixels::I16(
            rows.iter().flat_map(|r| r.chunks_exact(2).take(width).map(|s| u16::from_be_bytes([s[0], s[1]]))).collect(),
        ),
        (png::ColorType::Grayscale, 8) => Pixels::L(bytes(1)),
        (png::ColorType::Grayscale, 1) => {
            Pixels::One(unpack_bits(&buffer, 1, width, height, stride).iter().map(|v| v * 255).collect())
        }
        (png::ColorType::Grayscale, bits) => {
            let scale = 255 / ((1u8 << bits) - 1);
            Pixels::L(unpack_bits(&buffer, bits, width, height, stride).iter().map(|v| v * scale).collect())
        }
        (png::ColorType::GrayscaleAlpha, _) => Pixels::La(bytes(2)),
        (png::ColorType::Rgb, _) => Pixels::Rgb(bytes(3)),
        (png::ColorType::Rgba, _) => Pixels::Rgba(bytes(4)),
        (png::ColorType::Indexed, bits) => {
            let palette = palette_from(reader.info().palette.as_deref().unwrap_or_default());
            let indices = if bits == 8 { bytes(1) } else { unpack_bits(&buffer, bits, width, height, stride) };
            Pixels::P(indices, palette)
        }
    };
    Ok(Picture { width, height, pixels })
}

/// A GIF's first frame, on its screen, as Pillow opens it: palette indices, the screen filled with the transparent
/// index (or 0) where the frame doesn't reach, or grey when there's no palette at all.
fn gif(data: &[u8]) -> Result<Picture, String> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    let mut decoder = options.read_info(Cursor::new(data)).map_err(|e| e.to_string())?;
    let (width, height) = (usize::from(decoder.width()), usize::from(decoder.height()));
    let global = decoder.global_palette().map(<[u8]>::to_vec);
    let frame = decoder.read_next_frame().map_err(|e| e.to_string())?.ok_or("the GIF has no frames")?;
    let mut indices = vec![frame.transparent.unwrap_or(0); width * height];
    let (left, top, w) = (usize::from(frame.left), usize::from(frame.top), usize::from(frame.width));
    for (i, index) in frame.buffer.iter().enumerate() {
        let (x, y) = (left + i % w, top + i / w);
        if x < width && y < height {
            indices[y * width + x] = *index;
        }
    }
    let pixels = match frame.palette.clone().or(global) {
        Some(palette) => Pixels::P(indices, palette_from(&palette)),
        None => Pixels::L(indices),
    };
    Ok(Picture { width, height, pixels })
}

/// A JPEG, decoded by the same library Pillow uses, so it comes out the same.
fn jpeg(data: &[u8]) -> Result<Picture, String> {
    let decoded = decode_jpeg(data).map_err(|e| match e {
        JpegError::NoLibrary => "JPEG pictures need libturbojpeg, libjpeg-turbo's TurboJPEG library: install it with \
                                 your distro's packages (libturbojpeg0, turbojpeg or libjpeg-turbo)"
            .to_owned(),
        JpegError::Cmyk => "CMYK JPEG pictures aren't supported".to_owned(),
        JpegError::Bad(why) => why,
    })?;
    let pixels = if decoded.grey { Pixels::L(decoded.pixels) } else { Pixels::Rgb(decoded.pixels) };
    Ok(Picture { width: decoded.width, height: decoded.height, pixels })
}

/// Any other format the image library reads, in the layout closest to Pillow's.
fn other(data: &[u8]) -> Result<Picture, String> {
    let decoded = image::load_from_memory(data).map_err(|e| e.to_string())?;
    let (width, height) = (decoded.width() as usize, decoded.height() as usize);
    let pixels = match decoded {
        image::DynamicImage::ImageLuma8(p) => Pixels::L(p.into_raw()),
        image::DynamicImage::ImageLumaA8(p) => Pixels::La(p.into_raw()),
        image::DynamicImage::ImageRgb8(p) => Pixels::Rgb(p.into_raw()),
        other if other.color().has_alpha() => Pixels::Rgba(other.into_rgba8().into_raw()),
        other => Pixels::Rgb(other.into_rgb8().into_raw()),
    };
    Ok(Picture { width, height, pixels })
}

impl Picture {
    /// Decodes PNG, GIF and JPEG exactly as Pillow does, and BMP and WebP through the image library.
    pub fn decode(data: &[u8]) -> Result<Picture, String> {
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            png(data)
        } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
            gif(data)
        } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            jpeg(data)
        } else {
            other(data)
        }
    }

    // ---- conversions, as Pillow's Convert.c makes them --------------------------------------------------------------

    /// Grey, by ITU-R 601-2 luma in Pillow's fixed point.
    pub fn to_l(&self) -> Vec<u8> {
        let luma = |c: &[u8]| {
            ((u32::from(c[0]) * 19595 + u32::from(c[1]) * 38470 + u32::from(c[2]) * 7471 + 0x8000) >> 16) as u8
        };
        match &self.pixels {
            Pixels::One(v) | Pixels::L(v) => v.clone(),
            Pixels::La(v) => v.iter().step_by(2).copied().collect(),
            Pixels::Rgb(v) => v.chunks_exact(3).map(luma).collect(),
            Pixels::Rgba(v) => v.chunks_exact(4).map(luma).collect(),
            Pixels::P(v, palette) => v.iter().map(|i| luma(&palette[usize::from(*i)])).collect(),
            Pixels::I16(v) => v.iter().map(|g| u8::try_from(*g).unwrap_or(255)).collect(),
        }
    }

    /// 1 bit per pixel: Floyd-Steinberg from grey or RGB, a plain threshold from a palette.
    pub fn to_bitmap(&self) -> Bitmap {
        match &self.pixels {
            Pixels::One(v) => v.iter().map(|p| *p != 0).collect(),
            Pixels::Rgb(v) => dither(self.width, &v.chunks_exact(3).map(luma_thousandths).collect::<Vec<_>>()),
            Pixels::Rgba(v) => dither(self.width, &v.chunks_exact(4).map(luma_thousandths).collect::<Vec<_>>()),
            Pixels::P(v, palette) => {
                v.iter().map(|i| luma_thousandths_exact(&palette[usize::from(*i)]) >= 128_000).collect()
            }
            Pixels::L(_) | Pixels::La(_) | Pixels::I16(_) => {
                dither(self.width, &self.to_l().iter().map(|l| i32::from(*l)).collect::<Vec<_>>())
            }
        }
    }

    /// The same picture with grey inverted, as `convert("L")` then `point(255 - p)` makes it.
    #[must_use]
    pub fn inverted(&self) -> Picture {
        Picture {
            width: self.width,
            height: self.height,
            pixels: Pixels::L(self.to_l().iter().map(|l| 255 - l).collect()),
        }
    }

    /// The packed frame: resized to the panel when it isn't that size, then 1 bit.
    pub fn frame(&self) -> [u8; FB_LEN] {
        let fitted =
            if (self.width, self.height) == (WIDTH, HEIGHT) { self.clone() } else { self.resized(WIDTH, HEIGHT) };
        pack(&fitted.to_bitmap())
    }

    // ---- resizing ---------------------------------------------------------------------------------------------------

    /// Pillow's `resize(size, LANCZOS)`: nearest neighbour for 1-bit and palette pictures, and premultiplied alpha.
    #[must_use]
    pub fn resized(&self, width: usize, height: usize) -> Picture {
        let lanczos = |data: &[u8], channels: usize| lanczos8(data, channels, self.width, self.height, width, height);
        let pixels = match &self.pixels {
            Pixels::One(v) => Pixels::One(nearest(v, self.width, self.height, width, height)),
            Pixels::P(v, palette) => Pixels::P(nearest(v, self.width, self.height, width, height), palette.clone()),
            Pixels::L(v) => Pixels::L(lanczos(v, 1)),
            Pixels::Rgb(v) => Pixels::Rgb(lanczos(v, 3)),
            Pixels::La(v) => Pixels::La(unpremultiply(&lanczos(&premultiply(v, 2), 2), 2)),
            Pixels::Rgba(v) => Pixels::Rgba(unpremultiply(&lanczos(&premultiply(v, 4), 4), 4)),
            Pixels::I16(v) => Pixels::I16(lanczos16(v, self.width, self.height, width, height)),
        };
        Picture { width, height, pixels }
    }
}

/// L(rgb) in Convert.c: luma in thousandths, then whole.
fn luma_thousandths(c: &[u8]) -> i32 {
    luma_thousandths_exact(c) / 1000
}

fn luma_thousandths_exact(c: &[u8]) -> i32 {
    i32::from(c[0]) * 299 + i32::from(c[1]) * 587 + i32::from(c[2]) * 114
}

/// Pillow's Floyd-Steinberg to black and white, a row at a time, left to right, with its integer error terms.
fn dither(width: usize, grey: &[i32]) -> Bitmap {
    let mut out = Vec::with_capacity(grey.len());
    let mut errors = vec![0i32; width + 1];
    for row in grey.chunks(width) {
        let (mut l, mut l0, mut l1) = (0i32, 0i32, 0i32);
        for (x, value) in row.iter().enumerate() {
            l = (value + (l + errors[x + 1]) / 16).clamp(0, 255);
            let lit = l > 128;
            out.push(lit);
            l -= if lit { 255 } else { 0 };
            let l2 = l;
            let d2 = l + l;
            l += d2;
            errors[x] = l + l0;
            l += d2;
            l0 = l + l1;
            l1 = l2;
            l += d2;
        }
        errors[row.len()] = l0;
    }
    out
}

/// MULDIV255: a * b / 255, rounded, in Pillow's integer form.
fn mul_div_255(a: u8, b: u8) -> u8 {
    let t = u32::from(a) * u32::from(b) + 128;
    (((t >> 8) + t) >> 8) as u8
}

/// Alpha premultiplied into the colour channels (RGBA to RGBa, LA to La).
fn premultiply(data: &[u8], channels: usize) -> Vec<u8> {
    data.chunks_exact(channels)
        .flat_map(|px| {
            let alpha = px[channels - 1];
            px[..channels - 1].iter().map(move |c| mul_div_255(*c, alpha)).chain(std::iter::once(alpha))
        })
        .collect()
}

/// Back from premultiplied alpha.
fn unpremultiply(data: &[u8], channels: usize) -> Vec<u8> {
    data.chunks_exact(channels)
        .flat_map(|px| {
            let alpha = px[channels - 1];
            px[..channels - 1]
                .iter()
                .map(move |c| match alpha {
                    0 | 255 => *c,
                    _ => (255 * u32::from(*c) / u32::from(alpha)).min(255) as u8,
                })
                .chain(std::iter::once(alpha))
        })
        .collect()
}

/// Pillow's nearest neighbour scaling: each output pixel samples the input at its centre, stepping in floating point.
fn nearest(data: &[u8], width: usize, height: usize, out_width: usize, out_height: usize) -> Vec<u8> {
    let (step_x, step_y) = (width as f64 / out_width as f64, height as f64 / out_height as f64);
    let mut columns = Vec::with_capacity(out_width);
    let mut x = step_x * 0.5;
    for _ in 0..out_width {
        columns.push(x as usize);
        x += step_x;
    }
    let mut out = Vec::with_capacity(out_width * out_height);
    let mut y = step_y * 0.5;
    for _ in 0..out_height {
        let row = &data[(y as usize).min(height - 1) * width..][..width];
        out.extend(columns.iter().map(|c| row[(*c).min(width - 1)]));
        y += step_y;
    }
    out
}

const PRECISION_BITS: u32 = 32 - 8 - 2;

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let x = x * std::f64::consts::PI;
    x.sin() / x
}

fn lanczos(x: f64) -> f64 {
    if (-3.0..3.0).contains(&x) { sinc(x) * sinc(x / 3.0) } else { 0.0 }
}

/// For each output pixel: the first input pixel it reads, and its weights.
type Coefficients = Vec<(usize, Vec<f64>)>;

/// precompute_coeffs in Pillow's Resample.c, for the whole input.
fn coefficients(in_size: usize, out_size: usize) -> Coefficients {
    let scale = in_size as f64 / out_size as f64;
    let filterscale = scale.max(1.0);
    let support = 3.0 * filterscale;
    (0..out_size)
        .map(|xx| {
            let center = (xx as f64 + 0.5) * scale;
            let xmin = ((center - support + 0.5) as i64).max(0) as usize;
            let xmax = ((center + support + 0.5) as i64).min(in_size as i64) as usize - xmin;
            let mut weights: Vec<f64> =
                (0..xmax).map(|x| lanczos((x as f64 + xmin as f64 - center + 0.5) * (1.0 / filterscale))).collect();
            let total: f64 = weights.iter().sum();
            if total != 0.0 {
                for w in &mut weights {
                    *w /= total;
                }
            }
            (xmin, weights)
        })
        .collect()
}

/// The weights as Pillow's 8-bit passes use them: fixed point, rounded away from zero.
fn fixed(weights: &[f64]) -> Vec<i32> {
    let one = f64::from(1u32 << PRECISION_BITS);
    weights.iter().map(|w| if *w < 0.0 { (-0.5 + w * one) as i32 } else { (0.5 + w * one) as i32 }).collect()
}

fn clip8(sum: i32) -> u8 {
    (sum >> PRECISION_BITS).clamp(0, 255) as u8
}

/// One 8-bit pass over `lines` lines of `len` pixels: `at(line, i)` is where pixel i of a line is.
fn pass8(
    data: &[u8],
    channels: usize,
    lines: usize,
    coefficients: &Coefficients,
    at: impl Fn(usize, usize) -> usize,
) -> Vec<Vec<u8>> {
    let weights: Vec<(usize, Vec<i32>)> = coefficients.iter().map(|(first, w)| (*first, fixed(w))).collect();
    let at = &at;
    (0..lines)
        .map(|line| {
            weights
                .iter()
                .flat_map(|(first, w)| {
                    (0..channels).map(move |c| {
                        let sum = w.iter().enumerate().fold(1i32 << (PRECISION_BITS - 1), |sum, (i, k)| {
                            sum.wrapping_add(i32::from(data[at(line, first + i) * channels + c]).wrapping_mul(*k))
                        });
                        clip8(sum)
                    })
                })
                .collect()
        })
        .collect()
}

/// Pillow's Lanczos resize of 8-bit channels: horizontal then vertical, each clipped to 8 bits, except for a picture
/// over 100 times taller than wide being made shorter, which Pillow resizes vertically first.
fn lanczos8(data: &[u8], channels: usize, width: usize, height: usize, out_width: usize, out_height: usize) -> Vec<u8> {
    let horizontal = |data: &[u8], w: usize, h: usize| -> Vec<u8> {
        if out_width == w {
            return data.to_vec();
        }
        pass8(data, channels, h, &coefficients(w, out_width), |row, x| row * w + x).concat()
    };
    let vertical = |data: &[u8], w: usize, h: usize| -> Vec<u8> {
        if out_height == h {
            return data.to_vec();
        }
        // a pass over columns, put back into rows
        let columns = pass8(data, channels, w, &coefficients(h, out_height), |column, y| y * w + column);
        (0..out_height)
            .flat_map(|y| columns.iter().flat_map(move |c| c[y * channels..][..channels].iter().copied()))
            .collect()
    };
    if height > width * 100 && out_height < height {
        let shorter = vertical(data, width, height);
        horizontal(&shorter, width, out_height)
    } else {
        let narrower = horizontal(data, width, height);
        vertical(&narrower, out_width, height)
    }
}

/// Pillow's Lanczos resize of 16-bit grey, which sums in floating point and rounds half away from zero.
fn lanczos16(data: &[u16], width: usize, height: usize, out_width: usize, out_height: usize) -> Vec<u16> {
    let round = |s: f64| (if s >= 0.0 { s + 0.5 } else { s - 0.5 }) as i32;
    let pass = |data: &[u16],
                lines: usize,
                coefficients: &Coefficients,
                at: &dyn Fn(usize, usize) -> usize|
     -> Vec<Vec<u16>> {
        (0..lines)
            .map(|line| {
                coefficients
                    .iter()
                    .map(|(first, w)| {
                        let sum: f64 =
                            w.iter().enumerate().map(|(i, k)| f64::from(data[at(line, first + i)]) * k).sum();
                        round(sum).clamp(0, 65535) as u16
                    })
                    .collect()
            })
            .collect()
    };
    let horizontal = |data: &[u16], w: usize, h: usize| -> Vec<u16> {
        if out_width == w {
            return data.to_vec();
        }
        pass(data, h, &coefficients(w, out_width), &|row, x| row * w + x).concat()
    };
    let vertical = |data: &[u16], w: usize, h: usize| -> Vec<u16> {
        if out_height == h {
            return data.to_vec();
        }
        let columns = pass(data, w, &coefficients(h, out_height), &|column, y| y * w + column);
        (0..out_height).flat_map(|y| columns.iter().map(move |c| c[y])).collect()
    };
    if height > width * 100 && out_height < height {
        horizontal(&vertical(data, width, height), width, out_height)
    } else {
        vertical(&horizontal(data, width, height), out_width, height)
    }
}
