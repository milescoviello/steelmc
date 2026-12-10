//! Depth in millimetres from the sensors, and the firmware's own actuation levels.

use crate::Error;
use steelmc_common::float_repr;

/// The firmware's own curve: position as n/255 of a key's calibrated range -> distance in mm. The sensors are not
/// linear: half the sensor range is already 3.0 mm.
const CURVE: [(u8, f64); 20] = [
    (0, 0.0),
    (5, 0.2),
    (8, 0.4),
    (12, 0.6),
    (16, 0.8),
    (21, 1.0),
    (26, 1.2),
    (31, 1.4),
    (38, 1.6),
    (46, 1.8),
    (55, 2.0),
    (65, 2.2),
    (77, 2.4),
    (91, 2.6),
    (108, 2.8),
    (128, 3.0),
    (151, 3.2),
    (180, 3.4),
    (206, 3.7),
    (215, 4.0),
];
pub const TRAVEL_MM: f64 = 4.0;
/// The firmware's actuation levels: tenths of a mm per level, and the thresholds its press and release points come from.
const LEVEL_TENTHS: [u8; 20] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32, 34, 37, 40];
const LEVEL_THRESHOLDS: [u8; 40] = [
    5, 5, 4, 5, 6, 8, 10, 12, 14, 16, 18, 21, 23, 26, 28, 31, 34, 38, 42, 46, 50, 55, 60, 65, 71, 77, 84, 91, 99, 108,
    118, 128, 139, 151, 165, 180, 201, 206, 210, 215,
];
/// Below this a key counts as untouched: some keys rest up to 0.14 mm above their calibrated rest value.
pub const AT_REST_MM: f64 = 0.2;

/// Position as n/255 of the key's range -> millimetres.
pub fn curve_mm(n: f64) -> f64 {
    if n <= 0.0 {
        return 0.0;
    }
    for pair in CURVE.windows(2) {
        let ((x0, mm0), (x1, mm1)) = (pair[0], pair[1]);
        if n <= f64::from(x1) {
            return mm0 + (mm1 - mm0) * (n - f64::from(x0)) / f64::from(x1 - x0);
        }
    }
    TRAVEL_MM
}

/// Depth in mm -> (mm the keyboard calls it, press point, release point), at the nearest of the firmware's 20 levels.
pub fn actuation_level(mm: f64) -> Result<(f64, u8, u8), Error> {
    if !(0.1..=TRAVEL_MM).contains(&mm) {
        return Err(Error::Invalid(format!(
            "actuation must be between 0.1 and {} mm, not {}",
            float_repr(TRAVEL_MM),
            float_repr(mm)
        )));
    }
    let distance = |i: usize| (f64::from(LEVEL_TENTHS[i]) / 10.0 - mm).abs();
    let level = (1..LEVEL_TENTHS.len()).fold(0, |best, i| if distance(i) < distance(best) { i } else { best });
    let (press, release) = match level {
        0 => (LEVEL_THRESHOLDS[1], LEVEL_THRESHOLDS[1]),
        19 => (LEVEL_THRESHOLDS[39], LEVEL_THRESHOLDS[38]),
        _ => (LEVEL_THRESHOLDS[2 * level + 2], LEVEL_THRESHOLDS[2 * level + 1]),
    };
    Ok((f64::from(LEVEL_TENTHS[level]) / 10.0, press, release))
}

#[cfg(test)]
mod tests {
    use super::{actuation_level, curve_mm};

    #[test]
    fn curve_and_levels() {
        assert_eq!(curve_mm(0.0), 0.0);
        assert_eq!(curve_mm(128.0), 3.0);
        assert_eq!(curve_mm(255.0), 4.0);
        assert_eq!(actuation_level(1.5).unwrap(), (1.4, 34, 31));
        assert_eq!(actuation_level(0.1).unwrap(), (0.1, 5, 5));
        assert_eq!(actuation_level(4.0).unwrap(), (4.0, 215, 210));
        assert!(actuation_level(4.5).is_err());
        assert!(actuation_level(f64::NAN).is_err());
    }
}
