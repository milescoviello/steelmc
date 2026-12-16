//! The steelmc app: one window for the SteelSeries devices steelmc supports, with no vendor software. Each page
//! talks to its device off the GUI thread, because a sleeping device takes seconds to fail.

pub mod ask;
pub mod font;
pub mod layout;
pub mod mouse;
pub mod pick;
pub mod runner;
pub mod text;
pub mod theme;
pub mod widgets;

use eframe::egui::{self, Align2, CentralPanel, Context, Frame, Rect, Sense, pos2, vec2};
use mouse::{MouseDevice, MousePage};
use runner::Runner;
use theme::{ACCENT, CHASSIS, EDGE, MUTED, TEXT, bold_font};
use widgets::paint::{fill, text_width};

const TAB_HEIGHT: f32 = 38.0;

/// The devices the window talks to. The real ones, or stand-ins for tests and screenshots.
pub struct Devices {
    pub mouse: Box<dyn MouseDevice>,
}

impl Devices {
    pub fn real() -> Devices {
        Devices { mouse: Box::new(mouse::device::Aerox9) }
    }
}

pub struct App {
    pub mouse: MousePage,
    pub tab: usize,
}

impl App {
    /// The window's pages, each with a thread for its device, starting to load straight away.
    pub fn new(ctx: &Context, devices: Devices) -> App {
        theme::apply(ctx);
        let wake = ctx.clone();
        let mut mouse =
            MousePage::new(Runner::thread(devices.mouse, move || wake.request_repaint()), ask::Confirm::Ask);
        mouse.refresh();
        App { mouse, tab: 0 }
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let bar = Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), TAB_HEIGHT));
        fill(ui.painter(), bar, EDGE);
        let mut x = bar.left();
        for (i, name) in ["Mouse"].iter().enumerate() {
            let width = (text_width(ui, name, &bold_font()) + 52.0).ceil();
            let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, TAB_HEIGHT));
            let response = ui.interact(rect, ui.id().with(("tab", i)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, self.tab == i, *name));
            let picked = self.tab == i;
            if picked {
                fill(ui.painter(), rect, CHASSIS);
                fill(ui.painter(), Rect::from_min_size(rect.min, vec2(width, 2.0)), ACCENT);
            }
            let color = if picked || response.hovered() { TEXT } else { MUTED };
            ui.painter().text(rect.center() + vec2(0.0, 1.0), Align2::CENTER_CENTER, *name, bold_font(), color);
            if response.clicked() {
                self.tab = i;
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
            self.tabs(ui);
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let page =
                Rect::from_min_max(pos2(ui.max_rect().left(), ui.max_rect().top() + TAB_HEIGHT), ui.max_rect().max);
            layout::at(ui, page, |ui| self.mouse.show(ui));
        });
        let next = self.mouse.tick(self.tab == 0);
        if let Some(at) = next {
            ctx.request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
        }
    }
}
