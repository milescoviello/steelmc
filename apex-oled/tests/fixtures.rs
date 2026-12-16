//! Every case recorded from the Python apex-oled (before it was removed) must print the same output, return the same
//! status, open the same nodes, send the same frames to the panel and the same commands to the daemon.

use apex_oled::cli::{Clock, Fonts, World, main_with};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use steelmc_hid::freetype::{FontError, Text};
use steelmc_hid::turbojpeg::{JpegError, decode_jpeg};
use steelmc_hid::{OpenError, Replay, Transport, fixtures, hex, unhex};

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().unwrap_or_default().to_owned()
}

/// The raqm version the recording's Pillow had.
const RAQM_VERSION: &str = "0.10.1";

/// The recorded panel, shared by every open, and the clock each frame costs time on.
struct Panel {
    replay: Rc<RefCell<Replay>>,
    now: Rc<Cell<f64>>,
    cost: f64,
}

impl Transport for Panel {
    fn write(&mut self, report: &[u8]) -> std::io::Result<()> {
        self.replay.borrow_mut().write(report)
    }
    fn read(&mut self, len: usize, timeout: Duration) -> std::io::Result<Option<Vec<u8>>> {
        self.replay.borrow_mut().read(len, timeout)
    }
    fn set_feature(&mut self, report: &[u8]) -> std::io::Result<()> {
        self.now.set(self.now.get() + self.cost);
        self.replay.borrow_mut().set_feature(report)
    }
    fn get_feature(&mut self, id: u8, len: usize) -> std::io::Result<Vec<u8>> {
        self.replay.borrow_mut().get_feature(id, len)
    }
}

struct FakeClock {
    now: Rc<Cell<f64>>,
    sleeps: Rc<Cell<usize>>,
}

impl Clock for FakeClock {
    fn now(&mut self) -> f64 {
        self.now.get()
    }
    fn sleep(&mut self, seconds: f64) {
        self.now.set(self.now.get() + seconds);
        self.sleeps.set(self.sleeps.get() + 1);
    }
}

/// A stand-in apex-oledd: answers each connection with the next recorded reply, and notes any request that isn't the
/// recorded one.
struct Daemon {
    stop: Arc<AtomicBool>,
    path: PathBuf,
    problems: Arc<Mutex<Vec<String>>>,
    thread: std::thread::JoinHandle<usize>,
}

impl Daemon {
    fn start(path: &Path, conversation: Vec<(String, String)>) -> Daemon {
        let listener = UnixListener::bind(path).expect("socket");
        let (stop, problems) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
        let (halt, noted) = (Arc::clone(&stop), Arc::clone(&problems));
        let thread = std::thread::spawn(move || {
            let mut served = 0;
            for stream in listener.incoming() {
                if halt.load(Ordering::SeqCst) {
                    break;
                }
                let mut stream = stream.expect("connection");
                let mut request = String::new();
                let _ = BufReader::new(&stream).read_line(&mut request);
                match conversation.get(served) {
                    Some((want, reply)) => {
                        if request != *want {
                            noted.lock().unwrap().push(format!("asked {request:?}, recorded {want:?}"));
                        }
                        let _ = stream.write_all(reply.as_bytes());
                    }
                    None => noted.lock().unwrap().push(format!("asked {request:?} after the recording ended")),
                }
                served += 1;
            }
            served
        });
        Daemon { stop, path: path.to_owned(), problems, thread }
    }

    /// Stops it, and returns how many requests it answered and what went wrong.
    fn finish(self) -> (usize, Vec<String>) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.path);
        let served = self.thread.join().expect("daemon thread");
        (served, self.problems.lock().unwrap().clone())
    }
}

fn build(root: &Path, nodes: &[Value]) {
    for node in nodes {
        let node = node.as_array().expect("node");
        let device = root.join(node[0].as_str().expect("name")).join("device");
        let (vendor, product) = node[1].as_str().expect("ids").split_once(':').expect("vendor:product");
        std::fs::create_dir_all(&device).expect("node");
        let uevent =
            format!("DRIVER=hid-generic\nHID_ID=0003:0000{}:0000{}\n", vendor.to_uppercase(), product.to_uppercase());
        std::fs::write(device.join("uevent"), uevent).expect("uevent");
        std::fs::write(device.join("report_descriptor"), unhex(node[2].as_str().expect("hex")).expect("hex"))
            .expect("descriptor");
    }
}

/// The made-up /sys and the case's files, in a fresh folder: (the hidraw class folder, $DIR).
fn setup(case: &Value, base: &Path) -> (PathBuf, PathBuf) {
    let _ = std::fs::remove_dir_all(base);
    let (root, folder) = (base.join("sys"), base.join("files"));
    std::fs::create_dir_all(&root).expect("sys");
    std::fs::create_dir_all(&folder).expect("files");
    build(&root, case["system"].as_array().expect("system"));
    for (name, data) in case["files"].as_object().expect("files") {
        std::fs::write(folder.join(name), unhex(data.as_str().expect("hex")).expect("hex")).expect("file");
    }
    let pictures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures");
    for name in case["pictures"].as_array().expect("pictures") {
        let name = name.as_str().expect("name");
        std::fs::copy(pictures.join(name), folder.join(name)).expect("picture");
    }
    (root, folder)
}

