//! The tray's alerts and what it shows, from battery readings.

use steelmc_tray::alerts::Alerts;
use steelmc_tray::batteries::{Level, Reading};
use steelmc_tray::view::{icon, lines};

fn mouse(percent: u8, charging: bool) -> Reading {
    Reading { name: "Aerox 9 Wireless".to_owned(), level: Level::Percent { percent, charging } }
}

#[test]
fn a_falling_battery_is_told_at_twenty_and_at_ten_once_each() {
    let mut alerts = Alerts::default();
    let said: Vec<Vec<String>> = [30, 20, 18, 10, 9, 5].into_iter().map(|p| alerts.check(&[mouse(p, false)])).collect();
    let want: Vec<Vec<String>> = vec![
        vec![],
        vec!["Aerox 9 Wireless battery low: 20%".to_owned()],
        vec![],
        vec!["Aerox 9 Wireless battery low: 10%".to_owned()],
        vec![],
        vec![],
    ];
    assert_eq!(said, want);
}

#[test]
fn charging_or_recovering_lets_it_be_told_again() {
    let mut alerts = Alerts::default();
    assert_eq!(alerts.check(&[mouse(15, false)]).len(), 1);
    assert_eq!(alerts.check(&[mouse(15, true)]), Vec::<String>::new(), "charging: nothing to say");
    assert_eq!(alerts.check(&[mouse(15, false)]).len(), 1, "unplugged again while low");
    assert_eq!(alerts.check(&[mouse(24, false)]), Vec::<String>::new(), "not yet recovered");
    assert_eq!(alerts.check(&[mouse(15, false)]), Vec::<String>::new());
    assert_eq!(alerts.check(&[mouse(40, false)]), Vec::<String>::new());
    assert_eq!(alerts.check(&[mouse(15, false)]).len(), 1, "after recovering");
}

#[test]
fn only_a_percentage_can_be_low() {
    let mut alerts = Alerts::default();
    let headset = Reading { name: "Arctis 9 Wireless".to_owned(), level: Level::Volts(3.4) };
    let asleep = Reading { name: "Rival 3".to_owned(), level: Level::Unknown("asleep".to_owned()) };
    assert_eq!(alerts.check(&[headset, asleep]), Vec::<String>::new());
}

#[test]
fn the_tray_shows_a_line_each_and_the_lowest_battery() {
    let readings = [
        mouse(64, true),
        Reading { name: "Arctis 9 Wireless".to_owned(), level: Level::Volts(3.95) },
        Reading { name: "Rival 3".to_owned(), level: Level::Percent { percent: 18, charging: false } },
        Reading { name: "Prime".to_owned(), level: Level::Unknown("it gave no level".to_owned()) },
    ];
    assert_eq!(
        lines(&readings),
        ["Aerox 9 Wireless: 64%, charging", "Arctis 9 Wireless: 3.95 V", "Rival 3: 18%", "Prime: it gave no level"]
    );
    assert_eq!(icon(&readings), "battery-low");
    assert_eq!(icon(&[mouse(8, false)]), "battery-caution");
    assert_eq!(icon(&[mouse(8, true)]), "input-mouse", "charging isn't low");
    assert_eq!(lines(&[]), ["No wireless SteelSeries device found"]);
}
