//! Key depth for other programs: UDP datagrams, OSC, and a WebSocket and HTTP server on this machine only.

use crate::Error;
use crate::keys::{SENSORS, printed};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use steelmc_common::{Json, base64, py_repr};
use steelmc_keymap::Keymap;

const OVERLAY_PAGE: &str = include_str!("overlay.html");
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub fn overlay_page(layout: Option<&Keymap>) -> String {
    let names =
        SENSORS.iter().filter_map(|s| Some((s.name, Json::from(printed(s.name, layout)?.to_string().as_str()))));
    OVERLAY_PAGE.replace("PRINTED = {}", &format!("PRINTED = {}", Json::obj(names).dumps()))
}

pub fn host_port(text: &str) -> Result<(String, u16), Error> {
    let bad = || Error::Invalid(format!("{} should look like 127.0.0.1:9000", py_repr(text)));
    let (host, port) = text.rsplit_once(':').ok_or_else(bad)?;
    if host.is_empty() || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    Ok((host.to_owned(), port.parse().map_err(|_| bad())?))
}

pub fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.starts_with("127.") || host == "::1"
}

pub trait Sink {
    fn send(&mut self, message: &Json);
}

pub struct UdpSink {
    socket: UdpSocket,
    target: (String, u16),
}

impl UdpSink {
    pub fn new(target: &str) -> Result<UdpSink, Error> {
        let target = host_port(target)?;
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| Error::Apex(format!("Can't send UDP: {e}")))?;
        Ok(UdpSink { socket, target })
    }
}

impl Sink for UdpSink {
    fn send(&mut self, message: &Json) {
        let _ = self.socket.send_to(message.dumps().as_bytes(), (self.target.0.as_str(), self.target.1));
    }
}

/// An OSC 1.0 message of one float.
pub fn osc_message(address: &str, value: f64) -> Vec<u8> {
    let padded = |data: &[u8]| {
        let mut out = data.to_vec();
        out.extend(std::iter::repeat_n(0, 4 - data.len() % 4));
        out
    };
    let mut out = padded(address.as_bytes());
    out.extend(padded(b",f"));
    out.extend((value as f32).to_be_bytes());
    out
}

/// `/apex/W <mm>` whenever a key's depth changes; `/apex/W/down` and `/apex/W/up <mm/s>` for events.
pub struct OscSink {
    socket: UdpSocket,
    target: (String, u16),
    last: Vec<(String, f64)>,
}

impl OscSink {
    pub fn new(target: &str) -> Result<OscSink, Error> {
        let target = host_port(target)?;
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| Error::Apex(format!("Can't send OSC: {e}")))?;
        Ok(OscSink { socket, target, last: Vec::new() })
    }

    fn post(&self, address: &str, value: f64) {
        let _ = self.socket.send_to(&osc_message(address, value), (self.target.0.as_str(), self.target.1));
    }
}

fn field<'a>(message: &'a Json, name: &str) -> Option<&'a Json> {
    let Json::Obj(pairs) = message else { return None };
    pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

fn float(value: &Json) -> f64 {
    match value {
        Json::Float(f) => *f,
        Json::Int(i) => *i as f64,
        _ => 0.0,
    }
}

impl Sink for OscSink {
    fn send(&mut self, message: &Json) {
        if let (Some(Json::Str(key)), Some(Json::Str(event))) = (field(message, "key"), field(message, "event")) {
            self.post(&format!("/apex/{key}/{event}"), field(message, "velocity").map_or(0.0, float));
            return;
        }
        let Json::Obj(pairs) = message else { return };
        let mut keys: Vec<String> = self.last.iter().map(|(k, _)| k.clone()).collect();
        keys.extend(pairs.iter().map(|(k, _)| k.clone()).filter(|k| !self.last.iter().any(|(l, _)| l == k)));
        for key in keys {
            let value = pairs.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, v)| float(v));
            if self.last.iter().find(|(k, _)| *k == key).map(|(_, v)| *v) != Some(value) {
                match self.last.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = value,
                    None => self.last.push((key.clone(), value)),
                }
                self.post(&format!("/apex/{key}"), value);
            }
        }
    }
}

pub fn ws_accept_value(key: &str) -> String {
    base64(&sha1_smol::Sha1::from(format!("{key}{WS_GUID}")).digest().bytes())
}

/// Web pages could otherwise connect and read keys. Only pages served from this machine may; programs send no Origin.
pub fn origin_allowed(origin: Option<&str>) -> bool {
    let Some(origin) = origin else { return true };
    let after_scheme = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let host_port = after_scheme.split('/').next().unwrap_or("");
    let host = host_port.rsplit_once(':').map_or(host_port, |(host, _)| host);
    ["localhost", "127.0.0.1", "[::1]"].contains(&host)
}

