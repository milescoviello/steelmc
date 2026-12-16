//! steelmc-update: update steelmc the way it was installed. From a git clone it pulls and runs install.sh again. From
//! a package (.deb, .rpm or Arch) it fetches the newest GitHub release's package for this system, checks it against the
//! release's SHA256SUMS and installs it with the package manager. From `make install` it fetches the release's source,
//! builds it with make and runs make install again. It only ever talks to GitHub.

pub mod app;
mod kind;
pub mod real;
mod release;

pub use kind::{Kind, install_kind};
pub use release::{Release, checksums, newer, parse_version, pick_asset};
use std::fmt::Write;
use std::path::{Path, PathBuf};

pub const REPO: &str = "milescoviello/steelmc";
pub const API: &str = "https://api.github.com/repos/milescoviello/steelmc/releases/latest";
const RESTART: &str = "Restart the app, and run apex-analog stop so its daemon starts again on the new code.";

/// Why an update stopped, said to whoever asked for it.
#[derive(Debug, PartialEq, Eq)]
pub struct Error(pub String);

/// A program that ran: its exit status (None when it couldn't start or was killed) and what it printed.
#[derive(Debug, Default)]
pub struct Ran {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    fn ok(&self) -> bool {
        self.status == Some(0)
    }
}

/// Everything outside the updater, so tests can stand in for it.
pub trait World {
    /// The body of a GET, asking for `accept`.
    fn fetch(&mut self, url: &str, accept: &str) -> Result<Vec<u8>, Error>;
    /// Runs a program; with `capture` its output is kept, else it goes to the terminal.
    fn run(&mut self, argv: &[String], capture: bool) -> Ran;
    fn say(&mut self, line: &str);
    /// Asks on the terminal and returns the answer, or None without a terminal.
    fn ask(&mut self, prompt: &str) -> Option<String>;
    /// Whether a program is on PATH.
    fn which(&self, program: &str) -> bool;
    fn euid(&self) -> u32;
    /// A new empty folder of its own; the updater removes it when done.
    fn temp_folder(&mut self) -> Result<PathBuf, Error>;
    /// The machine, in Rust's words (x86_64, aarch64): which build of a package fits it.
    fn arch(&self) -> &'static str;
}

/// How to run it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Only say whether there's an update.
    pub check_only: bool,
    /// Don't ask.
    pub yes: bool,
    /// From the app: ask for the password with pkexec.
    pub graphical: bool,
}

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

/// As root: sudo from a terminal, pkexec from the app.
fn elevate(argv: Vec<String>, graphical: bool, world: &dyn World) -> Vec<String> {
    if world.euid() == 0 {
        return argv;
    }
    let with = if graphical && world.which("pkexec") { "pkexec" } else { "sudo" };
    std::iter::once(with.to_owned()).chain(argv).collect()
}

fn install_package(kind: Kind, path: &Path, graphical: bool, world: &dyn World) -> Vec<String> {
    let path = path.to_string_lossy().into_owned();
    let argv = match kind {
        Kind::Deb if world.which("apt-get") => args(&["apt-get", "install", "-y", &path]),
        Kind::Deb => args(&["dpkg", "-i", &path]),
        Kind::Rpm if world.which("dnf") => args(&["dnf", "install", "-y", &path]),
        Kind::Rpm if world.which("zypper") => {
            args(&["zypper", "--non-interactive", "install", "--allow-unsigned-rpm", &path])
        }
        Kind::Rpm => args(&["rpm", "-U", &path]),
        _ => args(&["pacman", "-U", "--noconfirm", &path]),
    };
    elevate(argv, graphical, world)
}

/// Fetches one asset into `folder` and checks it against the release's SHA256SUMS.
fn download(name: &str, release: &Release, folder: &Path, world: &mut dyn World) -> Result<PathBuf, Error> {
    let Some(sums) = release.asset("SHA256SUMS") else {
        return Err(Error(
            "The release has no SHA256SUMS, so the download can't be checked. Nothing was installed.".into(),
        ));
    };
    let sums = checksums(&String::from_utf8_lossy(&world.fetch(sums, "application/octet-stream")?));
    let url = release.asset(name).expect("picked from the assets");
    let data = world.fetch(url, "application/octet-stream")?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &data);
    let hex = digest.as_ref().iter().fold(String::new(), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    });
    if sums.iter().find(|(n, _)| n == name).map(|(_, h)| h.as_str()) != Some(hex.as_str()) {
        return Err(Error(format!("{name} doesn't match its checksum. Nothing was installed.")));
    }
    let path = folder.join(name);
    std::fs::write(&path, data).map_err(|e| Error(format!("Couldn't save {name}: {e}")))?;
    Ok(path)
}

