//! What the views show about the computer: cheap /proc and /sys reads every frame, and the slow ones (nvidia-smi,
//! loginctl, gamemoded) polled now and then, as apex-oledd reads them.

use crate::text::is_space;

/// Everything the daemon reads from outside itself, so tests can stand in for the computer.
pub trait Host {
    /// A file's text, or None when it can't be read.
    fn read(&self, path: &str) -> Option<String>;
    /// Whether a file can be opened for reading.
    fn readable(&self, path: &str) -> bool;
    /// The names in a folder.
    fn children(&self, dir: &str) -> Vec<String>;
    /// What a command printed, or None when it couldn't run or took longer than `limit` seconds.
    fn run(&self, argv: &[&str], limit: f64) -> Option<String>;
    /// The body of an answer to an HTTP GET, or None without one (no server, an error status, a timeout).
    fn get(&self, url: &str) -> Option<String>;
    /// Seconds since the epoch.
    fn now(&self) -> f64;
    /// Seconds on a clock that only goes forward.
    fn monotonic(&self) -> f64;
    fn uid(&self) -> u32;
    /// (blocks free to the user, blocks) of the filesystem holding the home folder.
    fn home_disk(&self) -> Option<(u64, u64)>;
}

/// A file stripped of surrounding whitespace.
fn read(host: &dyn Host, path: &str) -> Option<String> {
    host.read(path).map(|t| t.trim_matches(is_space).to_owned())
}

fn read_int(host: &dyn Host, path: &str) -> Option<i64> {
    read(host, path)?.parse().ok()
}

/// Paths in `dir` whose names start with `prefix` and end with `suffix`, sorted.
fn glob(host: &dyn Host, dir: &str, prefix: &str, suffix: &str) -> Vec<String> {
    let mut found: Vec<String> = host
        .children(dir)
        .into_iter()
        .filter(|n| n.starts_with(prefix) && n.ends_with(suffix) && n.len() >= prefix.len() + suffix.len())
        .map(|n| format!("{dir}/{n}"))
        .collect();
    found.sort();
    found
}

/// What the GPU's driver says about it: nvidia-smi, or amdgpu's own files.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gpu {
    pub temp: i64,
    pub watts: f64,
    pub util: i64,
    /// GiB.
    pub vram_used: f64,
    pub vram_total: f64,
}

/// The GPU to read: an NVIDIA one, or the AMD one at this /sys path.
enum Card {
    Nvidia,
    Amd(String),
}

/// The graphical session's state, from logind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub locked: bool,
    pub idle: bool,
}

/// The cheap reads, made every frame.
pub struct Sensors<'h> {
    host: &'h dyn Host,
    cpu_temp_path: Option<String>,
    rapl: Option<String>,
    last_energy: Option<(f64, i64)>,
    last_cpu: Option<(i64, i64)>,
    last_swap: Option<(f64, i64, i64)>,
    /// The slow reads, which a thread of their own refreshes.
    pub slow: &'h std::sync::Mutex<Slow>,
}

/// The slow reads: nvidia-smi costs a fifth of a second, and loginctl and gamemoded ride along with it, so they run on
/// a thread of their own and the frames use the last answers.
#[derive(Debug, Default)]
pub struct Slow {
    gpu: Option<Gpu>,
    gpu_polled: Option<f64>,
    session: Option<Session>,
    gamemode: bool,
}

/// How long nvidia-smi, loginctl and gamemoded get to answer, in seconds.
const COMMAND_LIMIT: f64 = 5.0;
/// How often the slow reads are made.
pub const SLOW_INTERVAL: f64 = 5.0;
/// How seldom nvidia-smi is asked while the card looks idle: it's a GPU client itself, and asking it every few
/// seconds would keep an idle card from ever powering down.
const GPU_IDLE_INTERVAL: f64 = 60.0;
const RAPL: &str = "/sys/class/powercap/intel-rapl:0/energy_uj";

