#!/bin/bash
set -euo pipefail
mkdir -p "${1:?which folder to put it in}"
out=$(realpath "$1")
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' devices/Cargo.toml)
name="steelmc-$version"
committed=$(git log -1 --format=%ct)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

git archive --prefix="$name/" HEAD | tar -x -C "$work"
(
    cd "$work/$name"
    mkdir .cargo
    cargo vendor --quiet --locked vendor > /dev/null
    cat > .cargo/config.toml <<'CONFIG'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"

[net]
offline = true
CONFIG
    # Cargo wants every crate in the lock file to be there, but reads only the manifest of one it doesn't build.
    # Windows' are 60% of the total.
    find vendor/windows* vendor/winapi* -type f \
        ! -name Cargo.toml ! -name .cargo-checksum.json ! -path '*/src/lib.rs' -delete
    # compiled objects, which are for Windows too, don't belong in a source package
    find vendor -type f \( -name '*.o' -o -name '*.a' -o -name '*.lib' \) -print -delete | cut -d/ -f2 | sort -u |
        while read -r crate; do
            # cargo won't build a crate with a file missing from this list
            sed -i 's/"files":{[^}]*}/"files":{}/' "vendor/$crate/.cargo-checksum.json"
        done
    # with an empty home, so a crate this computer happens to have can't hide one that's missing here
    CARGO_HOME="$work/cargo-home" cargo fetch --quiet --locked
)
tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$committed" -czf "$out/$name.tar.gz" "$name"

cp packaging/rpm/steelmc.spec packaging/aur/steelmc/steelmc.install packaging/debian/debian.* "$out/"
cp packaging/scripts/postinstall.sh "$out/debian.postinst"
cp packaging/scripts/postremove.sh "$out/debian.postrm"
sed "s/@VERSION@/$version/" packaging/debian/steelmc.dsc > "$out/steelmc.dsc"
cat > "$out/debian.changelog" <<CHANGELOG
steelmc ($version-1) unstable; urgency=medium

  * See https://github.com/milescoviello/steelmc/blob/v$version/CHANGELOG.md

 -- milescoviello <miles@milescoviello.com>  $(date -R -u -d "@$committed")
CHANGELOG
sum=$(sha256sum "$out/$name.tar.gz" | cut -d' ' -f1)
sed -e 's|^source=.*|source=("$pkgname-$pkgver.tar.gz")|' -e "s|^sha256sums=.*|sha256sums=('$sum')|" \
    packaging/aur/steelmc/PKGBUILD > "$out/PKGBUILD"
# a worker with less than this runs out of room building the app
cat > "$out/_constraints" <<'CONSTRAINTS'
<constraints>
  <hardware>
    <disk><size unit="G">16</size></disk>
    <memory><size unit="G">6</size></memory>
  </hardware>
</constraints>
CONSTRAINTS
ls -l "$out"
