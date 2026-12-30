use std::collections::VecDeque;
use std::io;
use std::time::Duration;
use steelmc_common::Json;
use steelmc_devices::check::{
    Back, Look, Outcome, Owner, Restored, SAVES_ITSELF, Trial, plan, results_table, run, tried_text,
};
use steelmc_devices::definitions::Definitions;
use steelmc_devices::encode::frames;
use steelmc_devices::gear::Gear;
use steelmc_devices::{Error, System};
use steelmc_hid::Transport;

mod support;

#[derive(Default)]
struct Device {
    sent: Vec<Vec<u8>>,
}

impl Transport for Device {
    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.sent.push(report.to_vec());
        Ok(())
    }

    fn read(&mut self, len: usize, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        Ok((timeout > Duration::ZERO).then(|| vec![0; len]))
    }

    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        self.sent.push(report.to_vec());
        Ok(())
    }

    fn get_feature(&mut self, _id: u8, len: usize) -> io::Result<Vec<u8>> {
        Ok(vec![0; len])
    }
}

#[derive(Default)]
struct Scripted {
    answers: VecDeque<&'static str>,
    told: Vec<String>,
    rates: VecDeque<u32>,
}

impl Owner for Scripted {
    fn say(&mut self, text: &str) {
        self.told.push(text.to_owned());
    }

    fn ask(&mut self, question: &str) -> Option<String> {
        self.told.push(question.to_owned());
        self.answers.pop_front().map(str::to_owned)
    }

    fn measure_polling(&mut self) -> Result<u32, Error> {
        let rate = self.rates.pop_front().filter(|rate| *rate > 0);
        rate.ok_or_else(|| Error::Message("It didn't move enough to tell.".to_owned()))
    }
}

fn system(name: &str) -> System {
    let base = std::env::temp_dir().join(format!("steelmc-devices-check-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    System {
        usb: base.join("usb"),
        hidraw: base.join("hidraw"),
        os_release: base.join("os-release"),
        kernel: String::new(),
        remembered: base.join("devices.json"),
    }
}

fn trials(pid: &str, last_set: &Json) -> Vec<(String, Result<Trial, String>)> {
    let definitions = Definitions::load();
    let covered = definitions.find(pid).expect("a covered product");
    plan(covered, last_set)
}

fn value(name: &str, value: &str, back: Back) -> (String, Result<Trial, String>) {
    let look = Look::Ask(format!("Did it change to {value}?"));
    (
        name.to_owned(),
        Ok(Trial { setting: name.to_owned(), label: String::new(), value: Some(value.into()), back, look }),
    )
}

fn without_labels(plan: Vec<(String, Result<Trial, String>)>) -> Vec<(String, Result<Trial, String>)> {
    plan.into_iter().map(|(n, t)| (n, t.map(|t| Trial { label: String::new(), ..t }))).collect()
}

#[test]
fn each_setting_gets_a_small_change_and_what_was_there_goes_back() {
    let default = |v: &str| Back::Value(v.to_owned(), "its default");
    let want = vec![
        value("color", "ff0000", Back::Lighting("color_reset".into())),
        (
            "color_reset".to_owned(),
            Ok(Trial {
                setting: "color_reset".into(),
                label: String::new(),
                value: None,
                back: Back::Nothing,
                look: Look::Ask("Did that happen?".into()),
            }),
        ),
        value("idle_timeout", "5s", default("never")),
        value("idle_brightness", "99", default("100")),
        value("profile", "1", Back::Unknown),
        value("rapid_tap", "on", default("off")),
        value("ss_key", "a", default("ss")),
    ];
    assert_eq!(without_labels(trials("1612", &Json::obj::<String>([]))), want);
}

#[test]
fn a_setting_the_device_saves_by_itself_is_left_out() {
    let names = |pid: &str| -> Vec<(String, bool)> {
        let left_out = |t: &Result<Trial, String>| *t == Err(SAVES_ITSELF.to_owned());
        trials(pid, &Json::obj::<String>([])).iter().map(|(name, t)| (name.clone(), left_out(t))).collect()
    };
    let is = |name: &str, left_out: bool| (name.to_owned(), left_out);
    assert_eq!(
        names("1202"),
        [is("brightness", false), is("color", false), is("extra_keys", false), is("polling_rate", true)]
    );
    assert_eq!(names("1200"), [is("brightness", false), is("extra_keys", false), is("polling_rate", true)]);
}

#[test]
fn what_was_last_set_here_goes_back_rather_than_the_default() {
    let last = Json::obj([("idle_brightness", Json::from(40)), ("color", Json::from("00ff00"))]);
    let plan = without_labels(trials("1612", &last));
    let here = |v: &str| Back::Value(v.to_owned(), "last set here");
    assert_eq!(plan[0], value("color", "ff0000", here("00ff00")));
    assert_eq!(plan[3], value("idle_brightness", "41", here("40")));
}

#[test]
fn button_mappings_are_left_alone_and_dpi_moves_one_step() {
    let plan = trials("1836", &Json::obj::<String>([]));
    let find = |name: &str| plan.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).unwrap();
    assert_eq!(find("buttons_mapping"), Err("not tried: a test mapping could leave a button doing nothing".into()));
    let dpi = find("sensitivity").unwrap();
    assert_eq!((dpi.value.as_deref(), dpi.back), (Some("900, 1600"), Back::Value("800, 1600".into(), "its default")));
}

