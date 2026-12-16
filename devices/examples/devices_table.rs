//! Writes DEVICES.md's table of every device the definitions cover, between its start and end lines.

use std::path::Path;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::table::{END, START, markdown};

fn main() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../DEVICES.md");
    let text = std::fs::read_to_string(&path).expect("DEVICES.md at the top of the repository");
    let (before, rest) = text.split_once(START).expect("DEVICES.md has the table's start line");
    let (_, after) = rest.split_once(END).expect("DEVICES.md has the table's end line");
    let table = markdown(&Definitions::load());
    std::fs::write(&path, format!("{before}{START}\n{table}\n{END}{after}")).expect("DEVICES.md written");
}
