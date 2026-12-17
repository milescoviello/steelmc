//! Telling games where GameSense is: the `coreProps.json` file Windows games read, in each Wine and Proton prefix.
//! Each file written here is marked as this tool's, and only those are taken away again.

use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// The mark in the files written here.
const MARK: &str = "apex-analog gamesense";

/// Where a game in each Wine or Proton prefix under `home` looks for the address: the default Wine prefix, and each
/// game's prefix in Steam's default library.
pub fn core_props_paths(home: &Path) -> Vec<PathBuf> {
    let mut prefixes = vec![home.join(".wine")];
    for steam in [".local/share/Steam", ".steam/steam"] {
        let compat = home.join(steam).join("steamapps/compatdata");
        let mut found: Vec<PathBuf> = std::fs::read_dir(&compat)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|game| game.path().join("pfx"))
            .collect();
        found.sort();
        prefixes.extend(found);
    }
    let mut seen = Vec::new();
    prefixes
        .into_iter()
        .filter(|prefix| prefix.join("drive_c").is_dir())
        .filter(|prefix| {
            // ~/.steam/steam is usually a link to ~/.local/share/Steam: each prefix once
            let real = std::fs::canonicalize(prefix).unwrap_or_else(|_| prefix.clone());
            let new = !seen.contains(&real);
            seen.push(real);
            new
        })
        .map(|prefix| prefix.join("drive_c/ProgramData/SteelSeries/SteelSeries Engine 3/coreProps.json"))
        .collect()
}

fn ours(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|props| props.get("written_by").and_then(Value::as_str) == Some(MARK))
}

/// Writes the address to each path, leaving alone a file this tool didn't write. The paths written.
pub fn announce(paths: &[PathBuf], address: SocketAddr) -> Vec<PathBuf> {
    let props = json!({ "address": address.to_string(), "written_by": MARK }).to_string();
    paths
        .iter()
        .filter(|path| !path.exists() || ours(path))
        .filter(|path| {
            let made = path.parent().is_none_or(|dir| std::fs::create_dir_all(dir).is_ok());
            made && std::fs::write(path, &props).is_ok()
        })
        .cloned()
        .collect()
}

/// Takes away the files written here, so games see GameSense has gone.
pub fn withdraw(paths: &[PathBuf]) {
    for path in paths.iter().filter(|path| ours(path)) {
        let _ = std::fs::remove_file(path);
    }
}
