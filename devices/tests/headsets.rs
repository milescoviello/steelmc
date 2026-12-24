use std::io;
use std::path::PathBuf;
use std::time::Duration;
use steelmc_devices::System;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::gear::Gear;
use steelmc_hid::Transport;

#[derive(Default)]
struct Sent(Vec<Vec<u8>>);

impl Transport for Sent {
    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.0.push(report.to_vec());
        Ok(())
    }
    fn read(&mut self, _: usize, _: Duration) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn set_feature(&mut self, _: &[u8]) -> io::Result<()> {
        unreachable!("these headsets take output reports")
    }
    fn get_feature(&mut self, _: u8, _: usize) -> io::Result<Vec<u8>> {
        unreachable!("these headsets take output reports")
    }
}

fn sent(pid: &str, setting: &str, value: &str) -> Vec<Vec<u8>> {
    let definitions = Definitions::load();
    let nowhere = PathBuf::from("/nonexistent");
    let system = System {
        usb: nowhere.clone(),
        hidraw: nowhere.clone(),
        os_release: nowhere.clone(),
        kernel: String::new(),
        remembered: nowhere,
    };
    let mut device = Sent::default();
    let covered = definitions.find(pid).expect("a covered product");
    Gear::new(&mut device, pid, covered, &system, |_| {}).apply(setting, Some(value)).unwrap();
    device.0
}

fn padded(length: usize, bytes: &[u8]) -> Vec<u8> {
    let mut report = bytes.to_vec();
    report.resize(length, 0);
    report
}

#[test]
fn high_gain_is_two_and_low_gain_one() {
    for pid in ["12cb", "12cd"] {
        assert_eq!(sent(pid, "high_gain", "on"), [padded(64, &[6, 0x27, 2])]);
        assert_eq!(sent(pid, "high_gain", "off"), [padded(64, &[6, 0x27, 1])]);
    }
    assert_eq!(sent("1280", "high_gain", "on"), [padded(65, &[0, 0x27, 2])]);
}

#[test]
fn the_gamedac_gets_its_own_commands_without_a_report_id() {
    assert_eq!(sent("1280", "sidetone", "high"), [padded(65, &[0, 0x39, 3])]);
    assert_eq!(sent("1280", "eq_preset", "4"), [padded(65, &[0, 0x2E, 4])]);
    assert_eq!(sent("1280", "line_out_mode", "2"), [padded(65, &[0, 0x43, 2])]);
}

#[test]
fn an_arctis_5_setting_is_written_then_applied() {
    let apply = padded(39, &[4, 0x40, 1, 0x11, 0x54, 0x9B]);
    for pid in ["1250", "1251", "12a8", "12aa", "1252"] {
        let enable = padded(39, &[4, 0x40, 1, 0x11, 0x51, 0x84]);
        let half = padded(39, &[4, 0x40, 2, 0x12, 0xC6, 0xDE, 0x3F]);
        assert_eq!(sent(pid, "sidetone", "50"), [enable, half, apply.clone()], "{pid}");
        let quieter = padded(39, &[4, 0x40, 2, 0x10, 0x10, 0xF6, 0xF6]);
        assert_eq!(sent(pid, "mic_volume", "-10"), [quieter, apply.clone()], "{pid}");
    }
}

#[test]
fn only_the_arctis_7_is_treated_as_one() {
    let definitions = Definitions::load();
    let family = |pid: &str| definitions.find(pid).unwrap().family.get("family").unwrap().py_str();
    assert_eq!(["1260", "12ad"].map(family), ["arctis_7", "arctis_7"]);
    assert_eq!(["1252", "1280"].map(family), ["arctis_5", "arctis_pro_gamedac"]);
}
