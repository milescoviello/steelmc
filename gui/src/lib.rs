//! Each page talks to its device off the GUI thread, because a sleeping device takes seconds to fail.

pub mod ask;
pub mod font;
pub mod headset;
pub mod keyboard;
pub mod layout;
pub mod legend;
pub mod lettering;
pub mod mouse;
pub mod mouse_setups;
pub mod other;
pub mod pick;
pub mod runner;
pub mod sound;
pub mod text;
pub mod theme;
pub mod tray;
pub mod update;
pub mod widgets;

use eframe::egui::{self, Align2, CentralPanel, Context, Frame, Rect, Sense, pos2, vec2};
use headset::{HeadsetDevice, HeadsetPage};
use keyboard::KeyboardPage;
use keyboard::device::KeyboardDevice;
use keyboard::screen::Screen;
use lettering::{Desktop, Lettering};
use mouse::{MouseDevice, MousePage};
use mouse_setups::{MouseSetups, Setups};
use other::tab::{GearTab, Picks, Shows};
use other::{DevicesPage, GearDevices, Remembered};
use runner::Runner;
use sound::{SoundDevice, SoundPage};
use theme::{ACCENT, CHASSIS, EDGE, MUTED, TEXT, bold_font};
use tray::TraySwitch;
use update::UpdateBar;
use widgets::paint::{fill, text_width};

/// The name of its desktop entry too, which is how a desktop finds its icon.
pub const APP_ID: &str = "net.local.steelmc";
const TAB_HEIGHT: f32 = 38.0;

pub struct Devices {
    pub mouse: Box<dyn MouseDevice>,
    pub keyboard: Box<dyn KeyboardDevice>,
    pub screen: Box<dyn Screen>,
    pub headset: Box<dyn HeadsetDevice>,
    pub sound: Box<dyn SoundDevice>,
    pub gear: Box<dyn Fn() -> Box<dyn GearDevices>>,
    pub picks: Picks,
    pub remembered: Remembered,
    pub updates: Box<dyn update::Updates>,
    pub tray: Box<dyn tray::BatteryTray>,
    pub desktop: Desktop,
    pub mouse_setups: Box<dyn Setups>,
}

impl Devices {
    pub fn real() -> Devices {
        Devices {
            mouse: Box::new(mouse::device::Aerox9),
            keyboard: Box::new(keyboard::device::Analog::find()),
            screen: Box::new(keyboard::screen::Oledd::new()),
            headset: Box::new(headset::device::Arctis9),
            sound: Box::new(sound::device::Pipewire::here()),
            gear: Box::new(|| Box::new(other::device::Steelmc::new())),
            picks: Picks::here(),
            remembered: std::rc::Rc::new(other::device::last_set),
            updates: Box::new(update::Releases),
            tray: Box::new(tray::SteelmcTray),
            desktop: Box::new(steelmc_keymap::Keymap::of_desktop),
            mouse_setups: Box::new(mouse_setups::device::Here::new()),
        }
    }
}

/// Beside this program first, where every install puts both: one started from a menu may not have that folder on PATH.
fn installed(program: &str) -> std::ffi::OsString {
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|folder| folder.join(program)));
    beside.filter(|p| p.is_file()).map_or_else(|| program.into(), std::path::PathBuf::into_os_string)
}

fn open_url(url: &str) -> bool {
    match std::process::Command::new("xdg-open").arg(url).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Mouse,
    Keyboard,
    Headset,
    Sound,
    Other,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Mouse, "Mouse"),
    (Tab::Keyboard, "Keyboard"),
    (Tab::Headset, "Headset"),
    (Tab::Sound, "Sound"),
    (Tab::Other, "Other devices"),
];

pub struct App {
    pub mouse: MousePage,
    pub keyboard: KeyboardPage,
    keyboard_drawn: keyboard::view::Drawn,
    pub headset: HeadsetPage,
    pub sound: SoundPage,
    pub other: DevicesPage,
    pub mouse_tab: GearTab,
    pub keyboard_tab: GearTab,
    pub headset_tab: GearTab,
    pub update_bar: UpdateBar,
    pub tray: TraySwitch,
    pub lettering: Lettering,
    pub mouse_setups: MouseSetups,
    pub tab: Tab,
}

