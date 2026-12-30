//! Das Fenster: Kopf mit Banner, Status und Anmeldung, Einstellungen, kleine Fenster darüber.

use std::sync::atomic::{AtomicBool, Ordering};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui::{
    self, Color32, FontId, Id, Key, Modal, Modifiers, RichText, ScrollArea, Sense, Stroke, SystemTheme, Theme, Ui, UiBuilder,
    ViewportCommand, vec2,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::app::{App, Dialog, PROVIDERS, RELEASES, State, THEMES, lock};
use crate::desktop;
use crate::texts::{LANGUAGES, Texts};
use crate::theme::{self, BODY, SMALL, bold, button, focus_ring, gold_button, link, muted, switch};
use crate::tray::{Tray, Waker};
use crate::update::{Phase, Release};

const WIDTH: f32 = 560.0;
const LINKS: [(&str, &str); 2] =
    [("Twitch", "https://www.twitch.tv/yippundyapp"), ("YouTube", "https://www.youtube.com/@YippUndYapp")];
/// Titelleiste und etwas Luft bis zur Taskleiste
const OUTSIDE: f32 = 48.0;

pub struct Window {
    app: Arc<Mutex<App>>,
    waker: Arc<Waker>,
    tray: Option<Rc<Tray>>,
    banner: Option<(f32, egui::TextureHandle)>,
    dark: Option<bool>,
    /// Titel in der Sprache, für die Schrift und Fenstertitel zuletzt gesetzt wurden
    title: &'static str,
    icon_scale: f32,
    /// Zahl der kleinen Fenster im letzten Bild: ändert sie sich, bekommt das oberste die Tastatur
    dialogs_seen: usize,
    choosing: Arc<AtomicBool>,
}

/// Zeigt das Fenster, bis es geschlossen wird.
pub fn run(app: &Arc<Mutex<App>>, waker: &Arc<Waker>, tray: &Rc<Tray>) -> eframe::Result {
    let title = lock(app).texts.get("title");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([WIDTH, 700.0])
            .with_resizable(false)
            .with_maximize_button(false)
            // Windows nimmt das Symbol der Exe, siehe set_window_icon
            .with_icon(egui::IconData::default()),
        centered: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Soulscraft",
        options,
        Box::new(|cc| Ok(Box::new(Window::new(cc, app.clone(), waker.clone(), Some(tray.clone()))))),
    );
    waker.set_window(None);
    result
}

