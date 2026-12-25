# apex-oled

Drive the 128×40 OLED on a **SteelSeries Apex Pro Gen 3** keyboard from Linux,
and, not yet tried on a real one, on the earlier Apex Pro, Apex Pro TKL
(first and 2022), Apex 7, Apex 7 TKL, Apex 7 (2024) and Apex 5, and on both Apex
Pro TKL Wireless models, by cable or through the dongle.

No SteelSeries GG, no hidapi, no kernel module, no root. One Rust program
talking to `/dev/hidrawN`, and a daemon that shares the panel.

```
┌────────────────────────────────┐
│ RAM ▓▓▓▓░░░░   VRM ▓░░░░░░░    │
│ CPU    57c    2%       18W     │
│ GPU    51c    1%       11W     │
└────────────────────────────────┘
```

## The protocol

This is the part worth reading for a port somewhere else.

The keyboard exposes five HID interfaces. **Interface 1** (vendor usage page
`0xFFC0`) declares a *feature* report — that's the screen. Its size and
framing differ by generation:

```
full size  642 bytes = [0x61]            + 640-byte framebuffer + [0x00]
TKL Gen 3, TKL (2022)  644 bytes = [0x38 0x83 0x00]  + 640-byte framebuffer + [0x00]
TKL Wireless  641 bytes = [0x0C 0x01] + offset + length + a piece of the framebuffer
              (each two bytes, low first; 0x4C through the dongle)
```

The Apex Pro TKL Wireless models have their screen on interface 3, and copy each piece
into its framebuffer in RAM, so a frame is eight reports of 80 bytes.

640 bytes is 128×40 pixels at 1 bit each. Their order differs by model:

```
pages  5 pages × 128 columns, one byte per column (SSD1306 order),
       bit N of that byte = the pixel at y = page*8 + N
rows   40 rows × 16 bytes, the leftmost pixel in each byte's top bit

pages  Apex Pro Gen 3, Apex Pro TKL Gen 3, Apex 7 (2024), Apex Pro TKL Wireless (2024)
rows   Apex Pro, Apex Pro TKL, Apex Pro TKL (2022), Apex 7, Apex 7 TKL, Apex 5,
       Apex Pro TKL Wireless
```

**The wrong order renders as garbage.** That's the one non-obvious detail: if
pixels visibly change but look like noise, the transport is fine and the
packing is wrong. The command that receives a frame doesn't show the order,
since it only copies 640 bytes. The firmware's own drawing into that buffer
does.

Delivery is a `SET_REPORT` control transfer, done here with the
`HIDIOCSFEATURE` ioctl directly on the hidraw node, so there's no hidapi
dependency. hidraw expects a leading report-number byte, which is `0x00`
because this descriptor declares no report IDs; the kernel strips it before
the transfer.

Identify the right node by matching the **report descriptor** rather than
hardcoding `hidrawN` — the number moves across replugs:

```
06 c0 ff          Usage Page (Vendor 0xFFC0)
  09 f2 96 82 02  Usage 0xF2, Report Count 0x0282   ← 642 bytes (full size)
  09 f2 96 84 02  Usage 0xF2, Report Count 0x0284   ← 644 bytes (TKL)
  b1 02           Feature
```

