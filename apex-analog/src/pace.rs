//! Off unless chosen (`apex-analog idle-rate on`): the first press after a pause is seen up to a slow period late,
//! which shows in its speed and timing in the typing profile.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const IDLE_HZ: f64 = 10.0;
pub const QUIET_FOR: Duration = Duration::from_secs(2);
/// Measured on an Apex Pro Gen 3 with no key touched: some sensors wander up to 12 counts within a minute. 24 counts
/// is still under 0.13 mm on the shortest calibrated range, below the 0.2 mm where a key counts as touched.
const NOISE: u16 = 24;
const CHANNELS: usize = 14;

#[derive(Debug, Default)]
pub struct Pace {
    still: Option<(Instant, BTreeMap<u8, Vec<u16>>)>,
}

impl Pace {
    pub fn next(&mut self, banks: &BTreeMap<u8, Vec<u8>>, now: Instant, hz: f64, on: bool) -> f64 {
        if !on {
            self.still = None;
            return hz;
        }
        let values = filtered(banks);
        let started = match &self.still {
            Some((since, reference)) if !moved(reference, &values) => *since,
            _ => {
                self.still = Some((now, values));
                now
            }
        };
        if now.duration_since(started) >= QUIET_FOR { hz.min(IDLE_HZ) } else { hz }
    }
}

/// The 14 filtered counts come after the 14 raw ones.
fn filtered(banks: &BTreeMap<u8, Vec<u8>>) -> BTreeMap<u8, Vec<u16>> {
    let values = |reply: &Vec<u8>| -> Vec<u16> {
        (0..CHANNELS)
            .filter_map(|i| reply.get(28 + 2 * i..30 + 2 * i).map(|v| u16::from_le_bytes([v[0], v[1]])))
            .collect()
    };
    banks.iter().map(|(bank, reply)| (*bank, values(reply))).collect()
}

fn moved(before: &BTreeMap<u8, Vec<u16>>, now: &BTreeMap<u8, Vec<u16>>) -> bool {
    before.len() != now.len()
        || before.iter().any(|(bank, was)| {
            now.get(bank)
                .is_none_or(|is| is.len() != was.len() || was.iter().zip(is).any(|(a, b)| a.abs_diff(*b) > NOISE))
        })
}

#[cfg(test)]
mod tests {
    use super::{IDLE_HZ, Pace, QUIET_FOR};
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    fn frame(value: u16) -> BTreeMap<u8, Vec<u8>> {
        let mut reply = vec![0u8; 56];
        for i in 0..14 {
            reply[28 + 2 * i..30 + 2 * i].copy_from_slice(&value.to_le_bytes());
        }
        BTreeMap::from([(1, reply)])
    }

    #[test]
    fn at_rest_it_slows_down_and_a_press_brings_it_back() {
        let mut pace = Pace::default();
        let start = Instant::now();
        let at = |s: f64| start + Duration::from_secs_f64(s);
        assert_eq!(pace.next(&frame(3000), at(0.0), 60.0, true), 60.0);
        assert_eq!(
            pace.next(&frame(3003), at(1.0), 60.0, true),
            60.0,
            "noise isn't a press, but not quiet long enough"
        );
        assert_eq!(pace.next(&frame(2998), at(QUIET_FOR.as_secs_f64()), 60.0, true), IDLE_HZ);
        assert_eq!(pace.next(&frame(2500), at(3.0), 60.0, true), 60.0, "a key moved");
        assert_eq!(pace.next(&frame(2500), at(4.0), 60.0, true), 60.0, "quiet again, but only for a second");
        assert_eq!(pace.next(&frame(2500), at(5.1), 60.0, true), IDLE_HZ);
    }

    #[test]
    fn sensors_wandering_at_rest_keep_it_slow() {
        let mut pace = Pace::default();
        let start = Instant::now();
        let at = |s: f64| start + Duration::from_secs_f64(s);
        pace.next(&frame(3000), at(0.0), 60.0, true);
        assert_eq!(pace.next(&frame(3000), at(QUIET_FOR.as_secs_f64()), 60.0, true), IDLE_HZ);
        for (s, value) in [(2.5, 3012), (3.0, 2988), (3.5, 3009), (4.0, 2991)] {
            assert_eq!(pace.next(&frame(value), at(s), 60.0, true), IDLE_HZ, "{value} is noise, not a press");
        }
        assert_eq!(pace.next(&frame(3040), at(4.5), 60.0, true), 60.0, "a touch");
    }

    #[test]
    fn off_it_always_reads_at_the_rate_asked_for() {
        let mut pace = Pace::default();
        let start = Instant::now();
        for s in [0.0, 5.0, 10.0] {
            assert_eq!(pace.next(&frame(3000), start + Duration::from_secs_f64(s), 60.0, false), 60.0);
        }
    }

    #[test]
    fn a_slow_program_is_not_sped_up() {
        let mut pace = Pace::default();
        let start = Instant::now();
        pace.next(&frame(3000), start, 5.0, true);
        assert_eq!(pace.next(&frame(3000), start + Duration::from_secs(3), 5.0, true), 5.0);
    }
}
