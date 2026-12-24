use crate::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const EVENT_SIZE: usize = 24;
const EV_SYN: u16 = 0;
const EV_REL: u16 = 2;
const SYN_REPORT: u16 = 0;
const REL_X_AND_Y: u64 = 0b11;
const O_NONBLOCK: i32 = 0o4000;
/// The kernel keeps 64 events for a reader, about 20 ms of movement at 1000 Hz.
const READ_EVERY: Duration = Duration::from_millis(2);
const FEWEST_REPORTS: usize = 50;
pub const LONG_ENOUGH: Duration = Duration::from_secs(4);

fn read_hex(path: &Path) -> Option<u64> {
    let text = fs::read_to_string(path).ok()?;
    u64::from_str_radix(text.split_whitespace().last()?, 16).ok()
}

fn movement_nodes(sysfs: &Path, pid: &str) -> Vec<String> {
    let mut nodes: Vec<String> = fs::read_dir(sysfs)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("event"))
        .filter(|name| {
            let device = sysfs.join(name).join("device");
            read_hex(&device.join("id/vendor")) == Some(0x1038)
                && read_hex(&device.join("id/product")) == u64::from_str_radix(pid, 16).ok()
                && read_hex(&device.join("capabilities/rel")).is_some_and(|bits| bits & REL_X_AND_Y == REL_X_AND_Y)
        })
        .collect();
    nodes.sort();
    nodes
}

#[derive(Default)]
struct Movements {
    micros: Vec<u64>,
    moved: bool,
}

impl Movements {
    fn take(&mut self, data: &[u8]) {
        for event in data.chunks_exact(EVENT_SIZE) {
            let long = |at: usize| u64::from_ne_bytes(event[at..at + 8].try_into().expect("eight bytes"));
            let short = |at: usize| u16::from_ne_bytes([event[at], event[at + 1]]);
            match (short(16), short(18)) {
                (EV_REL, 0 | 1) => self.moved = true,
                (EV_SYN, SYN_REPORT) if std::mem::take(&mut self.moved) => {
                    self.micros.push(long(0) * 1_000_000 + long(8));
                }
                _ => {}
            }
        }
    }
}

/// A mouse skips a report when it hasn't moved, so only the shorter gaps show its rate.
fn hertz(micros: &[u64]) -> Option<u32> {
    let mut gaps: Vec<u64> = micros.windows(2).map(|t| t[1].saturating_sub(t[0])).filter(|gap| *gap > 0).collect();
    if gaps.len() < FEWEST_REPORTS {
        return None;
    }
    gaps.sort_unstable();
    u32::try_from(1_000_000 / gaps[gaps.len() / 4]).ok()
}

pub fn nearest(measured: u32, rates: &[u32]) -> Option<u32> {
    let ratio = |rate: u32| (f64::from(measured) / f64::from(rate)).ln().abs();
    rates.iter().copied().min_by(|a, b| ratio(*a).total_cmp(&ratio(*b)))
}

