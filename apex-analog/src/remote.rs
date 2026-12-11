//! The daemon that owns the keyboard: each call gets its own answer, so any number of programs share the keyboard.
//! Frames are one byte (the request, or the answer's status), a little-endian u32 length, then that many bytes.

use crate::{Check, Error, Link};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const OPEN: u8 = 0;
pub const ASK: u8 = 1;
pub const WRITE: u8 = 2;
pub const JOB: u8 = 3;
pub const OFF: u8 = 4;
pub const STATUS: u8 = 5;
pub const QUIT: u8 = 6;
/// The next frame of the keys every streaming program reads; the daemon reads them once for all of them.
pub const FRAME: u8 = 7;

const OK: u8 = 0;
const LOST: u8 = 1;
const NOT_FOUND: u8 = 2;
const DENIED: u8 = 3;

const ASK_TRIES: usize = 10;

/// Whether this program has said that changes on this model are experimental: once, from the side a person watches.
static WARNED: AtomicBool = AtomicBool::new(false);

/// Where the daemon listens.
pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).unwrap_or_else(|| "/tmp".into());
    PathBuf::from(dir).join("apex-analog.sock")
}

/// One connection to the daemon.
pub struct Remote {
    sock: UnixStream,
    /// The last shared frame this connection got, and whether the daemon shares frames at all.
    seen: u64,
    shares: bool,
}

impl Remote {
    pub fn connect(path: &std::path::Path) -> std::io::Result<Remote> {
        let sock = UnixStream::connect(path)?;
        sock.set_read_timeout(Some(Duration::from_secs(15)))?;
        sock.set_write_timeout(Some(Duration::from_secs(15)))?;
        Ok(Remote { sock, seen: 0, shares: true })
    }

    /// One request and its answer.
    pub fn call(&mut self, op: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        let lost = |e: std::io::Error| Error::Disconnected(format!("Lost the apex-analog daemon: {e}"));
        let length = u32::try_from(data.len()).expect("requests are small");
        let mut frame = Vec::with_capacity(5 + data.len());
        frame.push(op);
        frame.extend(length.to_le_bytes());
        frame.extend(data);
        self.sock.write_all(&frame).map_err(lost)?;
        let mut head = [0; 5];
        self.sock.read_exact(&mut head).map_err(lost)?;
        let mut reply = vec![0; u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize];
        self.sock.read_exact(&mut reply).map_err(lost)?;
        if head[0] == OK {
            return Ok(reply);
        }
        let message = String::from_utf8_lossy(&reply).into_owned();
        Err(match head[0] {
            LOST => Error::Disconnected(message),
            NOT_FOUND => Error::NotFound(message),
            DENIED => Error::AccessDenied(message),
            _ => Error::Apex(message),
        })
    }
}

impl Link for Remote {
    fn ask(&mut self, payload: &[u8], valid: Check) -> Result<Vec<u8>, Error> {
        for _ in 0..ASK_TRIES {
            let reply = self.call(ASK, payload)?;
            if !reply.is_empty() && valid.is_none_or(|check| check(&reply)) {
                return Ok(reply);
            }
        }
        Err(Error::Disconnected("The keyboard stopped answering.".to_owned()))
    }

    fn write(&mut self, payload: &[u8]) -> Result<(), Error> {
        self.call(WRITE, payload).map(|_| ()) // the daemon leaves the gap, so nobody else's command lands in it
    }

    fn experimental(&mut self, model: &str) {
        if !WARNED.swap(true, Ordering::Relaxed) {
            eprintln!("{}", crate::keyboard::experimental_note(model));
        }
    }

    fn frame(&mut self, banks: &[u8], hz: f64) -> Result<Option<Vec<Vec<u8>>>, Error> {
        if !self.shares {
            return Ok(None);
        }
        let mut data = (hz as f32).to_le_bytes().to_vec();
        data.extend(self.seen.to_le_bytes());
        data.extend(banks);
        let reply = match self.call(FRAME, &data) {
            Ok(reply) => reply,
            Err(Error::Apex(_)) => {
                self.shares = false; // a daemon from before shared frames: ask bank by bank
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        let odd = || Error::Apex("The apex-analog daemon answered oddly.".to_owned());
        let (seq, mut rest) = reply.split_first_chunk::<8>().ok_or_else(odd)?;
        let mut replies = Vec::new();
        for &bank in banks {
            let [number, length, tail @ ..] = rest else { return Err(odd()) };
            let length = usize::from(*length);
            if *number != bank || tail.len() < length {
                return Err(odd());
            }
            replies.push(tail[..length].to_vec());
            rest = &tail[length..];
        }
        self.seen = u64::from_le_bytes(*seq);
        Ok(Some(replies))
    }
}

#[cfg(test)]
mod tests {
    use super::{ASK, FRAME, Remote};
    use crate::{Error, Link};
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;

    /// Requests or answers: (op or status, bytes).
    type Frames = Vec<(u8, Vec<u8>)>;

    /// A daemon that answers each request from a script of (status, reply), and returns what it was asked.
    fn daemon(script: Frames) -> (std::path::PathBuf, std::thread::JoinHandle<Frames>) {
        let path = std::env::temp_dir().join(format!("apex-analog-remote-{}-{}", std::process::id(), script.len()));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        let handle = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            for (status, reply) in script {
                let mut head = [0; 5];
                conn.read_exact(&mut head).unwrap();
                let mut data = vec![0; u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize];
                conn.read_exact(&mut data).unwrap();
                seen.push((head[0], data));
                conn.write_all(&[status]).unwrap();
                conn.write_all(&(reply.len() as u32).to_le_bytes()).unwrap();
                conn.write_all(&reply).unwrap();
            }
            seen
        });
        (path, handle)
    }

    #[test]
    fn asks_until_a_reply_fits_and_maps_errors() {
        let (path, handle) = daemon(vec![
            (0, vec![]),
            (0, vec![9]),
            (0, vec![0xE2, 3]),
            (1, b"unplugged".to_vec()),
            (2, b"gone".to_vec()),
        ]);
        let mut remote = Remote::connect(&path).unwrap();
        assert_eq!(remote.ask(&[0xE2], Some(&|r: &[u8]| r[0] == 0xE2)).unwrap(), [0xE2, 3]);
        assert_eq!(remote.ask(&[0xE2], None), Err(Error::Disconnected("unplugged".to_owned())));
        assert_eq!(remote.call(ASK, &[0xE2]), Err(Error::NotFound("gone".to_owned())));
        let seen = handle.join().unwrap();
        assert_eq!(seen.len(), 5);
        assert!(seen.iter().all(|(op, data)| *op == ASK && data == &[0xE2]));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_daemon_without_shared_frames_means_asking_bank_by_bank() {
        let (path, handle) = daemon(vec![(4, b"unknown request 7".to_vec()), (0, vec![0xE2, 3])]);
        let mut remote = Remote::connect(&path).unwrap();
        assert_eq!(remote.frame(&[1, 2], 60.0), Ok(None));
        assert_eq!(remote.frame(&[1, 2], 60.0), Ok(None), "asked once only");
        assert_eq!(remote.call(ASK, &[0xE2]).unwrap(), [0xE2, 3]);
        let seen = handle.join().unwrap();
        assert_eq!(seen[0].0, FRAME);
        assert_eq!(seen[0].1, [&60f32.to_le_bytes()[..], &[0; 8], &[1, 2]].concat());
        std::fs::remove_file(&path).unwrap();
    }
}