impl<'h> Sensors<'h> {
    /// Finds the sensors, and takes a first reading of the counters so the first frame has a baseline.
    pub fn new(host: &'h dyn Host, slow: &'h std::sync::Mutex<Slow>) -> Sensors<'h> {
        let mut s =
            Sensors { host, cpu_temp_path: None, rapl: None, last_energy: None, last_cpu: None, last_swap: None, slow };
        s.resolve();
        if let Some(uj) = s.rapl.as_deref().and_then(|rapl| read_int(host, rapl)) {
            s.last_energy = Some((host.now(), uj));
        }
        s.cpu_util();
        s.swap_rate();
        s
    }

    /// The CPU package temperature input (coretemp's Package, or k10temp's Tdie/Tctl), and the RAPL counter.
    fn resolve(&mut self) {
        let h = self.host;
        for hwmon in glob(h, "/sys/class/hwmon", "hwmon", "") {
            let preferred: &[&str] = match read(h, &format!("{hwmon}/name")).as_deref() {
                Some("coretemp") => &["Package id 0"],
                Some("k10temp") => &["Tdie", "Tctl"],
                _ => continue,
            };
            let mut inputs: Vec<(Option<String>, String)> = Vec::new();
            for label in glob(h, &hwmon, "temp", "_label") {
                let name = read(h, &label);
                let input = label.replace("_label", "_input");
                match inputs.iter_mut().find(|(n, _)| *n == name) {
                    Some(entry) => entry.1 = input,
                    None => inputs.push((name, input)),
                }
            }
            for name in preferred {
                let found = inputs.iter().find(|(n, _)| n.as_deref() == Some(*name)).map(|(_, p)| p.clone());
                if let Some(path) = found.filter(|p| h.readable(p)) {
                    self.cpu_temp_path = Some(path);
                    break;
                }
            }
            if self.cpu_temp_path.is_some() {
                break;
            }
        }
        self.rapl = h.readable(RAPL).then(|| RAPL.to_owned());
    }

    /// Degrees C.
    pub fn cpu_temp(&mut self) -> Option<i64> {
        if self.cpu_temp_path.is_none() {
            self.resolve();
        }
        Some(read_int(self.host, self.cpu_temp_path.as_ref()?)?.div_euclid(1000))
    }

    /// Busy percentage across all cores since the last call, from /proc/stat; iowait counts as idle.
    pub fn cpu_util(&mut self) -> Option<f64> {
        let line = read_first_line(self.host, "/proc/stat")?;
        let values: Vec<i64> = line
            .split(is_space)
            .filter(|p| !p.is_empty())
            .skip(1)
            .take(10)
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        let (total, idle) = (values.iter().sum::<i64>(), *values.get(3)? + *values.get(4)?);
        let prev = self.last_cpu.replace((total, idle))?;
        let (dt, di) = (total - prev.0, idle - prev.1);
        if dt <= 0 {
            return None;
        }
        Some((100.0 * (dt - di) as f64 / dt as f64).clamp(0.0, 100.0))
    }

    /// Package power from the RAPL energy counter, differentiated.
    pub fn cpu_watts(&mut self) -> Option<f64> {
        let rapl = self.rapl.clone()?;
        let now = self.host.now();
        let uj = read_int(self.host, &rapl)?;
        let prev = self.last_energy.replace((now, uj))?;
        let (dt, duj) = (now - prev.0, uj - prev.1);
        if dt <= 0.0 || duj < 0 {
            return None; // the counter wrapped
        }
        Some(duj as f64 / dt / 1e6)
    }

    /// (used, total) GiB, used being MemTotal - MemAvailable.
    pub fn mem(&self) -> Option<(f64, f64)> {
        let fields = meminfo(self.host, &["MemTotal", "MemAvailable"])?;
        let (total, available) = (fields[0]?, fields[1]?);
        Some(((total - available) as f64 / 1_048_576.0, total as f64 / 1_048_576.0))
    }

    /// (used, total) GiB of swap, or None with none set up.
    pub fn swap(&self) -> Option<(f64, f64)> {
        let fields = meminfo(self.host, &["SwapTotal", "SwapFree"])?;
        let total = fields[0].filter(|t| *t != 0)?;
        let free = fields[1]?;
        Some(((total - free) as f64 / 1_048_576.0, total as f64 / 1_048_576.0))
    }

    /// (in, out) MiB/s of paging since the last call, from /proc/vmstat.
    pub fn swap_rate(&mut self) -> Option<(f64, f64)> {
        let text = self.host.read("/proc/vmstat")?;
        let (mut pages_in, mut pages_out) = (None, None);
        for line in text.lines() {
            let value = || line.split(is_space).filter(|p| !p.is_empty()).nth(1).and_then(|v| v.parse::<i64>().ok());
            if line.starts_with("pswpin ") {
                pages_in = Some(value()?);
            } else if line.starts_with("pswpout ") {
                pages_out = Some(value()?);
            }
        }
        let (pages_in, pages_out) = (pages_in?, pages_out?);
        let now = self.host.now();
        let prev = self.last_swap.replace((now, pages_in, pages_out))?;
        let dt = now - prev.0;
        if dt <= 0.0 {
            return None;
        }
        let rate = |pages: i64| (pages.max(0) * 4) as f64 / 1024.0 / dt;
        Some((rate(pages_in - prev.1), rate(pages_out - prev.2)))
    }

    pub fn gpu(&self) -> Option<Gpu> {
        self.slow.lock().expect("the slow reads").gpu
    }

    pub fn session(&self) -> Option<Session> {
        self.slow.lock().expect("the slow reads").session
    }

    /// Whether gamemoded says a game asked for it.
    pub fn gamemode(&self) -> bool {
        self.slow.lock().expect("the slow reads").gamemode
    }

    pub fn home_disk(&self) -> Option<(u64, u64)> {
        self.host.home_disk()
    }
}

