# Contributing

## Tests

```
cargo test -p apex-analog
python3 -m unittest
```

No keyboard needed. The Rust tests replay what `record_fixtures.py` recorded from `apex_analog.py`, the Python version, so a change to how a command behaves goes into the Python first, then the recordings, then the Rust. Tests that make virtual devices skip when `/dev/uinput` or the ALSA sequencer isn't reachable. The Python suite runs on 3.8 or newer; CI runs it on 3.8, 3.11, 3.14 and 3.15, and parses the file against the 3.8 grammar so it stays compatible.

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

- `apex_analog.py` stays one file, standard library only, until the Python tools go (#19).
- README claims stay honest: say what was tested on hardware and what is only simulated.
- Commit messages say what changed in behaviour, not what was refactored.
