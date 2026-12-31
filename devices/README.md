# steelmc-devices

Which SteelSeries devices are plugged in, and which tool here works with each.

```
steelmc-devices          # list them
steelmc-devices probe    # everything Linux knows about them
steelmc-devices report   # the same, with a link that opens a GitHub issue with it filled in
steelmc-devices --json
```

It only reads what Linux already shows in `/sys`, and sends nothing to any device, so it's safe to run on anything.

It's written in Rust: `./install.sh` builds it with cargo (Rust 1.85 or newer) into `~/.local/bin`, and asks once for the udev rule that lets it reach the devices without sudo. The definitions in `families/` and the catalog are built into the program.

## Settings for many more mice

`families/` holds definitions for over 70 more SteelSeries mice: Rival, Sensei, Prime, Kana and Kinzu, and the Aerox 3 and Aerox 5, wired and wireless. They say which commands set each thing and how its value is sent. Depending on the mouse that's DPI stages, polling rate, colours and lighting effects, button mappings, brightness, sleep and dim timers, battery and saving.

```
steelmc-devices settings 1824            # what a Rival 3 can be set to; nothing needs to be plugged in
steelmc-devices set 1824 sensitivity 400,800,1600
steelmc-devices set 1824 logo_color ff8000
steelmc-devices set 1824 buttons_mapping button4=f13,button5=numpad8
steelmc-devices show 1824                # battery and firmware where it reports them, and what was last set here
steelmc-devices save 1824                # keep it after the mouse loses power, on mice that can
```

A button left out of `buttons_mapping` goes back to its default. A button can be:

