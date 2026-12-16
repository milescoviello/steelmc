//! The app's quiet daily check: which version to offer in its banner. It looks at most once a day, says nothing when
//! offline or up to date, and Not now hides a version until the next one.

use crate::{API, Kind, Release, World, install_kind, newer};
use std::path::{Path, PathBuf};
use steelmc_common::Json;

const DAY: f64 = 86400.0;

/// `$XDG_STATE_HOME/steelmc/update.json`, or under ~/.local/state.
pub fn state_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").filter(|d| !d.is_empty()).map_or_else(
        || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"),
        PathBuf::from,
    );
    base.join("steelmc").join("update.json")
}

/// The state file, or an empty one when it's missing or unreadable.
fn load(path: &Path) -> Json {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| Json::parse(&text).ok())
        .filter(|state| matches!(state, Json::Obj(_)))
        .unwrap_or(Json::Obj(Vec::new()))
}

fn save(path: &Path, state: &Json) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    std::fs::write(&temp, state.dumps())?;
    std::fs::rename(&temp, path)
}

/// STEELMC_NO_UPDATE_CHECK set to anything turns the check off.
pub fn turned_off() -> bool {
    std::env::var_os("STEELMC_NO_UPDATE_CHECK").is_some_and(|v| !v.is_empty())
}

/// One look: where the state file is, the time (seconds since the epoch), and the install, as `update` takes it.
pub struct Look<'a> {
    pub state_file: &'a Path,
    pub now: f64,
    pub root: &'a Path,
    pub probe: &'a Path,
    pub installed: &'a str,
    pub turned_off: bool,
}

/// The version to offer, or None: turned off, no newer release, already dismissed, or no way to tell (offline, no
/// release yet, a copy that updates another way: git, the AUR helper or by hand). The state file keeps when it last
/// looked, what it found and what was dismissed.
pub fn check_for_app(look: &Look<'_>, world: &mut dyn World) -> Option<String> {
    if look.turned_off {
        return None;
    }
    let (state_file, now) = (look.state_file, look.now);
    let mut state = load(state_file);
    let due = state.get("checked").and_then(Json::as_f64).is_none_or(|checked| now - checked >= DAY);
    if due {
        if matches!(install_kind(look.root, look.probe, world), Kind::Git | Kind::AurGit | Kind::Copy) {
            return None;
        }
        let release = Release::parse(&world.fetch(API, "application/vnd.github+json").ok()?).ok()?;
        state.insert("latest", Json::from(release.version));
        state.insert("checked", Json::from(now));
        save(state_file, &state).ok()?;
    }
    let latest = state.get("latest").and_then(Json::as_str).filter(|l| !l.is_empty())?;
    let dismissed = state.get("dismissed").and_then(Json::as_str) == Some(latest);
    (newer(latest, look.installed) && !dismissed).then(|| latest.to_owned())
}

/// Not now: hide this version's banner until a newer one is out.
pub fn dismiss(state_file: &Path, version: &str) -> std::io::Result<()> {
    let mut state = load(state_file);
    state.insert("dismissed", Json::from(version));
    save(state_file, &state)
}
