//! Every situation recorded from steelmc_update.py (record_fixtures.py) must say the same, run the same programs,
//! fetch the same URLs and end the same here.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use steelmc_update::app::{Look, check_for_app, dismiss};
use steelmc_update::{Error, Options, Ran, World, checksums, parse_version, update};

/// The recorded world: GitHub's pages, the programs' answers, the terminal, and an install folder.
struct Recorded {
    pages: BTreeMap<String, Option<Vec<u8>>>,
    programs: serde_json::Map<String, Value>,
    typed: Option<String>,
    base: PathBuf,
    root: PathBuf,
    probe: PathBuf,
    temps: Vec<PathBuf>,
    said: Vec<String>,
    asked: Vec<String>,
    ran: Vec<Vec<String>>,
    fetched: Vec<[String; 2]>,
}

impl Recorded {
    /// Paths as the recording wrote them.
    fn shown(&self, text: &str) -> String {
        let mut text = text.replace(&*self.probe.to_string_lossy(), "$PROBE");
        for temp in &self.temps {
            text = text.replace(&*temp.to_string_lossy(), "$TMP");
        }
        text.replace(&*self.root.to_string_lossy(), "$ROOT").replace(&*self.base.to_string_lossy(), "$BASE")
    }
}

impl World for Recorded {
    fn fetch(&mut self, url: &str, accept: &str) -> Result<Vec<u8>, Error> {
        self.fetched.push([url.to_owned(), accept.to_owned()]);
        match self.pages.get(url).cloned().flatten() {
            Some(body) => Ok(body),
            None if url == steelmc_update::API => Err(Error("No release has been published yet.".into())),
            None => Err(Error(format!("GitHub said 404 for {url}"))),
        }
    }

    fn run(&mut self, argv: &[String], _capture: bool) -> Ran {
        self.ran.push(argv.iter().map(|a| self.shown(a)).collect());
        // a recorded program matches by its first word and then its other words anywhere after
        let found = self.programs.iter().find(|(key, _)| {
            let words: Vec<&str> = key.split(' ').collect();
            !["which", "euid"].contains(&key.as_str())
                && argv[0] == words[0]
                && words[1..].iter().all(|w| argv[1..].iter().any(|a| a == w))
        });
        let (status, stdout) = found
            .map_or((0, String::new()), |(_, v)| (v[0].as_i64().unwrap() as i32, v[1].as_str().unwrap().to_owned()));
        if argv[0] == "tar" && status == 0 {
            let into = &argv[argv.iter().position(|a| a == "-C").unwrap() + 1];
            std::fs::create_dir_all(Path::new(into).join("milescoviello-steelmc-abc1234")).unwrap();
        }
        Ran { status: Some(status), stdout, stderr: String::new() }
    }

    fn say(&mut self, line: &str) {
        let line = self.shown(line);
        self.said.push(line);
    }

    fn ask(&mut self, prompt: &str) -> Option<String> {
        // without a terminal, nothing is asked
        if self.typed.is_some() {
            self.asked.push(prompt.to_owned());
        }
        self.typed.clone()
    }

    fn which(&self, program: &str) -> bool {
        self.programs.get("which").and_then(Value::as_array).is_some_and(|l| l.iter().any(|p| p == program))
    }

    fn euid(&self) -> u32 {
        self.programs.get("euid").and_then(Value::as_u64).map_or(1000, |e| e as u32)
    }

    fn temp_folder(&mut self) -> Result<PathBuf, Error> {
        let folder = self.base.join(format!("tmp{}", self.temps.len()));
        std::fs::create_dir_all(&folder).unwrap();
        self.temps.push(folder.clone());
        Ok(folder)
    }

    /// The machine the recordings were made on, whichever one runs the tests.
    fn arch(&self) -> &'static str {
        "x86_64"
    }
}

