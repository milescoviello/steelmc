# AGENTS.md

**Reread this file often and never drop a rule from it.** This repository is public: write everything (code,
comments, docs, commits, issues, PRs) as neutral project text for any reader. No personal names, private hosts or
IPs, tokens, local setup details, or "you" addressed to a maintainer.

steelmc configures SteelSeries gear on Linux with no vendor software: one app plus per-device tools (`apex-analog`,
`apex-oled`, `aerox`, `arctis`, `devices`). See [README.md](README.md) and each tool's README.

## Check before every push

`./check.sh` (every tool's hardware-independent tests, with `DeprecationWarning` as an error, then `cargo fmt`,
`cargo clippy` with warnings as errors and `cargo test`) must pass. CI runs the same tests on Python 3.14 and 3.15,
plus the GUI, an install into a scratch root, and a build on the oldest supported Rust (`rust-version` in
`Cargo.toml`).

## Rules

- Never send a command to a device whose firmware handler has not been read first. Some commands sit one bit away
  from safe reads; one sweep once put a keyboard into its emergency bootloader. Every command a tool can send is
  listed in its README's safety section.
- Only explicit save commands write flash, and they ask first. Nothing resets or recalibrates a device.
- Devices are marked supported, tested or experimental, and a change to an untested device says so when first used.
- No SteelSeries firmware or code in the repository.
- Tests run without hardware. Never test against a device in CI.
- Release assets are built from the tagged commit and listed in `SHA256SUMS`.

## Code

- Every function does what it says or fails with a clear error. No fake success, no silent fallback.
- Short functions and files, clear names, comments only where useful. No dead code. No TODOs: open an issue.
- Every fixed bug gets a regression test.
- The tools are moving from Python to Rust (#20). A Rust tool replaces its Python one only when it sends the same
  reports and prints the same output for every recorded case (`<tool>/tests/*.json`, recorded from the Python by
  `<tool>/record_fixtures.py` with `hid/record.py`). Then the Python goes, and its recordings stay as the reference: a
  change in behaviour changes the Rust and the recorded case together. `unsafe` lives only in `hid/`, each block with a
  `SAFETY:` comment.

## GitHub workflow

- An issue for every task and bug. One branch per topic, one PR per branch with `Fixes #N`.
- Label every issue and PR (type, area, priority p0-p2) and put it in a milestone.
- Conventional Commits for commits and PR titles. PR body: What, Tested, checklist.
- Merge your own PR once CI passes and the diff review is clean.
- Docs change in the same commit as the code. Few, short markdown files; notes and logs go in the PR or issue.
- Author `milescoviello`. No emojis.