impl Slow {
    /// Whether the NVIDIA card is powered up; reading this doesn't wake it.
    pub fn gpu_awake(host: &dyn Host) -> bool {
        let h = host;
        for device in glob(h, "/sys/bus/pci/devices", "", "") {
            let class = read(h, &format!("{device}/class")).unwrap_or_default();
            let display = class.get(..6).is_some_and(|c| c == "0x0300" || c == "0x0302");
            if read(h, &format!("{device}/vendor")).as_deref() == Some("0x10de") && display {
                return read(h, &format!("{device}/power/runtime_status")).as_deref() == Some("active");
            }
        }
        false
    }

    /// An AMD card that isn't runtime-suspended, which reading its files would wake. An integrated one, or one
    /// whose power isn't managed, has no such state to check.
    fn amd_awake(host: &dyn Host) -> Option<String> {
        glob(host, "/sys/bus/pci/devices", "", "").into_iter().find(|device| {
            let class = read(host, &format!("{device}/class")).unwrap_or_default();
            let display = class.get(..6).is_some_and(|c| c == "0x0300" || c == "0x0302" || c == "0x0380");
            let status = read(host, &format!("{device}/power/runtime_status"));
            read(host, &format!("{device}/vendor")).as_deref() == Some("0x1002")
                && display
                && matches!(status.as_deref(), None | Some("active" | "unsupported"))
        })
    }

    /// Reads the card that's awake: an NVIDIA one through nvidia-smi, else an AMD one through amdgpu's files. While
    /// it looks idle, only once a minute: asking keeps a card from powering down.
    pub fn poll_gpu(&mut self, host: &dyn Host) {
        let card = if Slow::gpu_awake(host) {
            Card::Nvidia
        } else if let Some(device) = Slow::amd_awake(host) {
            Card::Amd(device)
        } else {
            (self.gpu, self.gpu_polled) = (None, None);
            return;
        };
        let now = host.monotonic();
        let busy = self.gpu.is_some_and(|g| g.util > 0) || self.gamemode;
        if self.gpu_polled.is_some_and(|polled| !busy && now - polled < GPU_IDLE_INTERVAL) {
            return;
        }
        self.gpu_polled = Some(now);
        self.gpu = match card {
            Card::Amd(device) => amd_gpu(host, &device),
            Card::Nvidia => {
                let query = "--query-gpu=temperature.gpu,power.draw,utilization.gpu,memory.used,memory.total";
                host.run(&["nvidia-smi", query, "--format=csv,noheader,nounits"], COMMAND_LIMIT)
                    .and_then(|out| parse_gpu(&out))
            }
        };
    }