impl Window {
    pub fn new(cc: &eframe::CreationContext, app: Arc<Mutex<App>>, waker: Arc<Waker>, tray: Option<Rc<Tray>>) -> Self {
        let texts = lock(&app).texts;
        theme::setup(&cc.egui_ctx, texts);
        waker.set_window(Some(cc.egui_ctx.clone()));
        Self {
            app,
            waker,
            tray,
            banner: None,
            dark: None,
            title: texts.get("title"),
            icon_scale: 0.0,
            dialogs_seen: 0,
            choosing: Arc::default(),
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context, dark: bool) {
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            ctx.set_theme(if dark { Theme::Dark } else { Theme::Light });
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(if dark { SystemTheme::Dark } else { SystemTheme::Light }));
        }
    }

    fn apply_language(&mut self, ctx: &egui::Context, texts: Texts) {
        let title = texts.get("title");
        if self.title != title {
            self.title = title;
            theme::setup(ctx, texts);
            ctx.send_viewport_cmd(ViewportCommand::Title(title.into()));
        }
    }

    fn apply_icon(&mut self, frame: &eframe::Frame, scale: f32) {
        if self.icon_scale != scale
            && let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::Win32(window) = handle.as_raw()
        {
            self.icon_scale = scale;
            desktop::set_window_icon(window.hwnd.get(), scale);
        }
    }

    /// Banner in genau der gezeichneten Größe, damit es bei jeder Windows-Skalierung scharf bleibt.
    fn banner(&mut self, ui: &mut Ui, app: &App) {
        let scale = ui.pixels_per_point();
        if self.banner.as_ref().is_none_or(|(s, _)| *s != scale) {
            let Ok(image) = image::load_from_memory(include_bytes!("../assets/banner.png")) else { return };
            let width = (WIDTH * scale).round() as u32;
            let height = (width as f32 * image.height() as f32 / image.width() as f32).round() as u32;
            let image = image.resize_exact(width, height, image::imageops::FilterType::Lanczos3).into_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &image);
            self.banner = Some((scale, ui.ctx().load_texture("banner", pixels, egui::TextureOptions::LINEAR)));
        }
        let Some((_, texture)) = &self.banner else { return };
        let (rect, _) = ui.allocate_exact_size(texture.resolution_vec2() / scale, Sense::hover());
        let all = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), rect, all, Color32::WHITE);
        version(ui, rect.right_top(), || app.versions());
    }

    fn choose_folder(&self, frame: &eframe::Frame, current: &str) {
        if self.choosing.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut picker = rfd::FileDialog::new().set_parent(frame);
        if !current.is_empty() {
            picker = picker.set_directory(current);
        }
        let (app, choosing) = (self.app.clone(), self.choosing.clone());
        thread::spawn(move || {
            let picked = picker.pick_folder();
            choosing.store(false, Ordering::SeqCst);
            if let Some(picked) = picked {
                lock(&app).choose_folder(&picked);
            }
        });
    }

    fn page(&mut self, ui: &mut Ui, frame: &eframe::Frame, app: &mut App) {
        ui.spacing_mut().item_spacing.y = 0.0;
        self.banner(ui, app);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 16)).show(ui, |ui| {
            ui.set_width(WIDTH - 40.0);
            let line = ui.visuals().widgets.noninteractive.bg_stroke;
            egui::Frame::new().inner_margin(16).stroke(line).corner_radius(6).show(ui, |ui| {
                ui.set_width(ui.available_width());
                status(ui, app);
                account(ui, app);
            });
            self.settings(ui, frame, app);
            ui.add_space(20.0);
            ui.separator();
            ui.add_space(12.0);
            let color = muted(ui);
            ui.label(RichText::new(app.texts.get("privacy_short")).size(SMALL).color(color));
            ui.add_space(8.0);
            footer(ui, app);
        });
    }

    fn settings(&self, ui: &mut Ui, frame: &eframe::Frame, app: &mut App) {
        let t = app.texts;
        ui.add_space(20.0);
        ui.label(RichText::new(t.get("settings")).font(bold(16.0)));
        ui.add_space(8.0);
        ui.label(t.get("folder"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let wide = text_width(ui, t.get("choose")) + 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x;
            let mut folder = app.folder.as_str();
            let edit = egui::TextEdit::singleline(&mut folder).margin(vec2(10.0, 7.0)).desired_width(ui.available_width() - wide);
            ui.add(edit).on_hover_text(&app.folder);
            if button(ui, t.get("choose"), true).clicked() {
                self.choose_folder(frame, &app.folder);
            }
        });
        ui.add_space(8.0);
        if switch(ui, t.get("autostart"), app.autostart_on) {
            app.set_autostart(!app.autostart_on);
        }
        ui.add_space(4.0);
        if switch(ui, t.get("tray"), app.keeps_in_tray()) {
            app.set_tray(!app.keeps_in_tray());
        }
        ui.add_space(4.0);
        if switch(ui, t.get("upd_auto"), app.auto_update()) {
            app.set_auto_update(!app.auto_update());
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, t.get("upd_check"), !matches!(app.phase, Phase::Checking | Phase::Downloading)).clicked() {
                app.check_updates(true);
            }
            let state = match app.phase {
                Phase::Unchecked => String::new(),
                Phase::Checking => t.get("upd_checking").into(),
                Phase::Current => t.get("upd_none").into(),
                Phase::Unreachable => t.get("upd_offline").into(),
                Phase::Available | Phase::Downloading | Phase::Failed => new_version(t, app.release.as_ref()).unwrap_or_default(),
            };
            ui.add(egui::Label::new(state).wrap());
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(t.get("backup"));
            if button(ui, t.get("restore"), true).clicked() {
                app.open_restore();
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let label = ui.label(t.get("look"));
            let current = app.theme();
            let combo = egui::ComboBox::from_id_salt("look").width(170.0).selected_text(t.nth("looks", current)).show_ui(ui, |ui| {
                for index in 0..THEMES.len() {
                    if ui.selectable_label(index == current, t.nth("looks", index)).clicked() {
                        app.set_theme(index);
                    }
                }
            });
            combo.response.labelled_by(label.id);
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let label = ui.label(t.get("lang"));
            let (current, automatic) = (app.language(), t.nth("looks", 0));
            let shown = LANGUAGES.iter().find(|l| l.0 == current).map_or(automatic, |l| l.1);
            // hoch genug für alle Sprachen ohne Rollen
            let combo = egui::ComboBox::from_id_salt("lang").width(170.0).height(400.0).selected_text(shown).show_ui(ui, |ui| {
                for (code, name) in [("", automatic)].into_iter().chain(LANGUAGES) {
                    if ui.selectable_label(code == current, name).clicked() {
                        app.set_language(code);
                    }
                }
            });
            combo.response.labelled_by(label.id);
        });
    }

    /// Das oberste kleine Fenster nimmt Tastatur und Maus; die darunter bleiben sichtbar.
    fn dialogs(&mut self, ctx: &egui::Context, app: &mut App) {
        let count = app.dialogs.len();
        let fresh = count != self.dialogs_seen;
        self.dialogs_seen = count;
        for (depth, dialog) in app.dialogs.clone().into_iter().enumerate() {
            let top = depth + 1 == count;
            let answer = Modal::new(Id::unique(("dialog", depth)))
                .frame(egui::Frame::window(&ctx.global_style()).inner_margin(20))
                .show(ctx, |ui| dialog_content(ui, app, &dialog, depth, fresh && top))
                .inner;
            let escape = top && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if let Some(yes) = answer.or(escape.then_some(false)).filter(|_| top) {
                app.dialogs.remove(depth);
                match dialog {
                    Dialog::AskForget => app.forget(yes),
                    Dialog::AskRestore(name) if yes => app.restore(name),
                    _ => {}
                }
            }
        }
    }
}

