# cargo already strips the programs
%global debug_package %{nil}

Name:           steelmc
Version:        0.1.3
Release:        1%{?dist}
Summary:        Configure SteelSeries mice, keyboards, headsets and more

License:        MIT
URL:            https://github.com/milescoviello/steelmc
Source0:        %{url}/archive/refs/tags/v%{version}.tar.gz#/%{name}-%{version}.tar.gz
ExclusiveArch:  x86_64 aarch64

BuildRequires:  cargo >= 1.85
BuildRequires:  gcc
BuildRequires:  make
BuildRequires:  systemd-rpm-macros
%if 0%{?suse_version}
# openSUSE refuses a package whose folders belong to none it was built with
BuildRequires:  systemd
BuildRequires:  udev
%endif

# Loaded while it runs, so rpm can't find them in the programs. Fedora's names or openSUSE's; the window's by file, which
# is the same on both.
Requires:       (turbojpeg or libturbojpeg0)
Requires:       (freetype or libfreetype6)
Requires:       (libraqm or libraqm0)
Requires:       /usr/bin/fc-match
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)
Requires:       libEGL.so.1()(64bit)
Requires:       libGL.so.1()(64bit)
Requires:       libwayland-client.so.0()(64bit)
Requires:       libwayland-cursor.so.0()(64bit)
Requires:       libwayland-egl.so.1()(64bit)
Requires:       libX11.so.6()(64bit)
Requires:       libX11-xcb.so.1()(64bit)
Requires:       libxcb.so.1()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Recommends:     libnotify
%if 0%{?suse_version}
Recommends:     pipewire-tools
%else
Recommends:     pipewire-utils
%endif

%description
One app and a set of command line tools for SteelSeries gear on Linux: key
actuation, rapid trigger, bindings and lighting for Apex keyboards and their
screens, DPI and buttons for mice, and sidetone, EQ and ChatMix for headsets.
Not affiliated with SteelSeries.

%prep
%autosetup

%build
make TARGETDIR=target

%check
cargo test --workspace --locked --quiet --target-dir target

%install
make DESTDIR=%{buildroot} PREFIX=%{_prefix} UDEVDIR=%{_udevrulesdir} MODLOADDIR=%{_modulesloaddir} \
    DOCDIR=%{_docdir}/%{name} LICDIR=%{_licensedir}/%{name} TARGETDIR=target install

%post
udevadm control --reload-rules 2>/dev/null || :
udevadm trigger --subsystem-match=hidraw --subsystem-match=input --subsystem-match=misc 2>/dev/null || :
modprobe uinput 2>/dev/null || :

%postun
udevadm control --reload-rules 2>/dev/null || :

%files
%license %{_licensedir}/%{name}/LICENSE
%doc %{_docdir}/%{name}/
%{_bindir}/aerox
%{_bindir}/apex-analog
%{_bindir}/apex-oled
%{_bindir}/apex-oledd
%{_bindir}/apex-oledd-supervise
%{_bindir}/arctis
%{_bindir}/steelmc
%{_bindir}/steelmc-audio
%{_bindir}/steelmc-devices
%{_bindir}/steelmc-tray
%{_bindir}/steelmc-update
%{_prefix}/lib/%{name}/
%{_datadir}/applications/net.local.steelmc.desktop
%{_modulesloaddir}/steelmc.conf
%{_udevrulesdir}/70-aerox.rules
%{_udevrulesdir}/70-apex-analog.rules
%{_udevrulesdir}/70-arctis.rules
%{_udevrulesdir}/70-steelmc-devices.rules
%{_udevrulesdir}/99-steelseries-apex-oled.rules
%{_userunitdir}/apex-analog.service
%{_userunitdir}/apex-oledd.service