/// A recorded world for case `n`: its install folder laid out, GitHub and the programs answering as recorded.
fn stage(a: &Value, n: usize) -> Recorded {
    let base = std::env::temp_dir().join(format!("steelmc-update-test-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = if a["layout"] == "make" { base.join("usr/lib/steelmc") } else { base.join("steelmc") };
    std::fs::create_dir_all(root.join("devices")).unwrap();
    if a["layout"] == "git" {
        std::fs::create_dir_all(root.join(".git")).unwrap();
    }
    let pages =
        a["pages"].as_object().unwrap().iter().map(|(url, body)| (url.clone(), body.as_str().map(unhex))).collect();
    Recorded {
        pages,
        programs: a["programs"].as_object().unwrap().clone(),
        typed: a["typed"].as_str().map(str::to_owned),
        probe: root.join("devices/steelmc_devices.py"),
        base,
        root,
        temps: Vec::new(),
        said: Vec::new(),
        asked: Vec::new(),
        ran: Vec::new(),
        fetched: Vec::new(),
    }
}

fn replay(case: &Value, n: usize) -> Value {
    let a = &case["args"];
    let mut world = stage(a, n);
    let (root, base) = (world.root.clone(), world.base.clone());
    let flag = |key: &str| a["options"][key].as_bool().unwrap_or_default();
    let options = Options { check_only: flag("check_only"), yes: flag("yes"), graphical: flag("graphical") };
    let probe = world.probe.clone();
    let status = match update(options, &root, &probe, a["installed"].as_str().unwrap(), &mut world) {
        Ok(status) => status,
        Err(Error(message)) => {
            let message = world.shown(&message);
            world.said.push(format!("steelmc-update: {message}"));
            1
        }
    };
    let _ = std::fs::remove_dir_all(&base);
    json!({"status": status, "said": world.said, "asked": world.asked, "ran": world.ran, "fetched": world.fetched})
}

/// The state file holding `before` (none for null), in a folder of its own.
fn state_file(before: &Value, folder: &Path) -> PathBuf {
    let path = folder.join("steelmc/update.json");
    let _ = std::fs::remove_dir_all(folder);
    if let Some(text) = before.as_str() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    path
}

fn replay_check(case: &Value, n: usize) -> Value {
    let a = &case["args"];
    let mut world = stage(a, n);
    let (root, probe, base) = (world.root.clone(), world.probe.clone(), world.base.clone());
    let state = state_file(&a["state"], &base.join("state"));
    let look = Look {
        state_file: &state,
        now: a["now"].as_f64().unwrap(),
        root: &root,
        probe: &probe,
        installed: a["installed"].as_str().unwrap(),
        turned_off: a["off"].as_bool().unwrap(),
    };
    let offer = check_for_app(&look, &mut world);
    let after = std::fs::read_to_string(&state).ok();
    let _ = std::fs::remove_dir_all(&base);
    json!({"offer": offer, "state": after, "ran": world.ran, "fetched": world.fetched})
}

fn replay_dismiss(case: &Value, n: usize) -> Value {
    let a = &case["args"];
    let folder = std::env::temp_dir().join(format!("steelmc-update-state-{}-{n}", std::process::id()));
    let state = state_file(&a["state"], &folder);
    dismiss(&state, a["version"].as_str().unwrap()).unwrap();
    let after = std::fs::read_to_string(&state).ok();
    let _ = std::fs::remove_dir_all(&folder);
    json!({"state": after})
}

/// Hex to bytes.
fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn every_recorded_situation_matches_the_python_updater() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/update.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json");
    assert!(cases.len() >= 50, "only {} cases", cases.len());
    let failures: Vec<String> = cases
        .iter()
        .enumerate()
        .filter_map(|(n, case)| {
            let a = &case["args"];
            let got = match case["call"].as_str().unwrap() {
                "parse_version" => json!(parse_version(a["text"].as_str().unwrap())),
                "checksums" => {
                    let sums = checksums(a["text"].as_str().unwrap());
                    Value::Object(sums.into_iter().map(|(name, hash)| (name, json!(hash))).collect())
                }
                "check_for_app" => replay_check(case, n),
                "dismiss" => replay_dismiss(case, n),
                _ => replay(case, n),
            };
            (got != case["result"]).then(|| format!("{}: got {got}, recorded {}", a, case["result"]))
        })
        .collect();
    assert!(failures.is_empty(), "{} of {} differ:\n\n{}", failures.len(), cases.len(), failures.join("\n\n"));
}
