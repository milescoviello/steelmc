#!/bin/bash
# What CI checks, without any SteelSeries device: formatting, clippy with warnings as errors, and every test of every
# tool and the app.
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked --quiet -- -D warnings
cargo test --workspace --all-features --locked --quiet
echo "check: ok"
