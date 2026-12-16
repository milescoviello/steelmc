//! Live key depths from `apex-analog stream`, and the keyboard's screen picture: test_gui.py's Stream and Screen
//! checks, against stand-in streams.

use serde_json::{Map, Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use steelmc_app::keyboard::screen::{WIDTH, image};
use steelmc_app::keyboard::stream::DepthStream;

/// A stand-in stream: a shell script with this body.
fn script(name: &str, body: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("steelmc-stream-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("fake-stream");
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The stand-in, run by the shell: a script just written can't be run itself while another test's thread forks
/// ("text file busy").
fn stream(path: &Path, retry: Duration) -> DepthStream {
    DepthStream::new(vec!["/bin/sh".to_owned(), path.to_string_lossy().into_owned()], retry)
}

/// Polls for a few seconds, keeping every change, until `done` says so.
fn watch(stream: &mut DepthStream, seen: &mut Vec<Value>, done: impl Fn(&[Value]) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end && !done(seen) {
        if let Some(depths) = stream.poll() {
            seen.push(Value::Object(depths));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done(seen)
}

#[test]
fn frames_arrive_and_only_changes_are_passed_on() {
    let path = script("frames", "echo '{}'\necho '{}'\necho '{\"W\": 1.5}'\nsleep 5\n");
    let mut s = stream(&path, Duration::from_secs(3));
    let mut seen = Vec::new();
    s.start();
    assert!(watch(&mut s, &mut seen, |seen| !seen.is_empty()));
    assert_eq!(seen, [json!({"W": 1.5})]);
    seen.extend(s.stop().map(Value::Object));
    assert_eq!(seen, [json!({"W": 1.5}), json!({})]);
    assert!(!s.running());
}

#[test]
fn a_half_written_line_waits_for_the_rest() {
    let path = script("half", "printf '{\"W\": 1'\nsleep 0.1\nprintf '.5}\\n'\nsleep 5\n");
    let mut s = stream(&path, Duration::from_secs(3));
    let mut seen = Vec::new();
    s.start();
    assert!(watch(&mut s, &mut seen, |seen| !seen.is_empty()));
    assert_eq!(seen, [json!({"W": 1.5})]);
    s.stop();
}

#[test]
fn garbage_is_ignored() {
    let path = script("garbage", "echo 'not json'\necho '{\"W\": 2.0}'\nsleep 5\n");
    let mut s = stream(&path, Duration::from_secs(3));
    let mut seen = Vec::new();
    s.start();
    assert!(watch(&mut s, &mut seen, |seen| seen.contains(&json!({"W": 2.0}))));
    s.stop();
}

#[test]
fn a_dead_stream_lets_go_of_held_keys_and_starts_again() {
    let path = script("dead", "echo '{\"W\": 2.0}'\n");
    let mut s = stream(&path, Duration::from_millis(10));
    let mut seen = Vec::new();
    s.start();
    let twice = |seen: &[Value]| seen.iter().filter(|v| **v == json!({"W": 2.0})).count() >= 2;
    assert!(watch(&mut s, &mut seen, twice), "{seen:?}");
    assert!(seen.contains(&json!({})));
    s.stop();
}

#[test]
fn stopped_means_stopped() {
    let path = script("stopped", "echo '{\"W\": 2.0}'\n");
    let mut s = stream(&path, Duration::from_millis(10));
    s.start();
    s.stop();
    for _ in 0..10 {
        assert_eq!(s.poll(), None);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!s.running());
}

#[test]
fn not_installed_is_quiet() {
    let mut s = DepthStream::new(vec!["/nonexistent/apex-analog".to_owned()], Duration::from_millis(10));
    s.start();
    assert!(!s.running());
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(s.poll(), None);
    assert!(!s.running());
}

#[test]
fn stopping_clears_what_was_held() {
    let path = script("held", "echo '{\"W\": 2.0}'\nsleep 5\n");
    let mut s = stream(&path, Duration::from_secs(3));
    let mut seen = Vec::new();
    s.start();
    assert!(watch(&mut s, &mut seen, |seen| !seen.is_empty()));
    assert_eq!(s.stop(), Some(Map::new()));
}

#[test]
fn screen_pixels_land_in_the_right_place() {
    let mut fb = vec![0u8; 640];
    fb[WIDTH + 3] = 1 << 2; // page 1, column 3, bit 2: row 10
    let pixels = image(&fb);
    assert_eq!(pixels.len(), 128 * 40);
    assert_eq!(pixels[10 * WIDTH + 3], 255);
    assert_eq!(pixels[9 * WIDTH + 3], 0);
    assert_eq!(pixels[10 * WIDTH + 4], 0);
}
