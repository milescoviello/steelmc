//! Where apex-analog keeps its settings and state, and how it writes them: privately, and all at once.

use serde_json::Value;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use steelmc_common::Json;

fn base(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable).filter(|v| !v.is_empty()).map_or_else(|| home().join(fallback), PathBuf::from)
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// Where settings, state and runtime files go: the XDG folders, or their usual places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub config: PathBuf,
    pub state: PathBuf,
    pub runtime: PathBuf,
}

impl Paths {
    pub fn from_env() -> Paths {
        Paths {
            config: base("XDG_CONFIG_HOME", ".config"),
            state: base("XDG_STATE_HOME", ".local/state"),
            runtime: runtime_dir(),
        }
    }

    /// `~/.config/apex-analog/NAME`.
    pub fn config(&self, name: &str) -> PathBuf {
        self.config.join("apex-analog").join(name)
    }

    /// `~/.local/state/apex-analog/NAME`.
    pub fn state(&self, name: &str) -> PathBuf {
        self.state.join("apex-analog").join(name)
    }

    /// `~/.config/autostart/apex-analog.desktop`.
    pub fn autostart(&self) -> PathBuf {
        self.config.join("autostart").join("apex-analog.desktop")
    }

    /// `~/.config/systemd/user/apex-analog.service`, the systemd user unit that runs the daemon.
    pub fn unit(&self) -> PathBuf {
        self.config.join("systemd/user/apex-analog.service")
    }

    /// The link that enables the unit at login, where `systemctl --user enable` puts it.
    pub fn unit_enabled(&self) -> PathBuf {
        self.config.join("systemd/user/default.target.wants/apex-analog.service")
    }

    /// The daemon's socket.
    pub fn socket(&self) -> PathBuf {
        self.runtime.join("apex-analog.sock")
    }
}

/// Where the daemon's socket and its jobs' logs live.
pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

/// A JSON file's contents, or an empty object when there's no file.
pub fn load_json(path: &Path) -> std::io::Result<Value> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(std::io::Error::other),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Object(serde_json::Map::new())),
        Err(e) => Err(e),
    }
}

/// Writes JSON readable only by this user, replacing the file in one step so a reader never sees half of it.
pub fn write_private(path: &Path, data: &Json) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temporary = path.with_extension(format!(
        "{}tmp",
        path.extension().map_or_else(String::new, |e| format!("{}.", e.to_string_lossy()))
    ));
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&temporary)?;
    file.write_all(data.dumps().as_bytes())?;
    std::fs::rename(&temporary, path)
}

/// A JSON value from a file, in the form the tools write.
pub fn to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Number(n) => n.as_i64().map_or_else(|| Json::Float(n.as_f64().unwrap_or(f64::NAN)), Json::Int),
        Value::String(s) => Json::Str(s.clone()),
        Value::Array(items) => Json::List(items.iter().map(to_json).collect()),
        Value::Object(map) => Json::obj(map.iter().map(|(k, v)| (k.as_str(), to_json(v)))),
    }
}

/// A JSON value as Python prints the value it decodes to.
pub fn value_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        Value::Number(n) => {
            n.as_i64().map_or_else(|| steelmc_common::float_repr(n.as_f64().unwrap_or(0.0)), |i| i.to_string())
        }
        Value::String(s) => steelmc_common::py_repr(s),
        Value::Array(items) => format!("[{}]", items.iter().map(value_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(map) => {
            format!(
                "{{{}}}",
                map.iter()
                    .map(|(k, v)| format!("{}: {}", steelmc_common::py_repr(k), value_repr(v)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{load_json, to_json, write_private};
    use steelmc_common::Json;

    #[test]
    fn writes_privately_and_reads_back() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("apex-analog-config-{}", std::process::id()));
        let path = dir.join("nested/daemon.json");
        assert_eq!(load_json(&path).unwrap(), serde_json::json!({}));
        let data =
            Json::obj([("lights", Json::List(vec!["lights".into(), "--keep".into()])), ("recording", true.into())]);
        write_private(&path, &data).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"lights": ["lights", "--keep"], "recording": true}"#);
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(to_json(&load_json(&path).unwrap()).dumps(), data.dumps());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
