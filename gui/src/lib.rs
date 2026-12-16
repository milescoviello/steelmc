//! The steelmc app: one window for the SteelSeries devices steelmc supports, with no vendor software. Each page
//! talks to its device off the GUI thread, because a sleeping device takes seconds to fail.

pub mod ask;
pub mod font;
pub mod headset;
pub mod keyboard;
pub mod layout;
pub mod mouse;
pub mod other;
pub mod pick;
pub mod runner;
pub mod text;
pub mod theme;
pub mod update;
pub mod widgets;

use eframe::egui::{self, Align2, CentralPanel, Context, Frame, Rect, Sense, pos2, vec2};
use headset::{HeadsetDevice, HeadsetPage};
use keyboard::KeyboardPage;
use keyboard::device::KeyboardDevice;
use keyboard::screen::Screen;
use mouse::{MouseDevice, MousePage};
use other::{DevicesPage, GearDevices};
use runner::Runner;
use theme::{ACCENT, CHASSIS, EDGE, MUTED, TEXT, bold_font};
use update::UpdateBar;
use widgets::paint::{fill, text_width};

const TAB_HEIGHT: f32 = 38.0;

/// The devices the window talks to. The real ones, or stand-ins for tests and screenshots.
pub struct Devices {
    pub mouse: Box<dyn MouseDevice>,
    pub keyboard: Box<dyn KeyboardDevice>,
    /// The keyboard's screen, through apex-oledd.
    pub screen: Box<dyn Screen>,
    pub headset: Box<dyn HeadsetDevice>,
    pub gear: Box<dyn GearDevices>,
    /// What was last set on a product through the Other devices page.
    pub remembered: Box<dyn Fn(&str) -> steelmc_common::Json>,
    /// Where the update notice learns of new releases.
    pub updates: Box<dyn update::Updates>,
}

impl Devices {
    pub fn real() -> Devices {
        Devices {
            mouse: Box::new(mouse::device::Aerox9),
            keyboard: Box::new(keyboard::device::Analog::find()),
            screen: Box::new(keyboard::screen::Oledd::new()),
            headset: Box::new(headset::device::Arctis9),
            gear: Box::new(other::device::Steelmc::new()),
            remembered: Box::new(other::device::last_set),
            updates: Box::new(update::Releases),
        }
    }
}

/// Opens a link in the desktop's browser; false when it can't be started.
fn open_url(url: &str) -> bool {
    match std::process::Command::new("xdg-open").arg(url).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

/// The pages, in the order of their tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Mouse,
    Keyboard,
    Headset,
    Other,
}

const TABS: [(Tab, &str); 4] =
    [(Tab::Mouse, "Mouse"), (Tab::Keyboard, "Keyboard"), (Tab::Headset, "Headset"), (Tab::Other, "Other devices")];

pub struct App {
    pub mouse: MousePage,
    pub keyboard: KeyboardPage,
    keyboard_drawn: keyboard::view::Drawn,
    pub headset: HeadsetPage,
    pub other: DevicesPage,
    pub update_bar: UpdateBar,
    pub tab: Tab,
}

impl App {
    /// The window's pages, each with a thread for its device, starting to load straight away.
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
        let runner = Runner::thread(devices.gear, wake());
        let mut other = DevicesPage::new(runner, ask::Confirm::Ask, Box::new(open_url), devices.remembered);
        mouse.refresh();
        keyboard.refresh();
        headset.refresh();
        other.refresh();
        let launch: update::Launch = Box::new(update::launch_steelmc_update);
        let mut update_bar = UpdateBar::new(Runner::thread(devices.updates, wake()), Box::new(update::dismiss), launch);
        update_bar.look();
        let keyboard_drawn = keyboard::view::Drawn::default();
        App { mouse, keyboard, keyboard_drawn, headset, other, update_bar, tab: Tab::Mouse }
    }

    /// The tab bar, `top` points down (under the update notice, when it's showing).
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
        ui.allocate_rect(bar, Sense::hover());
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        CentralPanel::default().frame(Frame::new().fill(CHASSIS)).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let top = self.update_bar.show(ui);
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
                Tab::Other => self.other.show(ui),
            });
        });
        self.keyboard.show_controller(ctx);
        self.other.pump();
        if self.update_bar.tick() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let next = [
            self.mouse.tick(self.tab == Tab::Mouse),
            self.keyboard.tick(self.tab == Tab::Keyboard),
            self.headset.tick(self.tab == Tab::Headset),
        ];
        if let Some(at) = next.into_iter().flatten().min() {
            ctx.request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
        }
    }
}
