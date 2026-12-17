//! GameSense served: requests over HTTP, the colours sent to the keyboard, and the files that tell games where it is.

use apex_analog::Error;
use apex_analog::gamesense::discovery::{announce, core_props_paths, withdraw};
use apex_analog::gamesense::paint::{Colours, Painter};
use apex_analog::gamesense::serve::Server;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};

/// Sends one request and returns the status and body.
fn request(address: SocketAddr, head: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(address).unwrap();
    let text = format!(
        "{head}\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(text.as_bytes()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let status = reply.split(' ').nth(1).unwrap().parse().unwrap();
    (status, reply.split("\r\n\r\n").nth(1).unwrap_or_default().to_owned())
}

fn post(address: SocketAddr, path: &str, body: &Value) -> (u16, String) {
    request(address, &format!("POST {path} HTTP/1.1"), &body.to_string())
}

#[test]
fn a_game_posts_events_and_the_keys_light() {
    let server = Server::start(0).unwrap();
    let address = server.address();
    assert!(address.ip().is_loopback());
    let handler = json!({"device-type": "rgb-per-key-zones", "zone": "w", "mode": "color", "color": {"red": 1, "green": 2, "blue": 3}});
    assert_eq!(post(address, "/bind_game_event", &json!({"game": "G", "event": "E", "handlers": [handler]})).0, 200);
    assert!(server.lighting().is_none(), "nothing shows before an event");
    assert_eq!(
        post(address, "/game_event", &json!({"game": "G", "event": "E", "data": {"value": 1}})),
        (200, "{}".to_owned())
    );
    assert_eq!(server.lighting().unwrap(), [(0x1A, [1, 2, 3])]);
    let (status, body) = post(address, "/game_event", &json!({"game": "G"}));
    assert_eq!((status, body.contains("Game or event string not specified")), (400, true));
}

#[test]
fn web_pages_and_other_methods_are_turned_away() {
    let server = Server::start(0).unwrap();
    let from_a_site = "POST /game_heartbeat HTTP/1.1\r\nOrigin: https://example.com";
    assert_eq!(request(server.address(), from_a_site, r#"{"game": "G"}"#).0, 403);
    assert_eq!(request(server.address(), "GET /game_heartbeat HTTP/1.1", "").0, 405);
}

#[derive(Default)]
struct Sent {
    calls: Vec<String>,
}

impl Colours for Sent {
    fn set(&mut self, keys: &[(u8, [u8; 3])]) -> Result<(), Error> {
        self.calls.push(format!("set {keys:?}"));
        Ok(())
    }

    fn own(&mut self) -> Result<(), Error> {
        self.calls.push("own".to_owned());
        Ok(())
    }
}

#[test]
fn only_changed_keys_are_sent_and_the_own_lighting_comes_back_once() {
    let (mut painter, mut sent) = (Painter::default(), Sent::default());
    painter.update(Some(vec![(0x1A, [1, 1, 1]), (0x04, [2, 2, 2])]), &mut sent).unwrap();
    painter.update(Some(vec![(0x1A, [1, 1, 1]), (0x04, [2, 2, 2])]), &mut sent).unwrap();
    painter.update(Some(vec![(0x1A, [1, 1, 1]), (0x04, [3, 3, 3])]), &mut sent).unwrap();
    painter.update(None, &mut sent).unwrap();
    painter.update(None, &mut sent).unwrap();
    assert_eq!(sent.calls, ["set [(26, [1, 1, 1]), (4, [2, 2, 2])]", "set [(4, [3, 3, 3])]", "own"]);
}

fn home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("apex-analog-gamesense-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    home
}

fn props(prefix: &Path) -> PathBuf {
    prefix.join("drive_c/ProgramData/SteelSeries/SteelSeries Engine 3/coreProps.json")
}

#[test]
fn every_wine_and_proton_prefix_is_told_once_and_only_our_files_go_again() {
    let home = home("prefixes");
    let (wine, proton) = (home.join(".wine"), home.join(".local/share/Steam/steamapps/compatdata/570/pfx"));
    for prefix in [&wine, &proton] {
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
    }
    std::fs::create_dir_all(home.join(".steam")).unwrap();
    std::os::unix::fs::symlink(home.join(".local/share/Steam"), home.join(".steam/steam")).unwrap();
    // a prefix with Engine's own file in it
    let other = home.join(".local/share/Steam/steamapps/compatdata/730/pfx");
    std::fs::create_dir_all(props(&other).parent().unwrap()).unwrap();
    std::fs::write(props(&other), r#"{"address": "127.0.0.1:1"}"#).unwrap();

    let paths = core_props_paths(&home);
    assert_eq!(paths, [props(&wine), props(&proton), props(&other)], "the Steam link isn't counted twice");
    let address: SocketAddr = "127.0.0.1:51248".parse().unwrap();
    let written = announce(&paths, address);
    assert_eq!(written, [props(&wine), props(&proton)]);
    let read: Value = serde_json::from_str(&std::fs::read_to_string(props(&proton)).unwrap()).unwrap();
    assert_eq!(read["address"], "127.0.0.1:51248");
    withdraw(&paths);
    assert!(!props(&wine).exists() && !props(&proton).exists());
    assert_eq!(std::fs::read_to_string(props(&other)).unwrap(), r#"{"address": "127.0.0.1:1"}"#);
}
