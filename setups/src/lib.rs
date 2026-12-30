pub mod follow;
pub mod mice;

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use steelmc_focus::Window;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mouse {
    pub setups: BTreeMap<String, Value>,
    pub apps: Vec<App>,
    pub otherwise: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    pub app: String,
    pub title: String,
    pub name: String,
    pub setup: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub mice: BTreeMap<String, Mouse>,
}

impl App {
    fn is_for(&self, window: &Window) -> bool {
        let app = self.app.is_empty() || self.app.eq_ignore_ascii_case(&window.app);
        app && window.title.to_lowercase().contains(&self.title.to_lowercase())
    }

    fn read(value: &Value) -> App {
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
        App {
            app: text("app"),
            title: text("window"),
            name: text("name"),
            setup: value["setup"].as_str().map(str::to_owned),
        }
    }

    fn write(&self) -> Value {
        let mut out = Map::new();
        for (key, text) in [("app", &self.app), ("window", &self.title), ("name", &self.name)] {
            if !text.is_empty() {
                out.insert(key.to_owned(), Value::from(text.as_str()));
            }
        }
        if let Some(setup) = &self.setup {
            out.insert("setup".to_owned(), Value::from(setup.as_str()));
        }
        Value::Object(out)
    }
}

impl Mouse {
    pub fn for_window(&self, window: &Window) -> Option<&str> {
        let app = self.apps.iter().find(|app| app.is_for(window));
        app.map_or(self.otherwise.as_deref(), |app| app.setup.as_deref())
    }

    fn read(value: &Value) -> Mouse {
        let setups = value["setups"].as_object().into_iter().flatten();
        Mouse {
            setups: setups.map(|(name, setup)| (name.clone(), setup.clone())).collect(),
            apps: value["apps"].as_array().into_iter().flatten().map(App::read).collect(),
            otherwise: value["otherwise"].as_str().map(str::to_owned),
        }
    }

    fn write(&self) -> Value {
        let apps: Vec<Value> = self.apps.iter().map(App::write).collect();
        json!({"setups": self.setups, "apps": apps, "otherwise": self.otherwise})
    }
}

pub fn path() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"), PathBuf::from);
    config.join("steelmc/mouse-setups.json")
}

impl Store {
    pub fn load(path: &Path) -> Result<Store, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Store::default()),
            Err(e) => return Err(format!("Couldn't read {}: {e}", path.display())),
        };
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{} has a mistake in it: {e}. Fix it or move it away.", path.display()))?;
        let mice = value.as_object().into_iter().flatten();
        Ok(Store { mice: mice.map(|(id, mouse)| (id.clone(), Mouse::read(mouse))).collect() })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let mice: Map<String, Value> = self.mice.iter().map(|(id, mouse)| (id.clone(), mouse.write())).collect();
        let text = serde_json::to_string_pretty(&Value::Object(mice)).expect("a Value is JSON");
        let unfinished = path.with_extension("json.tmp");
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        written
            .and_then(|()| std::fs::write(&unfinished, text))
            .and_then(|()| std::fs::rename(&unfinished, path))
            .map_err(|e| format!("Couldn't write {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::{App, Mouse, Store};
    use serde_json::json;
    use steelmc_focus::Window;

    fn window(app: &str, title: &str) -> Window {
        Window { app: app.to_owned(), title: title.to_owned() }
    }

    fn mouse() -> Mouse {
        let app = |app: &str, title: &str, setup: Option<&str>| App {
            app: app.to_owned(),
            title: title.to_owned(),
            name: String::new(),
            setup: setup.map(str::to_owned),
        };
        Mouse {
            setups: [("Game".to_owned(), json!([["sensitivity", "800"]]))].into(),
            apps: vec![app("steam_app_1", "", Some("Game")), app("", "youtube", None)],
            otherwise: Some("Desk".to_owned()),
        }
    }

    #[test]
    fn the_first_app_that_fits_decides() {
        let mouse = mouse();
        assert_eq!(mouse.for_window(&window("Steam_App_1", "BeamNG")), Some("Game"));
        assert_eq!(mouse.for_window(&window("firefox", "A video - YouTube")), None, "left as it is");
        assert_eq!(mouse.for_window(&window("konsole", "")), Some("Desk"));
    }

    #[test]
    fn what_is_kept_comes_back() {
        let path = std::env::temp_dir().join(format!("steelmc-setups-{}.json", std::process::id()));
        let store = Store { mice: [("1824".to_owned(), mouse())].into() };
        store.save(&path).unwrap();
        assert_eq!(Store::load(&path).unwrap(), store);
        std::fs::write(&path, "{").unwrap();
        assert!(Store::load(&path).unwrap_err().contains("has a mistake in it"));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(Store::load(&path).unwrap(), Store::default());
    }
}
