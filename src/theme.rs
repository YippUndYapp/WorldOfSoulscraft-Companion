//! Farben, Schriften und die eigenen Bedienelemente: Windows-11-Look mit den Farben aus Logo und Banner.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Response, RichText, Role, Sense,
    Stroke, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo, vec2,
};

use crate::texts::Texts;

pub const GOLD: Color32 = Color32::from_rgb(0xd9, 0xa4, 0x41);
const GOLD_HOVER: Color32 = Color32::from_rgb(0xf0, 0xc0, 0x60);
pub const INK: Color32 = Color32::from_rgb(0x1b, 0x14, 0x08);
pub const HEAD: Color32 = Color32::from_rgb(0x0d, 0x0b, 0x08);
pub const VERSION: Color32 = Color32::from_rgb(0x8a, 0x7a, 0x5a);
pub const OK: Color32 = Color32::from_rgb(0x4c, 0xaf, 0x50);
pub const ERROR: Color32 = Color32::from_rgb(0xe0, 0x55, 0x45);

pub const SMALL: f32 = 12.0;
pub const BODY: f32 = 14.0;

/// Nebentext, auf beiden Hintergründen über 4,5 : 1
pub fn muted(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_gray(0x9a) } else { Color32::from_gray(0x5c) }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Datei und Nummer der Schrift darin, für Text und Überschriften.
fn font_files(family: &str) -> [(&'static str, u32); 2] {
    match family {
        "Malgun Gothic" => [("malgun.ttf", 0), ("malgunbd.ttf", 0)],
        "Microsoft YaHei UI" => [("msyh.ttc", 1), ("msyhbd.ttc", 1)],
        "Microsoft JhengHei UI" => [("msjh.ttc", 1), ("msjhbd.ttc", 1)],
        _ => [("segoeui.ttf", 0), ("seguisb.ttf", 0)],
    }
}

/// Fehlt eine Schrift in Windows, bleibt die eingebaute; einzelne fremde Zeichen holt egui selbst aus Windows.
fn fonts(texts: Texts) -> FontDefinitions {
    let folder = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
    let folder = Path::new(&folder).join("Fonts");
    let mut fonts = FontDefinitions::default();
    let bold = FontFamily::Name("bold".into());
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(bold.clone(), fallback);
    let [text, heading] = font_files(texts.nth("font", 0));
    for (family, (file, index)) in
        [(FontFamily::Proportional, text), (bold, heading), (FontFamily::Monospace, ("consola.ttf", 0))]
    {
        if let Ok(data) = std::fs::read(folder.join(file)) {
            let data = FontData { index, ..FontData::from_owned(data) };
            fonts.font_data.insert(file.into(), Arc::new(data));
            fonts.families.entry(family).or_default().insert(0, file.into());
        }
    }
    fonts
}

fn style(style: &mut egui::Style, dark: bool) {
    let gray = Color32::from_gray;
    let (paper, face, hover, pressed, line, text) = if dark {
        (gray(0x1c), gray(0x2a), gray(0x32), gray(0x24), gray(0x3a), gray(0xfa))
    } else {
        (gray(0xfa), gray(0xff), gray(0xf3), gray(0xea), gray(0xcf), gray(0x1c))
    };
    let mut visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    visuals.panel_fill = paper;
    visuals.window_fill = paper;
    visuals.extreme_bg_color = if dark { gray(0x26) } else { gray(0xff) };
    visuals.window_stroke = Stroke::new(1.0, line);
    visuals.selection.bg_fill = GOLD;
    visuals.selection.stroke = Stroke::new(1.0, INK);
    let widgets = &mut visuals.widgets;
    for (state, fill) in [
        (&mut widgets.noninteractive, paper),
        (&mut widgets.inactive, face),
        (&mut widgets.hovered, hover),
        (&mut widgets.active, pressed),
        (&mut widgets.open, hover),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, line);
        state.fg_stroke = Stroke::new(1.0, text);
        state.corner_radius = CornerRadius::same(4);
        state.expansion = 0.0;
    }
    style.visuals = visuals;
    style.spacing.item_spacing = vec2(8.0, 0.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size.y = 32.0;
    style.text_styles.insert(TextStyle::Body, FontId::proportional(BODY));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(BODY));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(SMALL));
    style.interaction.selectable_labels = false;
}

pub fn setup(ctx: &egui::Context, texts: Texts) {
    ctx.set_fonts(fonts(texts));
    ctx.style_mut_of(egui::Theme::Dark, |s| style(s, true));
    ctx.style_mut_of(egui::Theme::Light, |s| style(s, false));
}

/// Rahmen um das mit der Tastatur angewählte Element; rollt es ins Bild, wenn die Auswahl dorthin springt.
pub fn focus_ring(ui: &Ui, response: &Response, radius: u8) {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if response.has_focus() {
        let color = ui.visuals().strong_text_color();
        ui.painter().rect_stroke(response.rect.expand(1.0), CornerRadius::same(radius + 1), Stroke::new(2.0, color), StrokeKind::Outside);
    }
}

pub fn button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let response = ui.add_enabled(enabled, egui::Button::new(text));
    focus_ring(ui, &response, 4);
    response
}

/// Hauptknopf in Logo-Gold.
pub fn gold_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), bold(BODY), INK);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(32.0, 13.0), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    let fill = if response.hovered() && enabled { GOLD_HOVER } else { GOLD };
    let fill = if enabled { fill } else { fill.gamma_multiply(0.55) };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    ui.painter().galley(Align2::CENTER_CENTER.align_size_within_rect(galley.size(), rect).min, galley, INK);
    focus_ring(ui, &response, 4);
    if enabled { response.on_hover_cursor(CursorIcon::PointingHand) } else { response }
}

/// Ruhiger Textlink, mit Maus und Tastatur bedienbar.
pub fn link(ui: &mut Ui, text: RichText, color: Color32) -> Response {
    let response = ui
        .scope(|ui| {
            ui.visuals_mut().hyperlink_color = color;
            ui.add(egui::Link::new(text.size(SMALL)))
        })
        .inner;
    focus_ring(ui, &response, 2);
    response
}

/// Schalter mit Beschriftung. true, wenn er gerade umgelegt wurde.
pub fn switch(ui: &mut Ui, text: &str, on: bool) -> bool {
    let track = Vec2::new(40.0, 20.0);
    let width = ui.available_width() - track.x - 10.0;
    let color = ui.visuals().text_color();
    let galley = ui.painter().layout(text.into(), FontId::proportional(BODY), color, width);
    let size = vec2(track.x + 10.0 + galley.size().x, galley.size().y.max(track.y) + 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, text));
    let bar = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - track.y / 2.0), track);
    let round = CornerRadius::same(10);
    let (knob, edge) = if on { (INK, GOLD) } else { (color, muted(ui)) };
    ui.painter().rect(bar, round, if on { GOLD } else { Color32::TRANSPARENT }, Stroke::new(1.0, edge), StrokeKind::Inside);
    let x = if on { bar.right() - 10.0 } else { bar.left() + 10.0 };
    ui.painter().circle_filled(egui::pos2(x, bar.center().y), if response.hovered() { 7.0 } else { 6.0 }, knob);
    ui.painter().galley(egui::pos2(bar.right() + 10.0, rect.center().y - galley.size().y / 2.0), galley, color);
    focus_ring(ui, &response, 4);
    response.clicked()
}
