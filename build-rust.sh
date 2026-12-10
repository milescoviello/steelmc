#!/bin/sh
# Build one of the tools written in Rust and print the path of its binary: build-rust.sh TOOL
# Used by the tools' install.sh. Needs cargo with Rust 1.85 or newer.
set -eu

repo=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
tool=$1
if ! command -v cargo >/dev/null 2>&1; then
    echo "$tool is written in Rust. Install cargo (your distro's package, or https://rustup.rs) and run this again." >&2
    exit 1
fi
version=$(cargo --version | sed -n 's/^cargo \([0-9]*\)\.\([0-9]*\).*/\1 \2/p')
major=${version% *} minor=${version#* }
if [ -z "$version" ] || [ "$major" -lt 1 ] || { [ "$major" -eq 1 ] && [ "$minor" -lt 85 ]; }; then
    echo "$tool needs Rust 1.85 or newer, and this is $(cargo --version). https://rustup.rs has a newer one." >&2
    exit 1
fi
(cd "$repo" && cargo build --release --locked --quiet -p "$tool")
echo "${CARGO_TARGET_DIR:-$repo/target}/release/$tool"
