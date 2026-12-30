use serde_json::Value;
use std::path::{Path, PathBuf};
use steelmc_devices::{System, cli};
use steelmc_hid::{Hidraw, OpenError};
use support::build;

mod support;

const CONTROL: &str = "usb/2-22/2-22:1.0";

struct Tree(PathBuf);

impl Tree {
    fn with_control_interface_taken(name: &str, driver: Option<&str>) -> Tree {
        let recorded = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json");
        let recorded: Value = serde_json::from_str(&std::fs::read_to_string(recorded).unwrap()).unwrap();
        let base = std::env::temp_dir().join(format!("steelmc-devices-taken-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        build(&base, recorded["systems"]["bench"].as_array().unwrap());
        std::fs::remove_dir_all(base.join("hidraw/hidraw44")).unwrap();
        std::fs::remove_dir_all(base.join(CONTROL).join("0003:1038:1206.002D")).unwrap();
        if let Some(driver) = driver {
            let link = format!("../../../../bus/usb/drivers/{driver}");
            std::os::unix::fs::symlink(link, base.join(CONTROL).join("driver")).unwrap();
        }
        Tree(base)
    }

    fn ran(&self, args: &[&str]) -> (i32, String, String) {
        let system = System {
            usb: self.0.join("usb"),
            hidraw: self.0.join("hidraw"),
            os_release: self.0.join("etc/os-release"),
            kernel: String::new(),
            remembered: self.0.join("devices.json"),
        };
        let open = |_: &Path| -> Result<Hidraw, OpenError> { unreachable!("there is no node to open") };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let args = std::iter::once(&"steelmc-devices").chain(args);
        let status = cli::main_with(args, &system, open, |_| {}, &mut out, &mut err, &mut std::io::empty());
        (status, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_interface_without_a_driver_is_not_called_unplugged() {
    let tree = Tree::with_control_interface_taken("none", None);
    let want = "steelmc-devices: The Apex 350 is plugged in, but the system has no driver on its control interface \
                (00). Another program or its udev rule may have taken it: turn that off, plug the device in again and \
                retry.\n";
    assert_eq!(tree.ran(&["set", "1206", "brightness", "3"]), (1, String::new(), want.to_owned()));
    let (_, report, _) = tree.ran(&["probe", "1206"]);
    let control = "  interface 00: class 03, subclass 00, protocol 00\n    no hidraw node, driver: none\n";
    assert!(report.contains(control), "{report}");
    assert_eq!(report.matches("no hidraw node").count(), 1, "the other interface has one");
}

#[test]
fn an_interface_another_program_has_open_says_so() {
    let tree = Tree::with_control_interface_taken("usbfs", Some("usbfs"));
    let want = "steelmc-devices: Another program has taken the Apex 350's control interface (00) from the system. \
                Close it, plug the device in again and retry.\n";
    assert_eq!(tree.ran(&["show", "1206"]), (1, String::new(), want.to_owned()));
    let (_, report, _) = tree.ran(&["probe", "1206"]);
    assert!(report.contains("    no hidraw node, driver: usbfs\n"), "{report}");
}

#[test]
fn an_unplugged_device_is_still_called_unplugged() {
    let tree = Tree::with_control_interface_taken("unplugged", None);
    let want = "steelmc-devices: The Apex isn't plugged in, or its control interface isn't there.\n";
    assert_eq!(tree.ran(&["show", "1202"]), (1, String::new(), want.to_owned()));
}