#[derive(Default)]
struct Shared {
    clients: Vec<TcpStream>,
    latest: String,
}

pub struct ServeSink {
    shared: Arc<Mutex<Shared>>,
}

impl ServeSink {
    pub fn new(port: u16) -> Result<ServeSink, Error> {
        ServeSink::with_page(port, OVERLAY_PAGE.to_owned())
    }

    pub fn with_page(port: u16, page: String) -> Result<ServeSink, Error> {
        let page: Arc<str> = page.into();
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| Error::Apex(format!("Can't serve on 127.0.0.1:{port}: {e}")))?;
        let shared = Arc::new(Mutex::new(Shared { latest: "{}".to_owned(), ..Shared::default() }));
        let accepting = Arc::clone(&shared);
        std::thread::spawn(move || {
            for client in listener.incoming().filter_map(Result::ok) {
                let shared = Arc::clone(&accepting);
                let page = Arc::clone(&page);
                std::thread::spawn(move || greet(client, &shared, &page));
            }
        });
        Ok(ServeSink { shared })
    }
}

fn greet(mut client: TcpStream, shared: &Mutex<Shared>, page: &str) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(2)));
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 8192 {
        match client.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => request.extend(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&request).into_owned();
    let headers: Vec<(String, String)> = text
        .split("\r\n")
        .skip(1)
        .map(|line| {
            let (name, value) = line.split_once(':').unwrap_or((line, ""));
            (name.trim().to_lowercase(), value.trim().to_owned())
        })
        .collect();
    let header = |name: &str| headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    if !origin_allowed(header("origin")) {
        let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let Some(key) = header("sec-websocket-key") else {
        let path = text.split(' ').nth(1).unwrap_or("/");
        let latest = shared.lock().map(|s| s.latest.clone()).unwrap_or_default();
        let (body, kind) = if path.split('?').next() == Some("/overlay") {
            (page.to_owned(), "text/html; charset=utf-8")
        } else {
            (latest, "application/json")
        };
        let _ = client.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        );
        return;
    };
    let reply = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        ws_accept_value(key)
    );
    if client.write_all(reply.as_bytes()).is_ok() && client.set_nonblocking(true).is_ok() {
        if let Ok(mut s) = shared.lock() {
            s.clients.push(client);
        }
    }
}

impl Sink for ServeSink {
    fn send(&mut self, message: &Json) {
        let data = message.dumps();
        let mut frame = vec![0x81];
        if data.len() < 126 {
            frame.push(data.len() as u8);
        } else {
            frame.push(126);
            frame.extend((data.len() as u16).to_be_bytes());
        }
        frame.extend(data.as_bytes());
        let Ok(mut shared) = self.shared.lock() else { return };
        shared.latest = data;
        shared.clients.retain_mut(|client| matches!(client.write(&frame), Ok(n) if n == frame.len()));
    }
}

#[cfg(test)]
mod tests {
    use super::{host_port, origin_allowed, osc_message, ws_accept_value};
    use steelmc_hid::hex;

    #[test]
    fn matches_python() {
        // osc_message and ws_accept_value from the Python version
        assert_eq!(hex(&osc_message("/apex/W", 1.65)), "2f617065782f57002c6600003fd33333");
        assert_eq!(
            hex(&osc_message("/apex/SPACE/down", 330.0)),
            "2f617065782f53504143452f646f776e000000002c66000043a50000"
        );
        assert_eq!(hex(&osc_message("/apex/ab", 0.0)), "2f617065782f6162000000002c66000000000000");
        assert_eq!(ws_accept_value("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn the_overlay_names_keys_as_the_layout_does() {
        assert_eq!(super::overlay_page(None), super::OVERLAY_PAGE);
        let mut symbols = vec![0; 2 * 128];
        symbols[2 * (21 + 8)..][..2].copy_from_slice(&[0x7A, 0x5A]);
        let page = super::overlay_page(Some(&steelmc_keymap::Keymap::new(0, 2, symbols)));
        assert!(page.contains(r#"const PRINTED = {"Y": "Z"};"#));
    }

    #[test]
    fn addresses_and_origins() {
        assert_eq!(host_port("127.0.0.1:9000").unwrap(), ("127.0.0.1".to_owned(), 9000));
        assert!(host_port("9000").is_err());
        assert!(host_port("host:").is_err());
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("http://localhost:8765")));
        assert!(origin_allowed(Some("http://127.0.0.1/overlay")));
        assert!(!origin_allowed(Some("https://example.com")));
    }
}