#[test]
fn a_run_tries_what_the_owner_says_puts_it_back_and_stops_when_asked() {
    let definitions = Definitions::load();
    let covered = definitions.find("1612").unwrap();
    let system = system("run");
    let mut device = Device::default();
    let mut gear = Gear::new(&mut device, "1612", covered, &system, |_| {});
    let plan = plan(covered, &Json::obj::<String>([]));
    let mut owner =
        Scripted { answers: VecDeque::from(["\n", "y\n", "n\n", "\n", "n\n", "q\n"]), ..Scripted::default() };
    let outcomes = run(&mut gear, &plan, &mut owner);
    drop(gear);
    let took = |seen| Outcome::Sent { seen, back: Restored::Done, measured: None };
    let stopped = Outcome::NotTried("not tried: the check was stopped".into());
    let want = vec![
        ("color".to_owned(), took(Some(true))),
        ("color_reset".to_owned(), Outcome::NotTried("not tried: skipped".into())),
        ("idle_timeout".to_owned(), took(Some(false))),
        ("idle_brightness".to_owned(), stopped.clone()),
        ("profile".to_owned(), stopped.clone()),
        ("rapid_tap".to_owned(), stopped.clone()),
        ("ss_key".to_owned(), stopped),
    ];
    assert_eq!(outcomes, want);
    assert!(!system.remembered.exists(), "a check never changes what was last set here");
    let settings = covered.family.get("settings").unwrap();
    let report =
        |name: &str, value: Option<&str>| [&[0][..], &frames(settings.get(name).unwrap(), value).unwrap()[0]].concat();
    let want_sent = vec![
        report("color", Some("ff0000")),
        report("color_reset", None),
        report("idle_timeout", Some("5s")),
        report("idle_timeout", Some("never")),
    ];
    assert_eq!(device.sent, want_sent);
    assert!(owner.told.iter().any(|t| t.contains("then puts the saved lighting back")));
}

#[test]
fn a_check_asks_only_about_what_shows_and_says_how_to_see_it() {
    let plan = trials("183c", &Json::obj::<String>([]));
    let find = |name: &str| plan.iter().find(|(n, _)| n == name).and_then(|(_, t)| t.clone().ok()).unwrap();
    assert_eq!(find("polling_rate").look, Look::PollingRate(125));
    assert_eq!(find("reactive_color").look, Look::Ask("Click its buttons: do the lights react in ff0000?".into()));
    let dark = "This shows only on lights that got no colour since the mouse was turned on or the rainbow effect ran. Did \
                those go dark?";
    assert_eq!(find("default_lighting").look, Look::Ask(dark.into()));
    assert_eq!(find("rainbow_effect").look, Look::Ask("Do the lights show the rainbow?".into()));
}

