//! Which SteelSeries devices are plugged in, and everything Linux shows about them, read from /sys only: nothing here
//! opens a device.

use crate::definitions::{DEDICATED, Definitions};
use crate::encode::{is_space, strip};
use crate::{System, VERSION};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use steelmc_common::Json;
use steelmc_hid::hex;

pub const VENDOR: &str = "1038";
const ISSUES: &str = "https://github.com/milescoviello/steelmc/issues/new";
/// GitHub turns away much longer links.
pub const URL_LIMIT: usize = 7500;

/// A file's text, stripped, or None when it can't be read.
fn read(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|bytes| strip(&String::from_utf8_lossy(&bytes)).to_owned())
}

/// The entries of a folder whose names start with `prefix`, hidden ones left out, sorted by name.
fn children(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
                .filter(|(name, _)| name.starts_with(prefix) && !name.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.into_iter().map(|(_, path)| path).collect()
}

fn base_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// One SteelSeries device found in /sys: what's printed or written as JSON, and where it is.
#[derive(Clone, Debug)]
pub struct Found {
    pub info: Json,
    pub path: PathBuf,
}

impl Found {
    fn field(&self, key: &str) -> &Json {
        self.info.get(key).unwrap_or(&Json::Null)
    }

    pub fn id(&self) -> String {
        self.field("id").py_str()
    }

    /// The product ID alone.
    pub fn pid(&self) -> String {
        self.id().split(':').nth(1).unwrap_or_default().to_owned()
    }
}

/// Every SteelSeries USB device plugged in, with what the catalog knows about it.
pub fn scan(usb: &Path, catalog: &Json, definitions: &Definitions) -> Vec<Found> {
    let covered: Vec<&str> = definitions.covered().map(|(pid, _)| pid).collect();
    let tried = |pid: &str| definitions.find(pid).is_some_and(|c| c.product.get("tested_in").is_some_and(Json::truthy));
    let mut found = Vec::new();
    for path in children(usb, "") {
        let port = base_name(&path);
        if read(&path.join("idVendor")).as_deref() != Some(VENDOR) || port.contains(':') {
            continue;
        }
        let pid = read(&path.join("idProduct")).unwrap_or_default().to_lowercase();
        let known = catalog.get(&pid);
        let entry = |key: &str| known.and_then(|k| k.get(key)).cloned().unwrap_or(Json::Null);
        let mut support = known.and_then(|k| k.get("support")).cloned().unwrap_or(Json::Obj(Vec::new()));
        if !support.truthy() && covered.contains(&pid.as_str()) {
            support = Json::obj([
                ("level", Json::from(if tried(&pid) { "tested" } else { "experimental" })),
                ("tools", Json::List(vec!["steelmc-devices".into()])),
            ]);
        }
        let partner = entry("paired_with");
        let partner_handled = partner.as_str().is_some_and(|p| covered.contains(&p) || DEDICATED.contains(&p));
        if !support.truthy() && partner.truthy() && partner_handled {
            let tool = format!("{VENDOR}:{}", partner.py_str());
            support = Json::obj([("level", Json::from("paired")), ("tools", Json::List(vec![tool.into()]))]);
        }
        let info = Json::obj([
            ("id", Json::from(format!("{VENDOR}:{pid}"))),
            ("product", read(&path.join("product")).into()),
            ("firmware", read(&path.join("bcdDevice")).into()),
            ("port", port.into()),
            ("known", Json::Bool(known.is_some())),
            ("name", entry("name")),
            ("kind", entry("kind")),
            ("part", entry("part")),
            ("support", support.get("level").cloned().unwrap_or(Json::Null)),
            ("tools", support.get("tools").cloned().unwrap_or(Json::List(Vec::new()))),
        ]);
        found.push(Found { info, path });
    }
    found
}

/// What a HID report descriptor says, decoded only as far as a report needs: which usage pages, and how big each
/// report is.
pub fn describe_hid(descriptor: &[u8]) -> Vec<(&'static str, Json)> {
    let mut pages: Vec<u64> = Vec::new();
    let mut reports: Vec<((u64, &str), u128)> = Vec::new();
    let (mut size, mut count, mut report_id) = (0, 0, 0);
    let mut i = 0;
    while i < descriptor.len() {
        let prefix = descriptor[i];
        if prefix == 0xFE {
            // a long item: skip it
            i += 3 + descriptor.get(i + 1).map_or(0, |n| usize::from(*n));
            continue;
        }
        let length = [0, 1, 2, 4][usize::from(prefix & 3)];
        let value = descriptor
            .get(i + 1..)
            .unwrap_or_default()
            .iter()
            .take(length)
            .rev()
            .fold(0, |n, b| n << 8 | u64::from(*b));
        let kind = match prefix & 0xFC {
            0x80 => Some("input"),
            0x90 => Some("output"),
            0xB0 => Some("feature"),
            0x04 => {
                if !pages.contains(&value) {
                    pages.push(value);
                }
                None
            }
            0x74 => {
                size = value;
                None
            }
            0x94 => {
                count = value;
                None
            }
            0x84 => {
                report_id = value;
                None
            }
            _ => None,
        };
        if let Some(kind) = kind {
            let bits = u128::from(size) * u128::from(count);
            match reports.iter_mut().find(|(key, _)| *key == (report_id, kind)) {
                Some((_, total)) => *total += bits,
                None => reports.push(((report_id, kind), bits)),
            }
        }
        i += 1 + length;
    }
    reports.sort_by(|a, b| a.0.cmp(&b.0));
    let reports = reports
        .into_iter()
        .map(|((id, kind), bits)| {
            Json::obj([
                ("id", Json::Int(id as i64)),
                ("kind", kind.into()),
                ("bytes", Json::Int(bits.div_ceil(8) as i64)),
            ])
        })
        .collect();
    vec![
        ("usage_pages", Json::List(pages.iter().map(|p| format!("{p:04x}").into()).collect())),
        ("vendor_defined", Json::Bool(pages.iter().any(|p| *p >= 0xFF00))),
        ("reports", Json::List(reports)),
    ]
}

/// A device's USB interfaces, and each one's HID nodes with their report descriptors.
pub fn interfaces(device: &Path) -> Json {
    let mut out = Vec::new();
    for interface in children(device, &format!("{}:", base_name(device))) {
        let attribute = |name: &str| Json::from(read(&interface.join(name)));
        let mut hidraws: Vec<PathBuf> =
            children(&interface, "").into_iter().flat_map(|child| children(&child.join("hidraw"), "hidraw")).collect();
        hidraws.sort_by_key(|p| p.to_string_lossy().into_owned());
        let hid = hidraws
            .iter()
            .map(|hidraw| {
                let hid_device = hidraw.parent().and_then(Path::parent).unwrap_or(&interface);
                let descriptor = fs::read(hid_device.join("report_descriptor")).unwrap_or_default();
                let mut fields = vec![
                    ("node", Json::from(format!("/dev/{}", base_name(hidraw)))),
                    ("descriptor", Json::from(hex(&descriptor))),
                ];
                fields.extend(describe_hid(&descriptor));
                Json::obj(fields)
            })
            .collect();
        let driver = driver(&interface).map_or(Json::Null, Json::from);
        out.push(Json::obj([
            ("number", attribute("bInterfaceNumber")),
            ("class", attribute("bInterfaceClass")),
            ("subclass", attribute("bInterfaceSubClass")),
            ("protocol", attribute("bInterfaceProtocol")),
            ("driver", driver),
            ("hid", Json::List(hid)),
        ]));
    }
    Json::List(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    NoDriver,
    ByProgram,
}

fn driver(interface: &Path) -> Option<String> {
    fs::read_link(interface.join("driver")).ok().map(|driver| base_name(&driver))
}

fn has_node(interface: &Path) -> bool {
    children(interface, "").iter().any(|child| !children(&child.join("hidraw"), "hidraw").is_empty())
}

pub fn taken(usb: &Path, pid: &str, interface: i64) -> Option<Taken> {
    let is = |path: &Path, name: &str, want: &str| read(&path.join(name)).is_some_and(|v| v.eq_ignore_ascii_case(want));
    let device = children(usb, "").into_iter().find(|d| is(d, "idVendor", VENDOR) && is(d, "idProduct", pid))?;
    let number = format!("{interface:02x}");
    let wanted = |i: &PathBuf| is(i, "bInterfaceNumber", &number) && is(i, "bInterfaceClass", "03");
    let interface = children(&device, &format!("{}:", base_name(&device))).into_iter().find(wanted)?;
    if has_node(&interface) {
        return None;
    }
    match driver(&interface).as_deref() {
        None => Some(Taken::NoDriver),
        Some("usbfs") => Some(Taken::ByProgram),
        Some(_) => None,
    }
}

fn level_words(support: &Json) -> String {
    match support.as_str() {
        None if *support == Json::Null => "not supported yet".to_owned(),
        Some("full") => "supported".to_owned(),
        Some("experimental") => "supported, changes experimental".to_owned(),
        Some("tested") => "supported, tried on a real one".to_owned(),
        Some("read-only") => "read-only for now".to_owned(),
        Some("part of a supported device") => "part of a supported device".to_owned(),
        Some("paired") => "the headset half of a set: its settings go through the transmitter".to_owned(),
        _ => support.py_str(),
    }
}

/// The first truthy of a device's fields, as text.
fn first_of(found: &Found, keys: &[&str], otherwise: &str) -> String {
    keys.iter().map(|k| found.field(k)).find(|v| v.truthy()).map_or_else(|| otherwise.to_owned(), Json::py_str)
}

/// One line about a device: what it is, and which tool here works with it.
pub fn describe(found: &Found) -> String {
    let name = first_of(found, &["product", "name"], "Unknown SteelSeries device");
    let part = found.field("part");
    let part = if *part == Json::Null || part.as_str() == Some("device") { String::new() } else { part.py_str() };
    let part = if part.is_empty() { String::new() } else { format!(" ({part})") };
    let level = level_words(found.field("support"));
    let mut chars = level.chars();
    let level = chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default();
    let tools: Vec<String> = found.field("tools").as_list().unwrap_or_default().iter().map(Json::py_str).collect();
    let tools = if tools.is_empty() { String::new() } else { format!(": {}", tools.join(", ")) };
    let known = if found.field("known").truthy() { "" } else { ", not in the catalog" };
    format!(
        "{}  {name}{part}, {}, firmware {}{known}. {level}{tools}",
        found.id(),
        first_of(found, &["kind"], "unknown kind"),
        found.field("firmware").py_str()
    )
}

/// Everything Linux knows about a device, for a report on one that isn't supported yet.
pub fn probe_report(found: &Found) -> String {
    let mut lines = vec![describe(found), format!("  port {}", found.field("port").py_str())];
    let (name, product) = (found.field("name"), found.field("product"));
    if name.truthy() && product.truthy() && name != product {
        lines.push(format!("  catalog name: {}", name.py_str()));
    }
    for interface in interfaces(&found.path).as_list().unwrap_or_default() {
        let field = |key: &str| interface.get(key).map(Json::py_str).unwrap_or_default();
        lines.push(format!(
            "  interface {}: class {}, subclass {}, protocol {}",
            field("number"),
            field("class"),
            field("subclass"),
            field("protocol")
        ));
        let nodes = interface.get("hid").and_then(Json::as_list).unwrap_or_default();
        if nodes.is_empty() && field("class") == "03" {
            let driver = interface.get("driver").filter(|d| d.truthy()).map_or_else(|| "none".to_owned(), Json::py_str);
            lines.push(format!("    no hidraw node, driver: {driver}"));
        }
        for hid in nodes {
            let list = |key: &str| hid.get(key).and_then(Json::as_list).unwrap_or_default();
            let reports: Vec<String> = list("reports")
                .iter()
                .map(|r| {
                    let field = |key: &str| r.get(key).map(Json::py_str).unwrap_or_default();
                    let id = r.get("id").filter(|id| id.truthy()).map(|id| format!(" (id {})", id.py_str()));
                    format!("{} {} bytes{}", field("kind"), field("bytes"), id.unwrap_or_default())
                })
                .collect();
            let pages: Vec<String> = list("usage_pages").iter().map(Json::py_str).collect();
            let pages = if pages.is_empty() { "none".to_owned() } else { pages.join(" ") };
            let reports = if reports.is_empty() { "no reports".to_owned() } else { reports.join(", ") };
            let vendor = if hid.get("vendor_defined").is_some_and(Json::truthy) { "; vendor-defined" } else { "" };
            let text = |key: &str| hid.get(key).map(Json::py_str).unwrap_or_default();
            lines.push(format!("    {}: usage pages {pages}; {reports}{vendor}", text("node")));
            lines.push(format!("      descriptor {}", text("descriptor")));
        }
    }
    lines.join("\n")
}

/// Python's `str.splitlines()`.
pub fn split_lines(text: &str) -> Vec<&str> {
    let breaks = |c: char| {
        matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}')
    };
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(breaks) {
        lines.push(&rest[..at]);
        let width =
            if rest[at..].starts_with("\r\n") { 2 } else { rest[at..].chars().next().map_or(1, char::len_utf8) };
        rest = &rest[at + width..];
    }
    if !rest.is_empty() {
        lines.push(rest);
    }
    lines
}

/// steelmc's version, the distro and the kernel: what a report needs to know about this computer, and nothing else.
pub fn system_line(system: &System) -> String {
    let mut pretty = String::new();
    for line in split_lines(&read(&system.os_release).unwrap_or_default()) {
        if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
            strip(value).trim_matches(['"', '\'']).clone_into(&mut pretty); // Gentoo quotes it with ', most with "
        }
    }
    let pretty = if pretty.is_empty() { "Linux" } else { &pretty };
    format!("steelmc {VERSION}, {pretty}, kernel {}", system.kernel)
}

