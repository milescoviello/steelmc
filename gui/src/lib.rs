//! Each page talks to its device off the GUI thread, because a sleeping device takes seconds to fail.

pub mod ask;
pub mod font;
pub mod headset;
pub mod keyboard;
pub mod layout;
pub mod legend;
pub mod lettering;
pub mod mouse;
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
use other::{DevicesPage, GearDevices};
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
    pub gear: Box<dyn GearDevices>,
    pub remembered: Box<dyn Fn(&str) -> steelmc_common::Json>,
    pub updates: Box<dyn update::Updates>,
    pub tray: Box<dyn tray::BatteryTray>,
    pub desktop: Desktop,
}

impl Devices {
    pub fn real() -> Devices {
        Devices {
            mouse: Box::new(mouse::device::Aerox9),
            keyboard: Box::new(keyboard::device::Analog::find()),
            screen: Box::new(keyboard::screen::Oledd::new()),
            headset: Box::new(headset::device::Arctis9),
            sound: Box::new(sound::device::Pipewire::here()),
            gear: Box::new(other::device::Steelmc::new()),
            remembered: Box::new(other::device::last_set),
            updates: Box::new(update::Releases),
            tray: Box::new(tray::SteelmcTray),
            desktop: Box::new(steelmc_keymap::Keymap::of_desktop),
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
    pub update_bar: UpdateBar,
    pub tray: TraySwitch,
    pub lettering: Lettering,
    pub tab: Tab,
}

impl App {
    pub fn new(ctx: &Context, devices: Devices) -> App {
        theme::apply(ctx);
        let wake = || {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let mut mouse = MousePage::new(Runner::thread(devices.mouse, wake()), ask::Confirm::Ask);
        let stream = devices.keyboard.stream_command();
        let (keys, screen) = (Runner::thread(devices.keyboard, wake()), Runner::thread(devices.screen, wake()));
        let stream_wake: keyboard::stream::Wake = {
            let ctx = ctx.clone();
            std::sync::Arc::new(move || ctx.request_repaint())
        };
        let mut keyboard = KeyboardPage::new(keys, screen, ask::Confirm::Ask, stream, stream_wake);
        let mut headset = HeadsetPage::new(Runner::thread(devices.headset, wake()), ask::Confirm::Ask);
        let sound = SoundPage::new(Runner::thread(devices.sound, wake()));
        let runner = Runner::thread(devices.gear, wake());
        let mut other = DevicesPage::new(runner, ask::Confirm::Ask, Box::new(open_url), devices.remembered);
        mouse.refresh();
        keyboard.refresh();
        headset.refresh();
        other.refresh();
        let launch: update::Launch = Box::new(update::launch_steelmc_update);
        let mut update_bar = UpdateBar::new(Runner::thread(devices.updates, wake()), Box::new(update::dismiss), launch);
        update_bar.look();
        let mut tray = TraySwitch::new(Runner::thread(devices.tray, wake()));
        tray.look();
        let mut lettering = Lettering::new(Runner::thread(devices.desktop, wake()));
        lettering.look();
        let keyboard_drawn = keyboard::view::Drawn::default();
        App { mouse, keyboard, keyboard_drawn, headset, sound, other, update_bar, tray, lettering, tab: Tab::Mouse }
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
        }
        if let Some(legend) = self.lettering.changed(ctx) {
            self.mouse.relabel(&legend);
            self.keyboard.relabel(&legend);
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
                Tab::Mouse => self.mouse.show(ui),
                Tab::Keyboard => self.keyboard.show(ui, &mut self.keyboard_drawn),
                Tab::Headset => self.headset.show(ui),
                Tab::Sound => self.sound.show(ui),
                Tab::Other => self.other.show(ui),
            });
        });
        self.keyboard.show_controller(ctx);
        self.keyboard.show_apps(ctx);
        self.other.pump();
        self.tray.pump();
        if self.update_bar.tick_still_updating() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let next = [
            self.mouse.tick(self.tab == Tab::Mouse),
            self.keyboard.tick(self.tab == Tab::Keyboard),
            self.headset.tick(self.tab == Tab::Headset),
            self.sound.tick(self.tab == Tab::Sound),
        ];
        if let Some(at) = next.into_iter().flatten().min() {
            ctx.request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
        }
    }
}
