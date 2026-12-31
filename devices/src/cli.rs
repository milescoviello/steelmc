use crate::check::{self, Owner};
use crate::definitions::{Covered, DEDICATED, Definitions, catalog, never_saved, saves_itself};
use crate::encode::{button_actions, frames};
use crate::gear::{Gear, remembered};
use crate::polling;
use crate::scan::{Found, describe, interfaces, probe_report, report, report_url, report_url_with, scan};
use crate::{Error, System, VERSION};
use clap::{Parser, Subcommand};
use std::io::{BufRead, Write};
use std::path::Path;
use std::time::Duration;
use steelmc_common::Json;
use steelmc_hid::{OpenError, Transport, hex};

const NO_TYPING: [&str; 5] = ["speakers", "microphone", "mousepad", "accessory", "lighting"];

#[derive(Debug, Parser)]
#[command(
    name = "steelmc-devices",
    about = "Which SteelSeries devices are plugged in, and settings for the ones steelmc's definitions cover.",
    disable_version_flag = true
)]
pub struct Args {
    /// show program's version number and exit
    #[arg(long)]
    version: bool,
    /// print JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// list them (the default)
    List,
    /// everything Linux knows about them, for a report
    Probe {
        /// only this one, like 1038:1652 or 1652
        id: Option<String>,
    },
    /// a report on one, with a link that opens a GitHub issue with it filled in
    Report {
        /// like 1038:1652 or 1652; leave it out for every one plugged in
        id: Option<String>,
    },
    /// what can be set on a device
    Settings {
        /// like 1824 or 1038:1824
        id: String,
    },
    /// battery, firmware and what was last set
    Show {
        /// like 1824 or 1038:1824
        id: String,
    },
    /// keep the current settings after it loses power
    Save {
        /// like 1824 or 1038:1824
        id: String,
    },
    /// try each setting on a real one, with you watching, and make a report of how it went
    Check {
        /// like 1824 or 1038:1824
        id: String,
    },
    /// change one setting
    Set {
        id: String,
        setting: String,
        #[arg(allow_negative_numbers = true)]
        value: Option<String>,
        #[arg(long, help = "don't ask before a setting that the device saves at once")]
        yes: bool,
    },
    #[command(hide = true)]
    UdevRules,
}

fn product_id(id: &str) -> String {
    id.to_lowercase().rsplit(':').next().unwrap_or_default().to_owned()
}

