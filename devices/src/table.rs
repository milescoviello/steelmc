//! DEVICES.md's table of every device the definitions cover, and how sure each one is.

use crate::definitions::{Covered, Definitions};
use std::fmt::Write;
use steelmc_common::Json;

/// The lines around the generated table in DEVICES.md.
pub const START: &str = "<!-- the table below is made by: cargo run -q -p steelmc-devices --example devices_table -->";
pub const END: &str = "<!-- end of the made table -->";

const ISSUES: &str = "https://github.com/milescoviello/steelmc/issues/";

/// Each kind's heading, in the order they're listed.
const KINDS: [(&str, &str); 8] = [
    ("keyboard", "Keyboards"),
    ("mouse", "Mice"),
    ("headset", "Headsets"),
    ("mousepad", "Mousepads"),
    ("microphone", "Microphones"),
    ("speakers", "Speakers"),
    ("lighting", "Lighting"),
    ("accessory", "Accessories"),
];

/// A section per kind, each a table in definition order.
pub fn markdown(definitions: &Definitions) -> String {
    let mut out = String::new();
    for (kind, heading) in kinds(definitions) {
        let rows: Vec<String> = definitions.covered().filter(|(_, c)| kind_of(c) == kind).map(row).collect();
        let _ = write!(out, "\n### {heading} ({})\n\n", rows.len());
        out.push_str("| Device | USB ID | Changes | Firmware read | Tried on a real one |\n|---|---|---|---|---|\n");
        out.push_str(&rows.concat());
    }
    out
}

/// The kinds the definitions have: the known ones in their order, then any other under its own name.
fn kinds(definitions: &Definitions) -> Vec<(String, String)> {
    let mut found: Vec<String> = Vec::new();
    for (_, covered) in definitions.covered() {
        let kind = kind_of(&covered);
        if !found.contains(&kind) {
            found.push(kind);
        }
    }
    let rank = |kind: &str| KINDS.iter().position(|(k, _)| *k == kind).unwrap_or(KINDS.len());
    found.sort_by_key(|kind| rank(kind));
    found
        .into_iter()
        .map(|kind| {
            let heading = KINDS.iter().find(|(k, _)| *k == kind).map_or_else(|| kind.clone(), |(_, h)| (*h).to_owned());
            (kind, heading)
        })
        .collect()
}

fn kind_of(covered: &Covered<'_>) -> String {
    covered.family.get("kind").map(Json::py_str).unwrap_or_default()
}

fn row((pid, covered): (&str, Covered<'_>)) -> String {
    let text = |key: &str| covered.product.get(key).filter(|v| v.truthy()).map(Json::py_str);
    let name = covered.name().replace('|', "\\|");
    let firmware = text("firmware_checked").unwrap_or_else(|| "not read".to_owned());
    let (changes, tried) = match text("tested_in") {
        Some(report) => {
            ("tested".to_owned(), tried(&report, text("tested_on"), text("tested_firmware"), &covered.untried()))
        }
        None => (covered.family.get("changes").map(Json::py_str).unwrap_or_default(), "not yet".to_owned()),
    };
    format!("| {name} | 1038:{pid} | {changes} | {firmware} | {tried} |\n")
}

/// "every setting, on 2026-12-12, firmware 0381 (#52)", the report linked, and the settings added since, which it
/// didn't cover.
fn tried(report: &str, on: Option<String>, firmware: Option<String>, added: &[String]) -> String {
    let link = match report.strip_prefix('#') {
        Some(number) => format!("[{report}]({ISSUES}{number})"),
        None => report.to_owned(),
    };
    let mut words = vec![match added {
        [] => "every setting".to_owned(),
        added => format!("every setting but {}", added.join(" and ")),
    }];
    words.extend(on.map(|date| format!("on {date}")));
    words.extend(firmware.map(|version| format!("firmware {version}")));
    format!("{} ({link})", words.join(", "))
}
