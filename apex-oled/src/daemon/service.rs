//! The `apex-oledd` program: the real computer behind the sensors, the socket other programs talk to, and the loop,
//! with the slow sensor reads on a thread of their own.

use super::config;
use super::draw::compose;
use super::game::mangohud_dir;
use super::input::{self, Presence, Seen};
use super::layout::Fonts;
use super::qwen::{Qwen, Servers};
use super::run::{Absence, Daemon, Kind, Panel, Views, Wait, actives, sources};
use super::sensors::{Host, SLOW_INTERVAL, Sensors, Slow};
use super::state::{Afk, Frame, State, Tools, act, handle, packed};
use crate::client::socket_path;
use crate::panel::{HEIGHT, WIDTH, unpack};
use crate::process::run;
use crate::text::{Canvas, FONT_DIRS, FontConfig};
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
    fn run(&self, argv: &[&str], limit: f64) -> Option<String> {
        run(argv, Duration::from_secs_f64(limit))
    }
    fn get(&self, url: &str) -> Option<String> {
        crate::http::get(url, Duration::from_secs(3)).ok()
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
    let Some(fonts) = daemon_fonts(&text, &config, &fontconfig) else {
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
    let mangohud = mangohud_dir(&config, host.uid());
    let mut views = Views::new(&home().join(".cache/nowplaying/state.json"), &mangohud);
    if let Some(path) = &args.preview {
        if wants_models(&kinds, &config) {
            let view = Servers::default().poll(&host, &config);
            views.qwen.lock().expect("the model view").set(view, host.now());
        }
        let mut daemon = Daemon {
            state: &mut state,
            config: &config,
            fonts: &fonts,
            sensors: &mut sensors,
            sources: &kinds,
            views: &mut views,
            absence: Absence::default(),
        };
        return preview(path, &mut daemon, &host, &slow);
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
    let qwen = std::sync::Arc::clone(&views.qwen);
    let polls_models = wants_models(&kinds, &config);
    let input::Start { hotkeys, presence, mut lines } = input::start(&config, &host);
    log(args.verbose, &mut lines);
    let (send, actions) = std::sync::mpsc::channel::<String>();
    let seen = Mutex::new(presence.as_ref().map(Presence::seen).unwrap_or_default());
    let inputs = Inputs {
        seen: &seen,
        timeout: presence.as_ref().map(|p| p.timeout),
        woken: &AtomicBool::new(false),
        actions: &actions,
    };
    std::thread::scope(|scope| {
        let (stopped, here) = (|| stop.load(Ordering::Relaxed), &host);
        if let Some(mut keys) = hotkeys {
            scope.spawn(move || keys.watch(here, &stopped, &|action| drop(send.send(action))));
        }
        if let Some(mut presence) = presence {
            let (shared, woken) = (inputs.seen, inputs.woken);
            let report = move |seen: Seen, input: bool| {
                *shared.lock().expect("what presence has seen") = seen;
                if input {
                    woken.store(true, Ordering::Relaxed);
                }
            };
            let verbose = args.verbose;
            scope.spawn(move || presence.watch(here, &stopped, &report, &|mut lines| log(verbose, &mut lines)));
        }
        scope.spawn(|| polls(&stop, &host, &slow, polls_models.then_some((&*qwen, &config))));
        let looped = Looped {
            server: &server,
            stop: &stop,
            verbose: args.verbose,
            device: args.device.as_deref(),
            inputs: &inputs,
        };
        looped.run(&mut state, &mut views, &config, &fonts, &mut sensors, &kinds, &host, &slow);
        stop.store(true, Ordering::Relaxed);
    });
    0
}

/// The slow reads every few seconds, and (`models`) the model servers on a thread of their own: a subprocess and HTTP,
/// which the panel mustn't wait on.
fn polls(stop: &AtomicBool, host: &RealHost, slow: &Mutex<Slow>, models: Option<(&Mutex<Qwen>, &Json)>) {
    std::thread::scope(|scope| {
        if let Some((qwen, config)) = models {
            scope.spawn(move || {
                let mut servers = Servers::default();
                while !stop.load(Ordering::Relaxed) {
                    let view = servers.poll(host, config);
                    let mut shown = qwen.lock().expect("the model view");
                    shown.set(view, host.now());
                    let wait = shown.next_poll();
                    drop(shown);
                    pause(stop, wait);
                }
            });
        }
        while !stop.load(Ordering::Relaxed) {
            slow.lock().expect("the slow reads").poll(host);
            pause(stop, SLOW_INTERVAL);
        }
    });
}

/// The configured family and fallbacks, from the first font folder that has the family.
fn daemon_fonts<'t, 'f>(text: &'t Text, config: &Json, fontconfig: &'f FontConfig<'f>) -> Option<Fonts<'t, 'f>> {
    let fonts_config = config.get("fonts");
    let family = fonts_config.and_then(|f| f.get("family")).map_or_else(|| "condensed".to_owned(), Json::py_str);
    let fallbacks: Vec<String> = fonts_config.and_then(|f| f.get("fallback")).and_then(Json::as_list).map_or_else(
        || crate::text::FALLBACK_FAMILIES.map(str::to_owned).to_vec(),
        |l| l.iter().map(Json::py_str).collect(),
    );
    let dirs: Vec<PathBuf> = FONT_DIRS.iter().map(PathBuf::from).collect();
    Fonts::new(text, &dirs, &family, &fallbacks, fontconfig)
}

/// Whether the model view is in use, so its servers are worth polling.
fn wants_models(kinds: &[Kind], config: &Json) -> bool {
    kinds.contains(&Kind::Qwen) && config::flag(config, "qwen", "enabled", true)
}

/// Sleeps `secs`, or until the daemon is stopping.
fn pause(stop: &AtomicBool, secs: f64) {
    let until = Instant::now() + Duration::from_secs_f64(secs);
    while !stop.load(Ordering::Relaxed) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Renders the first active source's frame to a PNG and says which source it was.
fn preview(path: &Path, daemon: &mut Daemon<'_, '_, '_, '_>, host: &dyn Host, slow: &Mutex<Slow>) -> i32 {
    slow.lock().expect("the slow reads").poll(host);
    std::thread::sleep(Duration::from_millis(1200)); // let the counters settle so the frame is real
    let now = host.now();
    let (kind, frame) = match daemon.first_frame(now) {
        Ok(found) => found,
        Err(e) => {
            eprintln!("apex-oledd: {e}");
            return 1;
        }
    };
    let frame = frame.unwrap_or_else(|| Frame::Canvas(Canvas::new(WIDTH, HEIGHT)));
    let (radius, period) = daemon.shift();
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
    inputs: &'a Inputs<'a>,
}

/// What the input threads hand the loop: what presence has seen (with its timeout, when it runs), whether a person
/// just did something, and the hotkeys' actions.
struct Inputs<'a> {
    seen: &'a Mutex<Seen>,
    timeout: Option<f64>,
    woken: &'a AtomicBool,
    actions: &'a std::sync::mpsc::Receiver<String>,
}

impl Inputs<'_> {
    /// For `status`: how long since input, the timeout, and how many devices are watched.
    fn afk(&self, monotonic: f64) -> Option<Afk> {
        let seen = *self.seen.lock().expect("what presence has seen");
        self.timeout.map(|after| Afk { idle_for: monotonic - seen.last_input, after, watching: seen.watching })
    }

    fn away(&self, monotonic: f64) -> bool {
        self.afk(monotonic).is_some_and(|a| a.watching > 0 && a.idle_for >= a.after)
    }
}

impl Looped<'_> {
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        state: &mut State,
        views: &mut Views,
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
            let absence =
                Absence { locked: session.locked, idle: session.idle, away: self.inputs.away(host.monotonic()) };
            let mut daemon = Daemon { state, config, fonts, sensors, sources: kinds, views, absence };
            let wait = daemon.step(&mut panel, now, &mut open, self.device, &hidraw, &mut lines);
            log(self.verbose, &mut lines);
            let (secs, woken) = match wait {
                Wait::Ticks(t) => (t, false),
                Wait::Woken(t) => (t, true),
            };
            self.wait(secs, woken, state, views, sensors, &Tools { fonts, config }, kinds, host);
            if woken {
                state.wake = false;
            }
        }
        Daemon::finish(&mut panel);
    }

    /// Waits, answering the socket meanwhile, until the time is up, the daemon is stopping, or (woken) a command
    /// wants the panel lit.
    #[allow(clippy::too_many_arguments)]
    fn wait(
        &self,
        secs: f64,
        woken: bool,
        state: &mut State,
        views: &mut Views,
        sensors: &Sensors<'_>,
        tools: &Tools<'_, '_, '_>,
        kinds: &[Kind],
        host: &dyn Host,
    ) {
        let until = Instant::now() + Duration::from_secs_f64(secs.max(0.0));
        let mut lines = Vec::new();
        while !(self.stop.load(Ordering::Relaxed) || woken && state.wake) {
            if self.inputs.woken.swap(false, Ordering::Relaxed) {
                state.wake = true; // someone's here: light a dark panel now
            }
            while let Ok(action) = self.inputs.actions.try_recv() {
                if let Ok(line) = act(state, tools, &action, host.now()) {
                    lines.push(line);
                }
            }
            log(self.verbose, &mut lines);
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let Some((mut stream, message)) = self.server.next(left.min(Duration::from_millis(100))) else { continue };
            let now = host.now();
            let reply = match message {
                Ok(message) => {
                    let mut names = |s: &mut State, at: f64| actives(kinds, s, views, sensors, tools.config, at);
                    match handle(state, &message, tools, now, self.inputs.afk(host.monotonic()), &mut names) {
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
