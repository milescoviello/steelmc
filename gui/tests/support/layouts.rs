use serde_json::Value;
use std::sync::LazyLock;
use steelmc_keymap::Keymap;

const X_CODE_FOR_LINUX_0: usize = 8;

/// What an X server with xkeyboard-config 2.46 gave for each layout and variant: every key alone, then with Shift.
pub static RECORDED: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../layouts.json")).expect("the recorded layouts"));

pub fn keymap(name: &str) -> Keymap {
    let codes = RECORDED["codes"].as_array().expect("key codes").iter().map(|c| c.as_u64().unwrap() as usize);
    let recorded = RECORDED["layouts"][name].as_array().unwrap_or_else(|| panic!("no layout called {name}"));
    let mut symbols = vec![0; 2 * 256];
    for (code, pair) in codes.zip(recorded.chunks(2)) {
        for (level, symbol) in pair.iter().enumerate() {
            symbols[2 * (code + X_CODE_FOR_LINUX_0) + level] = symbol.as_u64().unwrap() as u32;
        }
    }
    Keymap::new(0, 2, symbols)
}
