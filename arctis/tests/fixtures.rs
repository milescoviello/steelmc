//! Every case recorded from arctis.py (record_fixtures.py) must send the same reports and print the same output here.

use arctis::protocol::FIRMWARE_BCD;
use arctis::{Arctis, cli};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use steelmc_hid::{Replay, fixtures};

fn check(case: &fixtures::Case) -> Result<(), String> {
    let mut replay = Replay::new(case.trace.clone());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let input = case.input.as_ref().map(|typed| format!("{typed}\n")).unwrap_or_default();
    let argv = std::iter::once("arctis".to_owned()).chain(case.argv.iter().cloned());
    let status = catch_unwind(AssertUnwindSafe(|| {
        cli::main_with(
            argv,
            || Arctis::new(&mut replay, FIRMWARE_BCD, |_| {}),
            &mut out,
            &mut err,
            &mut input.as_bytes(),
        )
    }))
    .map_err(|panic| panic.downcast_ref::<String>().cloned().unwrap_or_else(|| "panicked".to_owned()))?;
    let (out, err) = (String::from_utf8_lossy(&out), String::from_utf8_lossy(&err));
    let mut problems = Vec::new();
    if status != case.status {
        problems.push(format!("status {status}, recorded {}", case.status));
    }
    if out != case.stdout {
        problems.push(format!("stdout\n{out}\nrecorded\n{}", case.stdout));
    }
    // Usage errors (status 2) come from each language's argument parser, in its own words.
    if case.status != 2 && err != case.stderr {
        problems.push(format!("stderr\n{err}\nrecorded\n{}", case.stderr));
    }
    if !replay.remaining().is_empty() {
        problems.push(format!("never sent or read: {:?}", replay.remaining()));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

#[test]
fn every_recorded_case_matches_the_python_tool() {
    let cases = fixtures::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json"));
    assert!(cases.len() >= 70, "only {} cases", cases.len());
    let failures: Vec<String> =
        cases.iter().filter_map(|case| check(case).err().map(|why| format!("{}: {why}", case.name))).collect();
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), cases.len(), failures.join("\n\n"));
}
