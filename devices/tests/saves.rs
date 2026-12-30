use serde_json::Value;
use std::io;
use std::path::Path;
use std::time::Duration;
use steelmc_devices::{System, cli};
use steelmc_hid::Transport;
use support::build;

mod support;

struct Keyboard<'a>(&'a mut Vec<Vec<u8>>);

impl Transport for Keyboard<'_> {
    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.0.push(report.to_vec());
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

struct Ran {
    status: i32,
    out: String,
    err: String,
    sent: Vec<Vec<u8>>,
}

fn ran(name: &str, args: &[&str], answer: &str) -> Ran {
    let recorded = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json");
    let recorded: Value = serde_json::from_str(&std::fs::read_to_string(recorded).unwrap()).unwrap();
    let base = std::env::temp_dir().join(format!("steelmc-devices-saves-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    build(&base, recorded["systems"]["bench"].as_array().unwrap());
    let system = System {
        usb: base.join("usb"),
        hidraw: base.join("hidraw"),
        os_release: base.join("etc/os-release"),
        kernel: String::new(),
        remembered: base.join("devices.json"),
    };
    let (mut sent, mut out, mut err) = (Vec::new(), Vec::new(), Vec::new());
    let args = ["steelmc-devices", "set", "1206"].iter().chain(args);
    let keyboard = Keyboard(&mut sent);
    let open = move |_: &Path| Ok(keyboard);
    let status = cli::main_with(args, &system, open, |_| {}, &mut out, &mut err, &mut answer.as_bytes());
    let _ = std::fs::remove_dir_all(&base);
    Ran { status, out: String::from_utf8(out).unwrap(), err: String::from_utf8(err).unwrap(), sent }
}

const QUESTION: &str = "The Apex 350 saves a new polling_rate to its memory at once, with everything else set on it \
                        now. Go on? [y/N] ";

#[test]
fn a_setting_the_device_saves_by_itself_is_sent_only_after_a_yes() {
    for (name, answer) in [("no", "n\n"), ("enter", "\n"), ("nobody", "")] {
        let ran = ran(name, &["polling_rate", "500"], answer);
        assert_eq!((ran.status, ran.out.as_str(), ran.sent.len()), (1, "", 0), "{name}");
        assert_eq!(ran.err, format!("{QUESTION}steelmc-devices: nothing was sent.\n"));
    }
    let ran = ran("yes", &["polling_rate", "500"], "y\n");
    assert_eq!((ran.status, ran.err.as_str()), (0, QUESTION));
    assert_eq!(ran.sent.len(), 1);
    assert_eq!(ran.sent[0][..4], [0, 4, 0, 2]);
    assert!(ran.out.ends_with("The device saved it, with everything else set on it now.\n"), "{}", ran.out);
}

#[test]
fn yes_beforehand_and_other_settings_are_not_asked_about() {
    let rate = ran("flag", &["polling_rate", "500", "--yes"], "");
    assert_eq!((rate.status, rate.err.as_str(), rate.sent.len()), (0, "", 1));
    let brightness = ran("other", &["brightness", "3"], "");
    assert_eq!((brightness.status, brightness.err.as_str(), brightness.sent.len()), (0, "", 5));
    assert!(brightness.out.contains("It lasts until the device loses power."), "{}", brightness.out);
}

#[test]
fn a_setting_that_saving_leaves_out_says_so() {
    let keys = ran("extra", &["extra_keys", "on"], "");
    assert_eq!((keys.status, keys.err.as_str(), keys.sent.len()), (0, "", 1));
    assert_eq!((keys.sent[0].len(), &keys.sent[0][..4]), (33, &[0, 2, 0, 2][..]));
    assert!(keys.out.ends_with("It lasts until the device loses power, and save doesn't keep it.\n"), "{}", keys.out);
    assert_eq!(ran("extra-off", &["extra_keys", "off"], "").sent[0][..4], [0, 2, 0, 1]);
}

#[test]
fn a_value_it_does_not_take_is_refused_without_a_question() {
    let ran = ran("value", &["polling_rate", "300"], "y\n");
    assert_eq!((ran.status, ran.sent.len()), (1, 0));
    assert!(!ran.err.contains("Go on?"), "{}", ran.err);
}
