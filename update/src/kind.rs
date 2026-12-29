use super::{World, args};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Git,
    Deb,
    Rpm,
    Copr,
    Arch,
    AurGit,
    Make,
    Copy,
}

pub fn install_kind(root: &Path, probe: &Path, world: &mut dyn World) -> Kind {
    if root.join(".git").is_dir() {
        return Kind::Git;
    }
    let probe = probe.to_string_lossy();
    let managers: [(Kind, &[&str]); 3] = [
        (Kind::Deb, &["dpkg", "-S"]),
        (Kind::Rpm, &["rpm", "-qf", "--qf", "%{VENDOR}"]),
        (Kind::Arch, &["pacman", "-Qo"]),
    ];
    for (kind, query) in managers {
        if !world.which(query[0]) {
            continue;
        }
        let ran = world.run(&args(&[query, &[&*probe]].concat()), true);
        if ran.status != Some(0) || format!("{}{}", ran.stdout, ran.stderr).contains("not owned") {
            continue;
        }
        let owner = ran.stdout.split("is owned by ").nth(1).and_then(|rest| rest.split_whitespace().next());
        if kind == Kind::Arch && owner.is_some_and(|o| o.ends_with("-git")) {
            return Kind::AurGit;
        }
        // Copr puts its own name on what it builds, and dnf already gets the next version from there
        if kind == Kind::Rpm && ran.stdout.starts_with("Fedora Copr") {
            return Kind::Copr;
        }
        return kind;
    }
    // make install leaves its root at PREFIX/lib/steelmc
    let name = |p: Option<&Path>| p.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    if name(Some(root)).as_deref() == Some("steelmc") && name(root.parent()).as_deref() == Some("lib") {
        return Kind::Make;
    }
    Kind::Copy
}
