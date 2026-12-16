# Contributing

## Tests

```
cargo test -p apex-analog
```

No keyboard needed. The tests replay what was recorded from the Python version before it was removed (`tests/keyboard.json`, `tests/cli.json`), so a change to how a command behaves changes the Rust and its recorded cases together, saying why in the PR. Tests that make virtual devices skip when `/dev/uinput` or the ALSA sequencer isn't reachable.

## On real hardware

```
./install.sh          # builds it into ~/.local/bin, plus a udev rule if access is missing
apex-analog info      # the keyboard, device access, and every key's settings
apex-analog health    # rest drift, noise and range on every switch; hands off the keys for 2 seconds
```

The tool refuses to run on firmware other than 4.16.8, with no override, because on other firmware the same bytes could mean something else.

## Don't send commands the tool doesn't already send

The keyboard's command set includes reset, reboot to bootloader, flash saves and calibration writes, and some commands sit one bit away from safe reads. Sending every command byte once put one keyboard into its emergency bootloader, and it took SteelSeries GG on Windows to get it back. Before adding a command, read its firmware handler and add it to the Safety table in the README.

## House rules

- README claims stay honest: say what was tested on hardware and what is only simulated.
- Commit messages say what changed in behaviour, not what was refactored.