fn watch(mut node: File, duration: Duration) -> io::Result<Movements> {
    let (mut movements, mut buffer) = (Movements::default(), [0; EVENT_SIZE * 64]);
    let end = Instant::now() + duration;
    while Instant::now() < end {
        match node.read(&mut buffer) {
            Ok(n) => movements.take(&buffer[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(READ_EVERY),
            Err(e) => return Err(e),
        }
    }
    Ok(movements)
}

fn cannot_open(path: &Path, error: &io::Error) -> String {
    let path = path.display();
    if error.kind() == io::ErrorKind::PermissionDenied {
        format!(
            "This account can't read the mouse's movement. To allow it until the mouse is unplugged, run this in a \
             terminal, then measure again: sudo setfacl -m u:$USER:r {path}"
        )
    } else {
        format!("Can't open {path}: {error}")
    }
}

pub fn measure(pid: &str, duration: Duration) -> Result<u32, Error> {
    let nodes = movement_nodes(Path::new("/sys/class/input"), pid);
    let name = nodes.first().ok_or_else(|| Error::Message("Linux shows no movement from this mouse.".to_owned()))?;
    let path = PathBuf::from("/dev/input").join(name);
    let node = OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open(&path);
    let node = node.map_err(|e| Error::Message(cannot_open(&path, &e)))?;
    let movements = watch(node, duration).map_err(|e| Error::Lost(format!("Lost the mouse: {e}")))?;
    hertz(&movements.micros).ok_or_else(|| Error::Message("It didn't move enough to tell.".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{EV_REL, EV_SYN, FEWEST_REPORTS, Movements, cannot_open, hertz, movement_nodes, nearest};
    use std::io::{Error, ErrorKind};
    use std::path::Path;

    fn event(micros: u64, kind: u16, code: u16) -> Vec<u8> {
        let time = [(micros / 1_000_000).to_ne_bytes(), (micros % 1_000_000).to_ne_bytes()].concat();
        [time, kind.to_ne_bytes().to_vec(), code.to_ne_bytes().to_vec(), 1i32.to_ne_bytes().to_vec()].concat()
    }

    fn moving(times: impl Iterator<Item = u64>) -> Movements {
        let mut movements = Movements::default();
        for t in times {
            movements.take(&[event(t, EV_REL, 0), event(t, EV_SYN, 0)].concat());
        }
        movements
    }

    #[test]
    fn a_rate_shows_through_jitter_and_skipped_reports() {
        for (period, rate) in [(1000, 1000), (2000, 500), (4000, 250), (8000, 125)] {
            let uneven = (0..400u64).filter(|i| i % 7 != 3).map(|i| 999_000_000 + i * period + (i * 37 % 90));
            let measured = hertz(&moving(uneven).micros).unwrap();
            assert_eq!(nearest(measured, &[125, 250, 500, 1000]), Some(rate), "measured {measured}");
        }
    }

    #[test]
    fn too_little_movement_gives_no_rate() {
        assert_eq!(hertz(&moving((0..FEWEST_REPORTS as u64).map(|i| i * 1000)).micros), None);
        assert_eq!(hertz(&[]), None);
    }

    #[test]
    fn clicks_and_the_wheel_are_not_movement() {
        let mut movements = Movements::default();
        movements.take(&[event(5, 1, 272), event(5, EV_SYN, 0), event(9, EV_REL, 8), event(9, EV_SYN, 0)].concat());
        assert_eq!(movements.micros, [0; 0]);
    }

    #[test]
    fn a_node_this_account_cannot_read_gives_the_command_that_allows_it() {
        let said = |kind| cannot_open(Path::new("/dev/input/event7"), &Error::from(kind));
        assert!(said(ErrorKind::PermissionDenied).ends_with("sudo setfacl -m u:$USER:r /dev/input/event7"));
        assert!(said(ErrorKind::NotFound).starts_with("Can't open /dev/input/event7"));
    }

    #[test]
    fn the_node_is_the_mouses_own_that_moves() {
        let sysfs = std::env::temp_dir().join(format!("steelmc-polling-{}", std::process::id()));
        let made =
            [("event3", "1038", "1858", "1943"), ("event4", "1038", "1858", "0"), ("event5", "046d", "1858", "3")];
        for (name, vendor, product, rel) in made {
            let device = sysfs.join(name).join("device");
            std::fs::create_dir_all(device.join("id")).unwrap();
            std::fs::create_dir_all(device.join("capabilities")).unwrap();
            for (file, text) in [("id/vendor", vendor), ("id/product", product), ("capabilities/rel", rel)] {
                std::fs::write(device.join(file), format!("{text}\n")).unwrap();
            }
        }
        assert_eq!(movement_nodes(&sysfs, "1858"), ["event3"]);
        assert_eq!(movement_nodes(&sysfs, "1824"), [""; 0]);
        std::fs::remove_dir_all(&sysfs).unwrap();
    }
}
