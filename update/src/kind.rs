//! How this copy of steelmc got here, which decides how it updates.

use super::World;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A git clone: pull and run install.sh again.
    Git,
    Deb,
    Rpm,
    Arch,
    /// steelmc-git from the AUR, which its AUR helper updates.
    AurGit,
    /// `make install`, so the root is PREFIX/lib/steelmc.
    Make,
    /// None of those, such as an unpacked zip.
    Copy,
}

/// The kind of install at `root`: a clone has `.git`; a package owns `probe` (a file it installed); `make install`
/// leaves its root at PREFIX/lib/steelmc.
pub fn install_kind(root: &Path, probe: &Path, world: &mut dyn World) -> Kind {
    if root.join(".git").is_dir() {
        return Kind::Git;
    }
    let probe = probe.to_string_lossy().into_owned();
    for (kind, program, flag) in [(Kind::Deb, "dpkg", "-S"), (Kind::Rpm, "rpm", "-qf"), (Kind::Arch, "pacman", "-Qo")] {
        if !world.which(program) {
            continue;
        }
        let ran = world.run(&[program.to_owned(), flag.to_owned(), probe.clone()], true);
        if ran.status != Some(0) || format!("{}{}", ran.stdout, ran.stderr).contains("not owned") {
            continue;
        }
        let owner = ran.stdout.split("is owned by ").nth(1).and_then(|rest| rest.split_whitespace().next());
        if kind == Kind::Arch && owner.is_some_and(|o| o.ends_with("-git")) {
            return Kind::AurGit;
        }
        return kind;
    }
    let name = |p: Option<&Path>| p.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    if name(Some(root)).as_deref() == Some("steelmc") && name(root.parent()).as_deref() == Some("lib") {
        return Kind::Make;
    }
    Kind::Copy
}
