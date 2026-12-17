//! GameSense over HTTP, on 127.0.0.1 only: each request a game posts is answered from the shared state, one request a
//! connection. Web pages from other sites are turned away; games send no Origin.

use super::screen::Shown;
use super::{GameSense, Reply};
use crate::Error;
use crate::lights::Rgb;
use crate::net::origin_allowed;
use serde_json::json;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The most a request may hold: a bitmap or a screen image is a few kilobytes.
const LIMIT: usize = 1 << 20;

pub struct Server {
    state: Arc<Mutex<GameSense>>,
    started: Instant,
    address: SocketAddr,
}

impl Server {
    /// Listens on 127.0.0.1:`port`, or a free port for 0.
    pub fn start(port: u16) -> Result<Server, Error> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| Error::Apex(format!("Can't serve GameSense on 127.0.0.1:{port}: {e}")))?;
        let address = listener.local_addr().map_err(|e| Error::Apex(format!("Can't serve GameSense: {e}")))?;
        let state = Arc::new(Mutex::new(GameSense::default()));
        let started = Instant::now();
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for client in listener.incoming().filter_map(Result::ok) {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || answer(client, &shared, started));
            }
        });
        Ok(Server { state, started, address })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Seconds since it started, the clock games' events are timed by.
    pub fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Every key's colour for the game showing now, or None when none is.
    pub fn lighting(&self) -> Option<Vec<(u8, Rgb)>> {
        self.state.lock().ok()?.lighting(self.now())
    }

    /// What the game showing puts on the screen now, or None.
    pub fn screen(&self) -> Option<Shown> {
        self.state.lock().ok()?.screen(self.now())
    }
}

/// What the server needs of a request.
struct Request {
    method: String,
    path: String,
    origin: Option<String>,
    body: String,
}

fn answer(mut client: TcpStream, state: &Mutex<GameSense>, started: Instant) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(2)));
    let Some(request) = read_request(&mut client) else { return };
    let refuse = |status, why: &str| Reply { status, body: json!({ "error": why }).to_string() };
    let reply = if !origin_allowed(request.origin.as_deref()) {
        refuse(403, "Only programs on this computer may send events")
    } else if request.method != "POST" {
        refuse(405, "GameSense takes POST requests")
    } else {
        match state.lock() {
            Ok(mut gs) => gs.handle(&request.path, &request.body, started.elapsed().as_secs_f64()),
            Err(_) => refuse(500, "The GameSense state is broken"),
        }
    };
    let reason = match reply.status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reply.status,
        reply.body.len()
    );
    let _ = client.write_all(head.as_bytes()).and_then(|()| client.write_all(reply.body.as_bytes()));
}

/// The request line, the Origin header and the body, as far as Content-Length says. None for anything that isn't a
/// whole request within the limit.
fn read_request(client: &mut TcpStream) -> Option<Request> {
    let mut data = Vec::new();
    let mut chunk = [0; 4096];
    let end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = client.read(&mut chunk).ok().filter(|n| *n > 0 && data.len() < LIMIT)?;
        data.extend(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, path) = (first.next()?.to_owned(), first.next()?.split('?').next()?.to_owned());
    let header = |name: &str| {
        head.split("\r\n").skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim().to_owned())
        })
    };
    let length: usize = header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
    if length > LIMIT {
        return None;
    }
    while data.len() < end + length {
        let n = client.read(&mut chunk).ok().filter(|n| *n > 0)?;
        data.extend(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&data[end..end + length]).into_owned();
    Some(Request { method, path, origin: header("origin"), body })
}
