//! Ablauf des Hauptthreads. Im Infobereich läuft nur eine Warteschleife; das Fenster entsteht erst beim Öffnen.
//! Wer die App nur mit Windows startet, lädt so nie den Grafiktreiber.

use std::rc::Rc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::app::{App, POLL, Setup, lock};
use crate::desktop::{self, Signals, Wish};
use crate::tray::{self, Tray, Waker};
use crate::{crash, log, ui};

/// Läuft, bis der Spieler die App beendet. Läuft sie schon, kommt nur ihr Fenster nach vorne. Mit `--quit` beendet der
/// Aufruf nur die laufende App; Rückgabewert 1, wenn das nicht klappt.
pub fn run(setup: Setup) {
    if std::env::args().any(|a| a == "--quit") {
        std::process::exit(i32::from(!desktop::quit_running(setup.autostart, Duration::from_secs(15))));
    }
    let Some(signals) = Signals::claim(setup.autostart) else { return };
    crash::catch();
    log::info(format!("Start App {}", crate::VERSION));
    desktop::set_app_id();
    let hidden = std::env::args().any(|a| a == "--tray");
    let waker = Waker::new();
    let app = App::start(setup, Arc::new({
        let waker = waker.clone();
        move || waker.wake()
    }));
    let tray = Rc::new(Tray::new(app.clone()));
    let wants_tray = lock(&app).keeps_in_tray() || hidden;
    let in_tray = wants_tray && tray.ensure();
    {
        let mut app = lock(&app);
        app.window_open = !(hidden && in_tray);
        app.sync(true);
    }
    thread::spawn({
        let app = app.clone();
        move || loop {
            match signals.wait(POLL) {
                Some(Wish::Show) => lock(&app).show(),
                Some(Wish::Quit) => lock(&app).quit(),
                None => {}
            }
            let mut app = lock(&app);
            app.tick();
            app.watch_updates();
        }
    });
    loop {
        let (quit, window_open) = {
            let app = lock(&app);
            (app.quit, app.window_open)
        };
        if quit {
            break;
        }
        if !window_open {
            tray.update();
            tray::wait();
            continue;
        }
        let result = ui::run(&app, &waker, &tray);
        if let Err(e) = &result {
            log::error(format!("Fenster: {e}"));
            desktop::error_box("World of Soulscraft", &e.to_string());
        }
        let stays = lock(&app).keeps_in_tray() && tray.ensure();
        let mut app = lock(&app);
        // Wunsch nach dem Fenster, während es zuging: gleich wieder öffnen (nicht, wenn es sich gar nicht öffnen lässt)
        app.window_open = app.raise && result.is_ok();
        app.quit |= !stays;
    }
    // zuletzt: das Setup wartet auf das Ende dieser App
    let mut app = lock(&app);
    if let Some(installer) = app.installer.take()
        && let Err(e) = (app.setup.start_setup)(&installer.setup, &installer.arguments())
    {
        log::error(format!("Update-Setup startet nicht: {e}"));
    }
}