/// From a clone: pull and run install.sh again (or, checking, count the commits waiting).
fn update_clone(options: Options, root: &Path, world: &mut dyn World) -> Result<i32, Error> {
    let root_arg = root.to_string_lossy().into_owned();
    if options.check_only {
        world.run(&args(&["git", "-C", &root_arg, "fetch", "--quiet"]), false);
        let behind = world.run(&args(&["git", "-C", &root_arg, "rev-list", "--count", "HEAD..@{u}"]), true);
        let behind = behind.stdout.trim();
        if !behind.is_empty() && behind != "0" {
            world.say(&format!("{behind} new commits are waiting. steelmc-update gets them."));
            return Ok(10);
        }
        world.say("Up to date.");
        return Ok(0);
    }
    if !world.run(&args(&["git", "-C", &root_arg, "pull", "--ff-only"]), false).ok() {
        return Err(Error("git pull didn't work. Is something changed in the clone? git status shows what.".into()));
    }
    let mut install = vec![root.join("install.sh").to_string_lossy().into_owned()];
    if options.yes {
        install.push("--yes".to_owned());
    }
    world.run(&install, false);
    world.say(&format!("Updated. {RESTART}"));
    Ok(0)
}

/// From `make install`: fetch the release's source, build it as this user, then make install as root.
fn make_install(
    release: &Release,
    root: &Path,
    folder: &Path,
    graphical: bool,
    world: &mut dyn World,
) -> Result<Vec<String>, Error> {
    let tarball = folder.join("steelmc.tar.gz");
    let data = world.fetch(&release.tarball, "application/octet-stream")?;
    std::fs::write(&tarball, data).map_err(|e| Error(format!("Couldn't save the source: {e}")))?;
    let unpack = args(&["tar", "-xzf", &tarball.to_string_lossy(), "-C", &folder.to_string_lossy()]);
    if !world.run(&unpack, false).ok() {
        return Err(Error("The release's source didn't unpack. Nothing was changed.".into()));
    }
    let source = std::fs::read_dir(folder)
        .ok()
        .and_then(|entries| entries.flatten().map(|e| e.path()).find(|p| p.is_dir()))
        .ok_or_else(|| Error("The release's source had no folder in it. Nothing was changed.".into()))?;
    let source = source.to_string_lossy().into_owned();
    // builds the tools in Rust as this user, never as root
    if !world.run(&args(&["make", "-C", &source]), false).ok() {
        return Err(Error(
            "Building the tools in Rust didn't finish (it needs cargo, Rust 1.85 or newer). Nothing was changed."
                .into(),
        ));
    }
    let prefix = root.parent().and_then(Path::parent).unwrap_or(Path::new("/")).to_string_lossy().into_owned();
    Ok(elevate(args(&["make", "-C", &source, &format!("PREFIX={prefix}"), "install"]), graphical, world))
}

/// Updates steelmc installed at `root` (`probe` is a file of it the package manager can be asked about), at
/// `installed` version. 0 when up to date or updated, 10 when checking finds a newer release.
pub fn update(
    options: Options,
    root: &Path,
    probe: &Path,
    installed: &str,
    world: &mut dyn World,
) -> Result<i32, Error> {
    let kind = install_kind(root, probe, world);
    match kind {
        Kind::Git => return update_clone(options, root, world),
        Kind::AurGit => {
            return Err(Error(
                "This is steelmc-git from the AUR: update it with your AUR helper (yay -S steelmc-git, say).".into(),
            ));
        }
        Kind::Copy if !options.check_only => {
            return Err(Error(format!(
                "This copy didn't come from git, a package or make install, so it can't update itself. Get the new \
                 one from https://github.com/{REPO}/releases, or clone it with git."
            )));
        }
        _ => {}
    }
    let release = Release::parse(&world.fetch(API, "application/vnd.github+json")?)?;
    if !newer(&release.version, installed) {
        world.say(&format!("Up to date ({installed})."));
        return Ok(0);
    }
    world.say(&format!("steelmc {} is out (you have {installed}). {}", release.version, release.url));
    if options.check_only {
        return Ok(10);
    }
    if !options.yes {
        if let Some(answer) = world.ask("Update now? [Y/n] ") {
            if answer.trim().to_lowercase().starts_with('n') {
                return Ok(0);
            }
        }
    }
    let folder = world.temp_folder()?;
    let installed = install(kind, &release, root, &folder, options.graphical, world);
    let _ = std::fs::remove_dir_all(&folder);
    installed?;
    world.say(&format!("Updated to {}. {RESTART}", release.version));
    Ok(0)
}

fn install(
    kind: Kind,
    release: &Release,
    root: &Path,
    folder: &Path,
    graphical: bool,
    world: &mut dyn World,
) -> Result<(), Error> {
    let argv = if kind == Kind::Make {
        make_install(release, root, folder, graphical, world)?
    } else {
        let name = pick_asset(kind, release, world.arch())?;
        let path = download(&name, release, folder, world)?;
        install_package(kind, &path, graphical, world)
    };
    if !world.run(&argv, false).ok() {
        return Err(Error("The package manager didn't finish. Nothing else was changed.".into()));
    }
    Ok(())
}
