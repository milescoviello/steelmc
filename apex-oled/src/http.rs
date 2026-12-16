//! A plain-HTTP GET for the model servers the daemon reads on this machine: no TLS, no redirects, no proxies.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// The body of a 2xx answer to GET `url` (`http://host[:port]/path`), or why there isn't one. `limit` bounds the
/// connect and each read and write.
pub fn get(url: &str, limit: Duration) -> Result<String, String> {
    let rest = url.strip_prefix("http://").ok_or_else(|| format!("not an http:// URL: {url}"))?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let path = if path.is_empty() { "/" } else { path };
    let address = if authority.contains(':') { authority.to_owned() } else { format!("{authority}:80") };
    let target = address.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
    let mut stream = TcpStream::connect_timeout(&target, limit).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(limit)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(limit)).map_err(|e| e.to_string())?;
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: {authority}\r\nAccept: application/json\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(|e| e.to_string())?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).map_err(|e| e.to_string())?;
    body(&answer)
}

/// The body of a whole HTTP/1.x answer, when its status is 2xx.
fn body(answer: &[u8]) -> Result<String, String> {
    let split = answer.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no end of headers")?;
    let head = String::from_utf8_lossy(&answer[..split]);
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or_default();
    // any 2xx, as urllib takes them
    if !status.split(' ').nth(1).is_some_and(|code| code.len() == 3 && code.starts_with('2')) {
        return Err(format!("answered {status}"));
    }
    let chunked = lines.any(|l| {
        let (name, value) = l.split_once(':').unwrap_or((l, ""));
        name.eq_ignore_ascii_case("transfer-encoding") && value.trim().eq_ignore_ascii_case("chunked")
    });
    let raw = &answer[split + 4..];
    let bytes = if chunked { unchunk(raw)? } else { raw.to_vec() };
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

/// A chunked body joined up.
fn unchunk(mut raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let end = raw.windows(2).position(|w| w == b"\r\n").ok_or("a cut-off chunk")?;
        let size = String::from_utf8_lossy(&raw[..end]);
        let size = usize::from_str_radix(size.split(';').next().unwrap_or_default().trim(), 16)
            .map_err(|_| format!("a bad chunk size: {size}"))?;
        raw = &raw[end + 2..];
        if size == 0 {
            return Ok(out);
        }
        out.extend_from_slice(raw.get(..size).ok_or("a cut-off chunk")?);
        raw = raw.get(size + 2..).ok_or("a cut-off chunk")?;
    }
}

#[cfg(test)]
mod tests {
    use super::{body, get};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn bodies_plain_and_chunked_and_only_from_a_2xx() {
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"), Ok("{}".to_owned()));
        let chunked =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n{\"a\r\n4;x=1\r\n\": 1\r\n1\r\n}\r\n0\r\n\r\n";
        assert_eq!(body(chunked), Ok("{\"a\": 1}".to_owned()));
        assert_eq!(body(b"HTTP/1.1 401 Unauthorized\r\n\r\nno"), Err("answered HTTP/1.1 401 Unauthorized".to_owned()));
        assert!(body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n{}").is_err());
        assert!(body(b"HTTP/1.1 200 OK\r\n").is_err());
    }

    #[test]
    fn asks_a_server_for_the_path() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let answer = std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            let mut request = [0u8; 512];
            let n = client.read(&mut request).unwrap();
            client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n{\"up\": 1}").unwrap();
            String::from_utf8_lossy(&request[..n]).into_owned()
        });
        let got = get(&format!("http://127.0.0.1:{port}/health"), Duration::from_secs(3));
        assert_eq!(got, Ok("{\"up\": 1}".to_owned()));
        assert!(answer.join().unwrap().starts_with("GET /health HTTP/1.1\r\nHost: 127.0.0.1:"));
        assert!(get("https://127.0.0.1/", Duration::from_secs(1)).is_err());
    }
}
