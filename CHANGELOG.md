# Changelog

## Unreleased

**New**

- **The macro keys of the first Apex keyboards can stay on** (Apex, Apex 350, Apex [RAW], Apex 300): tick **Set it again after a replug** under Extra keys, or run `steelmc-tray keep on`. The keyboard forgets them when it loses power, so steelmc turns them on again at each plug-in, at every login and after a suspend. It writes nothing to the keyboard.

**Tried on a real one**

- **The first Apex** (`1038:1202`): its owner reports that brightness, colour and turning on the macro keys work. The polling rate is the only setting left untried.

## 0.1.7

Every device has proper controls now, and a mouse can switch its settings with the app in front.

**New**

- **Proper controls for every device**, instead of text to type: a colour to pick, DPI steps, a menu for each mouse button, equalizer sliders, colours over time. They're sorted into Buttons, Sensitivity, Lighting and so on.
- **Mouse setups, and switching them by app:** save how a mouse is set under a name, then pick which app or game gets which. **Setups** at the top of the Mouse tab, for the Aerox 9 and every other mouse steelmc can set. It needs no SteelSeries keyboard, starts at login once it's on, and writes nothing to the mouse's memory. For a mouse that can't be asked how it's set, a setup holds what was set in steelmc. In a terminal: `steelmc-tray mouse-apps on`.
- **A picture of the keyboard** for the Apex Pro TKL, Apex Pro Mini, Apex 9, Apex 7 and Apex 5, wired and wireless: click keys or drag across them to set how deep they fire, rapid trigger or their colour. Before, that was a line like `1.8,w=0.5,a=0.5`. An ISO keyboard has a box to tick, since these don't say which they are.
- **The extra keys of the first Apex keyboards** (Apex, Apex 350, Apex [RAW], Apex 300, Guild Wars 2 Keyboard, OMEN Keyboard) can be turned on, with `steelmc-devices set 1202 extra_keys on` or in the app. They send nothing until then, and the keyboard forgets it when it's unplugged. Not tried on a real one yet.
- The Apex, 350, [RAW] and 300 are matched against their own firmware now, and the [RAW] and 300 no longer need sudo.

**Fixed**

- **The polling rate of the first Apex keyboards** (Apex, Apex 350, Apex [RAW], Apex 300, Guild Wars 2 Keyboard, OMEN Keyboard): the keyboard saves a new rate at once, with the colours and brightness it has at that moment. `steelmc-devices` and the app now ask first, and the guided check leaves it out. Before, the check said it saved nothing, and then saved its test colour.
- **A device that another program has taken over** was said not to be plugged in. A program that talks to it through libusb, or a udev rule that starts one, takes its control interface away from the system. The error now says so, and a device report names the driver of an interface that has no hidraw node.

**Tried on a real one**

- **The first Apex Pro** (`1038:1610`): its owner reports that the SteelSeries layer's glow colour and moving the layer to another key work too, and that an ISO board is drawn right, with its two extra keys and German letters. How long protection lasts is the only setting left untried.
- **The Apex Pro Gen 3's screen**, with the Rust `apex-oledd`.

## 0.1.6

The app shows your own mouse, keyboard and headset, and speaks the layout of your keyboard.

**New**

- **Keys are named as your keyboard layout names them**, whichever it is: a German keyboard shows Z, Y, Ä, Ö and Ü where they are, and a Russian or Hebrew one its own letters. What you type follows it too, so `ctrl+z` for a button or a key, `W/S` for rapid tap and the controller's rules mean the keys you see. The app asks the desktop for the layout, and takes the first if there are several. The overlay, the key-depth view on the keyboard's screen and the keys typed for other devices follow it as well. The command line still uses US names.
- **Your own device on the Mouse, Keyboard and Headset tabs**, whichever supported one it is. Until now those tabs were for a few models, and everything else was under Other devices. With two of a kind, pick one at the top of the tab, and it's remembered.

**Fixed**

- **Text typed by a shortcut or a macro** comes out as written on any keyboard layout, with AltGr and accents where a letter needs them. It used to assume a US keyboard, so "yes" came out as "zes" on a German one and umlauts were refused. A letter the layout doesn't have is refused by name.

## 0.1.5

Setups that switch with the app in front get a window of their own. A mouse or headset that's off no longer shows as full or starting up.

