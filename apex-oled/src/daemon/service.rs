//! The `apex-oledd` program: the real computer behind the sensors, the socket other programs talk to, and the loop,
//! with the slow sensor reads on a thread of their own.

use super::config;
use super::draw::compose;
use super::layout::Fonts;
use super::run::{Absence, Daemon, Kind, Panel, Wait, actives, sources};
use super::sensors::{Host, SLOW_INTERVAL, Sensors, Slow};
use super::state::{Frame, State, Tools, handle, packed};
use crate::client::socket_path;
use crate::panel::{HEIGHT, WIDTH, unpack};
use crate::process::run;
use crate::text::{Canvas, FONT_DIRS};
use clap::Parser;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use steelmc_common::Json;
use steelmc_hid::freetype::Text;
use steelmc_hid::{Hidraw, SYSFS_HIDRAW};

/// This computer, as the sensors read it.
pub struct RealHost {
    started: Instant,
}

impl Default for RealHost {
    fn default() -> RealHost {
        RealHost { started: Instant::now() }
    }
}

impl Host for RealHost {
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }
    fn readable(&self, path: &str) -> bool {
        std::fs::File::open(path).is_ok()
    }
    fn children(&self, dir: &str) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|entries| entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect())
            .unwrap_or_default()
    }
    fn run(&self, argv: &[&str]) -> Option<String> {
        run(argv, Duration::from_secs(5))
    }
    fn now(&self) -> f64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
    }
    fn monotonic(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }
    fn uid(&self) -> u32 {
        std::fs::metadata("/proc/self").map_or(0, |m| m.uid())
    }
    fn home_disk(&self) -> Option<(u64, u64)> {
        let home = std::env::var_os("HOME")?;
        let stat = rustix::fs::statvfs(Path::new(&home)).ok()?;
        Some((stat.f_bavail, stat.f_blocks))
    }
}

/// The socket other programs send commands to, one JSON object a connection. It's also the single-instance lock:
/// when something already answers on it, another daemon owns the panel.
pub struct Server {
    listener: UnixListener,
    path: PathBuf,
}

/// A daemon is already running.
pub struct AlreadyRunning;

impl Server {
    pub fn bind(path: &Path) -> Result<Server, AlreadyRunning> {
        let listener = match UnixListener::bind(path) {
            Ok(listener) => listener,
            Err(_) if UnixStream::connect(path).is_ok() => return Err(AlreadyRunning),
            Err(_) => {
                // a socket left behind by a crash
                let _ = std::fs::remove_file(path);
                UnixListener::bind(path).map_err(|_| AlreadyRunning)?
            }
        };
        listener.set_nonblocking(true).map_err(|_| AlreadyRunning)?;
        Ok(Server { listener, path: path.to_owned() })
    }

    /// Waits up to `timeout` for a connection, and returns it with its command, or the reason it couldn't be read.
    fn next(&self, timeout: Duration) -> Option<(UnixStream, Result<Json, String>)> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let mut fds = [PollFd::new(&self.listener, PollFlags::IN)];
        let wait = Timespec { tv_sec: timeout.as_secs() as i64, tv_nsec: i64::from(timeout.subsec_nanos()) };
        if poll(&mut fds, Some(&wait)).ok()? == 0 {
            return None;
        }
        let (mut stream, _) = self.listener.accept().ok()?;
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut data = Vec::new();
        let mut chunk = [0; 4096];
        let read = loop {
            if data.contains(&b'\n') || data.len() >= 1 << 20 {
                break Ok(());
            }
            match stream.read(&mut chunk) {
                Ok(0) => break Ok(()),
                Ok(n) => data.extend_from_slice(&chunk[..n]),
                Err(e) => break Err(e.to_string()),
            }
        };
        let message = read.and_then(|()| {
            let text = String::from_utf8(data).map_err(|e| e.to_string())?;
            Json::parse(if text.is_empty() { "{}" } else { &text })
        });
        Some((stream, message))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Debug, Parser)]