#[test]
fn the_default_lighting_is_tried_once_the_rainbow_effect_took_the_colours_off() {
    let purple = Json::obj([("logo_color", Json::from("800080")), ("z1_color", Json::from("800080"))]);
    for (pid, rainbow, colour) in [("183c", None, "logo_color"), ("1850", Some("bottom"), "z1_color")] {
        let plan = trials(pid, &purple);
        let names: Vec<&str> = plan.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names[..2], ["rainbow_effect", "default_lighting"], "1038:{pid}");
        let value = |at: usize| plan[at].1.as_ref().unwrap().value.as_deref();
        assert_eq!((value(0), value(1)), (rainbow, Some("off")), "1038:{pid}");
        let colour = plan.iter().find(|(name, _)| name == colour).unwrap().1.as_ref().unwrap();
        assert_eq!(colour.back, Back::Value("800080".into(), "last set here"), "1038:{pid}");
    }
    let wireless = trials("1854", &purple);
    assert_eq!(wireless[1].1.as_ref().unwrap().value.as_deref(), Some("off"), "not reactive, which is hard to see");
    let off = trials("183c", &Json::obj([("default_lighting", Json::from("off"))]));
    assert_eq!(off[1].1.as_ref().unwrap().value.as_deref(), Some("rainbow"));
}

#[test]
fn reactive_default_lighting_is_offered_only_where_the_firmware_reads_it() {
    let definitions = Definitions::load();
    let choices = |pid: &str| {
        let settings = definitions.find(pid).unwrap().family.get("settings").unwrap();
        let choices = settings.get("default_lighting").unwrap().get("choices").and_then(Json::as_obj).unwrap();
        choices.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>()
    };
    for pid in ["1836", "1850", "1870", "183c"] {
        assert_eq!(choices(pid), ["off", "rainbow"], "1038:{pid}");
    }
    for pid in ["183a", "1838", "1854", "1852"] {
        assert_eq!(choices(pid), ["off", "rainbow", "reactive", "reactive-rainbow"], "1038:{pid}");
    }
}

#[test]
fn the_results_name_the_version_that_made_them() {
    let text = tried_text(&[], &[]);
    assert!(text.starts_with(&format!("Guided check with steelmc {}:\n", env!("CARGO_PKG_VERSION"))), "{text}");
}

#[test]
fn a_test_colour_is_far_from_the_one_that_goes_back() {
    let tried = |last: &str| {
        let plan = trials("183c", &Json::obj([("logo_color", Json::from(last))]));
        plan.into_iter().find(|(n, _)| n == "logo_color").and_then(|(_, t)| t.unwrap().value).unwrap()
    };
    assert_eq!(tried("#ff1800"), "0000ff", "red is too close to the Rival 5's own orange");
    assert_eq!(tried("white"), "ff0000");
    assert_eq!(tried("red"), "00ff00");
    assert_eq!(tried("0000ff"), "ff0000");
}