fn text_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.into(), FontId::proportional(BODY), Color32::WHITE).size().x
}

/// Neben der Farbe zählt die Form: Kreis = in Ordnung, Ring = wartet, Dreieck = Problem.
fn mark(ui: &mut Ui, state: State) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 20.0), Sense::hover());
    let center = rect.center();
    match state {
        State::Ok => ui.painter().circle_filled(center, 5.0, theme::OK),
        State::Wait => ui.painter().circle_stroke(center, 4.0, Stroke::new(2.0, theme::GOLD)),
        State::Error => {
            let points = [vec2(0.0, -6.0), vec2(6.0, 5.0), vec2(-6.0, 5.0)].map(|p| center + p).to_vec();
            ui.painter().add(egui::Shape::convex_polygon(points, theme::ERROR, Stroke::NONE))
        }
    };
}

fn new_version(t: Texts, release: Option<&Release>) -> Option<String> {
    Some(t.fill("upd_new", &[&release?.version]))
}

fn status(ui: &mut Ui, app: &mut App) {
    ui.horizontal_top(|ui| {
        mark(ui, app.state);
        ui.add(egui::Label::new(RichText::new(&app.status).font(bold(15.0))).wrap());
    });
    if !app.detail.is_empty() {
        ui.add_space(4.0);
        ui.label(&app.detail);
    }
    let latest = new_version(app.texts, app.release.as_ref());
    if let Some(text) = latest.or_else(|| Some(app.texts.fill("update", &[app.update.as_ref()?]))) {
        ui.add_space(6.0);
        let color = ui.visuals().text_color();
        if link(ui, RichText::new(text).underline(), color).clicked() {
            if app.release.is_some() { app.offer_update() } else { app.open(RELEASES) }
        }
    }
    if let Some(addon) = &app.old_addon {
        ui.add_space(6.0);
        ui.label(app.texts.fill("old_addon", &[addon, crate::NEEDS_ADDON]));
    }
    ui.add_space(12.0);
}

