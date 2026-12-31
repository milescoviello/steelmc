# steelmc

**A SteelSeries GG alternative for Linux.** Set up Apex keyboards, Rival and Aerox mice, and Arctis headsets: actuation, rapid trigger, key bindings, DPI, lighting, keyboard screens, EQ and ChatMix, from an app or the command line. No account, no vendor software. Not affiliated with SteelSeries.

![The keyboard page: where each key fires, two keys being pressed, and the keyboard's own screen](docs/keyboard.png)

[Install](#install) · [Does it work with mine?](#does-it-work-with-mine) · [The app](#the-app) · [Command line](#command-line) · [Help test your device](#help-test-your-device) · [Project page](https://milescoviello.com/projects/steelmc/)

## What it does

- **Apex keyboards:** where each key fires, rapid trigger, rapid tap and protection. Rebind any key on three layers, right on the keyboard. Lighting effects, and what its screen shows. Turn keys into a game controller.
- **Rival, Aerox, Sensei and Prime mice:** DPI steps, polling rate, buttons, lighting, sleep timers and battery.
- **Arctis headsets:** sidetone, mic, EQ, battery and ChatMix. Separate Game and Chat outputs that follow the headset's dial.
- **And more:** QcK Prism mousepads, Alias microphones, Arena speakers, and the lights in MSI laptops and monitors.

On keyboards and mice, a change lasts until the device is unplugged or turned off, and stays only when you press save.

## Install

Pick your distro. Once it's added, steelmc updates with the rest of the system.

<details>
<summary><b>Fedora</b> 43, 44 and 45</summary>

```
sudo dnf copr enable milescoviello/steelmc
sudo dnf install steelmc
```
</details>

<details>
<summary><b>Arch</b>, CachyOS and EndeavourOS</summary>

```
curl -fsSL https://download.opensuse.org/repositories/home:/milescoviello/Arch/x86_64/home_milescoviello_Arch.key | sudo pacman-key --add -
sudo pacman-key --lsign-key FF84266A1EF58C1CABF75AB545B175AC3400FFF2
printf '\n[home_milescoviello_Arch]\nServer = https://download.opensuse.org/repositories/home:/milescoviello/Arch/x86_64\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu steelmc
```
</details>

<details>
<summary><b>Ubuntu</b> 26.04</summary>

```
curl -fsSL https://download.opensuse.org/repositories/home:/milescoviello/xUbuntu_26.04/Release.key | gpg --dearmor | sudo tee /etc/apt/keyrings/steelmc.gpg > /dev/null
echo 'deb [signed-by=/etc/apt/keyrings/steelmc.gpg] https://download.opensuse.org/repositories/home:/milescoviello/xUbuntu_26.04/ /' | sudo tee /etc/apt/sources.list.d/steelmc.list
sudo apt update
sudo apt install steelmc
```
</details>

<details>
<summary><b>Debian</b> 13</summary>

```
curl -fsSL https://download.opensuse.org/repositories/home:/milescoviello/Debian_13/Release.key | gpg --dearmor | sudo tee /etc/apt/keyrings/steelmc.gpg > /dev/null
echo 'deb [signed-by=/etc/apt/keyrings/steelmc.gpg] https://download.opensuse.org/repositories/home:/milescoviello/Debian_13/ /' | sudo tee /etc/apt/sources.list.d/steelmc.list
sudo apt update
sudo apt install steelmc
```
</details>

<details>
<summary><b>openSUSE</b> Tumbleweed and Leap 16</summary>

```
sudo zypper addrepo https://download.opensuse.org/repositories/home:/milescoviello/openSUSE_Tumbleweed/home:milescoviello.repo    # Leap: 16.0 instead of openSUSE_Tumbleweed
sudo zypper refresh
sudo zypper install steelmc
```
</details>

**Any other distro, or an older Debian or Ubuntu:** download a package from the [releases page](https://github.com/milescoviello/steelmc/releases) (.deb, .rpm or Arch, for Intel/AMD and ARM, on anything since 2018), or build it from a clone:

```
git clone https://github.com/milescoviello/steelmc
cd steelmc
./install.sh
```

`install.sh` works on Arch, Debian, Ubuntu, Fedora, openSUSE, Gentoo, Void and Alpine. It installs what's missing with the distro's own packages, builds everything, and asks for your password once, so the devices open without sudo. `./install.sh --yes` asks nothing else, and `./install.sh --systemd` starts the keyboard screen's daemon with systemd. To install one tool, run the `install.sh` in its folder.

Then open **SteelMC** from the app menu, or run `steelmc`. Replug the device if it doesn't show up straight away.

**Updating:** from a package repository, it updates with the rest of the system. Otherwise run `steelmc-update`, or press Update when the app says a new version is out. It updates steelmc the way it was installed, and checks every download against the release's checksums. The app asks GitHub at most once a day, and `STEELMC_NO_UPDATE_CHECK=1` turns that off.

## Does it work with mine?

steelmc covers more than 290 SteelSeries devices. [DEVICES.md](DEVICES.md) lists each one, with what was tried on a real one, on which firmware, and when.

| | |
|---|---|
| **Tried on a real one** | Apex Pro Gen 3, Apex Pro, Apex Pro TKL Wireless, the first Apex, Aerox 9 Wireless, Rival 5, Arctis 9 Wireless |
| **Experimental** | 79 more mice, 59 more headsets, 106 more keyboards (71 of them in MSI laptops), 28 MSI lighting devices, 11 mousepads, 2 microphones, 2 speakers |

Experimental means the commands come from the device's own firmware or from how the model is known to work, but nobody has reported trying them yet. The app says so before the first change. With one of these, [you can help](#help-test-your-device).

## The app

**Keyboard.** Each key shows where it fires, and fills as you press it. Click keys or drag a box around them to set their actuation, rapid trigger or protection. Under Bindings, click a key, the wheel or the button under it to change what it does: normally, while the SteelSeries key is held, or on a deeper press. Bindings live on the keyboard, so they work on any computer. Keys are named as in your desktop's keyboard layout, in any language.

![Rebinding Caps Lock to Esc](docs/bindings.png)

**Switch by app.** Pick an app that's open, and the setup and lighting it gets. The keyboard changes when that app comes to the front, on KDE, Hyprland, Sway and X11.

![A setup and lighting for each app](docs/apps.png)

**Controller.** Keys become sticks, triggers, buttons, or axes of their own, up to 64. A toggle key turns it on and off while the SteelSeries key is held.

![W, A, S and D picked for a stick](docs/controller.png)

**Mouse.** Rebind any button, and set the DPI steps, polling rate, sleep time and lighting. Save setups and pick which app or game gets which, with or without a SteelSeries keyboard.

![The mouse page](docs/mouse.png)

![Saved setups for a mouse, and the app each one goes with](docs/mouse-setups.png)

**Headset.** Battery, ChatMix and mic at a glance. Set sidetone, mic gain, surround, when it turns itself off, and the EQ.

![The headset page](docs/headset.png)

**Sound.** Separate Game and Chat outputs, set by the headset's dial or a slider, an equalizer for the headset and one for its mic. It works through PipeWire and changes nothing on the headset.

![The sound page](docs/sound.png)

**Your device on its own tab.** The Mouse, Keyboard and Headset tabs show the one you have, with a menu for each button, DPI steps, colours to pick, an equalizer, or a picture of the keyboard to click on. With two of a kind, pick one at the top.

![A Rival 3 on the Mouse tab, with a list to pick another mouse](docs/own-device.png)

![An Apex Pro TKL on the Keyboard tab, with W, A, S and D picked](docs/own-keyboard.png)

**Other devices.** Everything SteelSeries that's plugged in, with a control for each setting. **Test this device** tries them one at a time with you watching, puts each back, and ends with a report to send.

![A Rival 3's settings](docs/devices.png)

**Batteries in the tray**, at the top right, shows each wireless device's battery in the desktop's tray after every login, and says when one gets low.

## Command line

Everything the app does, and a good deal more.

| Tool | What it's for |
|---|---|
| [`apex-analog`](apex-analog/README.md) | Apex Pro keyboards: key depth, actuation, rapid trigger, bindings, lighting effects, macros, setups that switch by app, lights from games (GameSense), and keys as a controller, mouse or MIDI |
| [`apex-oled`](apex-oled/README.md) | The keyboard's screen: system stats, lyrics, notifications, video, or anything you draw |
| [`aerox`](aerox/README.md) | Aerox 9 Wireless |
| [`arctis`](arctis/README.md) | Arctis 9 Wireless |
| [`steelmc-devices`](devices/README.md) | Every other device: list them, change settings, check them, make a report |
| [`steelmc-audio`](audio/README.md) | Game and Chat outputs, and the EQ for the headset and its mic |
| [`steelmc-tray`](tray) | Batteries in the tray, and a notification when one runs low. `steelmc-tray keep on` turns the first Apex keyboards' macro keys on again after every replug |
| `steelmc-update` | Updates steelmc the way it was installed |

## Help test your device

Most devices here have never been tried on a real one, so if you have one, a few minutes help everyone else who does:

- **In the app:** the Mouse, Keyboard or Headset tab, or Other devices for the rest, then **Test this device** (**Check each setting** in 0.1.4 and older). It tries each one, asks what you see, puts it back and writes the report.
- **By hand:** [pick the form for your kind of device](https://github.com/milescoviello/steelmc/issues/new/choose). It says how to try each thing, with an example and boxes to tick. The Apex Pro, Apex Pro TKL and Apex Pro Gen 3 have their own, since the app's check doesn't cover them.

You can do part of it and add to it later.

## Safety

These tools come from reading each device's firmware, because commands aren't what they look like: on one mouse, some with the "read" bit set restore the defaults and save them. Each tool only sends commands whose handlers have been read, and stops on firmware it hasn't seen. Writing to flash always takes an explicit save. Each tool's README lists every command it can send.

## Building and packaging

Everything is in Rust, 1.85 or newer. `make && sudo make install` puts it under `/usr/local`, and `sudo make uninstall` takes it out again. Packagers: `make && make DESTDIR="$pkgdir" PREFIX=/usr install`. [`packaging`](packaging/README.md) has the recipes for Arch, Fedora, openSUSE, Debian and Ubuntu.

The app opens on any Wayland or X11 desktop: it draws with OpenGL and finds the desktop's font with fontconfig. `apex-oled` loads libjpeg-turbo, FreeType and raqm when it runs. The programs need glibc 2.28 or newer.

**Size and speed:** the app is 12.4 MB, each tool 0.8 to 2.5 MB, and a package with all of them 10 to 12 MB. At rest the app uses under 0.1% of a CPU core, 0.8% on the keyboard page, and 110 to 175 MB of memory. With the heatmap lighting and typing recording on, `apex-analog`'s daemon uses 1.8% of a core.

**Tests:** `./check.sh` runs formatting, lints and every test, with no device attached and nothing on screen. The pictures here are drawn by `cargo run -p steelmc --example screenshots -- FOLDER`, with sample data.
