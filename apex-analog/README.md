# apex-analog

Linux control for the SteelSeries Apex Pro Gen 3. See how far every key is pressed, in millimetres, and wire it to a game, the mouse, keystrokes, or another program. Set per-key lighting, actuation and rapid tap, with no vendor software.

[![tests](https://github.com/milescoviello/steelmc/actions/workflows/tests.yml/badge.svg)](https://github.com/milescoviello/steelmc/actions/workflows/tests.yml) [![license: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

```
git clone https://github.com/milescoviello/steelmc
cd steelmc/apex-analog
./install.sh
apex-analog
```

Press a key slowly and watch its bar. Ctrl-C quits. There is nothing to configure: `./install.sh` builds one program with cargo and puts it in `~/.local/bin`.

## Other keyboards

The original Apex Pro (`1038:1610`) and Apex Pro TKL (`1038:1614`) run firmware 4.16.8 too. Compared command by command, their firmware runs the same code as the Apex Pro Gen 3's for everything this tool sends, with the same keys on the same sensors. So everything works on them: key depth and all that's built on it, and changing actuation, rapid tap, bindings and lighting.

On the original Apex Pro, an owner reports that actuation, rapid trigger, rapid tap, lighting, bindings on every layer and on the wheel, where a deeper press starts, protection and saving work. Moving the SteelSeries layer to another key, its glow colour, and how long protection lasts are still **experimental** on it, and so is every change on the Apex Pro TKL: nobody has tried them on a real one yet, and the first such change each time says so. A change that isn't saved goes away when the keyboard is unplugged. Reports from owners of one are welcome.

## Requirements

Linux, and Rust's cargo, 1.85 or newer, to build it (the distro's package, or rustup). The program needs nothing else to run; `midi` loads libasound (alsa-lib) when it starts. It needs an Apex Pro Gen 3 (`1038:1640`) on firmware 4.16.8, and refuses to run on any other firmware. `./install.sh` sets up access with a udev rule, so it doesn't need root.

## Use the keys as a controller

```
apex-analog gamepad
```

W is throttle, S is brake, A and D steer. They now work as a real analog controller with an Xbox 360 layout, in anything that takes one.

While it runs, those keys stop typing and everything else types as normal. Press **Pause** to get them back for a moment, like for in-game chat, and press it again to resume. Ctrl-C ends it, and nothing stays held down.

Prefer stick movement for walking around? `apex-analog map stick`.

## Map any key to anything

```
apex-analog map W=rt A=lx- D=lx+ SPACE=a
```

Each rule is `KEY=OUTPUT`.

| Output | Names |
|---|---|
| Controller sticks | `lx-` `lx+` `ly-` `ly+` `rx-` `rx+` `ry-` `ry+` |
| Controller triggers | `lt` `rt` |
| Controller buttons | `a` `b` `x` `y` `lb` `rb` `back` `start` `guide` `ls` `rs` `dpad-up` `dpad-down` `dpad-left` `dpad-right` |
| Mouse movement and scroll, faster the deeper the press | `mouse-x-` `mouse-x+` `mouse-y-` `mouse-y+` `wheel-` `wheel+` `hwheel-` `hwheel+` |
| Mouse buttons | `mouse-left` `mouse-right` `mouse-middle` |
| Keystrokes | `key:F13`, `key:LSHIFT`, `key:UP` |
| A second controller | put `p2:` in front: `I=p2:rt`, `J=p2:lx-`, `K=p2:a` |
| Pedals on their own device, with no default bindings | `clutch` `handbrake` `pedal3` `pedal4` `pedal5` `pedal6` |
| A keystroke that repeats faster the deeper the press | `tap:RIGHT` |
| Desktop controls, faster the deeper the press | `volume+` `volume-` `brightness+` `brightness-` |
| Any command, repeating the same way | `run:COMMAND` |

Buttons and keystrokes switch on at 1 mm. Add `@mm` to choose the depth, which lets one key do two things:

```
apex-analog map W=key:W@0.5 W=key:LSHIFT@3.0     # shallow walks, deep sprints
```

More examples:

```
apex-analog map mouse                            # IJKL move the cursor, U and O scroll, H and ; click
apex-analog map drive Q=a E=b                    # a preset plus custom rules
apex-analog map drive --curve 1.5                # finer control near the top of the press
apex-analog map drive --deadzone 0.5 --full 3.0  # where the axis starts and where it reaches full
apex-analog map J=key:F13@0.5 --rapid 0.2        # re-trigger after moving 0.2 mm either way, anywhere in the travel
apex-analog map drive --no-swallow               # let the mapped keys keep typing too
apex-analog map drive2                           # two players on one keyboard: WASD and IJKL. stick2 is the walking version
apex-analog map manual                           # drive, plus LSHIFT as an analog clutch and SPACE as an analog handbrake
apex-analog map "]=volume+" "[=volume-"          # hold harder to change volume faster
apex-analog map "X=tap:LEFT" "C=tap:RIGHT"       # scrub through a video, faster the deeper the press
```

### Shortcuts on the SteelSeries key

Hold the SteelSeries key and press another key to fire something. The keyboard stops that key typing by itself while the SteelSeries key is held, so nothing has to grab the keyboard, and shortcuts run alongside everything else.

```
apex-analog shortcut add J volume+               # also key:F13, macro:NAME, run:COMMAND
apex-analog shortcut list
apex-analog shortcut remove J
```

The keys the keyboard uses for its own settings light up red while it is held. Those are refused here: Q, I, O, T and the left Meta key.

`manual` puts the clutch and handbrake on a separate pedals device, so they can't collide with any controller bindings. Bind those two axes once in the game's controls menu.

Save a setup as a file with one rule or option per line, then use it with `apex-analog map @myprofile.txt`.

Run `apex-analog map --help` for everything.

## Play it as an instrument

```
apex-analog midi
```

This opens a MIDI port called `Apex Analog`. Connect it from a DAW or synth, or with `aconnect`. No sound comes out until something is listening.

The Z row and Q row are laid out like piano keys, with the black keys on the row above each. How fast a key is pressed sets how loud the note starts, and how deep it is held sends pressure for that one note. SPACE sustains, LSHIFT is the mod wheel, and TAB and CAPS bend pitch up and down.

```
apex-analog midi --layout grid       # every key a note, rows a fourth apart, like a guitar: about 4 octaves
apex-analog midi --octave 1          # everything up an octave
apex-analog midi --cc F=74           # F's depth also sends controller 74
apex-analog midi --aftertouch channel  # for synths that don't take per-note pressure
apex-analog midi --soft 5 --hard 200 # tune how press speed maps to loudness
```

## Press deep for capitals

```
apex-analog type
```

Type lightly for lowercase, and press past 3.2 mm for a capital or the other symbol on that key, with no Shift. A key's keystroke goes out once its depth is settled, and keys always go out in the order they were pressed. Holding Ctrl, Alt or Win keeps shortcuts instant.

Choose something else for a deep press, per key, with `--combo`:

```
apex-analog type --combo J=LCTRL+J --combo K=F13
```

## Make keys glow

```
apex-analog lights
```

The whole keyboard goes dark, then each key glows brighter the deeper it is pressed and fades on release. Ctrl-C puts the normal lighting back. Add `--lights` to `gamepad`, `map` or `midi` to make their keys glow while in use.

```
apex-analog lights --keep            # keep the normal lighting: pressed keys glow whiter the deeper the press, then go back to normal
apex-analog lights --color 00C8FF --fade 0.5
apex-analog lights --base 0A0A14     # keep the rest of the board dimly lit instead of dark
apex-analog lights --keys WASD
apex-analog lights --mouse           # the Aerox 9 Wireless too
apex-analog lights --off             # normal lighting again, if something quit without restoring it
```

With `--mouse`, any effect reaches the Aerox 9 Wireless too: its three zones take the average colour of the keyboard's left, middle and right thirds, up to five times a second, and go back to the mouse's own lighting when the effect stops. The mouse is opened only for each change, so the app and `aerox` can still reach it. If it's asleep or out of range, the keyboard carries on and the job's log says why once.

More effects, also available on `gamepad`, `map` and `midi` with `--lights --effect NAME`:

```
apex-analog lights --effect ripple              # a wave spreads from each pressed key, stronger the faster the press
apex-analog lights --effect music               # bars that move with whatever this computer is playing
apex-analog lights --effect stats               # CPU on the F row and RAM on the number row. Also: --stats cpu,ram,temp,battery
apex-analog lights --effect heatmap             # each key by how much it is used, updating while typing
apex-analog lights --effect rev                 # BeamNG RPM across the number row, flashing at the shift point, with the gear on the F row
apex-analog gamepad --lights --effect rev       # the same while driving with W S A D
```

`ripple`, `music` and `heatmap` take `--keep` to run over the normal lighting. `stats` and `rev` only touch the rows they use.

The heatmap covers every key. ESC, the F row, the nav keys, arrows and numpad have no sensor, so their key presses are counted instead.

For `rev`, turn on OutGauge in BeamNG under Options, Other, Protocols, with address `127.0.0.1` and the same port as `--port` (default 4444). It needs nothing else from the game. `music` uses `parec` to listen to the audio output and doesn't record anything.

## Set colours from another program

```
echo '{"W": "FF0000", "ESC": [0, 255, 0]}' | apex-analog paint --stay
my-program | apex-analog paint          # one JSON object per line. {"all": "000000"} and {"clear": true} work too
```

```rust
let mut kb = apex_analog::Keyboard::open()?;   // the `apex_analog` crate, from a Rust program
kb.set_colors(&[("W".into(), [255, 0, 0]), ("F1".into(), [0, 0, 255])])?;
kb.set_all_colors(0, 0, 0)?;
kb.clear_colors()?;
```

## Light the keys from games

```
apex-analog gamesense                # in the background, in the lights' place
apex-analog off gamesense
```

In the steelmc app it's **Lights from games**, on the Keyboard tab.

Many games send lighting events through GameSense, SteelSeries' documented API. `apex-analog gamesense` answers them, and lights the keys as the game asks: zones like the function keys or WASD, bars that fill, counts, flashes, and pictures across the whole keyboard. When the game quits, or sends nothing for a while, the keyboard's own lighting comes back.

- It listens on 127.0.0.1 only, and turns away web pages from other sites. Nothing listens until it's started.
- Windows games under Wine or Proton look for it in `coreProps.json` in their prefix. It writes one into `~/.wine` and into each game's prefix in Steam's default library when it starts, and takes them away when it stops. It leaves alone any it didn't write. A game that was already running needs a restart to find it.
- It sends only the colour commands `paint` sends.
- Events for the keyboard's screen go to apex-oledd, which draws them over its own views for as long as the game says: text with the value, progress bars, and pictures. Icons aren't shown, and of the GoLisp a game can put in `arg`, only the plain value is understood. Without apex-oledd running, the keys still light, and it says once that the screen needs it.
- It takes the place of `lights` and `auto`, and like them it comes back at login if it was on.


No GG needed.

```
apex-analog actuation                # see what every key is set to
apex-analog actuation W 1.0          # W fires at 1.0 mm
apex-analog actuation WASD 1.2
apex-analog actuation all 1.8        # the level every key on this board was on before any changes
apex-analog rapid WASD on            # rapid trigger: fire and let go on every change of direction, per key
apex-analog rapid WASD on --distance 0.2   # ...once the key moves 0.2 mm (0.1 to 4.0)
apex-analog rapid-tap on A/D W/S     # rapid tap: of two keys held together, the last one pressed wins
apex-analog rapid-tap                # whether it's on, and its pairs
apex-analog protect WASD on          # protection: a slip onto these keys just after a neighbour fires doesn't type
apex-analog protect WASD on --deeper 1.5   # ...unless it goes 1.5 mm deeper than usual (0.1 to 4.0)
apex-analog protect --time 300       # ...for up to 300 ms (1 to 1000), for every key
```

**Rapid trigger** and **rapid tap** are two different things. With rapid trigger on, a key fires as soon as it moves down by its distance from where it last turned, and lets go as soon as it moves back up by it, anywhere in its travel. The keyboard's own menu calls this RAPID TAP. Rapid tap, as GG names it, is about pairs of keys: of two held together, only one counts. Out of the box that's the last one pressed (hold A, press D, and only D counts until it is released), and `A/D:first`, `:second` or `:neither` pick the first key, the second, or neither instead. Up to 10 pairs. SteelSeries + Q on the keyboard turns rapid tap on and off too.

**Protection** is for slips onto the key next to the one you meant. When a key fires, each key around it that has protection on needs a deeper press, for up to 500 ms or until you let go of the key that fired. Out of the box that's 2.0 mm deeper, and it never asks for more than 4.0 mm in all. A deliberate press still types, so it suits keys you hit by accident more than ones you press together. With rapid trigger on, it counts for a press that starts from the top; a key that is already partway down fires as usual.

Each uses what the firmware offers and reads the result back to check it. LGUI's actuation can't be changed this way.

These live in the keyboard's memory. To make them survive a replug, write them to flash:

```
apex-analog save                     # asks first, and shows the one command it will send
```

It replaces the active saved config with all current settings, using the same code as the keyboard's own Save Config menu. `--slot` picks another of the five.

## Rebind keys on the keyboard

These live on the keyboard itself, so they work with no software running, in any program and on any computer.

```
apex-analog bind CAPS esc                       # Caps Lock becomes Esc
apex-analog bind J media:play-pause --layer ss  # holding the SteelSeries key, J plays or pauses
apex-analog actuation W 3.0 --deep              # W's deeper press starts at 3.0 mm
apex-analog bind W e --layer deep               # and sends E
apex-analog bind WHEEL_DOWN media:next          # the volume wheel skips tracks instead
apex-analog bind CAPS default                   # put it back
apex-analog bindings                            # what's been changed, on every layer
```

Every key can be rebound, including the numpad, the F row, the wheel and the button under it. A key can send up to four keys at once (`ctrl+shift+t`), a media key, a mouse button, a scroll, or nothing. There are three layers: normally, while the SteelSeries key is held, and on a deeper press. Every key's deeper press starts at the very bottom until `actuation --deep` moves it, and it has to be deeper than where the key first fires.

Holding the SteelSeries key is what turns on its layer, so there are three ways to give that key something to do:

- `apex-analog shortcut add SS volume+`: fires on a quick tap with nothing else pressed, so holding it still works for combos. This one needs apex-analog running.
- `apex-analog bind SS media:mute --layer ss`: on the keyboard itself, firing on every press, combos included.
- `apex-analog layer-key SCRLK`: move the layer to another key, and then bind the SteelSeries key like any other. The keyboard's own functions on that layer, like SteelSeries + Q for rapid tap, can be rebound too, and `default` puts them back.

Bindings stay in the keyboard's memory until it is unplugged, like actuation. `apex-analog save` keeps them.

## Keep setups on this computer

Keep setups on this computer and switch between them. This doesn't touch the keyboard's flash:

```
apex-analog preset save gaming
apex-analog preset use gaming
apex-analog preset list
```

## Switch by app

In the steelmc app: **Keyboard**, then **Switch by app**. Pick an app that's open, and the setup and lighting it gets. Or write the same rules by hand:

```
apex-analog auto --example > ~/.config/apex-analog/auto.json     # then edit it
apex-analog auto --windows                                       # the apps that are open, for a rule's "app"
apex-analog auto
```

It follows the focused window and applies the first rule that fits: `"app"` is the app itself, and `"window"` a part of the window's title. A rule with both needs both. `"default"` is for every other app; without a preset there, the keys keep the last one's.

A rule sets the keyboard's preset and lighting, and the mouse and headset too: its `"mouse"` runs `aerox` with it and `"headset"` runs `arctis`, one command or a list, each time that rule takes over.

```json
{"app": "steam_app_284160", "preset": "gaming", "lights": "ripple", "mouse": "dpi 800", "headset": ["eq bass", "sidetone low"]}
```

It asks the desktop which window that is: KDE through `kdotool`, Hyprland through `hyprctl`, Sway through `swaymsg`, and other X11 sessions through `xdotool`. GNOME on Wayland doesn't tell other programs, so there it says so and stops. Run from a systemd unit, it needs the session's variables (`WAYLAND_DISPLAY`, `HYPRLAND_INSTANCE_SIGNATURE`, `SWAYSOCK`) in the user manager, as most desktops put them.

## Macros

```
apex-analog macro add hello 'text:Hi there!' 100 LCTRL+C    # type text, wait 100 ms, press a combo
apex-analog macro record mymacro                            # press keys, then Pause to finish
apex-analog macro run hello
apex-analog map J=macro:hello                               # fire it from a key
apex-analog map J=macro:hello@3.0                           # only on a deep press
```

Macros are saved on this computer and only run while `apex-analog` does. A recording stores key presses, in order, in a private file, so don't type passwords during one. Text is typed in the desktop's keyboard layout, the first one if there are several, and as on a US keyboard without a desktop.

## Start at login

```
apex-analog autostart on             # start the daemon at login, which brings back the lights and recording
apex-analog autostart on --systemd   # the same through a systemd user unit
apex-analog autostart off
```

`--systemd` writes `~/.config/systemd/user/apex-analog.service` and enables it, as `systemctl --user enable` would: systemd restarts the daemon if it fails, and it logs to the journal (`journalctl --user -u apex-analog`). Turning one way on takes the other away, so the daemon never starts twice. The packages and `make install` also ship the unit, not enabled: `systemctl --user enable --now apex-analog`.

The lights it brings back are whatever was last chosen, `lights --keep` until something else is. `apex-analog off lights` keeps them off.

## On the keyboard's own screen

```
apex-analog oled          # the deepest key's name, depth and actuation point, while pressing
apex-analog oled --map    # a live pressure map of every key
```

This hands frames to `apex-oledd` from `apex-oled`, so that daemon has to be running.

## Watch a magnet

```
apex-analog magnet
```

Shows how far every one of the 70 sensors has moved from rest, including the ones with no switch fitted. A strong magnet can act like a key press, so use a weak one and keep it away from anything that matters.

## Put it on a stream

```
apex-analog overlay
```

Add `http://127.0.0.1:8765/overlay` as an OBS browser source. It shows W A S D, SPACE, LSHIFT and LCTRL filling up as they are pressed, on a transparent background. Choose keys with `--keys`. Viewers can read anything shown, so be careful with `--keys all`.

## Learn a typing style

```
apex-analog profile
```

It records all the time in the background. This shows how deep and fast keys are pressed, how often they bottom out, how many presses stopped short of the actuation point, and what that means for the settings. `--off` and `--on` stop and start recording, and `--reset` clears it. Keys with no sensor only count how often they are pressed. It stores per-key totals only, never the order of keys, so it can't be read back as text.

## Check the switches

```
apex-analog health               # rest drift, noise and range on every switch, hands off the keys for 2 seconds
apex-analog health --press 60    # also press every key once to find any that don't reach the bottom
```

## Recognise a typist by how they press

An experiment, not security.

```
apex-analog typeprint enroll     # type a set phrase 8 times
apex-analog typeprint check      # try to pass, then see whether anyone else can
apex-analog typeprint forget     # delete it
```

It compares how deep, how fast and how long each key is pressed, and the gaps between keys. `check` exits 0 on a match and 1 otherwise. The phrase is fixed on purpose, so a real password can't end up in its file.

## Wire it into another program

**Any language, through a pipe.** One JSON object per line, holding every key currently pressed:

```
$ apex-analog stream
{"W": 2.41, "SPACE": 0.72}
$ apex-analog stream --keys WASD | jq .W
$ apex-analog stream --events
{"key": "W", "event": "down", "mm": 0.52, "velocity": 212.4, "t": 8123.4417}
```

**Over the network, on this machine:**

```
apex-analog stream --keys WASD --udp 127.0.0.1:9000     # one JSON datagram per update
apex-analog stream --keys WASD --osc 127.0.0.1:9000     # OSC, /apex/W <mm>, for music and visual tools
apex-analog stream --keys WASD --serve 8765             # WebSocket and HTTP on 127.0.0.1:8765
```

```javascript
new WebSocket("ws://127.0.0.1:8765").onmessage = e => console.log(JSON.parse(e.data).W);
```

`curl 127.0.0.1:8765` gets the latest reading. These run in the background, alongside anything else that's on. `apex-analog off stream` stops them.

These tools can see everything typed, so network outputs require choosing keys with `--keys`. `--keys all` only works on this machine. `--serve` listens on 127.0.0.1 only and refuses web pages from other sites.

**Check the setup:** `apex-analog info`, or `apex-analog info --json`, shows device access and each key's press and release points.

## How it runs

A small daemon owns the keyboard, and every command goes through it. It starts by itself the first time it is needed, and `apex-analog autostart on` starts it at login. Commands that follow the keys as they move share one read of them: the daemon reads the keys once a frame, at the fastest rate any of them asks for.

Long-running commands (`gamepad`, `map`, `midi`, `type`, `lights`, `auto`, `oled`, `overlay`, and `stream` with a network output) run as background jobs. The terminal comes straight back, and several can run at once:

```
apex-analog gamepad                  # the prompt comes straight back
apex-analog lights --effect ripple   # both are running now
apex-analog status                   # see what's on
apex-analog off gamepad              # turn one off
apex-analog stop                     # turn everything off, including the daemon
apex-analog gamepad --watch          # stay in this terminal and show live values instead
```

`gamepad`, `map`, `midi` and `type` share one slot because they all take over the keyboard, so starting one replaces another. `lights` and `auto` share another. The lights setting and typing recording come back at login; a controller never does, so the keys can't start the day not typing.

**Reading less while idle:** with `apex-analog idle-rate on`, once no key has moved for 2 seconds the daemon reads the keys 10 times a second instead of as fast as the running commands ask, and goes back to full speed from the first frame where one moves (a sensor wandering at rest, under 0.13 mm, doesn't count). With `lights --effect heatmap` and `record` running, the daemon and the two use 2.3% of one CPU core between them at full speed and 0.5% while idle. That cuts USB traffic and CPU time while idle, but the first press after a pause can be seen up to 0.1 s late, which shows in its timing in `profile` and in how fast a controller reacts to it. It's off by default, and `apex-analog idle-rate off` turns it off again.

`apex-analog help` lists everything, `apex-analog help COMMAND` gives the details of one, and `apex-analog --version` prints the version.

Rust programs using the `apex_analog` crate go through the daemon automatically if it's running, and talk to the keyboard directly if it isn't.

## Limits

- **61 keys have sensors** on a US keyboard, the main block. ESC, the F row, nav keys and arrows don't, so they can't report depth.
- **Millimetres come from the firmware's own actuation table**, not a physical measurement.
- **Online games:** virtual controllers and rapid-trigger keys can break the rules of games with anti-cheat. Check before using them there.
- **Network and pipe rates:** 60 updates a second by default, `--hz` to change it. Reading every key tops out near 190 a second, and reading keys from two rows near 490. Mapping defaults to 120.

## What's been tested

Apex Pro Gen 3 (`1038:1640`), firmware 4.16.8, Gentoo Linux, KDE Wayland.

- The test suite (`cargo test -p apex-analog`) needs no keyboard.
- apex-analog is written in Rust, ported from a Python version that was removed once the port was complete. Every keyboard call and command line recorded from the Python (`tests/keyboard.json` and `tests/cli.json`) gives the same reports, output, status and files in Rust, and the same virtual device, MIDI and command events; the recordings stay as the reference.
- The Rust version on real hardware: every read gave the same output as the Python, `stream`, `health` and `profile` the same results, and the virtual controller and the MIDI port appeared to Linux. Holding back keys was checked on keyboards made through uinput.
- With the Python version, checked on real hardware: sensor reads, the virtual controller as seen by Linux, holding back keys, and UDP, OSC, WebSocket and HTTP clients.
- A real drive: BeamNG.drive 0.40.4 through Proton saw it as `XBox Controller 1` with no setup, and it drove well on W, S, A and D. That's one person and one short session.
- The typing print passed on real key presses, `health` ran on the real keyboard, and an actuation change on W was read back and felt on a real press.
- **Tested only with simulated key depths so far:** MIDI playing feel, pressure typing, the typing profile's numbers, and two players or pedals inside a game. MIDI did reach a real ALSA client, the overlay did run in a real browser, and the extra controllers and pedals did appear to Linux as joysticks.
- `lights --keep` and the glow in `lights` work on the real keyboard.
- The daemon ran on the real keyboard with several jobs at once, replacing jobs, reporting mistakes, and recovering when killed. With the Python version, the daemon, glow and recording together used about 6% of one core, and about 8% with a controller on top. A real replug reconnected every job by itself. The Rust daemon with the heatmap and recording uses 1.8% of one core, the daemon's share being mostly the 300 reads a second of every key at 60 updates a second.
- Sent to the real keyboard and read back correctly: `actuation`, `rapid`, rapid tap's `1A` and `1B` (A/D and W/S, last pressed wins, felt right in a game), `preset use`, and `save` (the keyboard answered again after 0.5 s with its settings intact).
- `protect` turned protection on for S and off again, read back both times. With rapid trigger on, a light press of S just after D went down didn't type, a full press did, and a light press on its own did (2026-12). On the original Apex Pro, an owner reports that it works, at different depths too (#130). `--time` hasn't been tried on a real one yet.
- `bindings` read all three layers and the wheel on the real keyboard, and they matched the firmware's defaults. `bind` changed keys on the normal and SteelSeries layers and the wheel, read them back, and put them back. Setting where a deeper press starts, a deeper-press binding, and moving the SteelSeries layer to another key and back were also sent and read back. A real press of a rebound key and a binding kept through `save` and a replug haven't been tried yet.
- Ran on the real keyboard without errors, with key presses and music simulated: every lighting effect, `paint`, `auto`, `type`, `midi`, every `map` preset, and frames through the real `apex-oledd`. Whether they look and feel right still needs someone watching.
- GameSense was checked against the examples and rules in its public documentation, over real HTTP, but not yet with a game sending events.
- `rev` read real UDP packets in BeamNG's format from its own source, but hasn't received them from a running game. A `save` that changes a setting hasn't been followed by a replug yet.

## Safety

Unless something that sets colours or settings runs, this only reads the keyboard. Every command it can send is listed here, and each one's firmware handler was read first. Only `apex-analog save` reaches flash, and none of them reset the keyboard. `lights --mouse` sends the mouse only aerox's two temporary zone-colour commands, which its README lists; nothing that reaches its flash.

These eighteen only copy memory into the reply:

| Send | Reply | |
|---|---|---|
| `D7 <bank 1-5>` | 14 raw + 14 filtered `u16` | sensors for 14 channels |
| `DA <n> [<hid> 0 0 0 0]...` | `<hid> <u16 bottom> <u16 rest>`... | calibration |
| `B1 <n> [<hid> 0 0]...` | `<hid> <press> <release>`... | actuation points, n/255 of the key's range |
| `B2 <n> [<hid> 0]...` | `<hid> <mode>`... | per-key mode byte |
| `9E` | 1 byte | OLED `ACTUATION ICON` setting |
| `E2` | active config, then 24 bytes | which saved config is active |
| `E0` | 1 byte | which key turns on the SteelSeries layer while held |
| `E3 <layer> <n> [<hid> 0 0 0 0 0]...` | `<hid>` and 5 bytes of binding, per key | what keys do on a layer: 0 normal, 1 SteelSeries, 2 deeper press |
| `E4 <layer>` | two 5-byte bindings | what the wheel does on a layer |
| `B3 <2> <n> [<hid> 0 0]...` | `<hid> <press> <release>`... | where each key's deeper press starts |
| `B4 <n> [<hid> 0]...` | `<hid> <tenths of a mm>`... | each key's rapid trigger distance |
| `9A` | 1 byte | whether rapid tap is on |
| `B5 <n> [<hid> 0]...` | `<hid> <0 or 1>`... | whether each key has protection on |
| `B6 <n> [<hid> 0]...` | `<hid> <signed tenths of a mm>`... | how much deeper each key has to go while it's protected |
| `B7` | 4 bytes, low byte first | how long protection lasts, in ms |
| `CD` | 32 bytes, one bit per key code | which keys light up while the SteelSeries layer is on |
| `CE` | `<r> <g> <b>` | the colour they light up in |
| `9B <n> <first slot>` | `9B 0 <n>`, then `<slot> <key A> <key B> <mode> 0 0` per pair | rapid tap's pairs |

These sixteen change something in the keyboard's memory, and only on request:

| Send | | Used by |
|---|---|---|
| `3A <n> [<hid> <r> <g> <b>]...` | colours for up to 15 keys | `lights` |
| `3B` | back to normal lighting | `lights` |
| `31 <n> [<hid> <press> <release>]...` | actuation for up to 20 keys, as n/255 of the key's range | `actuation`, `preset` |
| `32 <n> [<hid> <mode>]...` | mode for up to 30 keys, 2 is rapid trigger | `rapid`, `preset` |
| `34 <n> [<hid> <tenths>]...` | rapid trigger distance for up to 30 keys, 1 to 40 tenths of a mm (the firmware ignores others) | `rapid --distance` |
| `1A <0 or 1>` | rapid tap off or on | `rapid-tap` |
| `1B <n> [<slot> <key A> <key B> <mode> 0 0]...` | up to 10 rapid tap pairs; mode 0 last pressed wins, 1 key A, 2 key B, 3 neither | `rapid-tap` |
| `35 <n> [<hid> <0 or 1>]...` | protection off or on for up to 30 keys | `protect` |
| `36 <n> [<hid> <tenths>]...` | how much deeper up to 30 keys have to go while they're protected, 1 to 40 tenths of a mm (the firmware takes negative ones too, which make a key fire sooner; this tool refuses them) | `protect --deeper` |
| `37 <4 bytes>` | how long protection lasts, 1 to 1000 ms, low byte first (the firmware takes any number) | `protect --time` |
| `63 <layer> <n> [<hid> <binding>]...` | what up to 10 keys do on layer 0, 1 or 2 | `bind` |
| `64 <layer> <up> <down>` | what the wheel does on layer 0 or 1 | `bind` |
| `60 <hid>` | which key turns on the SteelSeries layer | `layer-key` |
| `4D <32 bytes>` | which keys light up while the SteelSeries layer is on, one bit per key code | `ss-lights`, `bind` |
| `4E <r> <g> <b>` | the colour they light up in | `ss-lights` |
| `33 <2> <n> [<hid> <press> <release>]...` | where a deeper press starts, for up to 20 keys | `actuation --deep` |

Before `63` or `64` goes out, each binding is checked: only layers 0 to 2 (the firmware treats any other layer byte as the normal one), keys the firmware's own table lists, and kinds of action whose effect was read in its key handling. On-board macros and the kinds that weren't traced are refused, though a key's own default can always be put back.

This one writes flash, and only `apex-analog save` sends it, after asking first:

| Send | | |
|---|---|---|
| `09 <slot 1-5>` | all current settings, over that saved config | the firmware doesn't check the slot, so this tool does |

It refuses to run on any firmware but 4.16.8, and there's no override, because on other firmware the same bytes could do something else.

**Don't probe this keyboard blindly.** Its commands include reset, reboot to bootloader, flash saves and calibration writes, and some sit one bit away from safe reads. Sending every command byte once put mine in its emergency bootloader, and it took SteelSeries GG on Windows to get it back.

Taking over the keyboard to hold back mapped keys can't lock the user out: the kernel releases it the moment the program ends, however it ends.

## How depth works

Reports go to the vendor interface (usage page `0xFFC0`) as 64 bytes. Replies arrive raw on the same interface. There are 70 channels in 5 banks of 14. For each key:

```
position = (filtered - rest) / (bottom - rest)
```

Hall sensors aren't linear, so position isn't distance: half the sensor range is already 3.0 mm. `src/curve.rs` holds the firmware's table for converting between them.

## Credits

Not affiliated with SteelSeries. Contains no SteelSeries firmware or code. Reverse engineered from my own keyboard and its firmware for compatibility. MIT license.

Changes are listed in [CHANGELOG.md](CHANGELOG.md). To work on it, see [CONTRIBUTING.md](CONTRIBUTING.md).
