//! Every case recorded from aerox.py (record_fixtures.py) must send the same reports, print the same output, return
//! the same status and leave the same files here.

use aerox::{Aerox, cli};
use serde_json::Value;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use steelmc_hid::{Replay, fixtures};

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().unwrap_or_default().to_owned()
}

/// The files in a folder, by name.
fn files(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().into_owned(),
                        std::fs::read_to_string(e.path()).unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn check(case: &Value, dir: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).expect("folder");
    for (name, content) in case["files"].as_object().expect("files") {
        std::fs::write(dir.join(name), content.as_str().expect("text")).expect("write");
    }
    let shown = dir.to_string_lossy().into_owned();
    let mut replay = Replay::new(case["trace"].as_array().expect("trace").iter().map(fixtures::event));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let input = case["input"].as_str().map(|typed| format!("{typed}\n")).unwrap_or_default();
    let argv = std::iter::once("aerox".to_owned())
        .chain(case["argv"].as_array().expect("argv").iter().map(|a| a.as_str().expect("arg").replace("$DIR", &shown)));
    let kind = if case["kind"] == "wired" { "wired" } else { "dongle" };
    let product = case["product"].as_str().map(|p| u16::from_str_radix(p.trim_start_matches("0000"), 16).expect("hex"));
    let bcd = text(case, "bcd");
    let status = catch_unwind(AssertUnwindSafe(|| {
        cli::main_with(
            argv,
            || Aerox::new(&mut replay, "/dev/fake", kind, &bcd, product, |_| {}),
            &mut out,
            &mut err,
            &mut input.as_bytes(),
        )
    }))
    .map_err(|panic| panic.downcast_ref::<String>().cloned().unwrap_or_else(|| "panicked".to_owned()))?;
    let (out, err) =
        (String::from_utf8_lossy(&out).replace(&shown, "$DIR"), String::from_utf8_lossy(&err).replace(&shown, "$DIR"));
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
    if !replay.remaining().is_empty() {
        problems.push(format!("never sent or read: {:?}", replay.remaining()));
    }
    let after: BTreeMap<String, String> = case["after"]
        .as_object()
        .expect("after")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().expect("text").to_owned()))
        .collect();
    if files(dir) != after {
        problems.push(format!("files {:?}\nrecorded {after:?}", files(dir)));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

#[test]
fn every_recorded_case_matches_the_python_tool() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json");
    assert!(cases.len() >= 100, "only {} cases", cases.len());
    let dir: PathBuf = std::env::temp_dir().join(format!("aerox-fixtures-{}", std::process::id()));
    let failures: Vec<String> =
        cases.iter().filter_map(|case| check(case, &dir).err().map(|why| format!("{}: {why}", case["name"]))).collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), cases.len(), failures.join("\n\n"));
}
