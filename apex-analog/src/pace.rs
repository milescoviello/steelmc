//! Reading less often while every key is at rest. After a quiet spell the daemon drops to a slow rate, and the first
//! frame where a sensor moves brings it straight back. It's off unless chosen (`apex-analog idle-rate on`): the
//! first press after a pause is then seen up to a slow period late, which shows in its speed and timing in the
//! typing profile.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Reads a second while every key is at rest.
pub const IDLE_HZ: f64 = 10.0;
/// How long every key stays at rest before the reads slow down.
pub const QUIET_FOR: Duration = Duration::from_secs(2);
/// How far a sensor's filtered value may wander at rest: its noise is a count or two, a press moves it by hundreds.
const NOISE: u16 = 6;
/// The channels in a sensor bank's reply.
const CHANNELS: usize = 14;

#[derive(Debug, Default)]
pub struct Pace {
    /// When the quiet spell started, and the sensors then.
    still: Option<(Instant, BTreeMap<u8, Vec<u16>>)>,
}

impl Pace {
    /// The rate to read the next frame at: `hz`, the fastest any program asks for, or the slow rate once every key
    /// has been at rest for a while, when `on`.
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

/// Each bank's filtered values: 14 little-endian counts after the 14 raw ones.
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

    /// A bank with every filtered value at `value`.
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
