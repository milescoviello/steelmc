# Devices

Which SteelSeries devices steelmc works with, and how sure that is. `steelmc-devices` lists what's plugged in, with the level of each.

- **Supported**: a tool of its own, tried on a real one.
- **Tested**: covered by the definitions in [`devices/`](devices/README.md), and an owner tried every setting on a real one and reported back.
- **Experimental**: covered by the definitions, but nobody has tried changing its settings on a real one yet. Where "Firmware read" names a version, every command is in that firmware's command table; otherwise the definition follows how the model is known to work.
- **Read-only**: its settings can be read, not changed.

A device moves up a level only on a report that shows each setting applied and seen to take. `steelmc-devices check ID` walks its owner through that: it reads what the device reports, tries each setting one at a time and puts it back, saves nothing to the device, and ends with a link to a report with the results filled in. `steelmc-devices report ID`, or Report how it went on the app's Other devices tab, opens one without the check. Or go through it by hand: [each kind of device has a form](https://github.com/milescoviello/steelmc/issues/new/choose) that says how to try each thing, with boxes to tick.

## Tools of their own

| Device | USB ID | Tool | Level | Firmware | Tried on a real one |
|---|---|---|---|---|---|
| Apex Pro Gen 3 | 1038:1640 | apex-analog, apex-oled | supported | 4.16.8 | Settings sent and read back, key depth, bindings, lighting and saving (2026-11); the Rust version's reads, stream and virtual devices (2026-12); the screen with the earlier Python version, not yet with the Rust one. [More](apex-analog/README.md#whats-been-tested) |
| Apex Pro TKL Gen 3 | 1038:1642 | apex-oled | supported (the screen) | | Frames shown on the screen and handed back to the keyboard's own, with the earlier Python version (2026-10); not yet with the Rust one. Its other settings are in the definitions below, as Apex Pro TKL (2024). [More](apex-oled/README.md#the-protocol) |
| Apex Pro | 1038:1610 | apex-analog, apex-oled | supported, experimental (volume wheel, where a deeper press starts, SteelSeries layer's key and glow colour, protection time) | 4.16.8 | An owner reports that the screen ([#101](https://github.com/milescoviello/steelmc/issues/101)), actuation, rapid trigger and its distance, rapid tap, lighting, bindings on every layer, protection and saving work (2026-12, [#130](https://github.com/milescoviello/steelmc/issues/130)). The volume wheel, where a deeper press starts, the SteelSeries layer's key and glow colour, and how long protection lasts: not yet |
| Apex Pro TKL | 1038:1614 | apex-analog, apex-oled | experimental | 4.16.8 | not yet |
| Apex 7, Apex 7 TKL, Apex 7 (2024) | 1038:1612, 1038:1618, 1038:1652 | apex-oled (the screen) | experimental | 4.16.8 | not yet. Their other settings are in the definitions below |
| Apex Pro TKL Wireless, and its 2024 model | 1038:1632, 1038:1646 (cable), 1038:1630, 1038:1644 (dongle) | apex-oled (the screen) | experimental | 3.24.1 | not yet. Their other settings are in the definitions below |
| Apex Pro TKL (2022), Apex 5 | 1038:1628, 1038:161c | apex-oled (the screen) | experimental | 1.19.7, 2.1.1 | not yet. Their other settings are in the definitions below |
| Aerox 9 Wireless | 1038:1858 (dongle), 1038:185a (cable) | aerox | supported | 1.2.4 | Through the dongle: every setting changed and read back in its memory, one save, and a key bound to a side button (2026-11); the Rust version's reads (2026-12). By cable: not yet. [More](aerox/README.md#tested) |
| Aerox 9 Wireless WOW Edition | 1038:1874, 1038:1876 | aerox | read-only | 1.5.2 | not yet |
| Arctis 9 Wireless | 1038:12c2 | arctis | supported | 1.1 (transmitter) | Every read; sidetone, mic gain, surround, EQ and sleep changed, read back and put back, with the headset off (2026-11); the Rust version's reads (2026-12). Saving: not yet. [More](arctis/README.md#whats-been-tested) |

## Through the definitions

<!-- the table below is made by: cargo run -q -p steelmc-devices --example devices_table -->

### Keyboards (108)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| MSI GE62 keyboard | 1038:2001 | experimental | not read | not yet |
| MSI GE72 keyboard | 1038:2002 | experimental | not read | not yet |
| MSI GF62 keyboard | 1038:201c | experimental | not read | not yet |
| MSI GF72 keyboard | 1038:201e | experimental | not read | not yet |
| MSI GP62 keyboard | 1038:201d | experimental | not read | not yet |
| MSI GP63 keyboard | 1038:2028 | experimental | not read | not yet |
| MSI GP72 keyboard | 1038:201f | experimental | not read | not yet |
| MSI GP73 keyboard | 1038:2029 | experimental | not read | not yet |
| MSI GS60 keyboard | 1038:2005 | experimental | not read | not yet |
| MSI GS63 keyboard | 1038:200d | experimental | not read | not yet |
| MSI GS72 keyboard | 1038:2004 | experimental | not read | not yet |
| MSI GS73 keyboard | 1038:2010 | experimental | not read | not yet |
| MSI GT62 keyboard | 1038:200e | experimental | not read | not yet |
| MSI GT72 keyboard | 1038:2003 | experimental | not read | not yet |
| MSI GT73 keyboard | 1038:200f | experimental | not read | not yet |
| SteelSeries Gaming Keyboard (MSI laptop) | 1038:202a | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2006) | 1038:2006 | experimental | not read | not yet |
| SteelSeries Gaming Keyboard (MSI laptop, 2007) | 1038:2007 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2008) | 1038:2008 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (200a) | 1038:200a | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2014) | 1038:2014 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2016) | 1038:2016 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2018) | 1038:2018 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (201a) | 1038:201a | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2020) | 1038:2020 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2022) | 1038:2022 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2024) | 1038:2024 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2026) | 1038:2026 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (202b) | 1038:202b | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (202d) | 1038:202d | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (202e) | 1038:202e | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2031) | 1038:2031 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2034) | 1038:2034 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2036) | 1038:2036 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2037) | 1038:2037 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2038) | 1038:2038 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (203a) | 1038:203a | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (203b) | 1038:203b | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (203c) | 1038:203c | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (203d) | 1038:203d | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2041) | 1038:2041 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2042) | 1038:2042 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2043) | 1038:2043 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2044) | 1038:2044 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2045) | 1038:2045 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2046) | 1038:2046 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2048) | 1038:2048 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (204a) | 1038:204a | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (204c) | 1038:204c | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (204e) | 1038:204e | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2050) | 1038:2050 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2052) | 1038:2052 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2055) | 1038:2055 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2058) | 1038:2058 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (205a) | 1038:205a | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (205c) | 1038:205c | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (205d) | 1038:205d | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (205f) | 1038:205f | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2030) | 1038:2030 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2054) | 1038:2054 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2062) | 1038:2062 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (2063) | 1038:2063 | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (205b) | 1038:205b | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (205e) | 1038:205e | experimental | not read | not yet |
| MSI Per Key RGB Keyboard (202f) | 1038:202f | experimental | not read | not yet |
| SteelSeries Gaming Keyboard (MSI laptop, 203f) | 1038:203f | experimental | not read | not yet |
| SteelSeries Gaming Keyboard (MSI laptop, 2056) | 1038:2056 | experimental | not read | not yet |
| MSI GT80 keyboard | 1038:2000 | experimental | not read | not yet |
| MSI GT83 keyboard | 1038:2011 | experimental | not read | not yet |
| MSI GS40 keyboard | 1038:200c | experimental | not read | not yet |
| MSI GS43 keyboard | 1038:2012 | experimental | not read | not yet |
| Apex 7 | 1038:1612 | experimental | 4.16.8 | not yet |
| Apex 7 TKL | 1038:1618 | experimental | 4.16.8 | not yet |
| Apex 7 (2024) | 1038:1652 | experimental | 4.16.8 | not yet |
| Apex 5 | 1038:161c | experimental | 2.1.1 | not yet |
| Apex 5 (2024) | 1038:1650 | experimental | 2.2.3 | not yet |
| Apex Pro Mini | 1038:161e | experimental | 1.19.7 | not yet |
| Apex Pro Mini (2024) | 1038:1648 | experimental | 1.19.6 | not yet |
| Apex Pro TKL (2022) | 1038:1628 | experimental | 1.19.7 | not yet |
| Apex Pro TKL (2024) | 1038:1642 | experimental | 1.19.7 | not yet |
| Apex 9 Mini | 1038:1620 | experimental | 1.19.9 | not yet |
| Apex 9 TKL | 1038:1634 | experimental | 1.19.9 | not yet |
| Apex Pro Mini Wireless (dongle) | 1038:1624 | experimental | 3.24.1 | not yet |
| Apex Pro Mini Wireless | 1038:1626 | experimental | 3.24.1 | not yet |
| Apex Pro TKL Wireless (dongle) | 1038:1630 | tested | 3.24.1 | every setting but key colour, on 2026-12-12, firmware 0381 ([#52](https://github.com/milescoviello/steelmc/issues/52)) |
| Apex Pro TKL Wireless | 1038:1632 | experimental | 3.24.1 | not yet |
| Apex Pro TKL Wireless (2024) (dongle) | 1038:1644 | experimental | 3.24.1 | not yet |
| Apex Pro TKL Wireless (2024) | 1038:1646 | experimental | 3.24.1 | not yet |
| Apex 3 TKL | 1038:1622 | experimental | 3.0.4 | not yet |
| Apex 3 | 1038:161a | experimental | not read | not yet |
| Apex 150 | 1038:1616 | experimental | not read | not yet |
| Apex M800 | 1038:1600 | experimental | 2.7.0.0 | not yet |
| Apex M800 (Dota 2 International 2015) | 1038:1603 | experimental | 2.7.0.0 | not yet |
| Apex M800 (Dota 2) | 1038:1605 | experimental | not read | not yet |
| Apex M400 | 1038:160c | experimental | 0.21.0.0 | not yet |
| Apex M500 | 1038:1607 | experimental | 0.21.0.0 | not yet |
| Apex M500 (Evil Geniuses) | 1038:1609 | experimental | not read | not yet |
| Apex 100 | 1038:160e | experimental | not read | not yet |
| Apex M750 | 1038:0616 | experimental | not read | not yet |
| Apex M750 TKL | 1038:0617 | experimental | not read | not yet |
| Apex M750 TKL (PUBG) | 1038:0619 | experimental | not read | not yet |
| Apex M650 | 1038:0615 | experimental | not read | not yet |
| Apex | 1038:1202 | experimental | not read | not yet |
| Apex 350 | 1038:1206 | experimental | not read | not yet |
| OMEN Keyboard | 1038:120a | experimental | not read | not yet |
| Apex [RAW] | 1038:1200 | experimental | not read | not yet |
| Apex 300 | 1038:1208 | experimental | not read | not yet |
| Guild Wars 2 Keyboard | 1038:1204 | experimental | not read | not yet |

### Mice (80)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| Sensei Wireless | 1038:137c | experimental | not read | not yet |
| Sensei Wireless (base) | 1038:137e | experimental | not read | not yet |
| Rival 50 MSI Edition | 1038:1709 | experimental | not read | not yet |
| The Sims 4 mouse | 1038:1386 | experimental | not read | not yet |
| Sensei [RAW] Optical RGB | 1038:1800 | experimental | not read | not yet |
| Sensei [RAW] Optical v2 | 1038:1826 | experimental | not read | not yet |
| Aerox 3 Wireless Gen 2 (dongle) | 1038:1890 | experimental | 1.1.6 | not yet |
| Aerox 3 Wireless Gen 2 | 1038:1892 | experimental | 1.1.6 | not yet |
| Aerox 3 | 1038:1836 | experimental | 1.0.22+1922679c | not yet |
| Aerox 3 Wireless (wired mode) | 1038:183a | experimental | 1.11.4 | not yet |
| Aerox 3 Wireless CS2 Dragon Lore Edition (wired mode) | 1038:187a | experimental | 1.14.1 | not yet |
| Aerox 3 Wireless (2.4 GHz wireless mode) | 1038:1838 | experimental | 1.11.4 | not yet |
| Aerox 3 Wireless CS2 Dragon Lore Edition (2.4 GHz wireless mode) | 1038:1878 | experimental | not read | not yet |
| Aerox 5 | 1038:1850 | experimental | 1.0.1 | not yet |
| Aerox 5 Wireless (wired mode) | 1038:1854 | experimental | 1.11.4 | not yet |
| Aerox 5 Wireless Destiny 2 Edition (wired mode) | 1038:185e | experimental | 1.11.4 | not yet |
| Aerox 5 Wireless Diablo IV Edition (wired mode) | 1038:1862 | experimental | 1.11.4 | not yet |
| Aerox 5 Wireless (2.4 GHz wireless mode) | 1038:1852 | experimental | 1.11.4 | not yet |
| Aerox 5 Wireless Destiny 2 Edition (2.4 GHz wireless mode) | 1038:185c | experimental | 1.11.4 | not yet |
| Aerox 5 Wireless Diablo IV Edition (2.4 GHz wireless mode) | 1038:1860 | experimental | 1.11.4 | not yet |
| Kana v2 | 1038:137a | experimental | not read | not yet |
| Kinzu v2 | 1038:1366 | experimental | not read | not yet |
| Kinzu v2 | 1038:1378 | experimental | not read | not yet |
| Prime Rainbow 6 Siege Black Ice Edition | 1038:182a | experimental | 1.0.15+4244c08 | not yet |
| Prime | 1038:182e | experimental | 1.0.15+4244c08 | not yet |
| Prime CS:GO Neo Noir Edition | 1038:1856 | experimental | 1.0.15+4244c08 | not yet |
| Prime Mini | 1038:184d | experimental | 1.0.11 | not yet |
| Prime+ | 1038:182c | experimental | 1.0.16+c4f2004 | not yet |
| Prime Wireless (wired mode) | 1038:1842 | experimental | 1.1.7 | not yet |
| Prime Mini Wireless (wired mode) | 1038:184a | experimental | 1.1.7 | not yet |
| Prime Wireless (2.4 GHz wireless mode) | 1038:1840 | experimental | 1.1.7 | not yet |
| Prime Mini Wireless (2.4 GHz wireless mode) | 1038:1848 | experimental | 1.1.7 | not yet |
| Rival 100 | 1038:1702 | experimental | not read | not yet |
| Rival 100 (Dell China) | 1038:170a | experimental | not read | not yet |
| Rival 100 Dota 2 Edition (retail) | 1038:170b | experimental | not read | not yet |
| Rival 100 Dota 2 Edition (Lenovo) | 1038:170c | experimental | not read | not yet |
| Rival 105 | 1038:1814 | experimental | not read | not yet |
| Rival 110 | 1038:1729 | experimental | not read | not yet |
| Rival 106 | 1038:1816 | experimental | not read | not yet |
| Rival 3 | 1038:1824 | experimental | 0.81.0.0 | not yet |
| Rival 3 (firmware v0.37.0.0) | 1038:184c | experimental | 0.81.0.0 | not yet |
| Rival | 1038:1384 | experimental | not read | not yet |
| Rival Dota 2 Edition | 1038:1392 | experimental | not read | not yet |
| Rival 300 CS:GO Fade Edition | 1038:1394 | experimental | not read | not yet |
| Rival 300 | 1038:1710 | experimental | 0.104.0.0 | not yet |
| Rival 300 Fallout 4 Edition | 1038:1712 | experimental | 0.104.0.0 | not yet |
| Rival 300 Acer Predator Edition | 1038:1714 | experimental | 0.104.0.0 | not yet |
| Rival 300 CS:GO Fade Edition (stm32) | 1038:1716 | experimental | 0.104.0.0 | not yet |
| Rival 300 HP OMEN Edition | 1038:1718 | experimental | 0.104.0.0 | not yet |
| Rival 300 CS:GO Hyper Beast Edition | 1038:171a | experimental | not read | not yet |
| Rival 300 Evil Geniuses Edition | 1038:171c | experimental | not read | not yet |
| Rival 300S | 1038:1810 | experimental | not read | not yet |
| Rival 310 CS:GO Howl Edition | 1038:171e | experimental | 1.36.0.0 | not yet |
| Rival 310 | 1038:1720 | experimental | 1.36.0.0 | not yet |
| Rival 310 PUBG Edition | 1038:1736 | experimental | 1.36.0.0 | not yet |
| Rival 3 Gen 2 | 1038:1870 | experimental | 1.1.6+e57ff6a1 | not yet |
| Rival 3 Wireless (2.4 GHz mode) | 1038:1830 | experimental | 1.04.0.0 | not yet |
| Rival 3 Wireless Gen 2 (2.4 GHz mode) | 1038:1872 | experimental | 1.5.0.0 | not yet |
| Rival 5 | 1038:183c | tested | 1.0.16+344d4866 | every setting, on 2026-12-29, firmware 0100 ([#139](https://github.com/milescoviello/steelmc/issues/139)) |
| Rival 5 Destiny Edition | 1038:183e | experimental | 1.0.16+344d4866 | not yet |
| Rival 500 | 1038:170e | experimental | not read | not yet |
| Rival 600 | 1038:1724 | experimental | not read | not yet |
| Rival 600 Dota 2 Edition | 1038:172e | experimental | not read | not yet |
| Rival 650 Wireless (2.4 GHz wireless mode) | 1038:1726 | experimental | not read | not yet |
| Rival 650 Wireless (wired mode) | 1038:172b | experimental | not read | not yet |
| Rival 700 | 1038:1700 | experimental | not read | not yet |
| Rival 710 | 1038:1730 | experimental | not read | not yet |
| Rival 95 PC Bang | 1038:1704 | experimental | not read | not yet |
| Rival 95 | 1038:1706 | experimental | not read | not yet |
| Rival 95 MSI Edition | 1038:1707 | experimental | not read | not yet |
| Rival 100 PC Bang | 1038:1708 | experimental | not read | not yet |
| Sensei 310 | 1038:1722 | experimental | 1.36.0.0 | not yet |
| Sensei [RAW] Diablo III Edition | 1038:1362 | experimental | not read | not yet |
| Sensei [RAW] | 1038:1369 | experimental | not read | not yet |
| Sensei [RAW] Guild Wars 2 Edition | 1038:136d | experimental | not read | not yet |
| Sensei [RAW] CoD Black Ops II Edition | 1038:136f | experimental | not read | not yet |
| Sensei [RAW] World of Tanks Edition | 1038:1380 | experimental | not read | not yet |
| Sensei [RAW] Heroes of the Storm Edition | 1038:1390 | experimental | not read | not yet |
| Sensei TEN | 1038:1832 | experimental | 0.11.0.0 | not yet |
| Sensei TEN CS:GO Neon Rider Edition | 1038:1834 | experimental | 0.11.0.0 | not yet |

### Headsets (59)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| Arctis 1 Wireless Cyberpunk | 1038:12d0 | experimental | not read | not yet |
| Arctis 1 Wireless for Xbox Cyberpunk | 1038:12d2 | experimental | not read | not yet |
| Arctis Nova Pro | 1038:12cb | experimental | 1.10.8 | not yet |
| Arctis Nova Pro for Xbox | 1038:12cd | experimental | 1.13.14 | not yet |
| Arctis Nova 4 | 1038:12f2 | experimental | not read | not yet |
| Arctis Nova 4X | 1038:12f6 | experimental | not read | not yet |
| Siberia 150 | 1038:1228 | experimental | not read | not yet |
| Siberia 350 | 1038:1229 | experimental | not read | not yet |
| Siberia v3 Prism | 1038:1226 | experimental | not read | not yet |
| Siberia [RAW] Prism | 1038:1224 | experimental | not read | not yet |
| The Sims 4 headset | 1038:1222 | experimental | not read | not yet |
| Dell Performance USB Headset AE2 | 1038:122a | experimental | not read | not yet |
| Diablo III headset | 1038:1210 | experimental | not read | not yet |
| Siberia v2 Frost Blue | 1038:1211 | experimental | not read | not yet |
| Arctis Nova Elite | 1038:2244 | experimental | not read | not yet |
| Arctis Nova Pro Omni | 1038:2290 | experimental | 1.32.0 | not yet |
| Arctis GameBuds X (dongle) | 1038:2317 | experimental | 1.10.0 | not yet |
| Arctis Nova 7 | 1038:2202 | experimental | 2.31.0.0 | not yet |
| Arctis Nova 7X | 1038:2206 | experimental | 2.31.0.0 | not yet |
| Arctis Nova 7 Diablo IV Edition | 1038:223a | experimental | 2.31.0.0 | not yet |
| Arctis Nova 7X | 1038:2258 | experimental | 2.31.0.0 | not yet |
| Arctis Nova 7 WOW Edition | 1038:227a | experimental | 2.31.0.0 | not yet |
| Arctis Nova 7 Gen 2 | 1038:227e | experimental | 2.31 | not yet |
| Arctis Nova 7X | 1038:229e | experimental | 2.31 | not yet |
| Arctis Nova 7 | 1038:22a1 | experimental | 2.31 | not yet |
| Arctis Nova 7X | 1038:22a4 | experimental | 2.31 | not yet |
| Arctis Nova 7X | 1038:22a5 | experimental | 2.31 | not yet |
| Arctis Nova 7 Diablo IV Edition | 1038:22a9 | experimental | 2.31 | not yet |
| Arctis Nova 7X | 1038:22ad | experimental | 2.31 | not yet |
| Arctis Nova 7P | 1038:220a | experimental | 2.31.0.0 | not yet |
| Arctis Nova 7P | 1038:2298 | experimental | 2.31 | not yet |
| Arctis Nova 7P | 1038:22a7 | experimental | 2.31 | not yet |
| Arctis 7 | 1038:1260 | experimental | not read | not yet |
| Arctis 7 (2019) | 1038:12ad | experimental | not read | not yet |
| Arctis 5 | 1038:1250 | experimental | not read | not yet |
| Arctis 5 Dota 2 Edition | 1038:1251 | experimental | not read | not yet |
| Arctis 5 PUBG Edition (2018) | 1038:12a8 | experimental | not read | not yet |
| Arctis 5 (2018) | 1038:12aa | experimental | not read | not yet |
| Arctis Pro | 1038:1252 | experimental | not read | not yet |
| Arctis Pro GameDAC | 1038:1280 | experimental | 1.40 | not yet |
| Arctis 1 Wireless | 1038:12b3 | experimental | not read | not yet |
| Arctis 1 Wireless for Xbox | 1038:12b6 | experimental | not read | not yet |
| Arctis 7P Wireless | 1038:12d5 | experimental | not read | not yet |
| Arctis 7X Wireless | 1038:12d7 | experimental | not read | not yet |
| Arctis 7+ | 1038:220e | experimental | not read | not yet |
| Arctis 7P+ | 1038:2212 | experimental | not read | not yet |
| Arctis 7X+ | 1038:2216 | experimental | not read | not yet |
| Arctis 7+ Destiny 2 Edition | 1038:2236 | experimental | not read | not yet |
| Arctis Nova 3 | 1038:12ec | experimental | not read | not yet |
| Arctis Nova 3P Wireless | 1038:2269 | experimental | not read | not yet |
| Arctis Nova 3X Wireless | 1038:226d | experimental | not read | not yet |
| Arctis Nova 5 | 1038:2232 | experimental | not read | not yet |
| Arctis Nova 5X | 1038:2253 | experimental | not read | not yet |
| Arctis Nova 5X White | 1038:2264 | experimental | not read | not yet |
| Arctis Nova Pro Wireless | 1038:12e0 | experimental | not read | not yet |
| Arctis Nova Pro Wireless for Xbox | 1038:12e5 | experimental | not read | not yet |
| Arctis Nova Pro Wireless White | 1038:225d | experimental | not read | not yet |
| Arctis Pro Wireless | 1038:1290 | experimental | not read | not yet |
| Arctis GameBuds | 1038:230a | experimental | not read | not yet |

### Mousepads (11)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| QcK Prism Cloth M | 1038:150a | experimental | 1.2.0.0 | not yet |
| QcK Prism Cloth XL | 1038:150d | experimental | 1.2.0.0 | not yet |
| Dota 2 QcK Prism Cloth | 1038:1512 | experimental | 1.2.0.0 | not yet |
| QcK Prism Cloth Neon Rider | 1038:1514 | experimental | not read | not yet |
| QcK Prism Cloth 3XL | 1038:1516 | experimental | 1.2.0.0 | not yet |
| QcK Prism Cloth 4XL | 1038:1518 | experimental | 1.2.0.0 | not yet |
| QcK Prism Cloth 5XL | 1038:151a | experimental | 1.2.0.0 | not yet |
| QcK Prism Cloth XL Neo Noir Edition | 1038:151c | experimental | 1.2.0.0 | not yet |
| QcK Prism Cloth XL Destiny Edition | 1038:151e | experimental | 1.2.0.0 | not yet |
| QcK Prism Cloth XL Destiny 2 Edition | 1038:1520 | experimental | 1.5.0.0 | not yet |
| QcK Prism | 1038:1507 | experimental | 0.39.0.0 | not yet |

### Microphones (2)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| Alias | 1038:1b04 | experimental | 0.22.82 | not yet |
| Alias Pro | 1038:1b06 | experimental | not read | not yet |

### Speakers (2)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| Arena 7 | 1038:1a00 | experimental | 2.17.18 | not yet |
| Arena 9 | 1038:1a05 | experimental | 2.7.11 | not yet |

### Lighting (28)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| Mystic Light (1124) | 1038:1124 | experimental | 2.18.0.0 | not yet |
| MSI MPG27C (1126) | 1038:1126 | experimental | 2.26.0.0 | not yet |
| MSI MPG341CQ (1128) | 1038:1128 | experimental | 2.26.0.0 | not yet |
| MSI Lightbar (1130) | 1038:1130 | experimental | not read | not yet |
| MSI Aurora (1132) | 1038:1132 | experimental | not read | not yet |
| MSI Aurora (1134) | 1038:1134 | experimental | not read | not yet |
| MSI MEG381CQR (1136) | 1038:1136 | experimental | not read | not yet |
| MSI Dragon Shield (1138) | 1038:1138 | experimental | not read | not yet |
| MSI Dragon Tiamat (1139) | 1038:1139 | experimental | not read | not yet |
| MSI Aurora (113c) | 1038:113c | experimental | not read | not yet |
| MSI Aurora (113e) | 1038:113e | experimental | not read | not yet |
| MSI MPG341CQ (1140) | 1038:1140 | experimental | not read | not yet |
| MSI MEG381CQR (1142) | 1038:1142 | experimental | not read | not yet |
| MSI Aurora (1144) | 1038:1144 | experimental | not read | not yet |
| MSI Aurora (1145) | 1038:1145 | experimental | not read | not yet |
| MSI Mystic Light (1146) | 1038:1146 | experimental | not read | not yet |
| MSI Aurora (1149) | 1038:1149 | experimental | not read | not yet |
| MSI Aurora (114a) | 1038:114a | experimental | not read | not yet |
| MSI Matrix (114b) | 1038:114b | experimental | not read | not yet |
| MSI Matrix (114d) | 1038:114d | experimental | not read | not yet |
| MSI Matrix (1157) | 1038:1157 | experimental | not read | not yet |
| Light bar (1159) | 1038:1159 | experimental | not read | not yet |
| MSI Matrix (115b) | 1038:115b | experimental | not read | not yet |
| MSI Matrix (115f) | 1038:115f | experimental | not read | not yet |
| MSI Matrix (1161) | 1038:1161 | experimental | not read | not yet |
| MSI Matrix (1163) | 1038:1163 | experimental | not read | not yet |
| MSI Matrix (1165) | 1038:1165 | experimental | not read | not yet |
| MSI Matrix (1169) | 1038:1169 | experimental | not read | not yet |

### Accessories (1)

| Device | USB ID | Changes | Firmware read | Tried on a real one |
|---|---|---|---|---|
| Sims 4 Plumbob | 1038:1500 | experimental | not read | not yet |

<!-- end of the made table -->
