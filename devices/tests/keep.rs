use serde_json::Value;
use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use steelmc_devices::System;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::keep::Keeper;
use steelmc_hid::{OpenError, Transport};
use support::build;

mod support;

const NOTHING: [String; 0] = [];
const KEYS_ON: [u8; 4] = [0, 2, 0, 2];

type Sent = Rc<RefCell<Vec<Vec<u8>>>>;

struct Keyboard(Sent);

impl Transport for Keyboard {
    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.0.borrow_mut().push(report[..4].to_vec());
        Ok(())
    }

    fn read(&mut self, _len: usize, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }

    fn set_feature(&mut self, _report: &[u8]) -> io::Result<()> {
        unreachable!("it takes output reports")
    }

    fn get_feature(&mut self, _id: u8, _len: usize) -> io::Result<Vec<u8>> {
        unreachable!("it takes output reports")
    }
}

struct Bench {
    folder: PathBuf,
    system: System,
    definitions: Definitions,
    keeper: Keeper,
    sent: Sent,
    locked: bool,
}

impl Bench {
    fn new(name: &str, last_set: &str) -> Bench {
        let recorded = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json");
        let recorded: Value = serde_json::from_str(&std::fs::read_to_string(recorded).unwrap()).unwrap();
        let folder = std::env::temp_dir().join(format!("steelmc-devices-keep-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        build(&folder, recorded["systems"]["bench"].as_array().unwrap());
        let system = System {
            usb: folder.join("usb"),
            hidraw: folder.join("hidraw"),
            os_release: folder.join("etc/os-release"),
            kernel: String::new(),
            remembered: folder.join("devices.json"),
        };
        std::fs::write(&system.remembered, last_set).unwrap();
        let (definitions, keeper) = (Definitions::load(), Keeper::default());
        let bench = Bench { folder, system, definitions, keeper, sent: Sent::default(), locked: false };
        bench.plug_in("7");
        bench
    }

    fn plug_in(&self, address: &str) {
        std::fs::write(self.system.usb.join("2-22/devnum"), address).unwrap();
    }

    fn look(&mut self) -> Vec<String> {
        let (sent, locked) = (self.sent.clone(), self.locked);
        let open = move |node: &Path| {
            if locked { Err(OpenError::Permission(node.to_owned())) } else { Ok(Keyboard(sent.clone())) }
        };
        self.keeper.look(&self.system, &self.definitions, open, |_| {})
    }

    fn sent(&self) -> Vec<Vec<u8>> {
        self.sent.take()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn what_a_keyboard_forgets_is_set_once_at_each_plug_in() {
    let mut bench = Bench::new("replug", r#"{"1206": {"brightness": "3", "extra_keys": "on"}}"#);
    assert_eq!(bench.look(), NOTHING);
    assert_eq!(bench.sent(), [KEYS_ON], "brightness can be saved, so it's left alone");
    bench.look();
    assert_eq!(bench.sent().len(), 0);
    bench.plug_in("8");
    bench.look();
    assert_eq!(bench.sent(), [KEYS_ON]);
    bench.keeper.power_may_have_been_lost();
    bench.look();
    assert_eq!(bench.sent(), [KEYS_ON]);
}

#[test]
fn nothing_is_sent_for_what_was_not_set_or_is_how_it_starts() {
    for (name, last_set) in [
        ("never", "{}"),
        ("off", r#"{"1206": {"extra_keys": "off"}}"#),
        ("another", r#"{"1206": {"polling_rate": "500", "color": "ff0000"}, "1202": {"extra_keys": "on"}}"#),
    ] {
        let mut bench = Bench::new(name, last_set);
        assert_eq!(bench.look(), NOTHING, "{name}");
        assert_eq!(bench.sent().len(), 0, "{name}");
    }
}

#[test]
fn a_keyboard_that_is_not_ready_is_tried_again_and_told_of_once() {
    let mut bench = Bench::new("locked", r#"{"1206": {"extra_keys": "on"}}"#);
    bench.locked = true;
    let said: Vec<usize> = (0..6).map(|_| bench.look().len()).collect();
    assert_eq!(said, [0, 0, 1, 0, 0, 0]);
    bench.locked = false;
    assert_eq!(bench.look(), NOTHING);
    assert_eq!(bench.sent(), [KEYS_ON]);
}