/// Abgemeldet: die Anmeldung ist der Hauptknopf. Angemeldet: Abgleichen, darunter das Konto.
fn account(ui: &mut Ui, app: &mut App) {
    let t = app.texts;
    if app.session().is_some() {
        if gold_button(ui, t.get("sync"), true).clicked() {
            app.sync_now();
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(t.fill("signed_in", &[app.provider()]));
            if button(ui, t.get("logout"), true).clicked() {
                app.logout();
            }
        });
    } else {
        ui.label(t.get("login_as"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (key, name) in PROVIDERS {
                // Während eine Anmeldung im Browser offen ist, lässt sich keine weitere starten.
                if gold_button(ui, name, !app.signing).clicked() {
                    app.login(key);
                }
            }
        });
    }
}

/// Links der Knopf für die eigenen Daten, rechts die Links; passt das nicht nebeneinander, stehen sie untereinander.
fn footer(ui: &mut Ui, app: &mut App) {
    let t = app.texts;
    let data = t.get(if app.rejoin_mode() { "rejoin" } else { "forget" });
    let names = [t.get("privacy_link"), LINKS[0].0, LINKS[1].0];
    let links = names.iter().map(|n| text_width(ui, n) + 12.0).sum::<f32>();
    let fits = text_width(ui, data) + 24.0 + 12.0 + links < ui.available_width();
    let mut picked = None;
    let mut row = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let color = muted(ui);
        for (index, name) in names.iter().enumerate() {
            if link(ui, RichText::new(*name), color).clicked() {
                picked = Some(index);
            }
        }
    };
    let clicked = ui
        .horizontal(|ui| {
            let clicked = button(ui, data, !app.data_busy).clicked();
            if fits {
                let small: f32 = names
                    .iter()
                    .map(|n| ui.painter().layout_no_wrap((*n).into(), FontId::proportional(SMALL), Color32::WHITE).size().x + 12.0)
                    .sum();
                ui.add_space(ui.available_width() - small + 12.0);
                row(ui);
            }
            clicked
        })
        .inner;
    if !fits {
        ui.add_space(8.0);
        ui.horizontal(row);
    }
    if clicked {
        app.forget_or_rejoin();
    }
    match picked {
        Some(0) => app.dialogs.push(Dialog::Privacy),
        Some(index) => app.open(LINKS[index - 1].1),
        None => {}
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold(16.0)));
    ui.add_space(12.0);
}

/// Knopfzeile rechts unten.
fn buttons<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(20.0);
    let id = ui.scope_id().with("buttons");
    let width = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    ui.horizontal(|ui| {
        ui.add_space((ui.available_width() - width).max(0.0));
        let row = ui.scope_builder(UiBuilder::new(), add);
        ui.data_mut(|d| d.insert_temp(id, row.response.rect.width()));
        row.inner
    })
    .inner
}

/// Rückfrage. Vorgewählt ist Nein, damit ein schneller Druck auf Enter nichts löscht.
fn question(ui: &mut Ui, t: Texts, text: &str, fresh: bool) -> Option<bool> {
    ui.horizontal_top(|ui| {
        mark(ui, State::Error);
        ui.add(egui::Label::new(text).wrap());
    });
    buttons(ui, |ui| {
        let yes = button(ui, t.get("yes"), true);
        let no = button(ui, t.get("no"), true);
        if fresh {
            no.request_focus();
        }
        if yes.clicked() { Some(true) } else { no.clicked().then_some(false) }
    })
}

fn close(ui: &mut Ui, t: Texts, fresh: bool) -> Option<bool> {
    let close = button(ui, t.get("close"), true);
    if fresh {
        close.request_focus();
    }
    close.clicked().then_some(true)
}

