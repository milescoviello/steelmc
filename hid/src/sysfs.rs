use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One hidraw node: `/dev/hidrawN` and its sysfs entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub dev: PathBuf,
    pub sys: PathBuf,
}

/// Every hidraw node under `root` (normally [`crate::SYSFS_HIDRAW`]), sorted by name as text.
pub fn nodes(root: &Path) -> Vec<Node> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<Node> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.starts_with("hidraw").then(|| Node { dev: Path::new("/dev").join(&name), sys: entry.path(), name })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

impl Node {
    /// The HID device's uevent text.
    pub fn uevent(&self) -> io::Result<String> {
        fs::read_to_string(self.sys.join("device/uevent"))
    }

    /// Bus, vendor and product from the uevent's `HID_ID` line.
    pub fn hid_id(&self) -> Option<(u16, u16, u16)> {
        let uevent = self.uevent().ok()?;
        let id = uevent.lines().find_map(|line| line.strip_prefix("HID_ID="))?;
        let mut parts = id.split(':').map(|part| u32::from_str_radix(part, 16).ok());
        let (bus, vendor, product) = (parts.next()??, parts.next()??, parts.next()??);
        Some((u16::try_from(bus).ok()?, u16::try_from(vendor).ok()?, u16::try_from(product).ok()?))
    }

    /// The interface's HID report descriptor.
    pub fn report_descriptor(&self) -> io::Result<Vec<u8>> {
        fs::read(self.sys.join("device/report_descriptor"))
    }

    /// An attribute of the nearest USB device or interface above this node, such as `bcdDevice` or `bInterfaceNumber`.
    pub fn usb_attribute(&self, name: &str) -> Option<String> {
        let mut dir = fs::canonicalize(self.sys.join("device")).ok()?;
        loop {
            if let Ok(value) = fs::read_to_string(dir.join(name)) {
                return Some(value.trim().to_owned());
            }
            if !dir.pop() {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::nodes;
    use std::fs;
    use std::path::Path;

    fn fake_node(root: &Path, name: &str, usb: &Path, uevent: &str) {
        let hid = usb.join(format!("0003:1038:12C2.{name}"));
        fs::create_dir_all(&hid).unwrap();
        fs::write(hid.join("uevent"), uevent).unwrap();
        fs::write(hid.join("report_descriptor"), [0x06, 0xc0, 0xff]).unwrap();
        fs::create_dir_all(root.join(name)).unwrap();
        std::os::unix::fs::symlink(&hid, root.join(name).join("device")).unwrap();
    }

    #[test]
    fn finds_nodes_and_their_usb_attributes() {
        let tmp = std::env::temp_dir().join(format!("steelmc-hid-sysfs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let (root, usb) = (tmp.join("class"), tmp.join("devices/usb1/1-1"));
        let interface = usb.join("1-1:1.0");
        fs::create_dir_all(&interface).unwrap();
        fs::write(usb.join("bcdDevice"), "0101\n").unwrap();
        fs::write(interface.join("bInterfaceNumber"), "05\n").unwrap();
        fake_node(&root, "hidraw2", &interface, "DRIVER=hid-generic\nHID_ID=0003:00001038:000012C2\n");
        fake_node(&root, "hidraw10", &interface, "HID_ID=0003:00001038:00001640\n");
        fs::create_dir_all(root.join("other")).unwrap();

        let found = nodes(&root);
        let names: Vec<&str> = found.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["hidraw10", "hidraw2"]);
        assert_eq!(found[1].dev, Path::new("/dev/hidraw2"));
        assert_eq!(found[1].hid_id(), Some((3, 0x1038, 0x12c2)));
        assert_eq!(found[1].report_descriptor().unwrap(), [0x06, 0xc0, 0xff]);
        assert_eq!(found[1].usb_attribute("bcdDevice").as_deref(), Some("0101"));
        assert_eq!(found[1].usb_attribute("bInterfaceNumber").as_deref(), Some("05"));
        assert_eq!(found[1].usb_attribute("missing"), None);
        assert_eq!(nodes(&tmp.join("absent")), Vec::new());
        fs::remove_dir_all(&tmp).unwrap();
    }
}