#[command(name = "apex-oledd", about = "Arbitration daemon for the Apex Pro Gen 3 OLED.")]
struct Args {
    /// hidraw node (default: autodetect)
    #[arg(long)]
    device: Option<PathBuf>,
    /// config TOML
    #[arg(long)]
    config: Option<PathBuf>,
    /// restrict to these sources, comma-separated
    #[arg(long, value_name = "NAMES")]
    only: Option<String>,
    /// render one frame to a PNG (4x) and exit; for testing
    #[arg(long, value_name = "PNG")]
    preview: Option<PathBuf>,
    #[arg(short, long)]
    verbose: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// A frame scaled up four times, as an 8-bit grey PNG.
fn write_preview(path: &Path, frame: &Canvas) -> std::io::Result<()> {
    let scale = 4;
    let (w, h) = (frame.width * scale, frame.height * scale);
    let pixels: Vec<u8> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| if frame.get(x / scale, y / scale) { 255 } else { 0 })
        .collect();
    let mut encoder = png::Encoder::new(std::fs::File::create(path)?, w as u32, h as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
    writer.write_image_data(&pixels).map_err(std::io::Error::other)
}

fn log(verbose: bool, lines: &mut Vec<String>) {
    if verbose {
        let mut out = std::io::stdout().lock();
        for line in lines.iter() {
            let _ = writeln!(out, "{line}");
        }
        let _ = out.flush();
    }
    lines.clear();
}

/// Runs the daemon until SIGTERM or Ctrl-C, and returns its exit status: 3 when another one owns the panel.
pub fn main_with(command_line: impl IntoIterator<Item = std::ffi::OsString>) -> i32 {
    let args = match Args::try_parse_from(command_line) {
        Ok(args) => args,
        Err(e) => {
            let _ = e.print();
            return e.exit_code();
        }
    };
    let config = config::load(&args.config.clone().unwrap_or_else(|| home().join(".config/apex-oled/config.toml")));
    let Ok(text) = Text::load() else {
        eprintln!("apex-oledd: drawing text needs FreeType and raqm, which aren't installed");
        return 1;
    };
    let fontconfig = |argv: &[&str]| run(argv, Duration::from_secs(15));
    let fonts_config = config.get("fonts");
    let family = fonts_config.and_then(|f| f.get("family")).map_or_else(|| "condensed".to_owned(), Json::py_str);
    let fallbacks: Vec<String> = fonts_config.and_then(|f| f.get("fallback")).and_then(Json::as_list).map_or_else(
        || crate::text::FALLBACK_FAMILIES.map(str::to_owned).to_vec(),
        |l| l.iter().map(Json::py_str).collect(),
    );
    let dirs: Vec<PathBuf> = FONT_DIRS.iter().map(PathBuf::from).collect();
    let Some(fonts) = Fonts::new(&text, &dirs, &family, &fallbacks, &fontconfig) else {
        eprintln!("apex-oledd: no DejaVu Sans font found: install your distro's DejaVu fonts");
        return 1;
    };
    let host = RealHost::default();
    let slow = Mutex::new(Slow::default());
    let mut sensors = Sensors::new(&host, &slow);
    let kinds = match sources(&config, args.only.as_deref()) {
        Ok(kinds) => kinds,
        Err(message) => {
            eprintln!("{message}");
            return 1;
        }
    };
    let mut state = State { sources: kinds.iter().map(|k| k.name().to_owned()).collect(), ..State::default() };
    if let Some(path) = &args.preview {
        return preview(path, &mut state, &config, &fonts, &mut sensors, &kinds, &host, &slow);
    }
    let Ok(server) = Server::bind(&socket_path()) else {
        // exit 3 tells apex-oledd-supervise to stop rather than restart in a loop
        eprintln!("apex-oledd: already running");
        return 3;
    };
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        let _ = signal_hook::flag::register(signal, std::sync::Arc::clone(&stop));
    }
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                slow.lock().expect("the slow reads").poll(&host);
                let until = Instant::now() + Duration::from_secs_f64(SLOW_INTERVAL);
                while !stop.load(Ordering::Relaxed) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        let looped = Looped { server: &server, stop: &stop, verbose: args.verbose, device: args.device.as_deref() };
        looped.run(&mut state, &config, &fonts, &mut sensors, &kinds, &host, &slow);
        stop.store(true, Ordering::Relaxed);
    });
    0
}