Verified on `1038:1640` (Apex Pro Gen 3, wired, full size) and on
`1038:1642` (Apex Pro TKL Gen 3, wired). The TKL framing was taken from
OmniLED's validated `devices.lua` entry for that PID (interface 1, prepend
`38 83 00 00`) and then confirmed live: fill, checkerboard, and text frames
observed on the panel, and the `0x82` output report verified to return the
panel to the firmware screen. That put the picture one pixel to the right: the
firmware copies it from the fourth byte
([#112](https://github.com/milescoviello/steelmc/issues/112)). The TKL write is *persistent*: unlike the
full size's transient write, the image stays until overwritten or reset.

The earlier boards run firmware 4.16.8, as the Apex Pro Gen 3 does, and take the
same 642-byte report. On the Apex Pro (`1038:1610`) and Apex Pro TKL
(`1038:1614`) the firmware's frame handler (command `0x61`) is the Gen 3's. On
the Apex 7 (`1038:1612`), Apex 7 TKL (`1038:1618`) and Apex 7 (2024)
(`1038:1652`) it is too, apart from where it keeps its state in RAM: it checks
the same mode, copies the same 640 bytes and hands them to the screen. steelmc
0.1.0 sent all of them pages, which garbled the Apex Pro's screen
([#101](https://github.com/milescoviello/steelmc/issues/101)); the order above
is from each model's own drawing code, and an owner of the Apex Pro reports its
screen right since 0.1.1. Nobody has tried the others on a real one yet, so the
tool says so when it opens one; please report how it went in
[#29](https://github.com/milescoviello/steelmc/issues/29). The
udev rule covers all of these but the Apex 7 (2024), whose screen interface isn't
confirmed: it needs root, or a rule of your own, until someone reports it.

## Install

Building needs cargo (Rust 1.85 or newer). At run time it loads the libraries
it draws with: libjpeg-turbo's TurboJPEG for JPEG pictures, and FreeType and
raqm (with FriBiDi) for text, plus the DejaVu fonts. The repo's `install.sh`
gets them with the distro's packages (on AlmaLinux and RHEL, TurboJPEG is in
CRB and raqm in EPEL). Without TurboJPEG, JPEG pictures can't be shown; without
FreeType and raqm, text can't, and the daemon doesn't start.

### Any script

DejaVu has no Japanese, Chinese, Thai, Devanagari or emoji, and a font has no
fallback of its own, so on its own those would draw as empty boxes. Text goes
through a chain of faces instead: each character gets the first face that has it — DejaVu,
then `[fonts] fallback` (default Noto Sans CJK JP, Noto Emoji), then
fontconfig's ranking of every installed font, preferring the per-script Noto
Sans faces. Install fonts for the scripts needed (`media-fonts/noto`,
`media-fonts/noto-cjk`, `media-fonts/noto-emoji`).

Lines in scripts without spaces (Japanese, Chinese, Thai) wrap between
characters, following Japanese kinsoku rules — `、。` and small kana never start
a line. Korean wraps at its spaces.

raqm shapes the text, so Arabic letters join and Indic vowel signs sit in the
right place, and puts right-to-left text in reading order. `apex-oled info`
says whether it found FreeType and which raqm.

```bash
git clone https://github.com/milescoviello/steelmc ~/steelmc
~/steelmc/apex-oled/install.sh
```

That builds `apex-oled` and `apex-oledd` into `~/.local/bin`, installs a udev
rule so they don't need root, and drops a config file and an autostart entry,
which runs the daemon under `apex-oledd-supervise`. `install.sh --systemd`
starts it with a systemd user unit instead (`apex-oledd.service`): systemd
restarts it if it crashes, gives up on a crash loop, and it logs to the journal
(`journalctl --user -u apex-oledd`). Each run takes away what the other way
left. The packages and `make install` ship the unit, not enabled:
`systemctl --user enable --now apex-oledd`.

## CLI

```bash
apex-oled text "line one" "line two"
apex-oled image cover.png            # auto-resized and dithered
apex-oled marquee "long scrolling text"
apex-oled watch "sensors | grep Tctl" --interval 2
journalctl -f | apex-oled pipe       # rolling tail on the keyboard
apex-oled clear
apex-oled info                       # device, protocol, daemon status
```

Other programs can stream packed 640-byte frames to `apex-oled pipe --mode
frames`, push them through the daemon's socket, or use the `apex_oled` crate.

## Daemon

`apex-oledd` owns the panel and arbitrates between *sources* by priority, so
producers don't race to be the last writer:

| source | priority | shows |
|---|---|---|
| `notify` | 100 | transient frames pushed by the CLI over a unix socket |
| `game` | 30 | live **FPS** (via MangoHud), GPU/CPU load and temps, **swap in/out**, while gamemode runs or MangoHud is logging |
| `video` | 28 | packed frames synced to a matching now-playing track |
| `qwen` | 25 | local LLM (Strata or llama.cpp) prefill progress, live decode rate, context bar |
| `lyrics` | 20 | current synced lyric, else a now-playing card |
| `idle` | 0 | RAM/VRAM capacity bars over CPU and GPU rows |

### GPU readings

An NVIDIA card's come from `nvidia-smi`, asked only while the card is awake
(its `power/runtime_status`). Without an awake NVIDIA card, an AMD one's come
from amdgpu's own files: `gpu_busy_percent`, `mem_info_vram_used` and
`mem_info_vram_total`, and its hwmon's temperature and power. Those are read
only while the card isn't runtime-suspended, since reading them would wake
it. While a card looks idle it's asked once a minute at most, because asking
keeps it from powering down. The AMD readings haven't been tried on AMD
hardware yet.

### FPS in the game view

A game's frame rate is invisible from outside the process, so it comes from
MangoHud's CSV log: with auto-logging on, MangoHud appends a row per interval
and flushes it, and the daemon reads the newest row. Add to
`~/.config/MangoHud/MangoHud.conf` (the folder must match `[game]
mangohud_logs`; MangoHud expands only `~`, not `$XDG_RUNTIME_DIR`, so give the
absolute path):

```ini
output_folder=/run/user/1000/mangohud
autostart_log=1
log_interval=500
```

`/run/user` is tmpfs, so nothing touches the disk; the daemon creates the
folder and prunes logs older than two days. While logging, MangoHud draws a
small dot in its overlay's corner. Games without MangoHud keep the no-FPS
layout.

### The local-LLM view

A big prompt can take minutes to prefill before the first token, and that
looks the same as a hang. This view shows the prefill's progress, rate and
ETA, then the live decode rate, GPU, and how full the context window is. It
takes the screen only while a turn is running and for a few seconds after.

It reads [Strata](https://github.com/Niko1221/Strata) (`flashnext-serve`,
which omp talks to) from its `/metrics` and `/health`, or llama-server
through `qwen-status --json` and `/slots`. `[qwen] backend = "auto"` uses
whichever is up. Strata unloads the model after a quiet spell, and the panel
shows `loading` while a request waits for it to come back.

A server that is simply off stays quiet. If one of `[qwen] clients` (default
`omp`) is running while no server answers, its requests are failing. The
panel then turns white and shows **MODEL DOWN** for two minutes. After that
it gives the screen back, because a mostly-lit frame left up for hours would
burn in.

While the daemon runs, CLI writes route through it as expiring top-priority
frames (`--notify SECS`, default 5). `--direct` bypasses it.

Switch what it shows, from a shell or a desktop shortcut:

```bash
apex-oled mode --cycle          # auto -> idle -> lyrics -> qwen -> game
apex-oled mode lyrics
apex-oled blank
```

There is also an evdev hotkey listener (`[hotkeys]`, on by default). It can
key on right Meta specifically - which evdev distinguishes from left Meta and
desktop shortcut editors generally do not - but it can only *observe* the
keyboard, so the bound key still reaches the focused window. A compositor
shortcut running the commands above is the only way to actually swallow it.

The panel goes dark when the session locks, and after `afk_minutes` (default
5) without keyboard, mouse, touchpad or gamepad input; the first keypress
lights it again. KDE never marks the session idle in logind and won't tell a
Wayland client how long it has been idle, so this reads evdev directly -
every device a person operates, not just the Apex, observed and never
grabbed - which needs the `input` group. Synthetic input (ydotool, Sunshine
streaming) is ignored by name via `afk_ignore`. A CLI notification still
shows while away, then the panel goes dark again. `apex-oled info` shows the
countdown.

Adding a source is a `Kind` in `src/daemon/run.rs`, with when it's active,
what it draws and its frame rate, and a priority in `[sources]`.

The `lyrics` source reads a small JSON state file (default
`~/.cache/nowplaying/state.json`) written by a separate now-playing daemon, such as
[nowplaying](https://github.com/milescoviello/nowplaying), which
fingerprints audio and pulls synced lyrics from LRCLIB.
It only needs a handful of keys — `title`, `artist`, `playing`, `duration`,
`cover_file`, `lyrics_synced`, a `[[timestamp, text], ...]` lyrics list, and
an *anchor* pair (`anchor_wall`, `anchor_pos`) giving track position at a
wall-clock instant. Position is interpolated locally from that anchor, so the
display stays smooth without polling anything. Anything that writes that
shape to that file works.

## Animation

Any video can be pre-packed into raw frames and played back:

```bash
apex-oled video2fb clip.mp4 clip.fb --fit height   # or width / stretch; needs ffmpeg
apex-oled play clip.fb --loop
```

`play` asks the daemon to stand down for the duration and hands the panel back
afterwards, including on Ctrl-C. The lease is time-limited, so a player that
dies cannot keep the screen. A program that draws on the panel itself can do
the same with `apex-oled release SECS` and `apex-oled resume`, as `apex-doom`
does.

The `video` source goes further: point it at a track title and it plays the
frames *in sync with playback*, indexing them by the now-playing anchor rather
than a local clock, so it follows pause, resume and seeking instead of
drifting.

```toml
[video.tracks]
"some song" = "~/.local/share/apex-oled/somesong.fb"
```

Frames are 640 bytes each - about 4 MB per three-minute clip at 30fps - and
read from the file one at a time rather than held in memory.

## Doom

Yes. See [tools/doom](tools/doom/).

## Design notes

Things learned the hard way on a 128×40 one-bit panel:

- **Derive row positions from font metrics**, never hardcode y. A 10px font
  gives a 13px line, so three rows fit 40px exactly; 11px silently pushed the
  bottom row off the panel.
- **Wrap balanced, not greedy.** Greedy strands a lone word on the last row
  and looks broken at this size.
- **Prefer smaller type over motion.** Scrolling is a last resort — a long
  lyric drops its title header and shrinks a step instead of marqueeing.
- **Album art:** a fixed 128 threshold blanked 42 of 104 test covers — every
  uniformly dark or bright one. Otsu's method per image took that to 27.
  Covers are sharpened at target size first, because downscaling to 34px
  destroys the edges 1-bit output depends on. Dithering loses to thresholding
  at this scale every time: speckle reads as noise.
- **Throughput is not the limit; tearing is.** The panel accepts frames at
  ~989 fps (1.01 ms each, one USB frame interval), but it refreshes as a
  rolling scan, so writing faster than the scan just overwrites rows midway
  through being drawn. 30 fps is plenty.
- **Burn-in is real.** The frame walks a slow ±2px orbit and the panel blanks
  when the session locks or nobody has touched an input device for five
  minutes. The desktop is no help with the second: logind's IdleHint stays
  `no` forever under KDE, so absence is read from evdev.

`apex-oledd --preview out.png` renders one frame to a 4× PNG without touching
the panel — that's how to iterate on layout without squinting at a keyboard.

## Tests

```bash
cargo test -p apex-oled                 # no keyboard needed
cargo test -p apex-oled --test daemon   # just the daemon's
```

`apex-oled` and `apex-oledd` were ported from a Python version, removed once
the port was complete. Its recordings stay as the reference: `tests/fixtures.json`
(command lines, including `video2fb` with a stand-in ffmpeg, against a
made-up hidraw tree and a stand-in daemon: the frames sent, the commands to
the daemon, the output) and `tests/daemon.json` (the daemon's building blocks,
every view, input devices, and its own loop on scripted timelines), so a
change in behaviour changes the code and the recorded case together. Pictures
are decoded and text drawn with the same libraries the Python's image library
used, so both come out pixel for pixel the same; JPEG and text cases are
skipped where those libraries aren't installed. The text matches with FreeType
2.14 and newer; with Ubuntu 24.04's FreeType, raqm and HarfBuzz, the game
view's big frame rate comes out a pixel or two different. Text cases use the fonts in
`tests/fonts`, DejaVu and Noto faces cut down to the characters the cases draw
(their licences are in their name tables), and `fontconfig.json`, what
fontconfig says about them. `make_unicode_tables.py` writes the Unicode
properties the layout reads, from Python's `unicodedata`.

## Prior art

- [not-jan/apex-tux](https://github.com/not-jan/apex-tux) — Rust, covers
  several Apex models and lists this PID
- [SilasDaSilva/apex-pro-tkl-gen3-linux](https://github.com/SilasDaSilva/apex-pro-tkl-gen3-linux)
  — Gen 3 TKL

## License

MIT
