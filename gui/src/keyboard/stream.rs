//! Live key depths from `apex-analog stream`, a JSON line a frame. It runs only while the keyboard page is on screen,
//! and starts again a few seconds after it stops on its own. Only a frame that differs from the one before wakes the
//! window, so it draws nothing new while no key moves.

use serde_json::{Map, Value};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// How long after it stops on its own the stream starts again.
pub const RETRY: Duration = Duration::from_secs(3);

/// Called from the reading thread when there's something new to show.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What the reading thread passes on: a line, or the end of the stream.
enum Read {
    Line(String),
    Ended,
}

pub struct DepthStream {
    command: Vec<String>,
    retry: Duration,
    wake: Wake,
    running: Option<(Child, Receiver<Read>)>,
    wanted: bool,
    retry_at: Option<Instant>,
    /// The stream ended, after a frame that's shown first.
    ending: bool,
    last: Map<String, Value>,
}

impl DepthStream {
    pub fn new(command: Vec<String>, retry: Duration, wake: Wake) -> DepthStream {
        DepthStream {
            command,
            retry,
            wake,
            running: None,
            wanted: false,
            retry_at: None,
            ending: false,
            last: Map::new(),
        }
    }

    /// Whether `apex-analog stream` is running for it now.
    pub fn running(&self) -> bool {
        self.running.is_some()
    }

    pub fn start(&mut self) {
        self.wanted = true;
        if self.running.is_some() || self.retry_at.is_some() {
            return;
        }
        let Some((program, args)) = self.command.split_first() else { return };
        let Ok(mut child) =
            Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        else {
            // it didn't start at all (not installed, say): try again later, as when it stops
            self.retry_at = Some(Instant::now() + self.retry);
            return;
        };
        let (send, lines) = channel();
        let out = child.stdout.take().expect("stdout was piped");
        let wake = Arc::clone(&self.wake);
        std::thread::spawn(move || {
            let mut last = None;
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if last.as_ref() == Some(&line) {
                    continue;
                }
                if send.send(Read::Line(line.clone())).is_err() {
                    return;
                }
                last = Some(line);
                wake();
            }
            let _ = send.send(Read::Ended);
            wake();
        });
        self.running = Some((child, lines));
    }

    /// Stopped: and nothing looks held down. The depths to show now, if they changed.
    pub fn stop(&mut self) -> Option<Map<String, Value>> {
        self.wanted = false;
        self.retry_at = None;
        if let Some((mut child, _)) = self.running.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.ending = false;
        self.publish(Map::new())
    }

    /// The newest frame, if it changed; an ended stream shows nothing pressed and starts again later.
    pub fn poll(&mut self) -> Option<Map<String, Value>> {
        if self.retry_at.is_some_and(|at| Instant::now() >= at) {
            self.retry_at = None;
            if self.wanted {
                self.start();
            }
        }
        let (newest, ended) = match &self.running {
            Some((_, lines)) => newest(lines),
            None => return None,
        };
        self.ending |= ended;
        let frame = newest.and_then(|line| serde_json::from_str::<Value>(&line).ok()?.as_object().cloned());
        // the last frame before the end shows first; the end shows on the next look
        if let Some(changed) = frame.and_then(|depths| self.publish(depths)) {
            return Some(changed);
        }
        if !std::mem::take(&mut self.ending) {
            return None;
        }
        if let Some((mut child, _)) = self.running.take() {
            let _ = child.wait();
        }
        self.retry_at = self.wanted.then(|| Instant::now() + self.retry);
        self.publish(Map::new())
    }

    fn publish(&mut self, depths: Map<String, Value>) -> Option<Map<String, Value>> {
        if depths == self.last {
            return None;
        }
        self.last.clone_from(&depths);
        Some(depths)
    }

    /// When to look again for a retry, while one is due.
    pub fn retry_at(&self) -> Option<Instant> {
        self.retry_at
    }
}

/// The newest line waiting, and whether the stream ended. Only the newest frame matters.
fn newest(lines: &Receiver<Read>) -> (Option<String>, bool) {
    let mut last = None;
    for read in lines.try_iter() {
        match read {
            Read::Line(line) => last = Some(line),
            Read::Ended => return (last, true),
        }
    }
    (last, false)
}

impl Drop for DepthStream {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