- `default`, another button's name (`button4=button5`), `disable`, `dpi`, and on some mice `scrollup` and `scrolldown`
- a media key: `mute`, `playpause`, `next`, `previous`, `stop`, `volumeup`, `volumedown`
- a letter, a digit, or `f1` to `f24`
- `enter`, `escape`, `backspace`, `tab`, `space`, `capslock`, `printscreen`, `scrolllock`, `pause`, `insert`, `delete`, `home`, `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `menu`
- `minus`, `equal`, `leftbracket`, `rightbracket`, `backslash`, `nonushash`, `nonusbackslash`, `semicolon`, `quote`, `backtick`, `comma`, `dot`, `slash`
- `leftctrl`, `leftshift`, `leftalt`, `super`, `rightctrl`, `rightshift`, `rightalt`, `rightsuper`
- on the numpad: `numpad0` to `numpad9`, `numpad+`, `numpad-`, `numpad*`, `numpad/`, `numpad.`, `numpadenter`, `numlock`. `kp8` is the same key as `numpad8`
- short names: `esc`, `ctrl`, `shift`, `alt`, `meta` or `win`

The same key names work in a keyboard's per-key settings, like `actuation 1.8,w=0.5`.

Only the commands a definition lists are ever sent, and every value is checked first. A model someone has tried on a real one, and reported every setting worked on, says so instead of experimental: `settings`, the list and the app name its report, like the Apex Pro TKL Wireless through its dongle (#52). Most of these mice can't report their settings back, so the last values set here are kept in `~/.config/steelmc/devices.json`. **Changing settings on these is experimental**: the definitions come from how these mice are known to work, but nobody has tried them on a real one here. Please report what worked: `steelmc-devices report ID`, or Report how it went on the app's Other devices tab, opens an issue with the details filled in.

## Settings for many more headsets

`families/headsets.json` covers 42 more Arctis models: the Arctis 1 and 7 Wireless lines, the Arctis 5 and Arctis Pro, the Arctis 7+, the Arctis Pro Wireless and GameDAC, and the Nova 3, 3P, 5, 7, 7P and Pro Wireless, with their special editions. Depending on the model that's sidetone, mic volume and mute light, the equalizer (presets or custom bands), volume limiter, lights, the sleep timer and Bluetooth options. `show` reports what the headset says about itself: whether it's connected, its battery and charging, and ChatMix.

```
steelmc-devices settings 2202                 # an Arctis Nova 7
steelmc-devices set 2202 sidetone medium
steelmc-devices set 2202 equalizer bass
steelmc-devices set 2202 equalizer 2,1,0,0,0,0,0,1,2,3
steelmc-devices show 2202
```

**An Arctis 7 (2019, `1038:12ad`) whose receiver disappears on Linux 7.3 or later.** Several owners report that once the headset is off, its receiver drops off USB until it's plugged in again, and that the kernel's own driver for it is the cause ([ublue-os/bazzite#6411](https://github.com/ublue-os/bazzite/issues/6411)). Nothing in steelmc can bring it back. What they report helps is not loading that driver, then restarting:

```
echo "blacklist hid_steelseries_arctis" | sudo tee /etc/modprobe.d/arctis7.conf
```

Sound and the microphone keep working. The desktop no longer shows the headset's battery by itself.

## Settings for many more keyboards

`families/keyboards.json` covers 37 more Apex keyboards. On the Hall-effect boards (the Apex Pro Mini, Apex Pro TKL 2022 and 2024, and their wireless versions) that's the actuation point, rapid trigger and its sensitivity, and rapid tap, per key or for every key at once, and on the Apex Pro TKL Wireless each key's colour too, held until reset or the keyboard turns off. Others get what their firmware takes: key colours, lighting zones, brightness, the idle dimmer and timeout, which saved config is active, which key opens the SteelSeries layer, the lock key lights, and the polling rate. The wireless boards report their battery.

```
steelmc-devices settings 1642                       # an Apex Pro TKL (2024)
steelmc-devices set 1642 actuation 1.5              # every key at 1.5 mm
steelmc-devices set 1642 actuation 1.8,w=0.5,a=0.5  # W and A at 0.5 mm, the rest at 1.8 mm
steelmc-devices set 1642 rapid_trigger on
steelmc-devices set 1612 color ff8000               # an Apex 7, every key orange
steelmc-devices set 1630 color blue,w=red           # an Apex Pro TKL Wireless through its dongle
steelmc-devices set 1202 extra_keys on              # the first Apex: its macro keys send something
```

The macro keys of the first Apex keyboards (Apex, 350, [RAW], 300, Guild Wars 2, OMEN) send nothing until `extra_keys` is on, and the keyboard forgets it whenever it loses power. To have it set again after every replug, at login and after a suspend, run `steelmc-tray keep on`, or tick **Set it again after a replug** under it in the app. That sends what was last set and nothing else, and writes nothing to the keyboard. The Guild Wars 2 and OMEN keyboards need sudo for now, so it can't reach those two. Linux sees them as keys without a name, so a desktop can use them only once a udev hwdb file gives them one.

For 26 of these, every command was checked against the keyboard's own firmware, as SteelSeries GG ships it, before it went in: `settings` says which firmware. The rest have firmware that can't be read (or none in GG), so their commands come from GG's device files alone, and `settings` says that too. The same check marks 41 of the mice, 20 of the headsets and most of the mousepads above. A setting added after a model was tried on a real one is marked `untried` with what it is, so `settings`, `set` and the device table keep saying it hasn't been tried until a report covers it. For a few, which USB interface they use is a guess from their siblings, so the udev rule leaves them out (a wrong guess could open the interface keystrokes travel on) and they need sudo until someone reports `steelmc-devices probe` from a real one.

## Mousepads, microphones, and a few more

`families/mousepads.json` covers the QcK Prism Cloth pads in every size and edition (the colour of each edge, and brightness; all 9 with firmware in GG checked against it) and the hard QcK Prism. `families/extras.json` covers the Alias microphone (checked against its firmware) and Alias Pro (sidetone, mute, lights, output levels, 48 V phantom power and more), the Arctis Nova Pro with its base station, the Nova 4 and 4X, and the Nova Elite and Nova Pro Omni (sidetone, microphone, noise cancelling and transparency, timers, the screen, equalizer presets and custom bands; the Omni checked against its firmware), the Siberia 150, 350, v3 Prism and [RAW] Prism, the Sims 4 headset and Dell AE2 (light colour and automatic gain), the Diablo III headset and Siberia v2 Frost Blue (light colour and mic boost), the Arctis GameBuds X (noise cancelling, transparency, wear sensing and more; checked against its firmware), the Cyberpunk Arctis 1 Wireless, the Aerox 3 Wireless Gen 2 (polling up to 4000 Hz wireless, battery; checked against its firmware), the Sensei Wireless, Sensei [RAW] Optical, Rival 50 MSI Edition and Sims 4 mice, the Arena 7 and Arena 9 speakers (equalizer, sleep timer, and on the Arena 9 surround upmix and the screen; both checked against their firmware), and the Sims 4 Plumbob. Which USB interface these use is a guess. The speakers, microphones, pads and the Plumbob can't type, so the udev rule opens all their HID interfaces and the program finds the right one by its usage; the mice and headsets among them need sudo until someone confirms the interface with `steelmc-devices probe`.

## MSI laptop keyboards

Many MSI laptops have a SteelSeries keyboard inside. `extras.json` covers 71 of them: the 3-zone ones (GE62, GE72, GF62, GF72, GP62, GP63, GP72, GP73, GS60, GS63, GS72, GS73, GT62, GT72, GT73) get each zone's colour, the per-key ones get one colour for the whole board, going back to their own lighting, and saving, and the GT80, GT83, GS40 and GS43 get brightness. MSI's light bars, Aurora and Mystic Light lighting and the MPG27C, MPG341CQ and MEG381CQR monitors get colour, brightness and saving. GG ships no firmware for them and nobody has tried these, so they're the least sure of anything here. They need sudo, since which interface they use is a guess.

The Apex Pro boards, the Aerox 9 Wireless and the Arctis 9 have tools of their own, which go further, and keep them.

A wireless headset shows up on USB as two devices when its headset is plugged in too. `steelmc-devices` names the headset half and points to its transmitter, where its settings are.

## Checking a device

```
steelmc-devices check 1824
```

walks a device's owner through every setting its definition has. First it reads what the device reports (firmware, battery, status). Then, one setting at a time and only when they say yes, it sets a small change, asks whether it took, and puts it back: to the value last set here, the definition's default, or the device's own saved lighting. A mouse's polling rate can't be seen, so it's measured from how often Linux gets a movement while the mouse is moved. That only reads, and most accounts need one command first, which the check shows. A mouse's rainbow effect and default lighting come first, because the default lighting shows only on lights with no colour sent to them, and the rainbow effect takes the colours off. Where nothing is known to put back, it says so before asking. Button mappings are left alone, since a test mapping could leave a button doing nothing, and so is a setting that the device saves by itself (`"saves": true` in its definition), like the polling rate of the first Apex keyboards. `set` and the app ask before they send one of those (`--yes` skips the question). Nothing is saved to the device, and what was last set here stays as it was. At the end it prints the results, with the steelmc version that made them, and the device report, and a link that opens an issue with both filled in.

## Changing a definition

After changing anything in `families/` or `catalog.json`:

```
cargo run -q -p steelmc-devices -- udev-rules > devices/udev/70-steelmc-devices.rules
cargo run -q -p steelmc-devices --example devices_table   # the table in DEVICES.md
cargo test -p steelmc-devices
```

A model moves from experimental to tested only on an owner's report that shows each setting applied and read back. Its product then gets `tested_in` (the report's issue), `tested_on` (the date) and `tested_firmware` (the firmware the report shows). A setting the report doesn't cover gets `untried`, with the name to call it by.

No device is needed: the tests replay every case recorded from the earlier Python version (`tests/fixtures.json`) on a made-up `/sys`, with simulated devices. A change that alters a recorded case on purpose changes that case in the same commit.

## Devices that aren't supported yet

`catalog.json` lists over 500 SteelSeries product IDs, with each one's name, what kind of device it is, and which part of it the ID belongs to: the device itself, its wireless dongle, its bootloader, and so on. Only a few are supported so far, because a tool here only sends a device commands that have been checked against that device's own firmware, and changes only turn on once someone has tried them on the real thing.

To help add one, run `steelmc-devices report` with it plugged in (or press Ask for it on the app's Other devices tab). It prints the device's interfaces and HID report descriptors, the distro and kernel, and a link that opens a GitHub issue with all of it filled in. That's no private information, nothing is sent to the device to get it, and nothing is sent to GitHub until Submit is pressed there.
