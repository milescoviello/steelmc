//! Running other programs: fontconfig for faces, a shell command for `watch`, and the daemon's sensors.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What a command printed, whatever its exit status; None when it can't be started or takes longer than `limit`.
pub fn run(argv: &[&str], limit: Duration) -> Option<String> {
    let (program, rest) = argv.split_first()?;
    let mut child = Command::new(program)
        .args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let deadline = Instant::now().checked_add(limit);
    while child.try_wait().ok()?.is_none() {
        if deadline.is_some_and(|d| Instant::now() > d) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Some(String::from_utf8_lossy(&reader.join().ok()?).into_owned())
}

#[cfg(test)]
mod tests {
    use super::run;
    use std::time::Duration;

    #[test]
    fn output_whatever_the_status_and_nothing_past_the_limit() {
        assert_eq!(run(&["/bin/sh", "-c", "echo hi; exit 3"], Duration::from_secs(5)).as_deref(), Some("hi\n"));
        assert_eq!(run(&["/bin/sh", "-c", "sleep 5"], Duration::from_millis(50)), None);
        assert_eq!(run(&["/nonexistent/program"], Duration::from_secs(5)), None);
    }
}
