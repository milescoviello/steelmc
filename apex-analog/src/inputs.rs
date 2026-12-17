//! What some commands reach outside the keyboard: what's playing, system load, a game's car data, the focused window,
//! key events, virtual devices, MIDI and commands. One trait, so tests can stand in for each of them.

use crate::Error;
use crate::holder::{KeyGrab, Process, Recorded};
use crate::mapping::MacroEvent;
use crate::midi::MidiOut;
use crate::profile::KeySource;
use crate::vdev::{SharedKeys, VirtualDevice};
use std::collections::BTreeSet;
use std::io::Read;
use std::net::UdpSocket;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use steelmc_hid::uinput::Capabilities;

/// How loud each of 14 frequency bands is, 0 to 1.
pub trait Audio {
    fn levels(&self) -> [f64; 14];
}

/// Readings that each run 0 to 1. One this machine doesn't have reads 0.
pub trait Stats {
    fn read(&mut self, name: &str) -> f64;
}

/// Car data from a game: (gear, rpm, shift light). Gear 0 is reverse, 1 neutral, 2 first.
pub trait CarData {
    /// Every packet since the last call, oldest first.
    fn packets(&mut self) -> Vec<(u8, f32, bool)>;
}

pub trait Inputs {
    fn audio(&mut self) -> Box<dyn Audio>;
    fn stats(&mut self) -> Box<dyn Stats>;
    fn car_data(&mut self, port: u16) -> Result<Box<dyn CarData>, String>;
    /// The focused window's title.
    fn window_title(&mut self) -> Result<String, String>;
    fn key_events(&mut self) -> Option<Box<dyn KeySource>>;
    /// A virtual input device with this name, (bus, vendor, product, version) and capabilities.
    fn device(
        &mut self,
        name: &str,
        ids: (u16, u16, u16, u16),
        caps: &Capabilities,
    ) -> Result<Box<dyn VirtualDevice>, Error>;
    /// A way to keep these keys from typing, with the pause key that lets them type again; why not, if there's none.
    fn key_grab(&mut self, blocked: &BTreeSet<u16>, pause_code: Option<u16>) -> Result<Box<dyn KeyGrab>, String>;
    /// A virtual MIDI port with this name.
    fn midi(&mut self, name: &str) -> Result<Box<dyn MidiOut>, Error>;
    /// Starts a shell command, if it can.
    fn run(&mut self, command: &str) -> Option<Box<dyn Process>>;
    /// Plays a macro on this keyboard beside the key loop.
    fn play(&mut self, keys: SharedKeys, events: Vec<MacroEvent>) -> Box<dyn Process>;
    /// Listens to the keyboard until Pause: each key down or up, and the milliseconds since the one before. `None` if
    /// asked to stop first.
    fn record_macro(&mut self, stopped: &mut dyn FnMut() -> bool) -> Result<Option<Vec<Recorded>>, Error>;
}

/// The real computer.
pub struct System;

impl Inputs for System {
    fn audio(&mut self) -> Box<dyn Audio> {
        Box::new(AudioMeter::start())
    }

    fn stats(&mut self) -> Box<dyn Stats> {
        Box::new(SystemStats::default())
    }

    fn car_data(&mut self, port: u16) -> Result<Box<dyn CarData>, String> {
        let socket =
            UdpSocket::bind(("127.0.0.1", port)).map_err(|e| format!("Can't listen on UDP port {port}: {e}"))?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Box::new(OutGauge { socket }))
    }

    fn window_title(&mut self) -> Result<String, String> {
        let desktop = crate::window::desktop(|name| std::env::var(name).ok())?;
        let (program, args) = crate::window::command(desktop);
        // kdotool usually comes from cargo install, which leaves it in ~/.cargo/bin
        let tool = which(program).unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cargo/bin").join(program)
        });
        let out =
            Command::new(tool).args(args).stderr(Stdio::null()).output().map_err(|e| format!("{program}: {e}"))?;
        Ok(crate::window::title(desktop, &String::from_utf8_lossy(&out.stdout)))
    }

    fn key_events(&mut self) -> Option<Box<dyn KeySource>> {
        Some(Box::new(crate::keyevents::KeyEvents::default()))
    }

    fn device(
        &mut self,
        name: &str,
        ids: (u16, u16, u16, u16),
        caps: &Capabilities,
    ) -> Result<Box<dyn VirtualDevice>, Error> {
        crate::vdev::uinput_device(name, ids, caps)
    }

    fn key_grab(&mut self, blocked: &BTreeSet<u16>, pause_code: Option<u16>) -> Result<Box<dyn KeyGrab>, String> {
        crate::holder::Swallow::open(blocked, pause_code).map(|s| Box::new(s) as Box<dyn KeyGrab>)
    }

    fn midi(&mut self, name: &str) -> Result<Box<dyn MidiOut>, Error> {
        crate::midi::AlsaMidi::open(name).map(|m| Box::new(m) as Box<dyn MidiOut>)
    }

    fn run(&mut self, command: &str) -> Option<Box<dyn Process>> {
        crate::holder::Command::start(command).map(|c| Box::new(c) as Box<dyn Process>)
    }

    fn play(&mut self, keys: SharedKeys, events: Vec<MacroEvent>) -> Box<dyn Process> {
        Box::new(crate::holder::Playing::start(keys, events))
    }

    fn record_macro(&mut self, stopped: &mut dyn FnMut() -> bool) -> Result<Option<Vec<Recorded>>, Error> {
        crate::holder::record_macro(crate::holder::open_key_devices().map_err(Error::AccessDenied)?, stopped)
    }
}