/// The test fonts, and fontconfig's answers about them.
fn fonts() -> Fonts<'static> {
    let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
    let shown = fonts.to_string_lossy().into_owned();
    let text = std::fs::read_to_string(fonts.join("fontconfig.json")).expect("answers");
    let answers: Vec<(Vec<String>, String)> = serde_json::from_str::<Vec<(Vec<String>, String)>>(&text)
        .expect("json")
        .into_iter()
        .map(|(argv, out)| (argv.iter().map(|a| a.replace("$FONTS", &shown)).collect(), out.replace("$FONTS", &shown)))
        .collect();
    Fonts {
        dirs: vec![fonts],
        fontconfig: Box::new(move |argv: &[&str]| {
            let found = answers.iter().find(|(want, _)| want.iter().map(String::as_str).eq(argv.iter().copied()));
            Some(found.map(|(_, out)| out.clone()).unwrap_or_default())
        }),
        raqm_version: Box::new(|_| Some(RAQM_VERSION.to_owned())),
    }
}

/// What differs in the programs it ran (shell commands, and ffmpeg for video2fb) and the files it made.
fn ran_and_made(case: &Value, ran: &[String], piped: &[Vec<String>], folder: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let commands: Vec<String> = serde_json::from_value(case["commands"].clone()).expect("commands");
    if ran != commands {
        problems.push(format!("ran {ran:?}, recorded {commands:?}"));
    }
    let want: Vec<Vec<String>> = serde_json::from_value(case["piped"].clone()).unwrap_or_default();
    if piped != want {
        problems.push(format!("piped {piped:?}, recorded {want:?}"));
    }
    for (name, data) in case["made"].as_object().into_iter().flatten() {
        let made = std::fs::read(folder.join(name)).map(|d| hex(&d)).unwrap_or_default();
        if made != data.as_str().unwrap() {
            problems.push(format!("{name} isn't what was recorded"));
        }
    }
    problems
}

