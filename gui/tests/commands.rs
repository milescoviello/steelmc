//! The keyboard page runs apex-analog: every case recorded from gui.py's KeyboardDevice (record_fixtures.py) must run
//! the same command lines and come back with the same answer or message here. The stand-in apex-analog scripts are in
//! the recording, so both ran the same ones.

use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use steelmc_app::keyboard::device::{Analog, Call, KeyboardDevice};

fn names(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(|n| n.as_str().unwrap().to_owned()).collect()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// A recorded call, as the page would make it.
fn call(c: &[Value]) -> Call {
    match c[0].as_str().unwrap() {
        "set_actuation" => Call::SetActuation(names(&c[1]), c[2].as_f64().unwrap()),
        "set_rapid" => Call::SetRapid(names(&c[1]), c[2] == true, c[3].as_f64()),
        "set_rapid_tap" => Call::SetRapidTap(c[1] == true, names(&c[2])),
        "set_deep" => Call::SetDeep(names(&c[1]), c[2].as_f64().unwrap()),
        "bind" => Call::Bind(names(&c[1]), text(&c[2]), text(&c[3])),
        "restore_bindings" => {
            let items = c[1].as_array().unwrap().iter().map(|i| (text(&i[0]), text(&i[1]), text(&i[2])));
            Call::RestoreBindings(items.collect())
        }
        "sync_ss_lights" => Call::SyncSsLights,
        "set_ss_light_color" => Call::SetSsLightColor(text(&c[1])),
        "add_shortcut" => Call::AddShortcut(text(&c[1]), text(&c[2]), text(&c[3])),
        "remove_shortcut" => Call::RemoveShortcut(text(&c[1])),
        "lights" => Call::Lights(c[1].as_array().map(|_| names(&c[1])), c[2].as_str().map(str::to_owned)),
        "start" => Call::Start(text(&c[1])),
        "stop" => Call::Stop(text(&c[1])),
        "use_preset" => Call::UsePreset(text(&c[1])),
        "save_preset" => Call::SavePreset(text(&c[1])),
        "delete_preset" => Call::DeletePreset(text(&c[1])),
        "save" => Call::Save,
        "report" => Call::Report(text(&c[1])),
        "set_controller" => Call::SetController(c[1].clone(), c[2] == true),
        other => panic!("no call {other}"),
    }
}

fn run(scripts: &Value, case: &Value, folder: &Path) -> Value {
    let exe = folder.join("apex-analog");
    if let Some(script) = scripts[case["script"].as_str().unwrap()].as_str() {
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut device = Analog { exe: Some(exe.clone()), controller: folder.join("steelmc/controller.json") };
    let c = case["call"].as_array().unwrap();
    let result = if c[0] == "read" {
        device.read().map(|(mut data, bindings)| {
            data["bindings"] = bindings.map_or(Value::Null, |b| serde_json::from_str(&b.dumps()).unwrap());
            data
        })
    } else {
        device.call(&call(c)).map(Value::from)
    };
    let log = std::fs::read_to_string(exe.with_extension("log")).unwrap_or_default();
    let ran: Vec<Vec<&str>> = log
        .lines()
        .map(|line| line.split('\u{1f}').collect::<Vec<_>>())
        .map(|mut args| {
            args.pop();
            args
        })
        .collect();
    let result = result.map_or_else(|e| json!({"error": e.0}), |ok| json!({"ok": ok}));
    json!({"ran": ran, "result": result})
}

#[test]
fn every_recorded_apex_analog_command() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/commands.json");
    let recording: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut failed = Vec::new();
    for (n, case) in recording["cases"].as_array().unwrap().iter().enumerate() {
        let folder = std::env::temp_dir().join(format!("steelmc-commands-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let got = run(&recording["scripts"], case, &folder);
        let _ = std::fs::remove_dir_all(&folder);
        if got["ran"] != case["ran"] || got["result"] != case["result"] {
            failed.push(format!(
                "{} {}:\n  got {got}\n  recorded ran {} result {}",
                case["script"], case["call"], case["ran"], case["result"]
            ));
        }
    }
    assert!(failed.is_empty(), "{} differ:\n{}", failed.len(), failed.join("\n"));
}
