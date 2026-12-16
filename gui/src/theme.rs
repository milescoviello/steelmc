//! The look: a dark machined chassis, recessed wells and keycap buttons, the same on every desktop. Text uses the
//! desktop's own sans-serif font, found the way the rest of the desktop finds it (fontconfig).

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle};
use std::sync::{Arc, OnceLock};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const CHASSIS: Color32 = rgb(0x0026_282b);
pub const WELL: Color32 = rgb(0x001b_1d1f);
pub const CAP: Color32 = rgb(0x0034_373b);
pub const CAP_HOVER: Color32 = rgb(0x003e_4146);
pub const CAP_LIP: Color32 = rgb(0x001f_2123);
pub const EDGE: Color32 = rgb(0x000f_1011);
pub const LIGHT: Color32 = rgb(0x004d_5156);
pub const TEXT: Color32 = rgb(0x00ec_eef0);
pub const MUTED: Color32 = rgb(0x00a6_abb1);
pub const ACCENT: Color32 = rgb(0x0054_80ff);
/// A key on its way down, before it fires.
pub const ACCENT_DIM: Color32 = rgb(0x0037_509f);
pub const WARN: Color32 = rgb(0x00e3_a53a);
pub const BAD: Color32 = rgb(0x00f4_806b);
pub const PRIMARY: Color32 = rgb(0x002f_53c9);
pub const PRIMARY_HOVER: Color32 = rgb(0x003a_60dc);
pub const OFF: Color32 = rgb(0x002a_2c2f);
pub const OFF_TEXT: Color32 = rgb(0x0071_767c);
pub const WELL_SIDE: Color32 = rgb(0x003a_3d41);
pub const INERT: Color32 = rgb(0x0022_2427);
pub const INERT_TEXT: Color32 = rgb(0x006f_7379);

/// Titles are 11 pt whatever the desktop's size, as the Qt app's style sheet set them.
pub const TITLE: f32 = 11.0 * PX_PER_PT;
const PX_PER_PT: f32 = 96.0 / 72.0;
static BODY_PT: OnceLock<f32> = OnceLock::new();

fn body_pt() -> f32 {
    *BODY_PT.get().unwrap_or(&10.0)
}

/// The desktop's text size, and a point and a point and a half smaller for keycaps.
pub fn body_size() -> f32 {
    body_pt() * PX_PER_PT
}

pub fn small_size() -> f32 {
    (body_pt() - 1.0) * PX_PER_PT
}

pub fn tiny_size() -> f32 {
    (body_pt() - 1.5) * PX_PER_PT
}

pub fn title_font() -> FontId {
    FontId::new(TITLE, FontFamily::Name("bold".into()))
}

pub fn bold_font() -> FontId {
    FontId::new(body_size(), FontFamily::Name("bold".into()))
}

pub fn body_font() -> FontId {
    FontId::proportional(body_size())
}

/// Fonts, text sizes and colours for the whole app.
pub fn apply(ctx: &egui::Context) {
    let (family, points) = crate::font::desktop_font();
    BODY_PT.get_or_init(|| points);
    ctx.set_fonts(fonts(&family));
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, style);
}

fn style(style: &mut egui::Style) {
    style.text_styles = [
        (TextStyle::Body, body_font()),
        (TextStyle::Button, body_font()),
        (TextStyle::Small, FontId::proportional(small_size())),
        (TextStyle::Heading, title_font()),
        (TextStyle::Monospace, FontId::monospace(body_size())),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 4.0);
    // Rows are as tall as what's in them, as in Qt's layouts.
    style.spacing.interact_size.y = 18.0;
    let v = &mut style.visuals;
    v.override_text_color = None;
    // Disabled controls draw their own disabled colours instead of fading.
    v.disabled_alpha = 1.0;
    v.panel_fill = CHASSIS;
    v.window_fill = WELL;
    v.extreme_bg_color = EDGE;
    v.faint_bg_color = CAP;
    v.window_stroke = egui::Stroke::new(1.0_f32, LIGHT);
    v.window_corner_radius = egui::CornerRadius::ZERO;
    v.menu_corner_radius = egui::CornerRadius::ZERO;
    v.popup_shadow = egui::Shadow::NONE;
    v.window_shadow = egui::Shadow::NONE;
    v.selection.bg_fill = PRIMARY;
    v.selection.stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = ACCENT;
    v.text_cursor.stroke = egui::Stroke::new(1.0_f32, TEXT);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = egui::CornerRadius::ZERO;
        w.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);
        w.bg_stroke = egui::Stroke::new(1.0_f32, EDGE);
        w.bg_fill = CAP;
        w.weak_bg_fill = CAP;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_fill = CHASSIS;
    v.widgets.hovered.bg_fill = CAP_HOVER;
    v.widgets.hovered.weak_bg_fill = CAP_HOVER;
    v.widgets.active.bg_fill = CAP_LIP;
    v.widgets.active.weak_bg_fill = CAP_LIP;
    v.widgets.open = v.widgets.active;
}

/// The characters the app shows beyond the usual letters: arrows and the ellipsis, as hex for fontconfig.
const SYMBOLS: &str = "2026 2190 2191 2192 2193";

/// The desktop's font, regular and semibold, ahead of egui's own fonts (which still cover any glyph they lack).
fn fonts(desktop: &str) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut family = |name: &str, pattern: &str| {
        let mut list = fallback.clone();
        match crate::font::file(pattern) {
            Ok(bytes) => {
                fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
                list.insert(0, name.to_owned());
            }
            Err(why) => eprintln!("steelmc: {why}; using the built-in font"),
        }
        list
    };
    let mut regular = family("sans", desktop);
    let mut bold = family("sans-bold", &format!("{desktop}:weight=demibold"));
    // what the desktop's font lacks (arrows, say) comes from the font fontconfig offers for it, as Qt takes it
    match crate::font::file(&format!("{desktop}:charset={SYMBOLS}")) {
        Ok(bytes) => {
            fonts.font_data.insert("symbols".to_owned(), Arc::new(FontData::from_owned(bytes)));
            regular.insert(1, "symbols".to_owned());
            bold.insert(1, "symbols".to_owned());
        }
        Err(why) => eprintln!("steelmc: {why}; arrows may not show"),
    }
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    fonts
}