fn check(case: &Value, base: &Path) -> Result<(), String> {
    let (root, folder) = setup(case, base);
    let shown = folder.to_string_lossy().into_owned();
    let socket = folder.join("apex-oledd.sock");
    let daemon = case["daemon"].as_array().map(|talk| {
        let talk = talk.iter().map(|t| (t[0].as_str().unwrap().to_owned(), t[1].as_str().unwrap().to_owned()));
        Daemon::start(&socket, talk.collect())
    });
    let replay =
        Rc::new(RefCell::new(Replay::new(case["trace"].as_array().expect("trace").iter().map(fixtures::event))));
    let (now, sleeps) = (Rc::new(Cell::new(1000.0)), Rc::new(Cell::new(0)));
    let opened = Rc::new(RefCell::new(Vec::new()));
    let denied = case["denied"].as_bool().unwrap_or_default();
    let cost = case["send_cost"].as_f64().unwrap_or_default();
    let interrupt_after = case["interrupt_after"].as_u64().map(|n| n as usize);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let printed: Vec<String> =
        case["shell"].as_array().expect("shell").iter().map(|p| p.as_str().unwrap().to_owned()).collect();
    let ran = Rc::new(RefCell::new(Vec::new()));
    let piped: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
    let ffmpeg = unhex(case["ffmpeg"].as_str().unwrap_or_default()).expect("hex");
    let stdin = text(case, "stdin").into_bytes();
    let status = {
        let (panel_replay, panel_now, seen, slept) = (replay.clone(), now.clone(), opened.clone(), sleeps.clone());
        let mut world = World {
            hidraw: root.clone(),
            socket: socket.clone(),
            open: Box::new(move |path: &Path| {
                if denied {
                    return Err(OpenError::Permission(path.to_owned()));
                }
                seen.borrow_mut().push(path.to_string_lossy().into_owned());
                Ok(Panel { replay: panel_replay.clone(), now: panel_now.clone(), cost })
            }),
            clock: Box::new(FakeClock { now: now.clone(), sleeps: sleeps.clone() }),
            interrupted: Box::new(move || interrupt_after.is_some_and(|n| slept.get() >= n)),
            catch_signals: Box::new(|| {}),
            fonts: fonts(),
            input: Box::new(std::io::Cursor::new(stdin)),
            shell: {
                let ran = ran.clone();
                Box::new(move |command: &str| {
                    ran.borrow_mut().push(command.to_owned());
                    printed.get(ran.borrow().len() - 1).cloned().unwrap_or_default()
                })
            },
            piped: {
                let (piped, shown) = (piped.clone(), shown.clone());
                Box::new(move |argv: &[std::ffi::OsString]| {
                    piped.borrow_mut().push(argv.iter().map(|a| a.to_string_lossy().replace(&shown, "$DIR")).collect());
                    Ok(Box::new(std::io::Cursor::new(ffmpeg.clone())) as Box<dyn std::io::Read>)
                })
            },
        };
        // video2fb was a tool of its own, and is a command here
        let program = case["program"].as_str().filter(|p| *p == "video2fb");
        let argv = std::iter::once("apex-oled".to_owned())
            .chain(program.map(str::to_owned))
            .chain(case["argv"].as_array().expect("argv").iter().map(|a| a.as_str().unwrap().replace("$DIR", &shown)));
        main_with(argv, &mut world, &mut out, &mut err)
    };
    let mut problems = Vec::new();
    if let Some(daemon) = daemon {
        let recorded = case["daemon"].as_array().map_or(0, Vec::len);
        let (served, talk) = daemon.finish();
        problems.extend(talk);
        if served != recorded {
            problems.push(format!("the daemon was asked {served} times, recorded {recorded}"));
        }
    }
    let (out, err) =
        (String::from_utf8_lossy(&out).replace(&shown, "$DIR"), String::from_utf8_lossy(&err).replace(&shown, "$DIR"));
    let recorded = i32::try_from(case["status"].as_i64().expect("status")).expect("status");
    if status != recorded {
        problems.push(format!("status {status}, recorded {recorded}"));
    }
    if out != text(case, "stdout") {
        problems.push(format!("stdout\n{out}\nrecorded\n{}", text(case, "stdout")));
    }
    if recorded != 2 && err != text(case, "stderr") {
        problems.push(format!("stderr\n{err}\nrecorded\n{}", text(case, "stderr")));
    }
    let want: Vec<String> =
        case["opened"].as_array().expect("opened").iter().map(|p| p.as_str().unwrap().to_owned()).collect();
    if *opened.borrow() != want {
        problems.push(format!("opened {:?}, recorded {want:?}", opened.borrow()));
    }
    problems.extend(ran_and_made(case, &ran.borrow(), &piped.borrow(), &folder));
    if !replay.borrow().remaining().is_empty() {
        problems.push(format!("never sent: {} reports", replay.borrow().remaining().len()));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

#[test]
fn every_recorded_case_matches_the_python_tool() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json");
    assert!(cases.len() >= 50, "only {} cases", cases.len());
    let base = std::env::temp_dir().join(format!("apex-oled-fixtures-{}", std::process::id()));
    let no_jpeg = matches!(decode_jpeg(&[]), Err(JpegError::NoLibrary));
    let no_text = matches!(Text::load(), Err(FontError::NoLibrary(_)));
    let draws_text = |case: &Value| {
        let words = ["text", "pipe", "marquee", "watch", "info"];
        case["argv"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|a| words.contains(&a))
    };
    if no_text {
        eprintln!("FreeType or raqm isn't installed: the text cases are skipped");
    }
    let jpeg = |case: &Value| {
        let names = case["pictures"].as_array().into_iter().flatten().filter_map(Value::as_str);
        names.map(Path::new).any(|n| n.extension().is_some_and(|e| e == "jpg"))
    };
    if no_jpeg {
        eprintln!("libturbojpeg isn't installed: the JPEG cases are skipped");
    }
    let failures: Vec<String> = cases
        .iter()
        .filter(|case| !((no_jpeg && jpeg(case)) || (no_text && draws_text(case))))
        .filter_map(|case| {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(case, &base)));
            let why = match outcome {
                Ok(result) => result.err()?,
                Err(panic) => panic.downcast_ref::<String>().cloned().unwrap_or_else(|| "panicked".to_owned()),
            };
            Some(format!("{}: {why}", case["name"]))
        })
        .collect();
    let _ = std::fs::remove_dir_all(&base);
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), cases.len(), failures.join("\n\n"));
}

/// A case written here rather than recorded: `release` and `resume` came with the Rust tool, for programs like
/// apex-doom that draw on the panel themselves.
fn written(argv: &[&str], daemon: Option<&[(&str, &str)]>, stdout: &str) -> Value {
    serde_json::json!({
        "argv": argv, "status": 0, "stdout": stdout, "stderr": "", "trace": [], "system": [], "files": {},
        "pictures": [], "shell": [], "commands": [], "opened": [], "piped": [], "made": {},
        "daemon": daemon.map(|talk| talk.iter().map(|(ask, reply)| [format!("{ask}\n"), format!("{reply}\n")]).collect::<Vec<_>>()),
    })
}

#[test]
fn release_and_resume_ask_the_daemon_and_need_no_panel() {
    let base = std::env::temp_dir().join(format!("apex-oled-release-{}", std::process::id()));
    let cases = [
        written(
            &["release", "3600"],
            Some(&[(r#"{"cmd": "release", "secs": 3600.0}"#, r#"{"ok": true}"#)]),
            "released\n",
        ),
        written(&["release"], Some(&[(r#"{"cmd": "release", "secs": 30.0}"#, r#"{"ok": true}"#)]), "released\n"),
        written(&["resume"], Some(&[(r#"{"cmd": "resume"}"#, r#"{"ok": true}"#)]), "resumed\n"),
        written(&["release", "10"], None, "no daemon is running\n"),
        written(&["resume"], None, "no daemon is running\n"),
    ];
    for case in &cases {
        if let Err(why) = check(case, &base) {
            panic!("{}: {why}", case["argv"]);
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}
