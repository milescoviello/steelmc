# Install steelmc system-wide, the way a distro package would: make && sudo make install
# Packagers: make && make DESTDIR="$pkgdir" PREFIX=/usr install
#
# make builds the app and the tools (cargo, Rust 1.85 or newer); install copies them, so it never runs cargo as root.
#
# The programs go in $(BINDIR); apex-oled's daemon supervisor and example config go in $(LIBDIR). The udev rules let the
# logged-in user reach the devices without sudo; uinput is loaded at boot for apex-analog's virtual controllers.

PREFIX  ?= /usr/local
DESTDIR ?=
BINDIR  ?= $(PREFIX)/bin
LIBDIR  ?= $(PREFIX)/lib/steelmc
APPDIR  ?= $(PREFIX)/share/applications
DOCDIR  ?= $(PREFIX)/share/doc/steelmc
LICDIR  ?= $(PREFIX)/share/licenses/steelmc
# systemd user units for the daemons, not enabled: systemctl --user enable --now apex-oledd (or apex-analog)
USERUNITDIR ?= $(PREFIX)/lib/systemd/user
# udev and modules-load only read /usr/lib and /etc, so a /usr/local install puts these in /etc.
ifeq ($(PREFIX),/usr)
UDEVDIR    ?= /usr/lib/udev/rules.d
MODLOADDIR ?= /usr/lib/modules-load.d
else
UDEVDIR    ?= /etc/udev/rules.d
MODLOADDIR ?= /etc/modules-load.d
endif

RULES = aerox/udev/70-aerox.rules arctis/udev/70-arctis.rules devices/udev/70-steelmc-devices.rules \
        apex-analog/udev/70-apex-analog.rules apex-oled/udev/99-steelseries-apex-oled.rules
UNITS = apex-analog/apex-analog.service apex-oled/apex-oledd.service
# Tools in Rust, built into $(TARGETDIR)/release and installed into $(BINDIR)
CARGO     ?= cargo
TARGETDIR ?= $(or $(CARGO_TARGET_DIR),target)
RUST_TOOLS = steelmc arctis apex-analog aerox steelmc-devices apex-oled steelmc-update steelmc-tray steelmc-audio
# the programs they build (apex-oled builds two)
RUST_BINS = steelmc arctis apex-analog aerox steelmc-devices apex-oled apex-oledd steelmc-update steelmc-tray steelmc-audio
# command name -> file under $(LIBDIR)
COMMANDS = apex-oledd-supervise:apex-oled/apex-oledd-supervise

.PHONY: all build install uninstall test

all: build

build:
	$(CARGO) build --release --locked --target-dir "$(TARGETDIR)" $(addprefix -p ,$(RUST_TOOLS))

install:
	@for tool in $(RUST_BINS); do [ -x "$(TARGETDIR)/release/$$tool" ] || { echo "Run make first: $(TARGETDIR)/release/$$tool isn't built."; exit 1; }; done
	install -d "$(DESTDIR)$(LIBDIR)/apex-oled"
	install -m 0755 apex-oled/apex-oledd-supervise "$(DESTDIR)$(LIBDIR)/apex-oled/"
	install -m 0644 apex-oled/config.example.toml apex-oled/apex-oledd.desktop "$(DESTDIR)$(LIBDIR)/apex-oled/"
	install -d "$(DESTDIR)$(BINDIR)"
	for pair in $(COMMANDS); do ln -sfn "$(LIBDIR)/$${pair#*:}" "$(DESTDIR)$(BINDIR)/$${pair%%:*}"; done
	for tool in $(RUST_BINS); do install -m 0755 "$(TARGETDIR)/release/$$tool" "$(DESTDIR)$(BINDIR)/$$tool"; done
	install -d "$(DESTDIR)$(UDEVDIR)" "$(DESTDIR)$(MODLOADDIR)" "$(DESTDIR)$(APPDIR)" "$(DESTDIR)$(DOCDIR)" "$(DESTDIR)$(LICDIR)"
	install -d "$(DESTDIR)$(USERUNITDIR)"
	for unit in $(UNITS); do sed "s|^ExecStart=/usr/bin/|ExecStart=$(BINDIR)/|" $$unit > "$(DESTDIR)$(USERUNITDIR)/$${unit##*/}"; done
	install -m 0644 $(RULES) "$(DESTDIR)$(UDEVDIR)/"
	echo uinput > "$(DESTDIR)$(MODLOADDIR)/steelmc.conf"
	sed "s|^Exec=.*|Exec=$(BINDIR)/steelmc|" gui/net.local.steelmc.desktop > "$(DESTDIR)$(APPDIR)/net.local.steelmc.desktop"
	install -m 0644 README.md CHANGELOG.md "$(DESTDIR)$(DOCDIR)/" 2>/dev/null || install -m 0644 README.md "$(DESTDIR)$(DOCDIR)/"
	install -m 0644 LICENSE "$(DESTDIR)$(LICDIR)/"
	@if [ -z "$(DESTDIR)" ]; then \
	    udevadm control --reload-rules 2>/dev/null; \
	    udevadm trigger --subsystem-match=hidraw --subsystem-match=input --subsystem-match=misc 2>/dev/null; \
	    modprobe uinput 2>/dev/null; \
	    echo "Installed. Replug your SteelSeries devices if they don't open straight away."; \
	fi; true

uninstall:
	for pair in $(COMMANDS) $(RUST_BINS); do rm -f "$(DESTDIR)$(BINDIR)/$${pair%%:*}"; done
	rm -rf "$(DESTDIR)$(LIBDIR)" "$(DESTDIR)$(DOCDIR)" "$(DESTDIR)$(LICDIR)"
	for rule in $(RULES); do rm -f "$(DESTDIR)$(UDEVDIR)/$${rule##*/}"; done
	rm -f "$(DESTDIR)$(MODLOADDIR)/steelmc.conf" "$(DESTDIR)$(APPDIR)/net.local.steelmc.desktop"
	for unit in $(UNITS); do rm -f "$(DESTDIR)$(USERUNITDIR)/$${unit##*/}"; done

test:
	$(CARGO) test --workspace --locked
