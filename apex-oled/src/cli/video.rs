//! `video2fb`: any video, through ffmpeg, as packed 1-bit frames for `play` and the daemon's video view.

use super::{Fail, World};
use crate::panel::{HEIGHT, WIDTH, pack};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use steelmc_common::float_repr;
use steelmc_hid::Transport;

/// How a frame of another shape is fitted to the panel.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum Fit {
    /// the whole frame, pillarboxed
    Height,
    /// the panel filled, top and bottom cropped
    Width,
    /// distorted to fit
    Stretch,
}

/// Fills `buffer` from `from`; false when it ends first.
fn read_frame(from: &mut dyn Read, buffer: &mut [u8]) -> Result<bool, Fail> {
    let mut filled = 0;
    while filled < buffer.len() {
        match from.read(&mut buffer[filled..]) {
            Ok(0) => return Ok(false),
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Fail(format!("video2fb: reading ffmpeg's frames: {e}"))),
        }
    }
    Ok(true)
}

pub(crate) struct Options {
    pub(crate) fps: f64,
    pub(crate) fit: Fit,
    /// The grey level above which a pixel is lit (at or below, with `invert`).
    pub(crate) threshold: i64,
    pub(crate) invert: bool,
}

/// Writes `output` from `input`'s frames, scaled and made grey by ffmpeg, then cut at the threshold.
pub(crate) fn video2fb<T: Transport>(
    input: &OsString,
    output: &Path,
    options: &Options,
    world: &mut World<'_, T>,
    out: &mut dyn Write,
) -> Result<(), Fail> {
    let scale = match options.fit {
        Fit::Height => format!("scale=-1:{HEIGHT}:flags=lanczos,pad={WIDTH}:{HEIGHT}:(ow-iw)/2:0:color=black"),
        Fit::Width => format!("scale={WIDTH}:-1:flags=lanczos,crop={WIDTH}:{HEIGHT}"),
        Fit::Stretch => format!("scale={WIDTH}:{HEIGHT}:flags=lanczos"),
    };
    let filter = format!("fps={},{scale},format=gray", float_repr(options.fps));
    let argv: Vec<OsString> = ["ffmpeg", "-v", "error", "-i"]
        .into_iter()
        .map(OsString::from)
        .chain([input.clone()])
        .chain(["-vf", &filter, "-f", "rawvideo", "-pix_fmt", "gray", "-"].into_iter().map(OsString::from))
        .collect();
    let mut frames = (world.piped)(&argv).map_err(|e| Fail(format!("video2fb: can't run ffmpeg: {e}")))?;
    let shown = output.display();
    let mut file = std::fs::File::create(output).map_err(|e| Fail(format!("video2fb: {shown}: {e}")))?;
    let (mut count, mut grey) = (0usize, vec![0u8; WIDTH * HEIGHT]);
    while read_frame(&mut *frames, &mut grey)? {
        let above = |v: &u8| i64::from(*v) > options.threshold;
        let lit: Vec<bool> = grey.iter().map(|v| above(v) != options.invert).collect();
        file.write_all(&pack(&lit)).map_err(|e| Fail(format!("video2fb: {shown}: {e}")))?;
        count += 1;
    }
    drop(frames); // waits for ffmpeg
    if count == 0 {
        return Err(Fail("video2fb: no frames produced".to_owned()));
    }
    let size = std::fs::metadata(output).map_or(0, |m| m.len());
    let _ = writeln!(
        out,
        "{count} frames ({:.1}s at {}fps) -> {shown} ({:.1} MB)",
        count as f64 / options.fps,
        float_repr(options.fps),
        size as f64 / 1e6
    );
    Ok(())
}
