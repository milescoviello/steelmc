//! Every case recorded from steelmc_devices.py (record_fixtures.py) must print the same output, return the same
//! status, open the same node, send the same reports and leave the same settings file, on the same made-up /sys.

use serde_json::Value;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use steelmc_devices::{System, cli};
use steelmc_hid::{OpenError, Replay, fixtures, unhex};

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().unwrap_or_default().to_owned()
}

/// Builds one recorded /sys tree under `root`.
fn build(root: &Path, entries: &[Value]) {
    std::fs::create_dir_all(root).expect("root");
    for entry in entries {
        let step = entry.as_array().expect("entry");
        let path = root.join(step[1].as_str().expect("path"));
        let arg = || step[2].as_str().expect("content");
        match step[0].as_str() {
            Some("d") => std::fs::create_dir_all(&path).expect("dir"),
            Some("f") => std::fs::write(&path, arg()).expect("file"),
            Some("b") => std::fs::write(&path, unhex(arg()).expect("hex")).expect("file"),
            Some("l") => std::os::unix::fs::symlink(arg(), &path).expect("link"),
            _ => panic!("unknown entry {entry}"),
        }
    }
}

/// Every file in a folder and below it, by path from there.
fn files(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(here) = todo.pop() {
        for entry in std::fs::read_dir(&here).into_iter().flatten().filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else {
                let name = path.strip_prefix(dir).expect("inside").to_string_lossy().into_owned();
                out.insert(name, std::fs::read_to_string(&path).unwrap_or_default());
            }
        }
    }
    out
}

fn strings(value: &Value) -> BTreeMap<String, String> {
    value.as_object().expect("files").iter().map(|(k, v)| (k.clone(), v.as_str().expect("text").to_owned())).collect()
}

fn check(case: &Value, root: &Path, kernel: &str, config: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(config);
    std::fs::create_dir_all(config).expect("config");
    for (name, content) in strings(&case["files"]) {
        let path = config.join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        std::fs::write(path, content).expect("write");
    }
    let system = System {
        usb: root.join("usb"),
        hidraw: root.join("hidraw"),
        os_release: root.join("etc/os-release"),
        kernel: kernel.to_owned(),
        remembered: config.join("steelmc/devices.json"),
    };
    let mut replay = Replay::new(case["trace"].as_array().expect("trace").iter().map(fixtures::event));
    let denied = case["denied"].as_bool().unwrap_or_default();
    let mut opened: Option<PathBuf> = None;
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let argv = std::iter::once("steelmc-devices".to_owned())
        .chain(case["argv"].as_array().expect("argv").iter().map(|a| a.as_str().expect("arg").to_owned()));
    let status = catch_unwind(AssertUnwindSafe(|| {
        let (device, seen) = (&mut replay, &mut opened);
        let open = move |path: &Path| {
            *seen = Some(path.to_owned());
            if denied { Err(OpenError::Permission(path.to_owned())) } else { Ok(device) }
        };
        cli::main_with(argv, &system, open, |_| {}, &mut out, &mut err)
    }))
    .map_err(|panic| {
        let text = panic.downcast_ref::<String>().cloned();
        text.or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_default()
    })?;
    let (out, err) = (String::from_utf8_lossy(&out), String::from_utf8_lossy(&err));
    let mut problems = Vec::new();
    let recorded = i32::try_from(case["status"].as_i64().expect("status")).expect("status");
    if status != recorded {
        problems.push(format!("status {status}, recorded {recorded}"));
    }
    if out != text(case, "stdout") {
        problems.push(format!("stdout\n{out}\nrecorded\n{}", text(case, "stdout")));
    }
    // Usage errors (status 2) come from each language's argument parser, in its own words.
    if recorded != 2 && err != text(case, "stderr") {
        problems.push(format!("stderr\n{err}\nrecorded\n{}", text(case, "stderr")));
    }
    let want_opened = case["opened"].as_str().map(PathBuf::from);
    if !denied && opened != want_opened {
        problems.push(format!("opened {opened:?}, recorded {want_opened:?}"));
    }
    if !replay.remaining().is_empty() {
        problems.push(format!("never sent or read: {:?}", replay.remaining()));
    }
    let after = strings(&case["after"]);
    if files(config) != after {
        problems.push(format!("files {:?}\nrecorded {after:?}", files(config)));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

#[test]
fn every_recorded_case_matches_the_python_tool() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json");
    let recorded: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json");
    let cases = recorded["cases"].as_array().expect("cases");
    assert!(cases.len() >= 250, "only {} cases", cases.len());
    let base = std::env::temp_dir().join(format!("steelmc-devices-fixtures-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for (name, entries) in recorded["systems"].as_object().expect("systems") {
        build(&base.join(name), entries.as_array().expect("entries"));
    }
    let kernel = recorded["kernel"].as_str().expect("kernel");
    let config = base.join("config");
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let root = base.join(case["system"].as_str().expect("system"));
            check(case, &root, kernel, &config).err().map(|why| format!("{}: {why}", case["name"]))
        })
        .collect();
    let _ = std::fs::remove_dir_all(&base);
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), cases.len(), failures.join("\n\n"));
}