fn check_of_polling(answers: &[&'static str], rates: &[u32]) -> (String, Vec<Vec<u8>>, Vec<String>) {
    let definitions = Definitions::load();
    let covered = definitions.find("183c").unwrap();
    let system = system(&format!("polling-{}-{}", answers.len(), rates.len()));
    let mut device = Device::default();
    let mut gear = Gear::new(&mut device, "183c", covered, &system, |_| {});
    let plan: Vec<_> =
        trials("183c", &Json::obj::<String>([])).into_iter().filter(|(n, _)| n == "polling_rate").collect();
    let answers = answers.iter().copied().collect();
    let mut owner = Scripted { answers, rates: rates.iter().copied().collect(), ..Scripted::default() };
    let outcomes = run(&mut gear, &plan, &mut owner);
    drop(gear);
    (results_table(&plan, &outcomes), device.sent, owner.told)
}

#[test]
fn a_polling_rate_is_measured_while_the_mouse_moves_and_then_put_back() {
    let there_and_back = [vec![0, 0x2B, 4], vec![0, 0x2B, 1]];
    for (answers, rates, want) in [
        (&["y\n", "\n"][..], &[124][..], "| polling_rate | 125 | yes, measured 124 Hz | 1000 (its default) |"),
        (&["y\n", "\n"], &[998], "| polling_rate | 125 | no, measured 998 Hz | 1000 (its default) |"),
        (&["y\n", "\n", "\n"], &[0, 125], "| polling_rate | 125 | yes, measured 125 Hz | 1000 (its default) |"),
        (&["y\n", "n\n"], &[], "| polling_rate | 125 | sent, not measured | 1000 (its default) |"),
        (&["y\n"], &[], "| polling_rate | 125 | sent, not measured | 1000 (its default) |"),
    ] {
        let (table, sent, told) = check_of_polling(answers, rates);
        assert!(table.contains(want), "{table}");
        assert_eq!(sent, there_and_back);
        assert_eq!(told.iter().any(|t| t.contains("didn't move enough")), rates.contains(&0));
    }
}

#[test]
fn a_keyboards_polling_rate_has_nothing_to_measure() {
    let definitions = Definitions::load();
    let (pid, _) = definitions
        .covered()
        .find(|(_, c)| {
            c.family.get("kind").and_then(Json::as_str) == Some("keyboard")
                && c.family.get("settings").and_then(|s| s.get("polling_rate")).is_some()
        })
        .unwrap();
    let plan = trials(pid, &Json::obj::<String>([]));
    let polling = plan.into_iter().find(|(n, _)| n == "polling_rate").unwrap().1.unwrap();
    assert_eq!(polling.look, Look::NothingToSee);
}

#[test]
fn the_results_read_as_a_table() {
    let plan = vec![
        value("idle_timeout", "5s", Back::Value("never".into(), "its default")),
        value("profile", "1", Back::Unknown),
        ("buttons".to_owned(), Err("not tried: a test mapping could leave a button doing nothing".to_owned())),
    ];
    let outcomes = vec![
        ("idle_timeout".to_owned(), Outcome::Sent { seen: Some(true), back: Restored::Done, measured: None }),
        ("profile".to_owned(), Outcome::Sent { seen: None, back: Restored::Unknown, measured: None }),
        (
            "buttons".to_owned(),
            Outcome::NotTried("not tried: a test mapping could leave a button doing nothing".into()),
        ),
    ];
    assert_eq!(
        results_table(&plan, &outcomes),
        "| Setting | Tried | Took? | Put back |\n|---|---|---|---|\n\
         | idle_timeout | 5s | yes | never (its default) |\n\
         | profile | 1 | couldn't tell | nothing known to put back |\n\
         | buttons |  | not tried: a test mapping could leave a button doing nothing |  |"
    );
}

#[test]
fn check_has_no_json() {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let open = |_: &std::path::Path| -> Result<Device, steelmc_hid::OpenError> { Ok(Device::default()) };
    let status = steelmc_devices::cli::main_with(
        ["steelmc-devices", "check", "1612", "--json"],
        &system("json"),
        open,
        |_| {},
        &mut out,
        &mut err,
        &mut io::empty(),
    );
    assert_eq!(status, 2);
    assert_eq!(String::from_utf8(err).unwrap(), "steelmc-devices: check asks as it goes, so it has no --json.\n");
}

#[test]
fn the_command_reads_tries_and_writes_a_report_with_a_link() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.json");
    let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut system = system("command");
    let root = system.usb.parent().unwrap().join("sys");
    support::build(&root, recorded["systems"]["gentoo"].as_array().unwrap());
    (system.usb, system.hidraw) = (root.join("usb"), root.join("hidraw"));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut device = Device::default();
    let status = steelmc_devices::cli::main_with(
        ["steelmc-devices", "check", "1824"],
        &system,
        |_: &std::path::Path| -> Result<&mut Device, steelmc_hid::OpenError> { Ok(&mut device) },
        |_| {},
        &mut out,
        &mut err,
        &mut &b"q\n"[..],
    );
    let (out, err) = (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap());
    assert_eq!((status, err.as_str()), (0, ""), "{out}");
    assert!(out.starts_with("Checking the Rival 3 (1038:1824). Changing its settings is experimental"), "{out}");
    assert!(out.contains("| Setting | Tried | Took? | Put back |"), "{out}");
    assert!(out.contains("not tried: the check was stopped"), "{out}");
    assert!(out.contains("https://github.com/milescoviello/steelmc/issues/new?template=device.yml"), "{out}");
    assert!(out.contains("&tried=Guided+check"), "{out}");
    let definitions = Definitions::load();
    let covered = definitions.find("1824").unwrap();
    let settings = covered.family.get("settings").unwrap();
    for (name, trial) in plan(covered, &Json::obj::<String>([])) {
        let Ok(trial) = trial else { continue };
        let setting = [&[0][..], &frames(settings.get(&name).unwrap(), trial.value.as_deref()).unwrap()[0]].concat();
        assert!(!device.sent.contains(&setting), "{name} was sent");
    }
}