/// Some schließt das kleine Fenster; der Wert ist die Antwort auf eine Rückfrage.
fn dialog_content(ui: &mut Ui, app: &mut App, dialog: &Dialog, depth: usize, fresh: bool) -> Option<bool> {
    let t = app.texts;
    ui.set_width(if matches!(dialog, Dialog::Privacy | Dialog::Update) { 440.0 } else { 380.0 });
    ui.spacing_mut().item_spacing.y = 0.0;
    match dialog {
        Dialog::Info(text) => {
            ui.label(text);
            buttons(ui, |ui| close(ui, t, fresh))
        }
        Dialog::Warning(text) => {
            ui.horizontal_top(|ui| {
                mark(ui, State::Error);
                ui.add(egui::Label::new(text).wrap());
            });
            buttons(ui, |ui| close(ui, t, fresh))
        }
        Dialog::Privacy => {
            heading(ui, t.get("privacy_link"));
            ui.label(t.get("privacy"));
            ui.add_space(8.0);
            ui.label(t.get("privacy_upd"));
            buttons(ui, |ui| close(ui, t, fresh))
        }
        Dialog::Update => {
            let Some(release) = app.release.clone() else { return Some(false) };
            heading(ui, &t.fill("upd_new", &[&release.version]));
            let color = muted(ui);
            ui.label(RichText::new(t.fill("upd_have", &[crate::VERSION])).color(color));
            ui.add_space(12.0);
            if !release.notes.is_empty() {
                ui.label(RichText::new(t.get("upd_news")).font(bold(BODY)));
                ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                    release.notes.iter().for_each(|line| note(ui, line));
                });
            }
            let state = match app.phase {
                Phase::Downloading => Some("upd_loading"),
                Phase::Failed => Some("upd_failed"),
                _ => None,
            };
            if let Some(key) = state {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if app.phase == Phase::Downloading {
                        ui.spinner();
                    } else {
                        mark(ui, State::Error);
                    }
                    ui.label(t.get(key));
                });
            }
            buttons(ui, |ui| {
                if gold_button(ui, t.get("upd_install"), app.phase != Phase::Downloading).clicked() {
                    app.install_update(false);
                }
                let later = button(ui, t.get("upd_later"), true);
                if fresh {
                    later.request_focus();
                }
                later.clicked().then_some(false)
            })
        }
        Dialog::AskForget => question(ui, t, t.get("forget_ask"), fresh),
        Dialog::AskRestore(name) => question(ui, t, &t.fill("restore_ask", &[&app.backup_label(name)]), fresh),
        Dialog::Code(code) => {
            heading(ui, t.get("report_send"));
            ui.label(t.get("report_done"));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(code).font(FontId::monospace(32.0))).selectable(true));
            ui.add_space(12.0);
            ui.label(t.get("report_hint"));
            buttons(ui, |ui| {
                let copy = gold_button(ui, t.get("copy"), true);
                if fresh {
                    copy.request_focus();
                }
                if copy.clicked() {
                    ui.copy_text(code.clone());
                }
                close(ui, t, false)
            })
        }
        Dialog::Restore { names, selected, busy } => {
            heading(ui, t.get("restore_title"));
            ui.label(t.get("restore_pick"));
            ui.add_space(12.0);
            let mut chosen = *selected;
            let mut go = false;
            ScrollArea::vertical().max_height(13.0 * 28.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (index, name) in names.iter().enumerate() {
                    let row = backup_row(ui, &app.backup_label(name), index == *selected);
                    if fresh && index == *selected {
                        row.request_focus();
                    }
                    if row.gained_focus() {
                        row.scroll_to_me(None);
                    }
                    if row.gained_focus() || row.clicked() {
                        chosen = index;
                    }
                    go |= row.double_clicked() || ui.memory(|m| m.has_focus(row.id)) && ui.input(|i| i.key_pressed(Key::Enter)) && !fresh;
                }
            });
            if let Some(Dialog::Restore { selected, .. }) = app.dialogs.get_mut(depth) {
                *selected = chosen;
            }
            buttons(ui, |ui| {
                go |= gold_button(ui, t.get("restore_title"), !busy).clicked();
                if go && !busy {
                    app.dialogs.push(Dialog::AskRestore(names[chosen].clone()));
                }
                close(ui, t, false)
            })
        }
    }
}

/// Zeile aus den Release-Notizen, ohne die Zeichen von Markdown.
fn note(ui: &mut Ui, line: &str) {
    ui.add_space(4.0);
    if line.starts_with('#') {
        ui.label(RichText::new(line.trim_start_matches('#').trim()).font(bold(BODY)));
    } else {
        ui.horizontal_top(|ui| {
            ui.label("•");
            ui.add(egui::Label::new(line[1..].trim()).wrap());
        });
    }
}