/// A product whose interface is only a guess gets no rule, since a wrong guess could open the interface its keystrokes
/// travel on, unless it's a kind of device that can't type at all.
pub fn udev_rules(definitions: &Definitions) -> String {
    let mut lines = vec![
        "# steelmc-devices: let the logged-in user reach the interface each device's definition uses, and only that one."
            .to_owned(),
        "# Made from families/ by: steelmc-devices udev-rules. ATTRS must match on one parent each, hence two steps."
            .to_owned(),
    ];
    let mut covered: Vec<(&str, Covered<'_>)> = definitions.covered().collect();
    covered.sort_by(|a, b| a.0.cmp(b.0));
    for (pid, Covered { family, product }) in covered {
        let tag = format!("STEELMC_{}", pid.to_uppercase());
        let matches = format!(
            r#"KERNEL=="hidraw*", SUBSYSTEM=="hidraw", ATTRS{{idVendor}}=="1038", ATTRS{{idProduct}}=="{pid}""#
        );
        if product.get("interface_unconfirmed").is_some_and(Json::truthy) {
            if family.get("kind").and_then(Json::as_str).is_some_and(|k| NO_TYPING.contains(&k)) {
                lines.push(format!(r#"{matches}, MODE="0660", GROUP="input", TAG+="uaccess""#));
            }
            continue;
        }
        let interface = product.get("interface").and_then(Json::as_i64).unwrap_or_default();
        lines.push(format!(r#"{matches}, ENV{{{tag}}}="1""#));
        lines.push(format!(
            r#"ENV{{{tag}}}=="1", ATTRS{{bInterfaceNumber}}=="{interface:02x}", MODE="0660", GROUP="input", TAG+="uaccess""#
        ));
    }
    lines.join("\n") + "\n"
}

pub fn describe_setting(name: &str, s: &Json) -> String {
    let field = |key: &str| s.get(key).map(Json::py_str).unwrap_or_default();
    let item = |key: &str, i: usize| {
        s.get(key).and_then(Json::as_list).and_then(|l| l.get(i)).map(Json::py_str).unwrap_or_default()
    };
    let keys = |key: &str| -> Vec<&str> {
        s.get(key).and_then(Json::as_obj).unwrap_or_default().iter().map(|(k, _)| k.as_str()).collect()
    };
    let kind = field("type");
    let values = match kind.as_str() {
        "choice" => keys("choices").join(", "),
        "number" | "number_choice" => format!("{} to {}", item("input", 0), item("input", 1)),
        "dpi_stages" => format!(
            "up to {} DPI, {} to {}, like 400,800,1600",
            field("max_stages"),
            item("input", 0),
            item("input", 1)
        ),
        "color" | "color_split" => "a colour: RRGGBB or a name".to_owned(),
        "reactive_color" => "a colour, or off".to_owned(),
        "action" => "no value".to_owned(),
        "buttons" => format!(
            "BUTTON=ACTION,..., or default; a button left out goes back to its default. Buttons: {}. Actions: {}",
            keys("buttons").join(", "),
            button_actions(s)
        ),
        "eq" => {
            let presets = keys("presets").join(", ");
            let presets = if presets.is_empty() { String::new() } else { format!(", or a preset: {presets}") };
            format!("{} gains from {} to {} dB, comma separated{presets}", field("bands"), field("min"), field("max"))
        }
        "gradient" | "gradient2" => {
            "one colour, or [ms:]COLOR@PERCENT,..., like 2000ms:red@0,blue@50,red@100".to_owned()
        }
        "per_key" => {
            let one = if s.get("value").and_then(Json::as_str) == Some("color") {
                "a colour".to_owned()
            } else {
                let names = keys("values");
                let one = match names[..] {
                    [first, .., last] if names.len() > 8 => format!("{first} to {last}"),
                    _ => names.join(" or "),
                };
                let unit = s.get("unit").filter(|u| u.truthy()).map(|u| format!(" {}", u.py_str()));
                one + &unit.unwrap_or_default()
            };
            let example = s.get("default").filter(|d| d.truthy()).map_or_else(|| "red".to_owned(), Json::py_str);
            format!("{one} for every key, then KEY=VALUE for keys that differ, like {example},w=...")
        }
        "zones" => format!("one colour, or {} colours comma separated, one per zone", field("zones")),
        _ => "not supported yet".to_owned(),
    };
    let saved = if saves_itself(s) {
        "; the device saves it at once"
    } else if never_saved(s) {
        "; save doesn't keep it, steelmc-tray keep on does"
    } else {
        ""
    };
    format!("  {name:22} {}: {values}{saved}", field("label"))
}

fn covered<'a>(definitions: &'a Definitions, id: &str) -> Result<(String, Covered<'a>), Error> {
    let pid = product_id(id);
    if DEDICATED.contains(&pid.as_str()) {
        let catalog = catalog();
        let tools = catalog.get(&pid).and_then(|e| e.get("support")).and_then(|s| s.get("tools"));
        let tool = tools
            .filter(|t| t.truthy())
            .and_then(|t| t.as_list()?.first())
            .map_or_else(|| "its own tool".to_owned(), Json::py_str);
        return Err(Error::Message(format!("1038:{pid} has a tool of its own here: use {tool}.")));
    }
    match definitions.find(&pid) {
        Some(covered) => Ok((pid, covered)),
        None => Err(Error::Message(format!(
            "1038:{pid} isn't covered yet. steelmc-devices probe shows what's needed to add it."
        ))),
    }
}

fn settings(out: &mut dyn Write, json: bool, pid: &str, Covered { family, product }: Covered<'_>) {
    let field = |j: &Json, key: &str| j.get(key).cloned().unwrap_or(Json::Null);
    if json {
        let value = Json::obj([
            ("product", product.clone()),
            ("family", field(family, "name")),
            ("settings", field(family, "settings")),
        ]);
        let _ = writeln!(out, "{}", value.dumps());
        return;
    }
    let name = field(product, "name").py_str();
    let untried = Covered { family, product }.untried();
    let mut lines = vec![match product.get("tested_in").filter(|t| t.truthy()) {
        Some(issue) if untried.is_empty() => {
            format!("{name} (1038:{pid}). Every setting here was tried on a real one, and worked ({}).", issue.py_str())
        }
        Some(issue) => format!(
            "{name} (1038:{pid}). Every setting here but {} was tried on a real one, and worked ({}).",
            untried.join(" and "),
            issue.py_str()
        ),
        None => {
            format!("{name} (1038:{pid}). Changing settings is experimental: it hasn't been tried on a real one here.")
        }
    }];
    lines.push(match product.get("firmware_checked").filter(|f| f.truthy()) {
        Some(version) => format!(
            "Every command here is in its firmware {}'s command table, read from SteelSeries GG's copy.",
            version.py_str()
        ),
        None => {
            "These commands haven't been matched against its own firmware: it couldn't be read, or not every command \
                 turned up."
                .to_owned()
        }
    });
    if product.get("interface_unconfirmed").is_some_and(Json::truthy) {
        if family.get("kind").and_then(Json::as_str).is_some_and(|k| NO_TYPING.contains(&k)) {
            lines.push(
                "Which USB interface it uses is a guess, so it's found by its HID usage instead. steelmc-devices probe \
                 shows the real one: please report it."
                    .to_owned(),
            );
        } else {
            lines.push(format!(
                "Which USB interface it uses is a guess ({}), so the udev rule leaves it out and changing settings needs \
                 sudo for now. steelmc-devices probe shows the real one: please report it.",
                field(product, "interface").py_str()
            ));
        }
    }
    let all = family.get("settings").and_then(Json::as_obj).unwrap_or_default();
    let described: Vec<String> = all.iter().map(|(name, setting)| describe_setting(name, setting)).collect();
    lines.push(described.join("\n"));
    if family.get("save").is_some_and(Json::truthy) {
        lines.push("  steelmc-devices save keeps them after it loses power.".to_owned());
    }
    let _ = writeln!(out, "{}", lines.join("\n"));
}

fn show<T: Transport>(
    out: &mut dyn Write,
    json: bool,
    gear: &mut Gear<'_, T>,
    pid: &str,
    covered: Covered<'_>,
    system: &System,
) -> Result<(), Error> {
    let battery = gear.battery()?;
    let firmware = gear.firmware()?;
    let status = gear.status(covered.product)?;
    let last_set = remembered(&system.remembered, pid);
    if json {
        let value = Json::obj([
            ("name", Json::from(gear.name.as_str())),
            ("id", Json::from(format!("1038:{pid}"))),
            ("battery", battery),
            ("firmware", firmware),
            ("status", status),
            ("last_set", last_set),
        ]);
        let _ = writeln!(out, "{}", value.dumps());
        return Ok(());
    }
    let mut lines = vec![format!("{} (1038:{pid})", gear.name)];
    let charging = |j: &Json| if j.get("charging").is_some_and(Json::truthy) { ", charging" } else { "" };
    if battery.truthy() {
        let percent = battery.get("percent").map(Json::py_str).unwrap_or_default();
        lines.push(format!("  battery   {percent}%{}", charging(&battery)));
    }
    if firmware.truthy() {
        lines.push(format!("  firmware  {}", firmware.py_str()));
    }
    let disconnected = status.get("connected") == Some(&Json::Bool(false));
    if disconnected {
        lines.push("  headset   not connected: turn it on, or bring it closer".to_owned());
    }
    for (key, label) in [("battery", "battery"), ("left_battery", "left bud"), ("right_battery", "right bud")] {
        if let Some(value) = status.get(key).filter(|v| **v != Json::Null && !disconnected) {
            lines.push(format!("  {label:9} {}%{}", value.py_str(), charging(&status)));
        }
    }
    if let Some(chat) = status.get("chat").filter(|v| **v != Json::Null) {
        let game = status.get("game").map_or_else(|| "None".to_owned(), Json::py_str);
        lines.push(format!("  ChatMix   game {game}%, chat {}%", chat.py_str()));
    }
    for (name, value) in last_set.as_obj().unwrap_or_default() {
        lines.push(format!("  {name:22} {}   (last set here)", value.py_str()));
    }
    let _ = writeln!(out, "{}", lines.join("\n"));
    Ok(())
}

fn agreed(
    command: &Command,
    definitions: &Definitions,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<(), Error> {
    let Command::Set { id, setting, value, yes: false } = command else { return Ok(()) };
    let (_, covered) = covered(definitions, id)?;
    let Some(spec) = covered.family.get("settings").and_then(|s| s.get(setting)).filter(|s| saves_itself(s)) else {
        return Ok(());
    };
    frames(spec, value.as_deref())?;
    let _ = write!(
        err,
        "The {} saves a new {setting} to its memory at once, with everything else set on it now. Go on? [y/N] ",
        covered.name()
    );
    let _ = err.flush();
    let mut answer = String::new();
    let read = input.read_line(&mut answer).is_ok();
    if read && answer.trim().to_lowercase().starts_with('y') {
        Ok(())
    } else {
        Err(Error::Message("nothing was sent.".to_owned()))
    }
}

fn gear_command<T: Transport>(
    command: &Command,
    json: bool,
    definitions: &Definitions,
    system: &System,
    open: impl FnOnce(&Path) -> Result<T, OpenError>,
    pause: fn(Duration),
    out: &mut dyn Write,
) -> Result<(), Error> {
    let (Command::Settings { id } | Command::Show { id } | Command::Save { id } | Command::Set { id, .. }) = command
    else {
        unreachable!("only the commands that name a device come here");
    };
    let (pid, covered) = covered(definitions, id)?;
    if let Command::Settings { .. } = command {
        settings(out, json, &pid, covered);
        return Ok(());
    }
    let mut gear = Gear::open(&pid, covered, system, open, pause)?;
    match command {
        Command::Show { .. } => show(out, json, &mut gear, &pid, covered, system),
        Command::Set { setting, value, .. } => {
            let sent = gear.set(setting, value.as_deref())?;
            let keep = if covered.saves(setting) {
                " The device saved it, with everything else set on it now."
            } else if covered.never_saves(setting) {
                " It lasts until the device loses power, and save doesn't keep it. With steelmc-tray keep on, it's set \
                 again each time."
            } else if gear.has_save() {
                " It lasts until the device loses power. steelmc-devices save keeps it."
            } else {
                ""
            };
            let report = if covered.tried(setting) {
                "If it didn't take, please report it."
            } else {
                "This is experimental: if it didn't take, please report it."
            };
            let _ = writeln!(
                out,
                "Sent {setting} = {} to the {}. {report}{keep}",
                value.as_deref().unwrap_or("(done)"),
                gear.name
            );
            if json {
                let _ = writeln!(out, "{}", Json::obj([("sent", Json::from(hex(&sent)))]).dumps());
            }
            Ok(())
        }
        _ => {
            gear.save()?;
            let _ = writeln!(out, "Saved the {}'s current settings.", gear.name);
            Ok(())
        }
    }
}

fn found_json(found: &Found, with_interfaces: bool) -> Json {
    let mut info = found.info.clone();
    if with_interfaces {
        info.insert("interfaces", interfaces(&found.path));
    }
    info
}

fn listing(
    command: Option<&Command>,
    json: bool,
    system: &System,
    definitions: &Definitions,
    out: &mut dyn Write,
) -> i32 {
    let mut found = scan(&system.usb, &catalog(), definitions);
    let wanted = match command {
        Some(Command::Probe { id: Some(id) } | Command::Report { id: Some(id) }) if !id.is_empty() => {
            Some(product_id(id))
        }
        _ => None,
    };
    if let Some(want) = &wanted {
        found.retain(|d| d.id().ends_with(&format!(":{want}")));
    }
    match command {
        Some(Command::Report { .. }) => {
            if found.is_empty() {
                let _ = match &wanted {
                    Some(want) => writeln!(out, "1038:{want} isn't plugged in."),
                    None => writeln!(out, "No SteelSeries devices found."),
                };
                return 1;
            }
            for (i, d) in found.iter().enumerate() {
                let text = report(d, &remembered(&system.remembered, &d.pid()), system);
                let _ = writeln!(
                    out,
                    "{}{text}\n\nTo send it, open this and press Submit on GitHub (nothing is sent before that):\n{}",
                    if i > 0 { "\n" } else { "" },
                    report_url(d, &text)
                );
            }
            0
        }
        Some(Command::Probe { .. }) => {
            let text = if json {
                Json::List(found.iter().map(|d| found_json(d, true)).collect()).dumps_indented(1)
            } else if found.is_empty() {
                "No SteelSeries devices found.".to_owned()
            } else {
                found.iter().map(probe_report).collect::<Vec<_>>().join("\n\n")
            };
            let _ = writeln!(out, "{text}");
            i32::from(found.is_empty())
        }
        _ => {
            let text = if json {
                Json::List(found.iter().map(|d| found_json(d, false)).collect()).dumps_indented(1)
            } else if found.is_empty() {
                "No SteelSeries devices found.".to_owned()
            } else {
                found.iter().map(describe).collect::<Vec<_>>().join("\n")
            };
            let _ = writeln!(out, "{text}");
            0
        }
    }
}

struct Terminal<'a> {
    pid: &'a str,
    out: &'a mut dyn Write,
    input: &'a mut dyn BufRead,
}

impl Owner for Terminal<'_> {
    fn say(&mut self, text: &str) {
        let _ = writeln!(self.out, "{text}");
    }

    fn ask(&mut self, question: &str) -> Option<String> {
        let _ = write!(self.out, "{question}");
        let _ = self.out.flush();
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line),
        }
    }

    fn measure_polling(&mut self) -> Result<u32, Error> {
        polling::measure(self.pid, polling::LONG_ENOUGH)
    }
}

fn check_command<T: Transport>(
    id: &str,
    definitions: &Definitions,
    system: &System,
    open: impl FnOnce(&Path) -> Result<T, OpenError>,
    pause: fn(Duration),
    owner: &mut Terminal<'_>,
) -> Result<(), Error> {
    let (pid, covered) = covered(definitions, id)?;
    let found = scan(&system.usb, &catalog(), definitions)
        .into_iter()
        .find(|d| d.pid() == pid)
        .ok_or_else(|| Error::Message(format!("1038:{pid} isn't plugged in.")))?;
    let mut gear = Gear::open(&pid, covered, system, open, pause)?;
    let comes_back = if gear.has_save() { " Anything left changed comes back when it loses power." } else { "" };
    let tried = covered.product.get("tested_in").is_some_and(Json::truthy);
    let untried = covered.untried();
    let experimental = match (tried, untried.as_slice()) {
        (true, []) => String::new(),
        (true, left) => format!(" These haven't been tried on a real one here yet: {}.", left.join(", ")),
        (false, _) => {
            " Changing its settings is experimental: nobody has tried them on a real one here yet.".to_owned()
        }
    };
    owner.say(&format!(
        "Checking the {} (1038:{pid}).{experimental} First what it reports, then each setting, one at a time: it's \
         set, you say whether it took, and it's put back. Nothing is saved to the device.{comes_back} Enter says yes, \
         n skips a setting, q stops.\n",
        gear.name
    ));
    let reads: Vec<String> = check::read_all(&mut gear, covered.product)
        .into_iter()
        .filter_map(|(what, read)| match read {
            Ok(value) => value.truthy().then(|| format!("{what}: {}", value.dumps())),
            Err(e) => Some(format!("{what}: couldn't read ({e})")),
        })
        .collect();
    let reads = if reads.is_empty() { vec!["nothing to read".to_owned()] } else { reads };
    owner.say(&reads.join("\n"));
    let last = remembered(&system.remembered, &pid);
    let plan = check::plan(covered, &last);
    let outcomes = check::run(&mut gear, &plan, owner);
    let tried = check::tried_text(&plan, &outcomes);
    let text = format!("{}\n\nRead: {}", report(&found, &last, system), reads.join("; "));
    owner.say(&format!(
        "\n{tried}\n\n{text}\n\nTo send it, open this and press Submit on GitHub (nothing is sent before that):\n{}",
        report_url_with(&found, Some(&tried), &text)
    ));
    Ok(())
}

pub fn main_with<T: Transport>(
    command_line: impl IntoIterator<Item = impl Into<std::ffi::OsString> + Clone>,
    system: &System,
    open: impl FnOnce(&Path) -> Result<T, OpenError>,
    pause: fn(Duration),
    out: &mut dyn Write,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> i32 {
    let args = match Args::try_parse_from(command_line) {
        Ok(args) => args,
        Err(e) => {
            let usage = e.render().to_string();
            let _ = if e.use_stderr() { write!(err, "{usage}") } else { write!(out, "{usage}") };
            return e.exit_code();
        }
    };
    if args.version {
        let _ = writeln!(out, "{VERSION}");
        return 0;
    }
    let definitions = Definitions::load();
    match &args.command {
        Some(Command::Check { .. }) if args.json => {
            let _ = writeln!(err, "steelmc-devices: check asks as it goes, so it has no --json.");
            2
        }
        Some(Command::Check { id }) => {
            let mut owner = Terminal { pid: &product_id(id), out, input };
            match check_command(id, &definitions, system, open, pause, &mut owner) {
                Ok(()) => 0,
                Err(e) => {
                    let _ = writeln!(err, "steelmc-devices: {e}");
                    1
                }
            }
        }
        Some(Command::UdevRules) => {
            let _ = write!(out, "{}", udev_rules(&definitions));
            0
        }
        Some(
            command @ (Command::Settings { .. } | Command::Show { .. } | Command::Save { .. } | Command::Set { .. }),
        ) => match agreed(command, &definitions, err, input)
            .and_then(|()| gear_command(command, args.json, &definitions, system, open, pause, out))
        {
            Ok(()) => 0,
            Err(e) => {
                let _ = writeln!(err, "steelmc-devices: {e}");
                1
            }
        },
        command => listing(command.as_ref(), args.json, system, &definitions, out),
    }
}

#[cfg(test)]
mod tests {
    use super::udev_rules;
    use crate::definitions::Definitions;

    #[test]
    fn the_udev_rule_matches_the_definitions() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("udev/70-steelmc-devices.rules");
        let rules = udev_rules(&Definitions::load());
        assert!(
            std::fs::read_to_string(path).unwrap() == rules,
            "regenerate it: cargo run -q -p steelmc-devices -- udev-rules > devices/udev/70-steelmc-devices.rules"
        );
    }

    #[test]
    fn a_guessed_interface_gets_no_rule_unless_the_device_cannot_type() {
        let rules = udev_rules(&Definitions::load());
        assert!(rules.contains(r#"ATTRS{idProduct}=="1642""#));
        assert!(!rules.contains(r#"ATTRS{idProduct}=="1648""#), "Apex Pro Mini 2024: its interface is a guess");
        let speaker: Vec<&str> = rules.lines().filter(|l| l.contains(r#""1a05""#)).collect();
        assert_eq!(speaker.len(), 1, "Arena 9: a guess too, but it can't type");
        assert!(!speaker[0].contains("bInterfaceNumber"));
    }
}