fn which(name: &str) -> Option<std::path::PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// How loud each log-spaced frequency band is, 0 to about 0.5, from one Goertzel filter per band.
pub fn audio_bands(samples: &[f64], rate: f64, bands: usize) -> Vec<f64> {
    let (low, high): (f64, f64) = (60.0, 4500.0);
    if samples.is_empty() {
        return vec![0.0; bands];
    }
    (0..bands)
        .map(|band| {
            let frequency = low * (high / low).powf(band as f64 / (bands - 1) as f64);
            let coefficient = 2.0 * (2.0 * std::f64::consts::PI * frequency / rate).cos();
            let (mut previous, mut before) = (0.0, 0.0);
            for &sample in samples {
                (previous, before) = (sample + coefficient * previous - before, previous);
            }
            let power = (previous * previous + before * before - coefficient * previous * before).max(0.0);
            power.sqrt() / samples.len() as f64
        })
        .collect()
}

/// Listens to whatever this computer is playing, through the default output's monitor. Nothing is recorded or kept.
pub struct AudioMeter {
    levels: Arc<Mutex<[f64; 14]>>,
    process: Option<Child>,
}

impl AudioMeter {
    const RATE: u32 = 11025;
    const WINDOW: usize = 256;

    fn start() -> AudioMeter {
        let levels = Arc::new(Mutex::new([0.0; 14]));
        let process = Command::new("parec")
            .args([
                "--device=@DEFAULT_MONITOR@",
                &format!("--rate={}", Self::RATE),
                "--channels=1",
                "--format=s16le",
                "--latency-msec=30",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut process) = process else {
            eprintln!("The music effect needs parec (pulseaudio-utils or pipewire-pulse).");
            return AudioMeter { levels, process: None };
        };
        let mut out = process.stdout.take().expect("piped");
        let shared = Arc::clone(&levels);
        std::thread::spawn(move || {
            let mut peak = 0.02_f64;
            let mut buf = vec![0u8; Self::WINDOW * 2];
            while out.read_exact(&mut buf).is_ok() {
                let samples: Vec<f64> =
                    buf.chunks_exact(2).map(|s| f64::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0).collect();
                let bands = audio_bands(&samples, f64::from(Self::RATE), 14);
                peak = (peak * 0.997).max(bands.iter().copied().fold(0.0, f64::max)).max(0.02);
                let Ok(mut levels) = shared.lock() else { return };
                for (level, band) in levels.iter_mut().zip(&bands) {
                    let fresh = if *band > 0.0015 { (band / peak).sqrt() } else { 0.0 };
                    *level = fresh.max(*level - 0.06);
                }
            }
        });
        AudioMeter { levels, process: Some(process) }
    }
}

impl Audio for AudioMeter {
    fn levels(&self) -> [f64; 14] {
        self.levels.lock().map_or([0.0; 14], |l| *l)
    }
}

impl Drop for AudioMeter {
    fn drop(&mut self) {
        if let Some(process) = self.process.as_mut() {
            let _ = process.kill();
            let _ = process.wait();
        }
    }
}

fn read_number(path: &str) -> Option<f64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

#[derive(Default)]
struct SystemStats {
    cpu_last: Option<(u64, u64)>,
}

impl SystemStats {
    fn cpu(&mut self) -> f64 {
        let Ok(text) = std::fs::read_to_string("/proc/stat") else { return 0.0 };
        let fields: Vec<u64> =
            text.lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|f| f.parse().ok()).collect();
        if fields.len() < 5 {
            return 0.0;
        }
        let (idle, total) = (fields[3] + fields[4], fields.iter().sum::<u64>());
        let last = self.cpu_last.replace((idle, total));
        match last {
            Some((last_idle, last_total)) if total != last_total => {
                1.0 - (idle - last_idle) as f64 / (total - last_total) as f64
            }
            _ => 0.0,
        }
    }

