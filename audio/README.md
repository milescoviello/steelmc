# steelmc-audio

Separate Game and Chat outputs, balanced by a headset's ChatMix dial, and a ten-band EQ for the headset's output and for its microphone, through PipeWire.

Some headsets report their ChatMix dial but have only one output, so the dial does nothing until software mixes the two sides: the Arctis Nova 7, Arctis 7+ and Arctis Nova 5 lines among those [`devices`](../devices/README.md) covers. Headsets with a Chat output of their own, such as the Arctis 9 and Arctis 7, mix in hardware; their dial is left to them, and the EQ still works.

## Install

`make install` and the packages install it with the rest, as does `./install.sh` in a clone. It needs PipeWire as the sound server, with WirePlumber, and PipeWire's `pipewire`, `pw-dump` and `pw-cli` (in `pipewire-bin` on Debian and Ubuntu, `pipewire-utils` on Fedora, `pipewire` on Arch).

## Use

The app's Sound tab does all of this. From the command line:

```
steelmc-audio on               # start it; it stays on until `off`
steelmc-audio                  # what's on, and where it plays
steelmc-audio eq bass          # the output's EQ: flat, bass, treble, voices, off, or ten gains in dB
steelmc-audio eq 3,2,0,0,0,0,0,1,2,3
steelmc-audio mic-eq clear     # the mic's EQ: flat, clear, warm, off, or ten gains
steelmc-audio mix off          # no Game and Chat outputs, just the EQ
steelmc-audio balance 40       # for a headset with no dial: -100 is all Game, 0 both full, 100 all Chat
steelmc-audio list             # the outputs and mics PipeWire has
steelmc-audio output NAME      # play to this output instead of the SteelSeries headset (`auto` to go back)
steelmc-audio mic NAME         # take this mic instead of the headset's
steelmc-audio autostart on     # start it at login, while it's on
steelmc-audio off              # stop: everything it made is gone
```

It makes these, which show up in the desktop's sound settings and in each app's choice of output:

- **SteelMC Game** and **SteelMC Chat**: play a game to one and voice chat to the other. The dial sets how loud each is, read every half second; turning it towards Chat turns Game down.
- **SteelMC EQ**: the output with the EQ. With Game and Chat on, both go through it.
- **SteelMC mic**: the headset's mic with its EQ, for apps to record from.

The EQ's bands sit an octave apart from 31 Hz to 16 kHz, each up to 12 dB up or down. Everything is turned down by the largest boost first, so raised bands don't clip. Changes from the command line take effect within half a second, and gains change without a gap in the sound.

## How it works

It runs a `pipewire -c` process of its own, with its configuration in `$XDG_RUNTIME_DIR/steelmc-audio`, and nothing is written into PipeWire's own configuration. Game and Chat are loopbacks, and the EQs are filter-chains of PipeWire's built-in filters. When it stops, or the headset goes, that process ends and everything it made goes with it; apps playing to it move back to another output. It starts again when the headset comes back. The settings are kept in `~/.config/steelmc/audio.json`.

## Safety

It doesn't change anything on the headset. To read the dial it sends the status request from the headset's definition, the one `steelmc-devices show` uses, and nothing else.

## What's been tested

- The tests (`cargo test -p steelmc-audio`) need no PipeWire and no headset.
- PipeWire 1.4.2 with WirePlumber 0.5.8, in a container with a stand-in headset: tones played to Game and Chat and recorded from the headset came out at the levels each balance should give, and the EQ's bands and preamp at the levels their gains should give, set at start and while running. Turning Game and Chat off, and turning it all off, left none of its outputs behind.
- PipeWire 0.3.65 with WirePlumber 0.4.13: it made every output and the mic; how they were routed wasn't measured.
- Reading the dial of a real headset with one output hasn't been tried yet: that part is experimental.
