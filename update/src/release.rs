//! A GitHub release: its version, page, source and assets, and comparing versions.

use super::{Error, Kind, REPO};
use steelmc_common::Json;

/// The newest release, as the update needs it.
#[derive(Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub tarball: String,
    /// (name, download URL), in the release's order.
    pub assets: Vec<(String, String)>,
}

impl Release {
    /// From the releases API's JSON.
    pub fn parse(body: &[u8]) -> Result<Release, Error> {
        let bad = || Error("GitHub's answer about the newest release wasn't readable.".into());
        let data = Json::parse(&String::from_utf8_lossy(body)).map_err(|_| bad())?;
        let text = |key: &str| data.get(key).and_then(Json::as_str).unwrap_or_default().to_owned();
        let tag = data.get("tag_name").and_then(Json::as_str).ok_or_else(bad)?;
        let assets = data.get("assets").and_then(Json::as_list).unwrap_or_default();
        let assets = assets
            .iter()
            .map(|a| {
                let field = |key: &str| a.get(key).and_then(Json::as_str).map(str::to_owned);
                Some((field("name")?, field("browser_download_url")?))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(bad)?;
        Ok(Release {
            version: tag.trim_start_matches('v').to_owned(),
            url: text("html_url"),
            tarball: text("tarball_url"),
            assets,
        })
    }

    /// An asset's download URL, by name (the last, should a name come twice).
    pub fn asset(&self, name: &str) -> Option<&str> {
        self.assets.iter().rev().find(|(n, _)| n == name).map(|(_, url)| url.as_str())
    }
}

/// "v1.2.3" or "1.2.3" as numbers; anything after the numbers is ignored, and no numbers is (0).
pub fn parse_version(text: &str) -> Vec<u64> {
    let text = text.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    let mut parts = Vec::new();
    for part in text.split('.') {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            break;
        }
        parts.push(digits.parse().unwrap_or(u64::MAX));
        if digits.len() != part.len() {
            break; // "3-rc1": the numbers end here
        }
    }
    if parts.is_empty() { vec![0] } else { parts }
}

pub fn newer(latest: &str, current: &str) -> bool {
    parse_version(latest) > parse_version(current)
}

/// SHA256SUMS lines as (name, hash), each name once with its last hash.
pub fn checksums(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if let [hash, name] = parts[..] {
            let (name, hash) = (name.trim_start_matches('*').to_owned(), hash.to_lowercase());
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some(entry) => entry.1 = hash,
                None => out.push((name, hash)),
            }
        }
    }
    out
}

/// The release's package for this kind of install, built for `arch` (Rust's name for the machine: x86_64, aarch64).
pub fn pick_asset(kind: Kind, release: &Release, arch: &str) -> Result<String, Error> {
    let (suffix, word) = match kind {
        Kind::Deb => (format!("_{}.deb", debian_arch(arch)), "deb"),
        Kind::Rpm => (format!(".{arch}.rpm"), "rpm"),
        _ => (format!("-{arch}.pkg.tar.zst"), "arch"),
    };
    release.assets.iter().map(|(n, _)| n).find(|n| n.ends_with(&suffix)).cloned().ok_or_else(|| {
        Error(format!(
            "The newest release has no {word} package for this machine ({arch}). Get it from \
             https://github.com/{REPO}/releases"
        ))
    })
}

/// Debian's name for a machine, as its packages' names end.
fn debian_arch(arch: &str) -> &str {
    match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        let names = [
            "SHA256SUMS",
            "steelmc-1.2.0-1-aarch64.pkg.tar.zst",
            "steelmc-1.2.0-1-x86_64.pkg.tar.zst",
            "steelmc-1.2.0-1.aarch64.rpm",
            "steelmc-1.2.0-1.x86_64.rpm",
            "steelmc_1.2.0-1_amd64.deb",
            "steelmc_1.2.0-1_arm64.deb",
        ];
        let assets = names.iter().map(|n| ((*n).to_owned(), format!("https://example/{n}"))).collect();
        Release { version: "1.2.0".into(), url: String::new(), tarball: String::new(), assets }
    }

    #[test]
    fn each_machine_gets_its_own_build() {
        let picked = |kind, arch| pick_asset(kind, &release(), arch).unwrap();
        assert_eq!(picked(Kind::Deb, "x86_64"), "steelmc_1.2.0-1_amd64.deb");
        assert_eq!(picked(Kind::Deb, "aarch64"), "steelmc_1.2.0-1_arm64.deb");
        assert_eq!(picked(Kind::Rpm, "x86_64"), "steelmc-1.2.0-1.x86_64.rpm");
        assert_eq!(picked(Kind::Rpm, "aarch64"), "steelmc-1.2.0-1.aarch64.rpm");
        assert_eq!(picked(Kind::Arch, "x86_64"), "steelmc-1.2.0-1-x86_64.pkg.tar.zst");
        assert_eq!(picked(Kind::Arch, "aarch64"), "steelmc-1.2.0-1-aarch64.pkg.tar.zst");
    }

    #[test]
    fn a_machine_with_no_build_is_told_so() {
        let error = pick_asset(Kind::Deb, &release(), "riscv64").unwrap_err();
        assert!(error.0.contains("no deb package for this machine (riscv64)"), "{}", error.0);
    }
}