    fn ram() -> f64 {
        let Ok(text) = std::fs::read_to_string("/proc/meminfo") else { return 0.0 };
        let value = |name: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
                .and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok())
        };
        match (value("MemAvailable"), value("MemTotal")) {
            (Some(available), Some(total)) if total > 0.0 => 1.0 - available / total,
            _ => 0.0,
        }
    }

    fn temp() -> f64 {
        let scale = |millis: f64| ((millis / 1000.0 - 30.0) / 70.0).clamp(0.0, 1.0);
        let mut folders: Vec<_> = std::fs::read_dir("/sys/class/hwmon")
            .map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect())
            .unwrap_or_default();
        folders.sort();
        for folder in folders {
            let name = std::fs::read_to_string(folder.join("name")).unwrap_or_default();
            if ["coretemp", "k10temp", "zenpower"].contains(&name.trim()) {
                if let Some(value) = read_number(&folder.join("temp1_input").to_string_lossy()).filter(|v| *v != 0.0) {
                    return scale(value);
                }
            }
        }
        read_number("/sys/class/thermal/thermal_zone0/temp").filter(|v| *v != 0.0).map_or(0.0, scale)
    }

    fn battery() -> f64 {
        let mut folders: Vec<_> = std::fs::read_dir("/sys/class/power_supply")
            .map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect())
            .unwrap_or_default();
        folders.sort();
        folders
            .iter()
            .filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("BAT")))
            .find_map(|f| read_number(&f.join("capacity").to_string_lossy()))
            .map_or(0.0, |v| v / 100.0)
    }

    fn gpu() -> f64 {
        Command::new("nvidia-smi")
            .args(["--query-gpu=utilization.gpu", "--format=csv,noheader,nounits"])
            .stderr(Stdio::null())
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next()?.parse::<f64>().ok())
            .map_or(0.0, |v| v / 100.0)
    }
}

impl Stats for SystemStats {
    fn read(&mut self, name: &str) -> f64 {
        match name {
            "cpu" => self.cpu(),
            "ram" => Self::ram(),
            "temp" => Self::temp(),
            "battery" => Self::battery(),
            "gpu" => Self::gpu(),
            _ => 0.0,
        }
    }
}

/// BeamNG's car data in the OutGauge format: (gear, rpm, shift light on), or `None` for anything shorter.
pub fn parse_outgauge(data: &[u8]) -> Option<(u8, f32, bool)> {
    if data.len() < 92 {
        return None;
    }
    let rpm = f32::from_le_bytes(data[16..20].try_into().ok()?);
    let show_lights = u32::from_le_bytes(data[44..48].try_into().ok()?);
    Some((data[10], rpm, show_lights & 1 == 1))
}

struct OutGauge {
    socket: UdpSocket,
}

impl CarData for OutGauge {
    fn packets(&mut self) -> Vec<(u8, f32, bool)> {
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        while let Ok(n) = self.socket.recv(&mut buf) {
            if let Some(packet) = parse_outgauge(&buf[..n]) {
                out.push(packet);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::parse_outgauge;

    #[test]
    fn outgauge_like_python() {
        // OUTGAUGE.pack(1, b"car\0", 0, 3, 0, 20.0, 6543.5, 0, 90, 0.5, 3, 100, 0, 1, 0, 0, 0, b"", b"") from the Python version
        let packet = steelmc_hid::unhex(concat!(
            "0100000063617200000003000000a041007ccc45000000000000b4420000003f000040400000c842000000000100",
            "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
        ))
        .unwrap();
        assert_eq!(packet.len(), 92);
        assert_eq!(parse_outgauge(&packet), Some((3, 6543.5, true)));
        assert_eq!(parse_outgauge(&packet[..91]), None);
    }
}