**New**

- **Switch by app** on the app's Keyboard tab: pick an open app and the saved setup and lighting it gets, and the keyboard changes when that app comes to the front. Until now this was only a file written by hand, for `apex-analog auto`.
- **Lights from games** on the app's Keyboard tab: the switch for `apex-analog gamesense`, which lights the keys from games that send GameSense events.
- A rule for `apex-analog auto` can name the app itself, with `"app"`, and not only a part of its window's title. `apex-analog auto --windows` lists the apps that are open.
- **Batteries in the tray** has a switch in the app, at the top right. It starts at once and at every login.
- `steelmc-tray stop` ends the one that's running, and `steelmc-tray autostart status` says whether it starts at login.
- **ISO keyboards** are drawn as ISO in the app, with the tall Enter and the two keys US keyboards don't have, beside Enter and left Shift. Both can be set and rebound like the rest now, and lighting effects reach them. Not tried on a real one yet.
- **Test this device** on the Other devices tab, in plain sight next to the line that says nobody has tried yours. It was called Check each setting, at the bottom.

**Fixed**

- `apex-analog auto` says why it can't work and stops, on a desktop that doesn't tell which window is focused or without `kdotool` or `xdotool`. It used to stay on the default rule for ever.
- The Arctis 9's transmitter was said to be starting up for as long as the headset was off. It says the headset isn't heard from now.
- Starting `steelmc-tray` twice no longer shows two icons and every notification twice.
- A wireless Aerox 3, Aerox 5 or Prime, or a wireless Apex Pro on its receiver, that's off or asleep is said to be out of reach. Its battery used to show as 100% and charging, and a setting sent to it counted as made.

**Tried on a real one**

- **The first Apex Pro** (`1038:1610`): its owner reports that the volume wheel, the button under it and where a deeper press starts work too. Moving the SteelSeries layer to another key, its glow colour and how long protection lasts are the only ones left untried.

## 0.1.4

The app gets a Sound tab, and steelmc is ready for package repositories.

**New**

- **Sound tab** in the app: separate Game and Chat outputs with their balance, an equalizer for the headset and one for its mic, and which output to use. Until now this was only on the command line, as `steelmc-audio`.
- **Recipes to build from source** on Arch, Fedora, openSUSE, Debian 13 and Ubuntu 26.04, in `packaging/`.

**Changed**

- A copy installed from a package repository updates with the rest of the system. `steelmc-update` and the app leave it alone.

## 0.1.3

Protection for the Apex Pro keyboards, and fixes from the reports people sent in.

**New**

- **Protection** on the Apex Pro Gen 3 and the first Apex Pro and Apex Pro TKL, in the app and as `apex-analog protect`: just after a key fires, the keys around it have to be pressed deeper, so a slip doesn't type.
- **Numpad names** like `numpad8` and `numpad+` for a mouse's buttons and in `apex-analog bind`. Before, numpad 8 was only `kp8`.

**Fixed**

- **The volume wheel** and the button under it can be clicked on the app's picture of the keyboard to rebind them. They were only in a list that didn't say so.
- **What a mouse button can be set to** is now listed by `steelmc-devices settings`, and in the message for a name it doesn't know.

**Tried on a real one**

- **The Rival 5** (`1038:183c`) is listed as tested: its owner went through every setting on a real one, and they all work.
- **The first Apex Pro** (`1038:1610`): its owner reports that bindings on every layer, protection and saving to the keyboard work too, so those no longer say they haven't been tried. The volume wheel, where a deeper press starts, the SteelSeries layer's key and glow colour, and how long protection lasts still do.

## 0.1.2

Fixes from the first reports people sent in on their own devices.

**Fixed**

- **The guided device check** asked about a mouse's default lighting when it couldn't be seen, so a working mouse could get a "no". It now tries it after the rainbow effect, and turns it off to do so. The results name the steelmc version that made them.
- **Default lighting on the wired Aerox 3, Aerox 5 and Rival 3 Gen 2** no longer offers the reactive choices, which their firmware ignores. `reactive_color` sets lights that react to clicks.

**Tried on a real one**

- **The first Apex Pro** (`1038:1610`): an owner reports that its screen, actuation, rapid trigger, rapid tap and lighting work, so changing those no longer says they haven't been tried. Bindings, deeper presses and saving still do.

