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

#[test]
fn an_equalizer_takes_one_byte_per_band_in_half_decibels() {
    let gains = "-10,-5,0,0.5,1,2,3,4,5,10";
    let from_ten = [0, 10, 20, 21, 22, 24, 26, 28, 30, 40];
    for (pid, id, packet) in [("12cb", 6, 64), ("12cd", 6, 64), ("2202", 0, 64), ("220a", 0, 64)] {
        let report = padded(packet, &[&[id, 0x33][..], &from_ten].concat());
        assert_eq!(sent(pid, "equalizer", gains), [report], "{pid}");
    }
    for pid in ["1a00", "1a05"] {
        assert_eq!(sent(pid, "equalizer", gains)[0][..12], [&[6, 0x33][..], &from_ten].concat(), "{pid}");
    }
    let from_twelve = from_ten.map(|b| b + 4);
    assert_eq!(sent("12f2", "equalizer", gains)[0][..12], [&[0, 0x33][..], &from_twelve].concat());
}

#[test]
fn a_timer_is_sent_as_its_place_in_the_headsets_list() {
    let minutes = [("never", 0), ("1", 1), ("5", 2), ("10", 3), ("15", 4), ("30", 5), ("60", 6)];
    let timers = [
        ("12cb", "screen_dim_timer", [6, 0x83]),
        ("12cd", "screen_dim_timer", [6, 0x83]),
        ("2244", "sleep", [1, 0xC1]),
        ("2244", "screen_saver", [1, 0x83]),
        ("12e0", "sleep", [6, 0xC1]),
    ];
    for (pid, setting, command) in timers {
        for (typed, place) in minutes {
            assert_eq!(sent(pid, setting, typed)[0][..3], [&command[..], &[place]].concat(), "{pid} {setting} {typed}");
        }
    }
}

#[test]
fn a_nova_7_saves_with_the_report_id_it_uses() {
    for pid in ["2202", "220a"] {
        let on = sent(pid, "bluetooth_on_start", "on");
        assert_eq!(on, [padded(64, &[0, 0xB2, 1]), padded(64, &[0, 0x09])], "{pid}");
    }
}

#[test]
fn a_nova_3_has_no_microphone_volume_below_one() {
    let definitions = Definitions::load();
    let settings = definitions.find("12ec").unwrap().family.get("settings").unwrap();
    let choices = settings.get("mic_volume").unwrap().get("choices").unwrap().as_obj().unwrap();
    assert_eq!(choices.len(), 10);
    assert!(choices.iter().all(|(level, _)| level != "0"));
}
