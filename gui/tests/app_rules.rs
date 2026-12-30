// alone in its file: a second test starting a program would hold this one's open for writing, "Text file busy"
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use steelmc_app::keyboard::device::{Analog, Call, KeyboardDevice};

#[test]
fn rules_with_a_mistake_in_them_are_shown_and_never_replaced() {
    let recording: Value = serde_json::from_str(include_str!("commands.json")).unwrap();
    let folder = std::env::temp_dir().join(format!("steelmc-app-rules-{}", std::process::id()));
    let app_rules = folder.join("apex-analog/auto.json");
    std::fs::create_dir_all(app_rules.parent().unwrap()).unwrap();
    std::fs::write(&app_rules, "{\"rules\": [").unwrap();
    let exe = folder.join("apex-analog.sh");
    std::fs::write(&exe, recording["scripts"]["works"].as_str().unwrap()).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut device =
        Analog { exe: Some(exe), controller: folder.join("controller.json"), app_rules: app_rules.clone() };

    let why = device.read().unwrap().0["app_rules"]["unreadable"].as_str().unwrap().to_owned();
    assert!(why.contains("auto.json has a mistake in it"), "{why}");
    assert_eq!(std::fs::read_to_string(&app_rules).unwrap(), "{\"rules\": [");

    device.call(&Call::SetAppRules(json!({"rules": []}), false)).unwrap();
    assert_eq!(device.read().unwrap().0["app_rules"], json!({"rules": []}));
    let _ = std::fs::remove_dir_all(&folder);
}
