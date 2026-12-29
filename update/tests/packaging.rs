//! The AUR and Copr recipes name a version of their own, which has to follow each release.

use std::path::Path;

#[test]
fn the_recipes_build_this_version() {
    let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging");
    for (recipe, key) in [("aur/steelmc/PKGBUILD", "pkgver="), ("rpm/steelmc.spec", "Version:")] {
        let text = std::fs::read_to_string(packaging.join(recipe)).unwrap();
        let version = text.lines().find_map(|l| l.strip_prefix(key)).map(str::trim);
        assert_eq!(version, Some(steelmc_devices::VERSION), "{recipe}");
    }
}