/// A device report for an issue: this computer in one line, what Linux sees of the device, and what was set here.
pub fn report(found: &Found, last: &Json, system: &System) -> String {
    let mut lines = vec![system_line(system), String::new(), probe_report(found)];
    if last.truthy() {
        let set: Vec<String> =
            last.as_obj().unwrap_or_default().iter().map(|(k, v)| format!("{k} {}", v.py_str())).collect();
        lines.extend([String::new(), format!("Last set here: {}", set.join(", "))]);
    }
    lines.join("\n")
}

/// Python's `urllib.parse.quote_plus`.
fn quote_plus(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => out.push(char::from(b)),
            b' ' => out.push('+'),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

fn issue_url(fields: &[(&str, &str)]) -> String {
    let query: Vec<String> = fields.iter().map(|(k, v)| format!("{}={}", quote_plus(k), quote_plus(v))).collect();
    format!("{ISSUES}?{}", query.join("&"))
}

/// A link that opens a new GitHub issue with the report filled in. Nothing is sent until it's submitted there.
pub fn report_url(found: &Found, text: &str) -> String {
    report_url_with(found, None, text)
}

/// A report link with what was tried filled in too, as a guided check does.
pub fn report_url_with(found: &Found, tried: Option<&str>, text: &str) -> String {
    let name = first_of(found, &["product", "name"], "SteelSeries device");
    let title = format!("{name} ({})", found.id());
    let link = |report: &str| {
        let mut fields = vec![("template", "device.yml"), ("title", &title[..]), ("device", &title[..])];
        fields.extend(tried.map(|t| ("tried", t)));
        fields.push(("report", report));
        issue_url(&fields)
    };
    let url = link(text);
    if url.len() <= URL_LIMIT {
        return url;
    }
    // the report descriptors are the long part
    let short: Vec<&str> = split_lines(text)
        .into_iter()
        .filter(|line| !line.trim_start_matches(is_space).starts_with("descriptor "))
        .collect();
    link(&format!(
        "{}\n(The descriptors didn't fit in the link: steelmc-devices report prints them.)",
        short.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::{describe_hid, quote_plus, split_lines};
    use steelmc_common::Json;
    use steelmc_hid::unhex;

    #[test]
    fn descriptors_are_decoded_as_far_as_a_report_needs() {
        let arctis = unhex("06c0ff0901a10106c1ff150026ff00750809f09540810209f19540910209f2960202b102c0").unwrap();
        let fields = Json::obj(describe_hid(&arctis));
        let want = r#"{"usage_pages": ["ffc0", "ffc1"], "vendor_defined": true, "reports": [{"id": 0, "kind": "feature", "bytes": 514}, {"id": 0, "kind": "input", "bytes": 64}, {"id": 0, "kind": "output", "bytes": 64}]}"#;
        assert_eq!(fields.dumps(), want);
        let cut = Json::obj(describe_hid(&[0xFE, 0x10, 0x01, 0x02]));
        assert_eq!(cut.dumps(), r#"{"usage_pages": [], "vendor_defined": false, "reports": []}"#);
    }

    #[test]
    fn text_helpers_match_python() {
        assert_eq!(quote_plus("a b/é~"), "a+b%2F%C3%A9~");
        assert_eq!(split_lines("a\r\nb\rc\n\nd\n"), ["a", "b", "c", "", "d"]);
        assert_eq!(split_lines(""), Vec::<&str>::new());
    }
}