/// Renders the first active source's frame to a PNG and says which source it was.
#[allow(clippy::too_many_arguments)]
fn preview(
    path: &Path,
    state: &mut State,
    config: &Json,
    fonts: &Fonts<'_, '_>,
    sensors: &mut Sensors<'_>,
    kinds: &[Kind],
    host: &dyn Host,
    slow: &Mutex<Slow>,
) -> i32 {
    slow.lock().expect("the slow reads").poll(host);
    std::thread::sleep(Duration::from_millis(1200)); // let the counters settle so the frame is real
    let now = host.now();
    let names = actives(kinds, state, now);
    let kind =
        kinds.iter().copied().find(|k| names.iter().any(|n| n == k.name())).unwrap_or(*kinds.last().expect("a source"));
    let frame = match kind {
        Kind::Notify => state.notify.frame(),
        Kind::Idle => super::idle::render(sensors, config, fonts).ok().map(Frame::Canvas),
    }
    .unwrap_or_else(|| Frame::Canvas(Canvas::new(WIDTH, HEIGHT)));
    let display = |key: &str, default: f64| {
        config.get("display").and_then(|d| d.get(key)).and_then(Json::as_f64).unwrap_or(default)
    };
    let (radius, period) = (display("burnin_shift", 2.0), display("burnin_period", 611.0));
    let fb = packed(&frame, |c| compose(c, now, radius, period), radius);
    let canvas = Canvas { width: WIDTH, height: HEIGHT, pixels: unpack(&fb) };
    if let Err(e) = write_preview(path, &canvas) {
        eprintln!("apex-oledd: {}: {e}", path.display());
        return 1;
    }
    println!("{} -> {}", kind.name(), path.display());
    0
}

/// The loop, with the socket answered while it waits.
struct Looped<'a> {
    server: &'a Server,
    stop: &'a AtomicBool,
    verbose: bool,
    device: Option<&'a Path>,
}

impl Looped<'_> {
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        state: &mut State,
        config: &Json,
        fonts: &Fonts<'_, '_>,
        sensors: &mut Sensors<'_>,
        kinds: &[Kind],
        host: &dyn Host,
        slow: &Mutex<Slow>,
    ) {
        let mut panel = Panel::default();
        let mut open = |path: &Path| Hidraw::open(path);
        let mut lines = Vec::new();
        let hidraw = PathBuf::from(SYSFS_HIDRAW);
        while !self.stop.load(Ordering::Relaxed) {
            let now = host.now();
            let session = slow.lock().expect("the slow reads").session().unwrap_or_default();
            let absence = Absence { locked: session.locked, idle: session.idle, away: false };
            let mut daemon = Daemon { state, config, fonts, sensors, sources: kinds, absence };
            let wait = daemon.step(&mut panel, now, &mut open, self.device, &hidraw, &mut lines);
            log(self.verbose, &mut lines);
            let (secs, woken) = match wait {
                Wait::Ticks(t) => (t, false),
                Wait::Woken(t) => (t, true),
            };
            self.wait(secs, woken, state, &Tools { fonts, config }, kinds, host);
            if woken {
                state.wake = false;
            }
        }
        Daemon::finish(&mut panel);
    }

    /// Waits, answering the socket meanwhile, until the time is up, the daemon is stopping, or (woken) a command
    /// wants the panel lit.
    fn wait(
        &self,
        secs: f64,
        woken: bool,
        state: &mut State,
        tools: &Tools<'_, '_, '_>,
        kinds: &[Kind],
        host: &dyn Host,
    ) {
        let until = Instant::now() + Duration::from_secs_f64(secs.max(0.0));
        let mut lines = Vec::new();
        while !(self.stop.load(Ordering::Relaxed) || woken && state.wake) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let Some((mut stream, message)) = self.server.next(left.min(Duration::from_millis(100))) else { continue };
            let now = host.now();
            let reply = match message {
                Ok(message) => {
                    let mut names = |s: &mut State, at: f64| actives(kinds, s, at);
                    match handle(state, &message, tools, now, None, &mut names) {
                        Ok((reply, line)) => {
                            lines.extend(line);
                            reply
                        }
                        Err(e) => Json::obj([("ok", Json::Bool(false)), ("error", e.to_string().into())]),
                    }
                }
                Err(e) => Json::obj([("ok", Json::Bool(false)), ("error", e.into())]),
            };
            let _ = stream.write_all(format!("{}\n", reply.dumps()).as_bytes());
            log(self.verbose, &mut lines);
        }
    }
}
