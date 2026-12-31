use std::path::Path;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::table::{END, START, markdown};

fn table_in_devices_md() -> String {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../DEVICES.md")).unwrap();
    let (_, rest) = text.split_once(START).expect("the start line");
    rest.split_once(END).expect("the end line").0.to_owned()
}

#[test]
fn devices_md_has_the_table_the_definitions_make() {
    let made = format!("\n{}\n", markdown(&Definitions::load()));
    assert!(
        table_in_devices_md() == made,
        "DEVICES.md's table is out of date: cargo run -q -p steelmc-devices --example devices_table"
    );
}

#[test]
fn every_device_the_definitions_cover_has_a_row() {
    let table = table_in_devices_md();
    let rows = table.lines().filter(|l| l.starts_with("| ") && !l.starts_with("| Device |")).count();
    assert_eq!(rows, Definitions::load().covered().count());
}

#[test]
fn a_tested_device_says_what_was_tried_when_on_which_firmware_and_what_came_since() {
    let row = table_in_devices_md().lines().find(|l| l.contains("1038:1630")).unwrap().to_owned();
    assert_eq!(
        row,
        "| Apex Pro TKL Wireless (dongle) | 1038:1630 | tested | 3.24.1 | every setting but key colour, on 2026-12-12, \
         firmware 0381 ([#52](https://github.com/milescoviello/steelmc/issues/52)) |"
    );
}

#[test]
fn a_setting_added_after_the_report_counts_as_untried() {
    let definitions = Definitions::load();
    let dongle = definitions.find("1630").unwrap();
    assert!(dongle.tried("actuation"));
    assert!(!dongle.tried("color") && !dongle.tried("color_reset"));
    assert_eq!(dongle.untried(), ["key colour"]);
    let cable = definitions.find("1632").unwrap();
    assert!(!cable.tried("actuation"));
}

#[test]
fn a_setting_the_check_leaves_out_counts_as_untried() {
    let definitions = Definitions::load();
    let apex = definitions.find("1202").unwrap();
    assert!(["brightness", "color", "extra_keys"].iter().all(|setting| apex.tried(setting)));
    assert!(!apex.tried("polling_rate"));
    assert_eq!(apex.untried(), ["the polling rate"]);
}
