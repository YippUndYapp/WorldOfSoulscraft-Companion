//! Symbol im Infobereich (unten rechts neben der Uhr) und die Warteschleife, solange kein Fenster offen ist.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, TranslateMessage, WM_APP,
};

use crate::app::{App, lock};
use crate::log;

/// Weckt den Hauptthread: das Fenster zum Neuzeichnen, sonst die Warteschleife.
pub struct Waker {
    thread: u32,
    window: Mutex<Option<egui::Context>>,
}

impl Waker {
    /// Im Hauptthread anlegen.
    pub fn new() -> Arc<Self> {
        let mut message = MSG::default();
        // SAFETY: legt die Nachrichtenschlange dieses Threads an, damit kein Wecken verloren geht.
        let thread = unsafe {
            PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            GetCurrentThreadId()
        };
        Arc::new(Self { thread, window: Mutex::new(None) })
    }

    pub fn set_window(&self, window: Option<egui::Context>) {
        *self.window.lock().unwrap_or_else(PoisonError::into_inner) = window;
    }

    pub fn wake(&self) {
        // SAFETY: Nachricht ohne Zeiger an den eigenen Hauptthread.
        unsafe { PostThreadMessageW(self.thread, WM_APP, 0, 0) };
        if let Some(window) = &*self.window.lock().unwrap_or_else(PoisonError::into_inner) {
            window.request_repaint();
        }
    }
}

/// Wartet auf die nächste Nachricht (Symbol, Menü oder `Waker::wake`) und verteilt sie.
pub fn wait() {
    let mut message = MSG::default();
    // SAFETY: übliche Nachrichtenschleife des Hauptthreads.
    unsafe {
        if GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

pub struct Tray {
    app: Arc<Mutex<App>>,
    icon: RefCell<Option<Shown>>,
}

/// Das Symbol mit seinem Menü und dem Text, der gerade daran steht.
struct Shown {
    icon: TrayIcon,
    entries: Vec<MenuItem>,
    tooltip: String,
}

impl Tray {
    pub fn new(app: Arc<Mutex<App>>) -> Self {
        Self { app, icon: RefCell::new(None) }
    }

    /// Symbol anzeigen (einmalig anlegen). false, wenn es nicht geht. Nur im Hauptthread.
    pub fn ensure(&self) -> bool {
        let mut icon = self.icon.borrow_mut();
        if icon.is_none() {
            match self.create() {
                Ok(new) => *icon = Some(new),
                Err(e) => log::warning(format!("Infobereich: {e}")),
            }
        }
        icon.is_some()
    }

    /// Symbol, Menü und Text am Symbol nachführen. Nicht mit gesperrter `App` aufrufen.
    pub fn update(&self) {
        let (tooltip, wanted, texts) = {
            let app = lock(&self.app);
            (app.tooltip(), app.keeps_in_tray(), app.texts)
        };
        if wanted {
            self.ensure();
        }
        let mut icon = self.icon.borrow_mut();
        let Some(shown) = &mut *icon else { return };
        if shown.tooltip != tooltip {
            let _ = shown.icon.set_tooltip(Some(&tooltip));
            shown.tooltip = tooltip;
        }
        for entry in &shown.entries {
            let text = texts.get(&entry.id().0);
            if entry.text() != text {
                entry.set_text(text);
            }
        }
    }

    fn create(&self) -> Result<Shown, Box<dyn std::error::Error>> {
        type Action = fn(&mut App);
        let texts = lock(&self.app).texts;
        let entries: [(&str, Action); 6] = [
            ("open", App::show),
            ("sync", App::sync_now),
            ("report_send", App::send_report),
            ("report_copy", App::copy_report),
            ("log_open", |app| app.open_logs()),
            ("quit", App::quit),
        ];
        let menu = Menu::new();
        let items = entries.map(|(key, _)| MenuItem::with_id(key, texts.get(key), true, None)).to_vec();
        for item in &items {
            menu.append(item)?;
        }
        // In eigenen Threads: Windows ruft diese Funktionen mitten aus der Nachrichtenschleife auf.
        let app = self.app.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Some(&(_, action)) = entries.iter().find(|(key, _)| event.id == *key) {
                let app = app.clone();
                thread::spawn(move || action(&mut lock(&app)));
            }
        })));
        let app = self.app.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let app = app.clone();
                thread::spawn(move || lock(&app).show());
            }
        }));
        let logo = image::load_from_memory(include_bytes!("../assets/logo_64.png"))?.into_rgba8();
        let (width, height) = logo.dimensions();
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(Icon::from_rgba(logo.into_raw(), width, height)?)
            .build()?;
        Ok(Shown { icon, entries: items, tooltip: String::new() })
    }
}