    /// LockedHint and IdleHint for the graphical session.
    pub fn poll_session(&mut self, host: &dyn Host) {
        let h = host;
        let uid = h.uid().to_string();
        let mut id = h
            .run(&["loginctl", "show-user", &uid, "-p", "Display", "--value"], COMMAND_LIMIT)
            .map(|o| o.trim_matches(is_space).to_owned());
        if id.is_none() {
            self.session = None;
            return;
        }
        if id.as_deref() == Some("") {
            // no display session recorded: the first one with a seat is the graphical one
            let Some(sessions) = h.run(&["loginctl", "list-sessions", "--no-legend"], COMMAND_LIMIT) else {
                self.session = None;
                return;
            };
            id = sessions.lines().find_map(|line| {
                let parts: Vec<&str> = line.split(is_space).filter(|p| !p.is_empty()).collect();
                (parts.len() >= 4 && parts[3].starts_with("seat")).then(|| parts[0].to_owned())
            });
        }
        let Some(id) = id.filter(|i| !i.is_empty()) else {
            self.session = None;
            return;
        };
        self.session =
            h.run(&["loginctl", "show-session", &id, "-p", "LockedHint", "-p", "IdleHint"], COMMAND_LIMIT).map(|out| {
                let hint = |key: &str| {
                    out.trim_matches(is_space)
                        .lines()
                        .filter_map(|l| l.split_once('='))
                        .rfind(|(k, _)| *k == key)
                        .map(|(_, v)| v)
                        == Some("yes")
                };
                Session { locked: hint("LockedHint"), idle: hint("IdleHint") }
            });
    }

    pub fn poll_gamemode(&mut self, host: &dyn Host) {
        self.gamemode = host.run(&["gamemoded", "-s"], COMMAND_LIMIT).is_some_and(|out| out.contains("is active"));
    }

    /// All three, as the thread makes them every few seconds.
    pub fn poll(&mut self, host: &dyn Host) {
        self.poll_gpu(host);
        self.poll_session(host);
        self.poll_gamemode(host);
    }

    pub fn gpu(&self) -> Option<Gpu> {
        self.gpu
    }

    pub fn session(&self) -> Option<Session> {
        self.session
    }

    pub fn gamemode(&self) -> bool {
        self.gamemode
    }
}

fn read_first_line(host: &dyn Host, path: &str) -> Option<String> {
    host.read(path).map(|t| t.lines().next().unwrap_or_default().to_owned())
}

/// The kB values of /proc/meminfo keys, reading until the last one asked for.
fn meminfo(host: &dyn Host, keys: &[&str; 2]) -> Option<[Option<i64>; 2]> {
    let text = host.read("/proc/meminfo")?;
    let mut found = [None, None];
    for line in text.lines() {
        let (key, rest) = line.split_once(':').unwrap_or((line, ""));
        let Some(i) = keys.iter().position(|k| *k == key) else { continue };
        found[i] = Some(rest.split(is_space).find(|p| !p.is_empty())?.parse().ok()?);
        if i == 1 {
            break;
        }
    }
    Some(found)
}

/// amdgpu's figures for the card at `device`: how busy it is, VRAM in bytes, and its hwmon's temperature (m°C) and
/// power (µW). None when any of them is missing.
fn amd_gpu(host: &dyn Host, device: &str) -> Option<Gpu> {
    let hwmon = glob(host, &format!("{device}/hwmon"), "hwmon", "").into_iter().next()?;
    let figure = |path: &str| read_int(host, path);
    let power = figure(&format!("{hwmon}/power1_average")).or_else(|| figure(&format!("{hwmon}/power1_input")))?;
    let gib = |bytes: i64| bytes as f64 / f64::from(1u32 << 30);
    Some(Gpu {
        temp: figure(&format!("{hwmon}/temp1_input"))? / 1000,
        watts: power as f64 / 1e6,
        util: figure(&format!("{device}/gpu_busy_percent"))?,
        vram_used: gib(figure(&format!("{device}/mem_info_vram_used"))?),
        vram_total: gib(figure(&format!("{device}/mem_info_vram_total"))?),
    })
}

/// nvidia-smi's csv: temperature, watts, utilization, memory used and total in MiB.
fn parse_gpu(out: &str) -> Option<Gpu> {
    let fields: Vec<&str> = out.trim_matches(is_space).split(',').take(5).map(|f| f.trim_matches(is_space)).collect();
    let [temp, watts, util, used, total] = fields[..] else { return None };
    let float = |s: &str| crate::text::py_float(s);
    Some(Gpu {
        temp: float(temp).filter(|f| f.is_finite())?.trunc() as i64,
        watts: float(watts)?,
        util: float(util).filter(|f| f.is_finite())?.trunc() as i64,
        vram_used: float(used)? / 1024.0,
        vram_total: float(total)? / 1024.0,
    })
}
