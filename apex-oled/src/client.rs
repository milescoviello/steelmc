//! Talking to apex-oledd over its socket: one JSON object a line each way.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;
use steelmc_common::Json;

/// How long the daemon has to answer.
const TIMEOUT: Duration = Duration::from_secs(2);
/// The most of a reply that's read.
const REPLY_LIMIT: usize = 65536;

/// Where the daemon listens: $XDG_RUNTIME_DIR/apex-oledd.sock, or /tmp when that isn't set.
pub fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from).join("apex-oledd.sock")
}

/// Sends one command and returns the daemon's reply, or None when no daemon answers (then callers write to the panel
/// themselves).
pub fn send(path: &Path, message: &Json) -> Option<Json> {
    let mut stream = UnixStream::connect(path).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    stream.write_all(format!("{}\n", message.dumps()).as_bytes()).ok()?;
    let mut reply = Vec::new();
    let mut chunk = [0; 4096];
    while !reply.contains(&b'\n') && reply.len() < REPLY_LIMIT {
        match stream.read(&mut chunk).ok()? {
            0 => break,
            n => reply.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8(reply).ok()?;
    let reply = Json::parse(if text.is_empty() { "{}" } else { &text }).ok()?;
    (reply != Json::Null).then_some(reply)
}
