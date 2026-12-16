//! This computer and GitHub, for the updater and the app's daily check: HTTPS with the system's certificates, the
//! programs on PATH, and the terminal.

use crate::{API, Error, Ran, World};
use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

/// This computer and GitHub.
pub struct Real {
    agent: ureq::Agent,
}

impl Real {
    pub fn new() -> Real {
        // ring builds quicker than aws-lc; what it lacks (post-quantum key exchange) GitHub doesn't require
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(provider)
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .user_agent("steelmc-update")
            .build();
        Real { agent: config.into() }
    }
}

impl World for Real {
    fn fetch(&mut self, url: &str, accept: &str) -> Result<Vec<u8>, Error> {
        let response = self
            .agent
            .get(url)
            .header("Accept", accept)
            .call()
            .map_err(|e| Error(format!("Couldn't reach GitHub: {e}")))?;
        match response.status().as_u16() {
            200..=299 => {}
            404 if url == API => return Err(Error("No release has been published yet.".into())),
            code => return Err(Error(format!("GitHub said {code} for {url}"))),
        }
        let mut body = Vec::new();
        response
            .into_body()
            .into_reader()
            .read_to_end(&mut body)
            .map_err(|e| Error(format!("Couldn't reach GitHub: {e}")))?;
        Ok(body)
    }

    fn run(&mut self, argv: &[String], capture: bool) -> Ran {
        let (program, rest) = argv.split_first().expect("a program");
        let mut command = Command::new(program);
        command.args(rest);
        if capture {
            match command.stdin(Stdio::null()).output() {
                Ok(out) => Ran {
                    status: out.status.code(),
                    stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                },
                Err(_) => Ran::default(),
            }
        } else {
            Ran { status: command.status().ok().and_then(|s| s.code()), ..Ran::default() }
        }
    }

    fn say(&mut self, line: &str) {
        println!("{line}");
    }

    fn ask(&mut self, prompt: &str) -> Option<String> {
        if !std::io::stdin().is_terminal() {
            return None;
        }
        print!("{prompt}");
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        // the end of input is no: nothing changes
        match std::io::stdin().lock().read_line(&mut answer) {
            Ok(0) | Err(_) => Some("n".to_owned()),
            Ok(_) => Some(answer),
        }
    }

    fn which(&self, program: &str) -> bool {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path).any(|dir| {
            let file = dir.join(program);
            file.is_file()
                && std::fs::metadata(&file)
                    .is_ok_and(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0)
        })
    }

    fn euid(&self) -> u32 {
        std::os::unix::fs::MetadataExt::uid(&std::fs::metadata("/proc/self").expect("/proc/self"))
    }

    fn temp_folder(&mut self) -> Result<PathBuf, Error> {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let folder = std::env::temp_dir().join(format!("steelmc-update-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&folder).map_err(|e| Error(format!("Couldn't make a folder to download into: {e}")))?;
        Ok(folder)
    }

    fn arch(&self) -> &'static str {
        std::env::consts::ARCH
    }
}

/// Where steelmc is installed: PREFIX/lib/steelmc beside a `make install` or package's PREFIX/bin, else the clone this
/// was built from.
pub fn install_root(exe: &Path) -> PathBuf {
    let lib = exe.parent().and_then(Path::parent).map(|prefix| prefix.join("lib/steelmc"));
    match lib.filter(|l| l.is_dir()) {
        Some(lib) => lib,
        None => Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new("/")).to_owned(),
    }
}

impl Default for Real {
    fn default() -> Real {
        Real::new()
    }
}
