# Security

## Reporting

Open an [issue](https://github.com/milescoviello/steelmc/issues). If the details shouldn't be public yet, contact the maintainer through GitHub instead. There's no private advisory process.

## apex-analog: what it reads and writes

- Sensor reads only touch the keyboard's vendor interface. Nothing on the keyboard changes unless a command asks for it.
- `apex-analog save` is the only command that writes the keyboard's flash, and it asks first. Nothing resets or recalibrates the keyboard.
- `install.sh` installs a udev rule granting the logged-in user access (`uaccess`) to the keyboard's `hidraw` and `event` nodes and to `/dev/uinput`. Anyone logged in on this machine can then read the keyboard's sensors and create virtual devices. Run it as the desktop user, not root.
- Standard library only: `pip install .` pulls no third-party package, and no SteelSeries firmware or code is shipped.

## apex-analog: what can leak typed text

- `profile` stores per-key totals, never the order of keys, so it can't be read back as text.
- `typeprint` uses a fixed phrase, so a real password can't end up in its file.
- `macro record` stores key presses in order, in a private file — don't type passwords during a recording.
- `stream --udp`, `--osc`, `--serve` and `overlay` can carry every key press. `--serve` listens on 127.0.0.1 only and refuses pages from other sites. `--keys all` over the network is refused; list the keys to send.
- No audio is recorded: the `music` lighting effect listens to the audio output with `parec` and keeps nothing.