## 0.1.1

Fixes for the first problems people reported, and more devices. Most of it is for devices marked experimental in [DEVICES.md](https://github.com/milescoviello/steelmc/blob/main/DEVICES.md): it comes from their firmware or SteelSeries' own device files, and hasn't been tried on a real one yet. `steelmc-devices check` tries each setting on yours, puts it back, and writes the report that changes that.

**Fixed**

- **The screen on the Apex Pro, Apex Pro TKL, Apex 7 and Apex 7 TKL** was garbled: these keyboards take the pixels row by row, not in the Gen 3's order.
- **The screen on the Apex Pro TKL Gen 3** no longer sits one pixel to the right.
- **The app's Mouse, Keyboard and Headset tabs** name a device whose settings are on the Other devices tab and point there, instead of calling it not reachable.
- **The Arctis Pro and its GameDAC** are no longer treated as an Arctis 7, whose commands they don't take. The GameDAC gets its own settings: sidetone, high gain, equalizer preset and line out mode.
- **High gain on the Arctis Nova Pro**: on set low gain, and off did nothing.
- **Equalizers** on the Arctis Nova Pro, Nova 4, Arena 7 and Arena 9 sent bands in a form the device can't read, and the Nova 7 line got half the gain asked for.
- **Timers** on the Arctis Nova Pro and Nova Elite meant other times than they said (5 was 30 minutes), and the Nova Pro Wireless's were labelled wrong.
- **The Arctis Nova 7** now keeps its "Bluetooth on when powered on" setting, and has `save`.
- **`apex-analog idle-rate`** now holds while no key is touched: sensors wandering at rest brought the full read rate back every few seconds.

**New**

- **More keyboard screens** with `apex-oled` and its daemon: the Apex Pro TKL Wireless and its 2024 model (cable or dongle), the Apex Pro TKL (2022) and the Apex 5.
- **The Arctis 5** in all four editions, and the Arctis Pro: sidetone and microphone volume.
- **The guided device check** measures a mouse's polling rate while the mouse is moved, says how to see each setting, tries a colour far from the one it puts back, and no longer asks about a timer, which there's nothing to see of. Leaving it part way always puts the setting back.
- **Commands checked against their own firmware** for 35 more models, among them the Rival 3, Rival 310, Sensei TEN and Arctis Nova 7.

## 0.1.0

The first release. Every program here is written in Rust.

- **`steelmc`**, the app, has pages for:
  - the mouse: buttons, DPI stages, polling, sleep and lighting;
  - the headset;
  - the keyboard: live key depth, actuation and rapid trigger, rapid tap, bindings on three layers, shortcuts, the screen mirrored, and a game controller made from keys;
  - every other SteelSeries device plugged in, with a guided check that tries each setting and ends with a report.
- **`apex-analog`** handles the Apex Pro Gen 3's analog keys and much more:
  - the keys as a controller, mouse, MIDI or pressure typing;
  - lighting effects, also across the Aerox 9 Wireless;
  - per-app setups on KDE, Hyprland, Sway and X11;
  - GameSense for games that light SteelSeries keyboards;
  - a typing profile, and network outputs;
  - an optional slower idle read (`idle-rate`).
- **`apex-oled`** and its daemon `apex-oledd` drive the keyboard's screen: system stats (NVIDIA and AMD), lyrics, video, a game's FPS, a local model's speed, notifications, and custom frames or text in any script. The earlier Apex Pro and Apex 7 boards are experimental.
- **`aerox`** (Aerox 9 Wireless) and **`arctis`** (Arctis 9 Wireless) are the mouse's and headset's own tools.
- **`steelmc-devices`** lists every SteelSeries device plugged in. Its definitions cover hundreds more models, and [DEVICES.md](DEVICES.md) says how sure each one is.
- **`steelmc-tray`** puts wireless batteries in the tray, with an alert when one runs low.
- **`steelmc-audio`** makes Game and Chat outputs balanced by a headset's ChatMix dial, and EQ for the headset and its mic, through PipeWire.
- **`steelmc-update`** checks every download against `SHA256SUMS`.
- **Packages:** .deb, .rpm and Arch, for x86_64 and aarch64, on glibc 2.28 or newer. Optional systemd user units are included for the two daemons.