fn backup_row(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, text));
    let fill = if selected {
        theme::GOLD
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    let color = if selected { theme::INK } else { ui.visuals().text_color() };
    let place = rect.left_center() + vec2(10.0, 0.0);
    ui.painter().text(place, egui::Align2::LEFT_CENTER, text, FontId::proportional(BODY), color);
    if response.has_focus() {
        let ring = Stroke::new(2.0, ui.visuals().strong_text_color());
        ui.painter().rect_stroke(rect, 4.0, ring, egui::StrokeKind::Inside);
    }
    response
}

impl eframe::App for Window {
    /// Läuft auch bei minimiertem Fenster, `ui` nicht.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(tray) = &self.tray {
            tray.update();
        }
        let mut app = lock(&self.app);
        if app.quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if std::mem::take(&mut app.raise) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if let Some(text) = app.clipboard.take() {
            ctx.copy_text(text);
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let shared = self.app.clone();
        let mut app = lock(&shared);
        let ctx = ui.ctx().clone();
        (app.setup.on_frame)(&ctx);
        if app.quit {
            return;
        }
        self.apply_theme(&ctx, app.is_dark());
        self.apply_language(&ctx, app.texts);
        self.apply_icon(frame, ctx.native_pixels_per_point().unwrap_or(1.0));
        let paper = ui.visuals().panel_fill;
        let content = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(paper))
            .show(ui, |ui| ScrollArea::vertical().show(ui, |ui| self.page(ui, frame, &mut app)).content_size.y)
            .inner;
        self.dialogs(&ctx, &mut app);
        // Fenster so hoch wie sein Inhalt; passt das nicht auf den Bildschirm, rollt er.
        let room = desktop::work_height().map_or(f32::INFINITY, |h| h / ctx.pixels_per_point() - OUTSIDE);
        let wanted = vec2(WIDTH, content.min(room).ceil());
        if (ctx.content_rect().size() - wanted).abs().max_elem() > 1.0 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(wanted));
        }
        // Hell und Dunkel folgen Windows
        ctx.request_repaint_after(std::time::Duration::from_secs(3));
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.waker.set_window(None);
    }
}

/// Eigene Nummer oben rechts im Banner. Mit der Maus darauf oder per Tab erscheint, ob das Addon dazu passt.
fn version(ui: &Ui, corner: egui::Pos2, details: impl FnOnce() -> String) {
    let text = format!("v{}", crate::VERSION);
    let galley = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(11.0), theme::VERSION);
    let place = egui::Rect::from_min_size(corner + vec2(-10.0 - galley.size().x, 7.0), galley.size());
    let area = place.expand2(vec2(3.0, 1.0));
    ui.painter().rect_filled(area, 2.0, theme::HEAD);
    ui.painter().galley(place.min, galley, theme::VERSION);
    let response = ui.interact(area, ui.scope_id().with("version"), Sense::focusable_noninteractive());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
    focus_ring(ui, &response, 2);
    let mut tooltip = egui::Tooltip::for_enabled(&response);
    if response.has_focus() {
        tooltip.popup = tooltip.popup.open(true);
    }
    tooltip.show(|ui| ui.label(RichText::new(details()).size(SMALL)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zeichnet eine Sekunde lang die Nummer. true, wenn der Hinweis dabei erscheint.
    fn details_appear(event: egui::Event) -> bool {
        let (ctx, mut shown) = (egui::Context::default(), false);
        let mut events = vec![event];
        for step in 0..20 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))),
                time: Some(f64::from(step) * 0.05),
                events: if step == 1 { std::mem::take(&mut events) } else { Vec::new() },
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                version(ui, egui::pos2(400.0, 0.0), || {
                    shown = true;
                    String::new()
                });
            });
            output.textures_delta.clear();
        }
        shown
    }

    #[test]
    fn version_details_appear_for_mouse_and_keyboard() {
        assert!(details_appear(egui::Event::PointerMoved(egui::pos2(380.0, 13.0))));
        assert!(!details_appear(egui::Event::PointerMoved(egui::pos2(200.0, 100.0))));
        assert!(details_appear(egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }));
    }
}
