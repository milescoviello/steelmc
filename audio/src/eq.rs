//! Ten-band EQs: the bands, the presets, and reading one from the command line.

/// Each band's centre, an octave apart.
pub const FREQUENCIES: [f64; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// How wide each band is: an octave.
pub const Q: f64 = 1.41;
/// The most a band can raise or cut, in dB.
pub const LIMIT: f64 = 12.0;

/// Ten gains in dB, lowest band first.
pub type Bands = [f64; 10];

/// Starting points for the headset's output.
pub const OUTPUT_PRESETS: [(&str, Bands); 4] = [
    ("flat", [0.0; 10]),
    ("bass", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("treble", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 5.0, 6.0]),
    ("voices", [-3.0, -2.0, -1.0, 0.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0]),
];

/// Starting points for the microphone.
pub const MIC_PRESETS: [(&str, Bands); 3] = [
    ("flat", [0.0; 10]),
    ("clear", [-12.0, -9.0, -4.0, 0.0, 0.0, 1.0, 3.0, 3.0, 1.0, 0.0]),
    ("warm", [0.0, 1.0, 2.0, 2.0, 1.0, 0.0, -1.0, -1.0, -2.0, -3.0]),
];

/// How much to turn everything down first, so the raised bands don't clip: the largest boost.
pub fn preamp(bands: &Bands) -> f64 {
    -bands.iter().copied().fold(0.0, f64::max)
}

/// A preset's name, or ten gains in dB separated by commas or spaces.
pub fn parse(words: &[String], presets: &[(&str, Bands)]) -> Result<Bands, String> {
    let names = || presets.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ");
    if let [word] = words {
        if let Some((_, bands)) = presets.iter().find(|(name, _)| name == word) {
            return Ok(*bands);
        }
    }
    let gains: Vec<&str> = words.iter().flat_map(|w| w.split([',', ' '])).filter(|g| !g.is_empty()).collect();
    if gains.len() != 10 {
        return Err(format!("Give a preset ({}) or ten gains in dB, lowest band first.", names()));
    }
    let mut bands = [0.0; 10];
    for (band, gain) in bands.iter_mut().zip(gains) {
        *band = gain
            .parse::<f64>()
            .ok()
            .filter(|g| g.is_finite() && g.abs() <= LIMIT)
            .ok_or_else(|| format!("{gain} isn't a gain from -{LIMIT} to {LIMIT} dB."))?;
    }
    Ok(bands)
}

/// The preset these gains match, if any.
pub fn preset_name(bands: &Bands, presets: &[(&'static str, Bands)]) -> Option<&'static str> {
    presets.iter().find(|(_, b)| b.iter().zip(bands).all(|(x, y)| (x - y).abs() < 1e-9)).map(|(name, _)| *name)
}

/// The gains as they're typed: `6 5 4 2 0 0 0 0 0 0`.
pub fn describe(bands: &Bands) -> String {
    bands.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn a_preset_or_ten_gains() {
        assert_eq!(parse(&words("bass"), &OUTPUT_PRESETS), Ok(OUTPUT_PRESETS[1].1));
        assert_eq!(parse(&words("1,2,3,4,5,6,7,8,9,-10"), &OUTPUT_PRESETS).map(|b| b[9]), Ok(-10.0));
        assert_eq!(parse(&words("1 2 3 4 5 6 7 8 9 10"), &OUTPUT_PRESETS).map(|b| b[0]), Ok(1.0));
        assert!(parse(&words("clear"), &OUTPUT_PRESETS).unwrap_err().contains("bass"));
        assert!(parse(&words("1,2,3"), &OUTPUT_PRESETS).is_err());
        assert_eq!(
            parse(&words("0,0,0,0,0,0,0,0,0,13"), &OUTPUT_PRESETS),
            Err("13 isn't a gain from -12 to 12 dB.".into())
        );
        assert!(parse(&words("0,0,0,0,0,0,0,0,0,NaN"), &OUTPUT_PRESETS).is_err());
    }

    #[test]
    fn the_preamp_takes_off_the_largest_boost() {
        assert!((preamp(&OUTPUT_PRESETS[1].1) + 6.0).abs() < 1e-9);
        assert!((preamp(&MIC_PRESETS[2].1) + 2.0).abs() < 1e-9);
        assert!(preamp(&[-3.0; 10]).abs() < 1e-9);
        assert_eq!(preset_name(&MIC_PRESETS[1].1, &MIC_PRESETS), Some("clear"));
        assert_eq!(describe(&OUTPUT_PRESETS[1].1), "6 5 4 2 0 0 0 0 0 0");
    }
}