impl App {
    pub fn new(ctx: &Context, devices: Devices) -> App {
        theme::apply(ctx);
        let wake = || {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let mouse = MousePage::new(Runner::thread(devices.mouse, wake()), ask::Confirm::Ask);
        let stream = devices.keyboard.stream_command();
        let (keys, screen) = (Runner::thread(devices.keyboard, wake()), Runner::thread(devices.screen, wake()));
        let stream_wake: keyboard::stream::Wake = {
            let ctx = ctx.clone();
            std::sync::Arc::new(move || ctx.request_repaint())
        };
        let keyboard = KeyboardPage::new(keys, screen, ask::Confirm::Ask, stream, stream_wake);
        let headset = HeadsetPage::new(Runner::thread(devices.headset, wake()), ask::Confirm::Ask);
        let sound = SoundPage::new(Runner::thread(devices.sound, wake()));
        let gear = || {
            let runner = Runner::thread((devices.gear)(), wake());
            DevicesPage::new(runner, ask::Confirm::Ask, Box::new(open_url), devices.remembered.clone())
        };
        let mut other = gear();
        other.refresh();
        let [mouse_tab, keyboard_tab, headset_tab] = ["mouse", "keyboard", "headset"].map(|kind| {
            let mut tab = GearTab::new(kind, gear(), devices.picks.clone());
            tab.look();
            tab
        });
        let launch: update::Launch = Box::new(update::launch_steelmc_update);
        let mut update_bar = UpdateBar::new(Runner::thread(devices.updates, wake()), Box::new(update::dismiss), launch);
        update_bar.look();
        let mut tray = TraySwitch::new(Runner::thread(devices.tray, wake()));
        tray.look();
        let mut lettering = Lettering::new(Runner::thread(devices.desktop, wake()));
        lettering.look();
        let keyboard_drawn = keyboard::view::Drawn::default();
        App {
            mouse,
            keyboard,
            keyboard_drawn,
            headset,
            sound,
            other,
            mouse_tab,
            keyboard_tab,
            headset_tab,
            update_bar,
            tray,
            lettering,
            mouse_setups: MouseSetups::new(Runner::thread(devices.mouse_setups, wake())),
            tab: Tab::Mouse,
        }
    }

    fn show_mouse_setups(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.mouse.setups_asked) || std::mem::take(&mut self.mouse_tab.setups_asked) {
            let (id, name) = self.mouse_tab.device();
            self.mouse_setups.open(&id, &name);
        }
        self.mouse_setups.show(ctx);
        if self.mouse_setups.mouse_changed() {
            match self.mouse_tab.shows() {
                Shows::ItsOwnPage => self.mouse.refresh(),
                Shows::TheSettings => self.mouse_tab.show_again(),
            }
        }
    }

    pub fn pump_tabs(&mut self) {
        if self.mouse_tab.changed() == Some(Shows::ItsOwnPage) {
            self.mouse.refresh();
        }
        if self.keyboard_tab.changed() == Some(Shows::ItsOwnPage) {
            self.keyboard.refresh();
        }
        if self.headset_tab.changed() == Some(Shows::ItsOwnPage) {
            self.headset.refresh();
        }
    }

    fn tabs(&mut self, ui: &mut egui::Ui, top: f32) {
        let bar = Rect::from_min_size(ui.max_rect().min + vec2(0.0, top), vec2(ui.max_rect().width(), TAB_HEIGHT));
        fill(ui.painter(), bar, EDGE);
        let mut x = bar.left();
        for (tab, name) in TABS {
            let width = (text_width(ui, name, &bold_font()) + 52.0).ceil();
            let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, TAB_HEIGHT));
            let response = ui.interact(rect, ui.id().with(name), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, self.tab == tab, name));
            let picked = self.tab == tab;
            if picked {
                fill(ui.painter(), rect, CHASSIS);
                fill(ui.painter(), Rect::from_min_size(rect.min, vec2(width, 2.0)), ACCENT);
            }
            let color = if picked || response.hovered() { TEXT } else { MUTED };
            ui.painter().text(rect.center() + vec2(0.0, 1.0), Align2::CENTER_CENTER, name, bold_font(), color);
            if response.clicked() {
                self.tab = tab;
            }
            x += width;
        }
        self.tray.show(ui, Rect::from_min_max(pos2(x + 16.0, bar.top()), bar.max - vec2(14.0, 0.0)));
        ui.allocate_rect(bar, Sense::hover());
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.lettering.look();
            for tab in [&mut self.mouse_tab, &mut self.keyboard_tab, &mut self.headset_tab] {
                tab.look();
            }
        }
        self.pump_tabs();
        if let Some(legend) = self.lettering.changed(ctx) {
            self.mouse.relabel(&legend);
            self.keyboard.relabel(&legend);
            self.other.relabel(&legend);
            for tab in [&mut self.mouse_tab, &mut self.keyboard_tab, &mut self.headset_tab] {
                tab.gear.relabel(&legend);
            }
        }
        CentralPanel::default().frame(Frame::new().fill(CHASSIS)).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let top = self.update_bar.show_height(ui);
            self.tabs(ui, top);
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let page = Rect::from_min_max(
                pos2(ui.max_rect().left(), ui.max_rect().top() + top + TAB_HEIGHT),
                ui.max_rect().max,
            );
            layout::at(ui, page, |ui| match self.tab {
                Tab::Mouse if self.mouse_tab.shows() == Shows::TheSettings => self.mouse_tab.show(ui),
                Tab::Keyboard if self.keyboard_tab.shows() == Shows::TheSettings => self.keyboard_tab.show(ui),
                Tab::Headset if self.headset_tab.shows() == Shows::TheSettings => self.headset_tab.show(ui),
                Tab::Mouse => self.mouse.show(ui, &mut self.mouse_tab.pick),
                Tab::Keyboard => self.keyboard.show(ui, &mut self.keyboard_drawn, &mut self.keyboard_tab.pick),
                Tab::Headset => self.headset.show(ui, &mut self.headset_tab.pick),
                Tab::Sound => self.sound.show(ui),
                Tab::Other => self.other.show(ui),
            });
        });
        self.show_mouse_setups(ctx);
        self.keyboard.show_controller(ctx);
        self.keyboard.show_apps(ctx);
        self.other.pump();
        self.tray.pump();
        if self.update_bar.tick_still_updating() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let next = [
            self.mouse.tick(self.tab == Tab::Mouse && self.mouse_tab.shows() == Shows::ItsOwnPage),
            self.keyboard.tick(self.tab == Tab::Keyboard && self.keyboard_tab.shows() == Shows::ItsOwnPage),
            self.headset.tick(self.tab == Tab::Headset && self.headset_tab.shows() == Shows::ItsOwnPage),
            self.sound.tick(self.tab == Tab::Sound),
        ];
        if let Some(at) = next.into_iter().flatten().min() {
            ctx.request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
        }
    }
}
