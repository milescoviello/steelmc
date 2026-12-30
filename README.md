# steelmc

A SteelSeries GG alternative for Linux: set up Apex keyboards, Rival and Aerox mice, and Arctis headsets. Actuation, rapid trigger, DPI, lighting, screens, EQ and ChatMix, from an app or the command line. Not affiliated with SteelSeries.

Project page: [milescoviello.com/projects/steelmc](https://milescoviello.com/projects/steelmc/)

![The keyboard page, with sample data: a key bound on the SteelSeries layer, and the keyboard's screen mirrored](docs/bindings.png)

| Folder | What it is | Device |
|---|---|---|
| [`devices`](devices/README.md) | `steelmc-devices`: which SteelSeries devices are plugged in, and settings for 80 more mice, 55 more headsets, 108 more keyboards (71 of them in MSI laptops), 28 MSI lighting devices, 11 mousepads, 2 microphones and 2 speakers: DPI, polling, lighting, buttons, actuation, rapid trigger, sidetone, EQ, battery, ChatMix | Any, and most Rival, Sensei, Prime, Kana, Kinzu and Aerox mice, Apex keyboards, Arctis headsets, QcK Prism pads and Alias mics |
| [`gui`](gui) | `steelmc`: one window for all of it | All of these |
| [`audio`](audio/README.md) | `steelmc-audio`: separate Game and Chat outputs balanced by the headset's ChatMix dial, and EQ for the headset's output and mic, through PipeWire | Arctis headsets whose dial needs software mixing, and any output or mic for the EQ |
| [`tray`](tray) | `steelmc-tray`: each wireless device's battery in the tray, and a notification when one runs low | Wireless mice and headsets |
| [`aerox`](aerox/README.md) | `aerox`: battery, DPI, polling, sleep, button bindings, lighting | Aerox 9 Wireless mouse |
| [`arctis`](arctis/README.md) | `arctis`: battery, ChatMix, sidetone, mic gain, EQ, surround and the sleep timer | Arctis 9 Wireless headset |
| [`apex-analog`](apex-analog/README.md) | `apex-analog`: live key depth, actuation, rapid trigger, rapid tap, key bindings, lighting, shortcuts, and using key depth as analog input | Apex Pro Gen 3 keyboard, and the first Apex Pro and Apex Pro TKL, partly experimental |
| [`apex-oled`](apex-oled/README.md) | `apex-oled`: the keyboard's screen: system stats, lyrics, notifications, custom frames | Apex Pro Gen 3 keyboard, full size or TKL, and the first Apex Pro; most other Apex keyboards with a screen, experimental |

[DEVICES.md](DEVICES.md) lists every device, with how sure each one is: what was tried on a real one, on which firmware, and when.

## Install

**Any distro:**

```
git clone https://github.com/milescoviello/steelmc
cd steelmc
./install.sh
```

It installs anything missing with the distro's own packages (Rust's cargo, which builds everything here, and libjpeg-turbo, FreeType and raqm for the keyboard's screen) on Arch, Debian, Ubuntu, Fedora, openSUSE, Gentoo, Void and Alpine. It asks for the password once for the udev rules, so the devices open without sudo, and it puts SteelMC in the app menu. Everything is built from the clone, so `git pull` and `./install.sh` update it. `./install.sh --yes` doesn't ask anything, and `./install.sh --systemd` starts the keyboard screen's daemon with a systemd user unit instead of an autostart entry. To install just some tools, run the `install.sh` in their folders.

**Any distro, system-wide:** `make && sudo make install` builds the app and the tools and puts them under `/usr/local`, and `sudo make uninstall` takes them out again. Packagers: `make && make DESTDIR="$pkgdir" PREFIX=/usr install`. [`packaging`](packaging/README.md) has the recipes for the AUR and Fedora's Copr.

Everything here is written in Rust and builds with cargo, Rust 1.85 or newer. The app opens on any Wayland or X11 desktop: it draws with OpenGL (EGL on Wayland, GLX on X11) and finds the desktop's font with fontconfig. `apex-oled` loads libjpeg-turbo's TurboJPEG, FreeType and raqm when it runs.

**Updating:** `steelmc-update` updates steelmc the way it was installed. In a clone, it pulls and runs `install.sh` again. With a package, it gets the newest release's package for the distro and the machine (x86_64 or aarch64), checks it against the release's SHA256SUMS and installs it with the package manager. A copy from a package repository updates with the rest of the system, and `steelmc-git` from the AUR with the AUR helper: it says so instead. After `make install`, it gets the release's source, builds it with `make` and runs `make install` again. `steelmc-update --check` only says whether there's something new. When steelmc came from a package or `make install`, the app also shows a slim line at the top when a new release is out: Update runs `steelmc-update`, and Not now hides it until the next release. The app asks GitHub once a day at most, and `STEELMC_NO_UPDATE_CHECK=1` turns that off.

## The app

Run `steelmc`, or find SteelMC in the application menu.

**Mouse:** rebind any button, set DPI stages, polling rate and sleep time, and change lighting. Changes apply as they are made and last until the mouse powers off. **Save to mouse** keeps them, and **Undo changes** goes back to how things were when the page loaded.

![The mouse page](docs/real-mouse.png)

**Headset:** shows whether the headset is connected, its battery, ChatMix and mic. Set sidetone, mic gain, surround, when it turns itself off, and the EQ, as a preset or ten bands. Save to transmitter keeps them.

![The headset page, with sample data](docs/headset.png)

**Sound:** makes separate Game and Chat outputs, so a game and a voice chat each have their own volume, set by the headset's ChatMix dial or by a slider. It puts an equalizer on the headset and another on its mic, and says where it all plays. It works through PipeWire and changes nothing on the headset. [`steelmc-audio`](audio/README.md) does the same from the command line.

**Other devices:** lists every SteelSeries device plugged in. For the ones the definitions in `devices/` cover, it reads battery, connection and ChatMix and shows a control for every setting, and says whether its commands were checked against its own firmware. Changes there are experimental. **Check each setting** tries them one at a time with you watching, puts each back, and ends with a report to send, which is how a device moves up in [DEVICES.md](DEVICES.md).

![Another device's settings, with sample data](docs/devices.png)

**Keyboard:**
- Each key shows where it fires, fills as it is pressed, and sinks once it passes that point.
- Drag across keys to pick several, or drag from an empty spot (beside the keys too) to box them, then set their actuation or rapid trigger and its distance.
- **Rapid tap**: of two keys held together, the last one pressed wins, for clean strafing. Pairs like A/D W/S.
- The keyboard's screen is mirrored live. The page chooses what it shows, turn it off, or send it a message.
- **Bindings** rebinds any key on the keyboard itself, numpad and wheel included, so it works with no software running. Click a key, the wheel or the button under it on the picture to pick it. Each key has three layers: normally, while the SteelSeries key is held, and on a deeper press.
- Keys bound on the SteelSeries layer glow while it's held, like the keyboard's own; pick the glow colour.
- A lighting effect can reach the Aerox 9 Wireless too (The mouse too): its zones follow the keyboard's left, middle and right. **Your bindings** lists every change with a Remove button.
- Shortcuts fire while the SteelSeries key is held and another key is pressed. The keys the keyboard keeps for itself light up red while it is held, and can't be used.
- **Controller…** opens a window that turns keys into a game controller: any stick direction, trigger or button, an axis of their own (up to 64), or two keys sharing one axis. Holding the SteelSeries key and a chosen toggle key turns it off and on, and that key glows to show which.

![The Controller window, with sample data](docs/controller.png)

![The keyboard page, with sample data](docs/keyboard.png)

![Keys filling live as they're pressed](docs/keyboard-live.png)

![Dragging a box across the keys](docs/real-drag-select.png)

![The keyboard's screen mirrored in the app](docs/real-screen-mirror.png)

![Keys filling as they're pressed, with the screen's mode menu open](docs/real-live-depth.png)

The last three are from a slightly older build, where the enlarged screen view was cut off at the sides.

**Battery in the tray:** `steelmc-tray` puts each wireless device's battery in the tray: the Aerox 9 Wireless, the Arctis 9 (its voltage, since it gives no percentage), and any other device whose definition reads its battery. It looks once a minute, and with `notify-send` (libnotify) installed it says so when one falls to 20%, and again at 10%. Clicking it opens SteelMC. `steelmc-tray autostart on` starts it at login, and `steelmc-tray --once` just prints the levels. On a desktop without a tray, the notifications still come.

## Help test your device

Most devices here have never been tried on a real one, so if you have one, a few minutes help everyone else who does:

- **In the app:** Other devices, pick yours, then **Check each setting**. It tries each one, asks what you see, puts it back and writes the report.
- **By hand:** [pick the form for your kind of device](https://github.com/milescoviello/steelmc/issues/new/choose). It says how to try each thing, with an example and boxes to tick. The Apex Pro, Apex Pro TKL and Apex Pro Gen 3 have their own, since the app's check doesn't cover them.

You can do part of it and add to it later.

## Safety

These tools come from reading each device's firmware, because commands aren't what they look like: on the mouse, some with the "read" bit set restore defaults and save to flash. Each tool only sends commands whose handlers have been read, and stops on firmware it hasn't seen. Writing to flash always takes an explicit save.

## Size and speed

The release build of the app is 12.4 MB, and each tool 0.8 to 2.5 MB (x86_64; aarch64's are a little smaller). A package with all of them is 10 to 12 MB. They need glibc 2.28 or newer.

At rest, with GPU rendering on Wayland, the app uses under 0.1% of a CPU core on the mouse, headset and Other devices pages. On the keyboard page it uses 0.8%: it asks for the keyboard's screen every 400 ms to mirror it. It takes 110 to 175 MB of memory. apex-analog's daemon uses 1.8% of a core with the heatmap lighting and typing recording on ([apex-analog's README](apex-analog/README.md#whats-been-tested)).

## Tests

`./check.sh` runs the Rust workspace's formatting, lints and tests, with no device attached and nothing on screen.
The tools and the app were ported from Python (#20): each one's tests replay every case recorded from its Python
version, so the Rust sends the same reports and shows the same output. The Python is gone, and the recordings stay as
the reference.

```
cargo test --workspace                  # everything
cargo test -p steelmc                   # the app: every page, step by step
cargo test -p apex-analog               # creates virtual input devices if it's allowed to
```
