//! What the devices tests share: the made-up /sys trees the recordings were made on.

use serde_json::Value;
use std::path::Path;
use steelmc_hid::unhex;

/// Builds one recorded /sys tree under `root`.
pub fn build(root: &Path, entries: &[Value]) {
    std::fs::create_dir_all(root).expect("root");
    for entry in entries {
        let step = entry.as_array().expect("entry");
        let path = root.join(step[1].as_str().expect("path"));
        let arg = || step[2].as_str().expect("content");
        match step[0].as_str() {
            Some("d") => std::fs::create_dir_all(&path).expect("dir"),
            Some("f") => std::fs::write(&path, arg()).expect("file"),
            Some("b") => std::fs::write(&path, unhex(arg()).expect("hex")).expect("file"),
            Some("l") => std::os::unix::fs::symlink(arg(), &path).expect("link"),
            _ => panic!("unknown entry {entry}"),
        }
    }
}
