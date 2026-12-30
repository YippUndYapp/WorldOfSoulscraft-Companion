//! Zustand und Abläufe der App, ohne Fenster: Anmeldung, Abgleich, Daten löschen, Berichte, Sicherungen.
//!
//! Ein `App` lebt hinter einem Mutex. Lange Arbeit läuft in eigenen Threads (`background`), ihr Ergebnis kommt mit
//! gesperrtem Zustand zurück.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use chrono::Local;
use eframe::egui;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value as Json, json};

use crate::board::{ADDON, is_set, server_data_ok};
use crate::desktop::{self, Autostart};
use crate::folders::{self, account_saves, addon_version, addons_folder};
use crate::log;
use crate::login::{self, Session};
use crate::net::{Error, Object};
use crate::reports::{self, Pending};
use crate::saves::{self, Restored};
use crate::sync::{self, Outcome, read_dbs, retry_delay};
use crate::texts::{Texts, fill};
use crate::update::{self, Installer, Phase, Release};

pub const THEMES: [&str; 3] = ["system", "light", "dark"];
pub const PROVIDERS: [(&str, &str); 2] = [("discord", "Discord"), ("twitch", "Twitch")];
/// fest: nie vom Server
pub const RELEASES: &str = "https://github.com/YippUndYapp/WorldOfSoulscraft-Companion/releases/latest";
const SERVER: &str = "https://soulscraft-board.soulscraft-board.workers.dev";
/// Abstand zwischen den Blicken auf die Speicherdatei
pub const POLL: Duration = Duration::from_secs(5);
/// Bestenliste auch ohne eigene Änderung so oft holen
const REFRESH: Duration = Duration::from_secs(600);
/// So oft bei GitHub nach einer neuen Version sehen
const UPDATE_CHECK: Duration = Duration::from_secs(24 * 3600);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Ok,
    Wait,
    Error,
}

/// Kleine Fenster über dem Hauptfenster, das oberste zuletzt.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Info(String),
    Warning(String),
    AskForget,
    Privacy,
    Code(String),
    Restore { names: Vec<String>, selected: usize, busy: bool },
    AskRestore(String),
    Update,
}

/// Alles, was die App außerhalb des WoW-Ordners anfasst.
pub struct Setup {
    pub settings: PathBuf,
    pub backups: PathBuf,
    pub server: String,
    /// Name im Autostart und des Signals, an dem ein zweiter Start die laufende App erkennt
    pub autostart: &'static str,
    /// öffnet Links und Ordner
    pub open: fn(&str),
    pub wow_running: fn() -> bool,
    /// läuft in jedem gezeichneten Bild (Bildschirmfotos der Tests)
    pub on_frame: fn(&egui::Context),
    /// Liste der Releases und der Anfang jeder erlaubten Download-Adresse
    pub releases: String,
    pub downloads: String,
    pub start_setup: fn(&Path, &[&str]) -> io::Result<()>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            settings: desktop::roaming_data().join("settings.json"),
            backups: desktop::local_data().join("backups"),
            // Zum Testen gegen einen lokalen Server
            server: env::var("SOULSCRAFT_SERVER").unwrap_or_else(|_| SERVER.into()),
            autostart: desktop::RUN_NAME,
            open: desktop::open,
            wow_running: desktop::wow_running,
            on_frame: |_| {},
            releases: update::LIST.into(),
            downloads: update::DOWNLOADS.into(),
            start_setup: update::start,
        }
    }
}

pub struct App {
    pub texts: Texts,
    pub folder: String,
    pub state: State,
    pub status: String,
    pub detail: String,
    pub dialogs: Vec<Dialog>,
    /// Anmeldung im Browser läuft
    pub signing: bool,
    /// Löschen oder Wieder-Teilnehmen läuft
    pub data_busy: bool,
    pub autostart_on: bool,
    /// Nummer einer neueren App laut Server oder Addon
    pub update: Option<String>,
    /// neuere App, die sich herunterladen lässt
    pub release: Option<Release>,
    pub phase: Phase,
    pub installer: Option<Installer>,
    /// Nummer des installierten Addons, wenn es für diese App zu alt ist
    pub old_addon: Option<String>,
    /// Text für die Zwischenablage, den das Fenster beim nächsten Zeichnen übernimmt
    pub clipboard: Option<String>,
    pub window_open: bool,
    pub raise: bool,
    pub quit: bool,
    pub conf: Map<String, Json>,
    pub(crate) setup: Setup,
    autostart: Autostart,
    wake: Arc<dyn Fn() + Send + Sync>,
    this: Weak<Mutex<App>>,
    busy: bool,
    /// laufende Hintergrund-Aufgaben
    working: usize,
    update_checked: Option<Instant>,
    /// Version, deren Fenster in diesem Lauf schon aufging
    offered: Option<String>,
    /// heruntergeladenes Setup, das auf das Ende anderer Arbeit wartet
    ready: Option<Ready>,
    /// nach dem laufenden Abgleich gleich noch einer
    again: bool,
    last_mtime: Option<SystemTime>,
    last_sync: Option<Instant>,
    fails: u32,
    retry_at: Option<Instant>,
    /// zählt Anmeldungen und Abmeldungen: nur die jüngste gilt
    login_gen: u32,
    /// Seelen-IDs aus dem letzten Abgleich
    local: BTreeSet<String>,
    folder_bad: bool,
}

struct Ready {
    setup: PathBuf,
    version: String,
    automatic: bool,
}

pub fn lock(app: &Mutex<App>) -> MutexGuard<'_, App> {
    app.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text(conf: &Map<String, Json>, key: &str) -> Option<String> {
    conf.get(key).and_then(Json::as_str).filter(|s| !s.is_empty()).map(String::from)
}

fn list(conf: &Map<String, Json>, key: &str) -> Vec<String> {
    conf.get(key).and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str).map(String::from).collect()
}

/// Die letzten `n` Einträge einer Liste.
fn newest(mut items: Vec<String>, n: usize) -> Vec<String> {
    items.drain(..items.len().saturating_sub(n));
    items
}

fn load_settings(file: &Path) -> Map<String, Json> {
    fs::read(file).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
}

fn save_settings(file: &Path, conf: &Map<String, Json>) -> io::Result<()> {
    let mut out = Vec::new();
    conf.serialize(&mut serde_json::Serializer::with_formatter(&mut out, serde_json::ser::PrettyFormatter::with_indent(b" ")))?;
    fs::create_dir_all(file.parent().unwrap_or(file))?;
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, out)?;
    fs::rename(tmp, file)
}

/// "1.2.3" -> [1, 2, 3], None für alles andere
pub(crate) fn version(text: &str) -> Option<Vec<u32>> {
    let parts: Vec<&str> = text.split('.').collect();
    let number = |p: &&str| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    ((2..=4).contains(&parts.len()) && parts.iter().all(number)).then(|| parts.iter().filter_map(|p| p.parse().ok()).collect())
}

/// Liefert (Nummer einer neueren App, Nummer eines zu alten Addons). Eine neuere App gibt es laut Server oder weil das
/// Addon sie verlangt.
fn outdated(own: &str, latest: Option<&str>, addon: Option<&str>, needs_app: Option<&str>) -> (Option<String>, Option<String>) {
    let newer = [latest, needs_app].into_iter().flatten().filter(|v| version(v) > version(own)).max_by_key(|v| version(v));
    let old = addon.filter(|v| version(v).is_some_and(|v| Some(v) < version(crate::NEEDS_ADDON)));
    (newer.map(String::from), old.map(String::from))
}

/// Ergebnis des Abgleich-Threads.
struct Synced {
    result: Result<Outcome, String>,
    /// Merker der jetzt verschickten Berichte und Meldungen
    sent: Vec<String>,
    waiting: Vec<String>,
}

/// Was ein Abgleich beim Start wusste.
struct Job {
    server: String,
    backups: PathBuf,
    folder: PathBuf,
    session: Option<String>,
    forgotten: BTreeSet<String>,
    held: bool,
    sent: BTreeSet<String>,
    texts: Texts,
}

impl Job {
    fn run(&self) -> Synced {
        match saves::backup(&self.folder, &self.backups, Local::now()) {
            Ok(Some(name)) => log::info(format!("Spielstand gesichert: {name}")),
            Ok(None) => {}
            Err(e) => log::error(format!("Sicherung fehlgeschlagen: {e}")),
        }
        let session = self.session.as_deref().filter(|_| !self.held);
        let outcome = match sync::sync(&self.server, &self.folder, session, &self.forgotten) {
            Ok(outcome) => outcome,
            Err(e) => {
                let shown = match &e {
                    Error::Write(_) => self.texts.get("nowrite").into(),
                    // Nummer zeigen: unter ihr steht der Fehler im Server-Protokoll
                    Error::Server(rid) => self.texts.fill("server_err", &[rid]),
                    Error::Http(_) | Error::Net(_) => self.texts.get("error").into(),
                };
                log::error(format!("Abgleich fehlgeschlagen: {e}"));
                return Synced { result: Err(shown), sent: Vec::new(), waiting: Vec::new() };
            }
        };
        let errors: Vec<&str> = outcome.results.iter().filter_map(|r| r.get("err")?.as_str()).collect();
        log::info(format!(
            "Abgleich: {} Seele(n), {} Einträge, Fehler: {}",
            outcome.results.len(),
            entries(&outcome.board),
            if errors.is_empty() { "keine".into() } else { errors.join(", ") }
        ));
        let dbs = read_dbs(&self.folder).0;
        let (reports, names) = (reports::game_reports(&dbs), reports::name_reports(&dbs));
        let pending = reports::pending(reports, names, &self.sent, self.session.is_some(), self.held);
        Synced { sent: self.send(&pending), result: Ok(outcome), waiting: pending.waiting }
    }

    /// Fehlerberichte und Namensmeldungen aus dem Spiel verschicken. Liefert die Merker der erledigten.
    fn send(&self, pending: &Pending) -> Vec<String> {
        let Some(session) = &self.session else { return Vec::new() };
        let mut sent = Vec::new();
        for name in &pending.names {
            match reports::send_name_report(&self.server, session, name) {
                Ok(true) => {
                    log::info(format!("Namensmeldung über {} geschickt", name.target));
                    sent.push(name.key());
                }
                Ok(false) => {}
                Err(e) => {
                    log::warning(format!("Namensmeldung über {} nicht geschickt: {e}", name.target));
                    if matches!(e, Error::Http(400)) {
                        sent.push(name.key());
                    }
                }
            }
        }
        for report in &pending.reports {
            let me = report.me.as_deref();
            match reports::send_report(&self.server, session, &report.code, "game", &report.text, &log::tail(), me) {
                Ok(true) => {
                    log::info(format!("Fehlerbericht {} aus dem Spiel geschickt", report.code));
                    sent.push(report.code.clone());
                }
                Ok(false) => {}
                Err(e) => {
                    // 400: vom Server abgewiesen, kein endloser neuer Versuch; sonst (z. B. Tageslimit) beim nächsten Mal
                    log::warning(format!("Fehlerbericht {} nicht geschickt: {e}", report.code));
                    if matches!(e, Error::Http(400)) {
                        sent.push(report.code.clone());
                    }
                }
            }
        }
        sent
    }
}

fn entries(board: &Object) -> usize {
    board.get("profiles").and_then(Json::as_array).map_or(0, Vec::len)
}

impl App {
    /// `wake` weckt das Fenster oder die Warteschleife des Infobereichs, wenn sich etwas geändert hat.
    pub fn start(setup: Setup, wake: Arc<dyn Fn() + Send + Sync>) -> Arc<Mutex<Self>> {
        let mut conf = load_settings(&setup.settings);
        if !conf.get("theme").and_then(Json::as_str).is_some_and(|t| THEMES.contains(&t)) {
            conf.insert("theme".into(), json!("system"));
        }
        conf.entry("tray").or_insert(json!(true));
        let saved = text(&conf, "addons");
        let folder = match saved {
            Some(saved) if Path::new(&saved).is_dir() => saved,
            saved => folders::guess_addons().map(|f| f.to_string_lossy().into_owned()).or(saved).unwrap_or_default(),
        };
        let autostart = Autostart::new(setup.autostart);
        // Pfad auffrischen, falls die App verschoben wurde
        if autostart.stale()
            && let Err(e) = autostart.set(true)
        {
            log::warning(format!("Autostart: {e}"));
        }
        Arc::new_cyclic(|this| {
            Mutex::new(Self {
                texts: Texts::choose(&text(&conf, "lang").unwrap_or_default()),
                folder,
                state: State::Wait,
                status: String::new(),
                detail: String::new(),
                dialogs: Vec::new(),
                signing: false,
                data_busy: false,
                autostart_on: autostart.enabled(),
                update: None,
                release: None,
                phase: Phase::Unchecked,
                installer: None,
                old_addon: None,
                clipboard: None,
                window_open: false,
                raise: false,
                quit: false,
                conf,
                setup,
                autostart,
                wake,
                this: this.clone(),
                busy: false,
                working: 0,
                update_checked: None,
                offered: None,
                ready: None,
                again: false,
                last_mtime: None,
                last_sync: None,
                fails: 0,
                retry_at: None,
                login_gen: 0,
                local: BTreeSet::new(),
                folder_bad: false,
            })
        })
    }

    // ---------- Einstellungen ----------
    fn save(&self) {
        if let Err(e) = save_settings(&self.setup.settings, &self.conf) {
            log::error(format!("Einstellungen nicht gespeichert: {e}"));
        }
    }

    pub fn session(&self) -> Option<String> {
        text(&self.conf, "sess")
    }

    pub fn provider(&self) -> &'static str {
        let key = text(&self.conf, "prov");
        PROVIDERS.iter().find(|(k, _)| Some(*k) == key.as_deref()).map_or("…", |(_, name)| name)
    }

    pub fn theme(&self) -> usize {
        THEMES.iter().position(|t| self.conf["theme"] == *t).unwrap_or(0)
    }

    pub fn set_theme(&mut self, index: usize) {
        self.conf.insert("theme".into(), json!(THEMES[index]));
        self.save();
    }

    /// Gewählte Sprache, leer = wie Windows.
    pub fn language(&self) -> String {
        text(&self.conf, "lang").unwrap_or_default()
    }

    pub fn set_language(&mut self, lang: &str) {
        if lang.is_empty() {
            self.conf.shift_remove("lang");
        } else {
            self.conf.insert("lang".into(), json!(lang));
        }
        self.save();
        let old = std::mem::replace(&mut self.texts, Texts::choose(lang));
        let translate = |shown: &str| if shown.is_empty() { Some("") } else { old.translate(shown, self.texts) };
        match (translate(&self.status), translate(&self.detail)) {
            (Some(status), Some(detail)) => self.set_status(self.state, status, detail),
            // Meldung mit Uhrzeit oder Zahlen: der nächste Abgleich schreibt sie neu
            _ => self.sync(true),
        }
    }

    pub fn is_dark(&self) -> bool {
        match self.theme() {
            1 => false,
            2 => true,
            _ => desktop::system_prefers_dark(),
        }
    }

    pub fn keeps_in_tray(&self) -> bool {
        self.conf.get("tray").is_some_and(is_set)
    }

    pub fn set_tray(&mut self, on: bool) {
        self.conf.insert("tray".into(), json!(on));
        self.save();
    }

    pub fn auto_update(&self) -> bool {
        self.conf.get("auto_update").is_some_and(is_set)
    }

    pub fn set_auto_update(&mut self, on: bool) {
        self.conf.insert("auto_update".into(), json!(on));
        self.save();
    }

    pub fn set_autostart(&mut self, on: bool) {
        if let Err(e) = self.autostart.set(on) {
            log::warning(format!("Autostart: {e}"));
        }
        self.autostart_on = self.autostart.enabled();
    }

    pub fn choose_folder(&mut self, picked: &Path) {
        self.folder = addons_folder(picked).to_string_lossy().into_owned();
        self.check();
        self.sync(true);
    }

    fn held(&self) -> bool {
        self.conf.get("hold").is_some_and(is_set)
    }

    /// Nach „Löschen“ ohne Anmeldung: nichts hochladen, bis der Spieler löscht oder selbst abgleicht.
    fn set_hold(&mut self, on: bool) {
        if self.held() != on {
            if on {
                self.conf.insert("hold".into(), json!(true));
            } else {
                self.conf.shift_remove("hold");
            }
            self.save();
        }
    }

    fn sign_in(&mut self, session: Session, provider: &str) {
        self.conf.insert("sess".into(), json!(session.token));
        self.conf.insert("prov".into(), json!(provider));
        self.conf.insert("soul".into(), json!(session.soul));
        self.save();
    }

    fn sign_out(&mut self) {
        for key in ["sess", "prov", "soul"] {
            self.conf.shift_remove(key);
        }
        self.save();
    }

    fn forgotten(&self) -> BTreeSet<String> {
        list(&self.conf, "forgotten").into_iter().collect()
    }

    fn set_forgotten(&mut self, ids: &BTreeSet<String>) {
        self.conf.insert("forgotten".into(), json!(ids));
        self.save();
    }

    // ---------- Fenster und Hintergrund ----------
    pub fn set_status(&mut self, state: State, status: impl Into<String>, detail: impl Into<String>) {
        (self.state, self.status, self.detail) = (state, status.into(), detail.into());
        (self.wake)();
    }

    fn hint(&mut self, state: State, key: &str) {
        self.set_status(state, self.texts.get(key), "");
    }

    /// Text am Symbol im Infobereich: Fehler auch sehen, während kein Fenster offen ist. Windows zeigt 127 Zeichen.
    pub fn tooltip(&self) -> String {
        let line = if self.state == State::Error && !self.detail.is_empty() { &self.detail } else { &self.status };
        format!("World of Soulscraft\n{line}").chars().take(127).collect()
    }

    pub fn show(&mut self) {
        (self.window_open, self.raise) = (true, true);
        (self.wake)();
    }

    pub fn open(&self, target: &str) {
        (self.setup.open)(target);
    }

    pub fn quit(&mut self) {
        self.quit = true;
        (self.wake)();
    }

    fn open_dialog(&mut self, dialog: Dialog) {
        self.dialogs.push(dialog);
        (self.wake)();
    }

    /// `work` läuft im Hintergrund, `done` danach mit dem Ergebnis. Bei einem Fehler `fail` und ein Hinweis in der
    /// Statuszeile (kein automatischer neuer Versuch).
    fn background<T: 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T, Error> + Send + 'static,
        done: impl FnOnce(&mut Self, T) + Send + 'static,
        fail: impl FnOnce(&mut Self) + Send + 'static,
    ) {
        self.working += 1;
        let this = self.this.clone();
        thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(work));
            let Some(app) = this.upgrade() else { return };
            let mut app = lock(&app);
            app.working -= 1;
            match result {
                Ok(Ok(value)) => done(&mut app, value),
                failed => {
                    if let Ok(Err(e)) = failed {
                        log::error(format!("Hintergrund-Aufgabe fehlgeschlagen: {e}"));
                    }
                    fail(&mut app);
                    app.hint(State::Error, "net_again");
                }
            }
            (app.wake)();
        });
    }

    // ---------- Anmeldung ----------
    pub fn login(&mut self, provider: &'static str) {
        if self.signing || !self.check() {
            return;
        }
        self.signing = true;
        self.hint(State::Wait, "login_wait");
        self.login_gen += 1;
        let (login_gen, server) = (self.login_gen, self.setup.server.clone());
        let open = self.setup.open;
        let pages = (self.texts.get("page_ok").to_string(), self.texts.get("page_fail").to_string());
        self.background(
            move || {
                Ok(login::login(&server, provider, &open, LOGIN_TIMEOUT, pages).unwrap_or_else(|e| {
                    log::warning(format!("Anmeldung: {e}"));
                    None
                }))
            },
            move |app, session| {
                app.signing = false;
                // inzwischen neu angemeldet oder abgemeldet
                if login_gen != app.login_gen {
                    return;
                }
                match session {
                    Some(session) => {
                        app.sign_in(session, provider);
                        app.sync(true);
                    }
                    None => app.hint(State::Error, "login_failed"),
                }
            },
            |app| app.signing = false,
        );
    }

    pub fn logout(&mut self) {
        let session = self.session();
        self.login_gen += 1;
        self.set_hold(false);
        self.sign_out();
        if let Some(session) = session {
            let server = self.setup.server.clone();
            self.background(move || login::logout(&server, &session), |_, ()| {}, |_| {});
        }
        self.hint(State::Wait, "login_needed");
    }

    // ---------- Daten löschen, wieder teilnehmen ----------
    /// Wieder teilnehmen erst, wenn keine Seele dieses PCs (oder des Kontos) mehr zum Löschen übrig ist.
    pub fn rejoin_mode(&self) -> bool {
        let forgotten = self.forgotten();
        let soul = text(&self.conf, "soul");
        !forgotten.is_empty() && self.local.iter().chain(&soul).all(|s| forgotten.contains(s))
    }

    fn set_data_busy(&mut self) {
        self.data_busy = true;
        self.hint(State::Wait, "working");
    }

    pub fn forget_or_rejoin(&mut self) {
        if self.rejoin_mode() { self.rejoin() } else { self.ask_forget() }
    }

    fn rejoin(&mut self) {
        if !self.check() {
            return;
        }
        let Some(session) = self.session() else {
            self.hint(State::Wait, "login_needed");
            return;
        };
        let (server, folder, ids) = (self.setup.server.clone(), PathBuf::from(&self.folder), self.forgotten());
        self.set_data_busy();
        self.background(
            move || sync::rejoin(&server, &folder, &session, &ids),
            |app, (back, refused)| {
                let left = app.forgotten().into_iter().filter(|id| !back.contains(id)).collect();
                app.set_forgotten(&left);
                app.data_busy = false;
                if !back.is_empty() {
                    app.hint(State::Wait, "rejoin_done");
                    app.sync(true);
                } else if refused.iter().any(|e| e == "login") {
                    // Sitzung abgelaufen oder beendet
                    app.sign_out();
                    app.hint(State::Wait, "login_needed");
                } else if !refused.is_empty() {
                    app.hint(State::Error, "rejoin_failed");
                } else {
                    app.hint(State::Wait, "rejoin_none");
                }
            },
            |app| app.data_busy = false,
        );
    }

    fn ask_forget(&mut self) {
        if !self.check() {
            return;
        }
        if self.session().is_none() {
            self.set_hold(true);
            self.hint(State::Wait, "forget_login");
            return;
        }
        self.open_dialog(Dialog::AskForget);
    }

    /// Antwort auf die Rückfrage.
    pub fn forget(&mut self, yes: bool) {
        if !yes {
            self.set_hold(false);
            return;
        }
        // Sitzung während der Rückfrage abgelaufen: wie beim Löschen ohne Anmeldung
        let Some(session) = self.session() else {
            self.set_hold(true);
            self.hint(State::Wait, "forget_login");
            return;
        };
        let (server, folder) = (self.setup.server.clone(), PathBuf::from(&self.folder));
        let (soul, skip, soul_known) = (text(&self.conf, "soul"), self.forgotten(), self.conf.contains_key("soul"));
        let (this, used) = (self.this.clone(), session.clone());
        self.set_data_busy();
        self.background(
            move || {
                let mut deleted = false;
                // jede gelöschte Seele sofort merken, auch wenn danach ein Fehler kommt
                let mut mark = |id: &str| {
                    deleted = true;
                    if let Some(app) = this.upgrade() {
                        let mut app = lock(&app);
                        let mut all = app.forgotten();
                        all.insert(id.into());
                        app.set_forgotten(&all);
                    }
                };
                let left = sync::forget(&server, &folder, &session, &mut mark, soul.as_deref(), &skip)?;
                Ok((left, deleted))
            },
            move |app, (left, deleted): (IndexMap<String, String>, bool)| {
                // Sitzung abgelaufen: erst neu anmelden, bis dahin nichts hochladen
                let expired = left.values().any(|e| e == "login");
                if (deleted || expired) && app.session().as_deref() == Some(&used) {
                    // nach dem Löschen hat der Server die Sitzung beendet
                    app.sign_out();
                }
                app.set_hold(expired);
                app.data_busy = false;
                if expired && !deleted {
                    app.hint(State::Wait, "forget_login");
                } else if !left.is_empty() {
                    app.hint(State::Error, "forget_left");
                } else if deleted {
                    app.hint(State::Wait, "forget_done");
                } else {
                    // ältere Sitzung ohne gemerkte Seele: erst nach neuer Anmeldung bekannt
                    app.hint(State::Wait, if soul_known { "forget_none" } else { "forget_relogin" });
                }
            },
            |app| app.data_busy = false,
        );
    }

    // ---------- Neue Version, Fehlerberichte ----------
    /// Die Adresse zum Herunterladen steht fest in der App, der Server nennt nur die Nummer.
    fn compare_versions(&mut self, latest: Option<&Json>) {
        let field = |name| addon_version(Path::new(&self.folder), name);
        let (addon, needs_app) = (field("Version"), field("X-Needs-App"));
        (self.update, self.old_addon) =
            outdated(crate::VERSION, latest.and_then(Json::as_str), addon.as_deref(), needs_app.as_deref());
    }

    /// Beide Nummern und ob sie zusammenpassen. Liest die .toc neu, damit ein Update des Addons sofort zählt.
    pub fn versions(&self) -> String {
        let field = |name| addon_version(Path::new(&self.folder), name);
        let (addon, needs_app) = (field("Version"), field("X-Needs-App"));
        let (update, old) = outdated(crate::VERSION, None, addon.as_deref(), needs_app.as_deref());
        let mut text = self.texts.fill("versions", &[crate::VERSION, addon.as_deref().unwrap_or("–")]);
        let notes = [(addon.is_none(), "ver_none"), (update.is_some(), "ver_app"), (old.is_some(), "ver_addon")];
        let mut keys: Vec<&str> = notes.iter().filter(|(applies, _)| *applies).map(|(_, key)| *key).collect();
        if keys.is_empty() {
            keys.push("ver_fits");
        }
        for key in keys {
            text = text + "\n" + self.texts.get(key);
        }
        text
    }

    /// Beim Start und danach einmal am Tag nachsehen, auf Wunsch von selbst installieren.
    pub fn watch_updates(&mut self) {
        // beim Start mit Windows ist das Netz oft noch nicht da
        let wait = if self.phase == Phase::Unreachable { REFRESH } else { UPDATE_CHECK };
        if self.update_checked.is_none_or(|t| t.elapsed() > wait) {
            self.check_updates(false);
        }
        // Jede Version nur einmal: ein Setup, das scheitert, soll nicht bei jedem Start wiederkommen.
        if self.phase == Phase::Available
            && self.release.as_ref().map(|r| &r.version) != text(&self.conf, "update_tried").as_ref()
            && update::installed()
            && self.unattended()
        {
            self.install_update(true);
        }
        self.start_update();
    }

    /// `asked`: auf Knopfdruck, dann geht das Fenster auch nach „Später“ wieder auf.
    pub fn check_updates(&mut self, asked: bool) {
        if matches!(self.phase, Phase::Checking | Phase::Downloading) {
            return;
        }
        (self.phase, self.update_checked) = (Phase::Checking, Some(Instant::now()));
        let (releases, downloads) = (self.setup.releases.clone(), self.setup.downloads.clone());
        self.background(
            move || Ok(update::find(&releases, &downloads)),
            move |app, found| {
                app.phase = Phase::Current;
                match found {
                    Ok(release) => app.release = release,
                    Err(e) => {
                        log::warning(format!("Suche nach Updates: {e}"));
                        app.phase = Phase::Unreachable;
                    }
                }
                // was früher gefunden wurde, bleibt angeboten
                let Some(version) = app.release.as_ref().map(|r| r.version.clone()) else { return };
                app.phase = Phase::Available;
                if asked || app.offered.as_ref() != Some(&version) {
                    app.offered = Some(version);
                    app.offer_update();
                }
            },
            |app| app.phase = Phase::Unreachable,
        );
    }

    /// Unter andere kleine Fenster gelegt, damit es niemandem mitten in eine Antwort springt.
    pub fn offer_update(&mut self) {
        if !self.dialogs.contains(&Dialog::Update) {
            self.dialogs.insert(0, Dialog::Update);
        }
    }

    pub fn install_update(&mut self, automatic: bool) {
        let Some(release) = self.release.clone().filter(|_| matches!(self.phase, Phase::Available | Phase::Failed)) else {
            return;
        };
        self.phase = Phase::Downloading;
        self.background(
            move || Ok((update::download(&release), release.version)),
            move |app, (setup, version)| match setup {
                Ok(setup) => {
                    app.ready = Some(Ready { setup, version, automatic });
                    app.start_update();
                }
                Err(e) => {
                    log::error(format!("Update {version}: {e}"));
                    app.phase = Phase::Failed;
                }
            },
            |app| app.phase = Phase::Failed,
        );
    }

    /// Darf ein Update ohne Nachfrage laufen?
    fn unattended(&self) -> bool {
        self.auto_update() && !self.window_open && !self.busy && self.working == 0 && !(self.setup.wow_running)()
    }

    /// Beendet die App für das Setup, sobald kein Abgleich und keine Hintergrund-Aufgabe mehr läuft.
    fn start_update(&mut self) {
        let Some(ready) = self.ready.take() else { return };
        // inzwischen WoW gestartet oder „Später“ gewählt
        if !(if ready.automatic { self.unattended() } else { self.dialogs.contains(&Dialog::Update) }) {
            self.phase = Phase::Available;
            return;
        }
        // Eine offene Anmeldung im Browser hält nichts auf.
        if self.busy || self.working > usize::from(self.signing) {
            self.ready = Some(ready);
            return;
        }
        if ready.automatic {
            self.conf.insert("update_tried".into(), json!(ready.version));
            self.save();
        }
        log::info(format!("Update auf {}", ready.version));
        self.installer = Some(Installer { setup: ready.setup, hidden: !self.window_open });
        self.quit();
    }

    fn report_text(&self) -> String {
        let addon = Path::new(&self.folder).join(ADDON).is_dir();
        let head = format!(
            "World of Soulscraft App {}; {}; Rust; Ordner {}; Status: {} {}",
            crate::VERSION,
            desktop::windows_version(),
            if addon { "ok" } else { "fehlt" },
            self.status,
            self.detail
        );
        format!("{}\n\n{}", log::redact(&head), log::tail())
    }

    pub fn copy_report(&mut self) {
        self.clipboard = Some(self.report_text());
        self.show();
        self.open_dialog(Dialog::Info(self.texts.get("report_copied").into()));
    }

    pub fn open_logs(&self) {
        let _ = fs::create_dir_all(log::folder());
        self.open(&log::folder().to_string_lossy());
    }

    pub fn send_report(&mut self) {
        self.show();
        let Some(session) = self.session() else {
            self.open_dialog(Dialog::Info(self.texts.get("report_login").into()));
            return;
        };
        let (server, report, soul) = (self.setup.server.clone(), self.report_text(), text(&self.conf, "soul"));
        self.background(
            move || {
                let code = reports::new_code().map_err(|e| Error::Net(e.to_string()))?;
                log::info(format!("Fehlerbericht {code} aus der App"));
                Ok(reports::send_report(&server, &session, &code, "app", "", &report, soul.as_deref())?.then_some(code))
            },
            |app, code| {
                app.open_dialog(match code {
                    Some(code) => Dialog::Code(code),
                    None => Dialog::Warning(app.texts.get("report_fail").into()),
                });
            },
            |_| {},
        );
    }

    // ---------- Sicherungen ----------
    pub fn open_restore(&mut self) {
        if !self.check() {
            return;
        }
        let names = saves::backups(&self.setup.backups);
        self.open_dialog(if names.is_empty() {
            Dialog::Info(self.texts.get("restore_none").into())
        } else {
            Dialog::Restore { names, selected: 0, busy: false }
        });
    }

    pub fn backup_label(&self, name: &str) -> String {
        saves::label(name, self.texts.get("date"))
    }

    fn set_restore_busy(&mut self, on: bool) {
        for dialog in &mut self.dialogs {
            if let Dialog::Restore { busy, .. } = dialog {
                *busy = on;
            }
        }
    }

    pub fn restore(&mut self, name: String) {
        self.set_restore_busy(true);
        let (folder, backups, wanted) = (PathBuf::from(&self.folder), self.setup.backups.clone(), name.clone());
        let wow_running = self.setup.wow_running;
        self.background(
            move || {
                Ok(saves::restore(&folder, &backups, &wanted, wow_running()).unwrap_or_else(|e| {
                    log::error(format!("Wiederherstellen fehlgeschlagen: {e}"));
                    Restored::Failed
                }))
            },
            move |app, result| {
                log::info(format!("Wiederherstellen {name}: {result:?}"));
                app.set_restore_busy(false);
                let label = app.backup_label(&name);
                app.open_dialog(match result {
                    Restored::Done => Dialog::Info(app.texts.fill("restore_done", &[&label])),
                    // die Auswahl bleibt offen: WoW schließen und gleich noch einmal
                    Restored::WowRunning => Dialog::Warning(app.texts.get("restore_wow").into()),
                    Restored::Failed => Dialog::Warning(app.texts.get("restore_fail").into()),
                });
                if result == Restored::Done {
                    app.dialogs.retain(|d| !matches!(d, Dialog::Restore { .. }));
                }
            },
            |app| app.set_restore_busy(false),
        );
    }

    // ---------- Abgleich ----------
    /// Ordner prüfen und merken. true = alles bereit.
    pub fn check(&mut self) -> bool {
        let folder = Path::new(&self.folder);
        let problem = if self.setup.server.is_empty() {
            Some((State::Wait, "noserver"))
        } else if !folder.is_dir() {
            Some((State::Error, "nofolder"))
        } else if !folder.join(ADDON).is_dir() {
            Some((State::Error, "noaddon"))
        } else {
            None
        };
        if let Some((state, key)) = problem {
            // sobald der Ordner wieder passt, sofort abgleichen
            (self.last_mtime, self.folder_bad) = (None, true);
            self.hint(state, key);
            return false;
        }
        if self.folder_bad {
            self.folder_bad = false;
            self.hint(State::Wait, "waiting");
        }
        if text(&self.conf, "addons").as_deref() != Some(&self.folder) {
            self.conf.insert("addons".into(), json!(self.folder));
            self.save();
        }
        true
    }

    fn newest_save(&self) -> SystemTime {
        let saves = account_saves(Path::new(&self.folder));
        saves.iter().map(|f| sync::mtime(f)).max().unwrap_or(SystemTime::UNIX_EPOCH)
    }

    /// Alle paar Sekunden: gibt es etwas abzugleichen?
    pub fn tick(&mut self) {
        if !self.check() {
            return;
        }
        let due = Some(self.newest_save()) != self.last_mtime
            || self.last_sync.is_none_or(|t| t.elapsed() > REFRESH)
            // z. B. nach einem Addon-Update der leere Platzhalter
            || !server_data_ok(Path::new(&self.folder));
        if due && self.retry_at.is_none_or(|t| Instant::now() >= t) {
            self.sync(false);
        }
    }

    /// Abgleich auf Knopfdruck: hebt auch das Anhalten nach „Löschen“ ohne Anmeldung auf.
    pub fn sync_now(&mut self) {
        self.set_hold(false);
        self.sync(true);
    }

    /// `force`: auf Knopfdruck oder nach einer Änderung. Läuft gerade ein Abgleich, folgt er danach.
    pub fn sync(&mut self, force: bool) {
        if self.busy {
            self.again |= force;
            return;
        }
        if !self.check() {
            return;
        }
        (self.busy, self.last_mtime) = (true, Some(self.newest_save()));
        let job = Job {
            server: self.setup.server.clone(),
            backups: self.setup.backups.clone(),
            folder: PathBuf::from(&self.folder),
            session: self.session(),
            forgotten: self.forgotten(),
            held: self.held(),
            sent: list(&self.conf, "reports_sent").into_iter().collect(),
            texts: self.texts,
        };
        let this = self.this.clone();
        thread::spawn(move || {
            let synced = catch_unwind(AssertUnwindSafe(|| job.run())).unwrap_or_else(|_| Synced {
                result: Err(job.texts.get("error").into()),
                sent: Vec::new(),
                waiting: Vec::new(),
            });
            if let Some(app) = this.upgrade() {
                lock(&app).synced(&job, synced);
            }
        });
    }

    fn synced(&mut self, job: &Job, synced: Synced) {
        self.busy = false;
        if !synced.sent.is_empty() {
            // jeder Bericht nur einmal, auch wenn er noch im Spielstand liegt
            let all = [list(&self.conf, "reports_sent"), synced.sent].concat();
            self.conf.insert("reports_sent".into(), json!(newest(all, 100)));
            self.save();
        }
        let told = list(&self.conf, "reports_told");
        let fresh: Vec<String> = synced.waiting.into_iter().filter(|c| !told.contains(c)).collect();
        if let Some(code) = fresh.last().cloned() {
            // ohne Anmeldung: einmal pro Code Bescheid sagen
            self.conf.insert("reports_told".into(), json!(newest([told, fresh].concat(), 50)));
            self.save();
            self.show();
            self.open_dialog(Dialog::Info(self.texts.fill("report_wait", &[&code])));
        }
        match synced.result {
            Err(message) => {
                self.failed();
                // „Bitte im Browser anmelden“ bzw. „Einen Moment“ bleibt stehen
                if !(self.signing || self.data_busy) {
                    self.set_status(State::Error, message, "");
                }
            }
            // sonst hat sich die Anmeldung inzwischen geändert: der nächste zählt
            Ok(outcome) if job.session == self.session() => self.show_result(&job.forgotten, job.held, outcome),
            Ok(_) => {}
        }
        if std::mem::take(&mut self.again) {
            self.sync(true);
        }
        (self.wake)();
    }

    /// Nächster automatischer Versuch erst nach wachsender Wartezeit, damit ein toter Server nicht alle 5 s Anfragen
    /// bekommt.
    fn failed(&mut self) {
        self.fails += 1;
        self.retry_at = Some(Instant::now() + Duration::from_secs(retry_delay(self.fails)));
        self.last_mtime = None;
    }

    /// `forgotten` und `held`: Stand beim Start des Abgleichs.
    pub fn show_result(&mut self, forgotten: &BTreeSet<String>, held: bool, outcome: Outcome) {
        let Outcome { mut results, board, souls, broken } = outcome;
        let error = |r: &Object, name: &str| r.get("err").and_then(Json::as_str) == Some(name);
        let has = |r: &Object, key: &str| r.get(key).is_some_and(is_set);
        let field = |r: &Object, key: &str| r.get(key).and_then(Json::as_str).filter(|s| !s.is_empty()).map(String::from);
        if results.iter().any(|r| error(r, "login")) {
            // Sitzung abgelaufen oder beendet
            self.sign_out();
            results.clear();
        }
        let t = self.texts;
        self.local = souls.iter().cloned().collect();
        let linked = results
            .iter()
            .find(|r| has(r, "app"))
            .and_then(|r| field(r, "me"))
            .or_else(|| results.iter().filter(|r| error(r, "other soul")).find_map(|r| field(r, "soul")));
        if linked.is_some() && linked != text(&self.conf, "soul") {
            self.conf.insert("soul".into(), json!(linked));
            self.save();
        }
        let ids = |wanted: &dyn Fn(&Object) -> bool| -> BTreeSet<String> {
            results.iter().filter(|r| wanted(r)).filter_map(|r| field(r, "me")).collect()
        };
        let (gone, known) = (ids(&|r| has(r, "gone")), ids(&|r| !has(r, "err")));
        // Stand des Servers gilt, z. B. nach Neuinstallation
        let now_forgotten: BTreeSet<String> = &(forgotten - &known) | &gone;
        if now_forgotten != *forgotten {
            self.set_forgotten(&now_forgotten);
        }
        self.compare_versions(board.get("appv"));
        let n = entries(&board);
        let count = fill(t.nth("entries", usize::from(n != 1)), &[&n.to_string()]);
        let status = t.fill("ok", &[&Local::now().format("%H:%M").to_string(), &count]);
        let live: Vec<&Object> = results.iter().filter(|r| !has(r, "gone")).collect();
        let net = live.iter().any(|r| error(r, "net"));
        let others = live.iter().any(|r| error(r, "other soul"));
        let linked_here = live.iter().any(|r| has(r, "app"));
        let name_taken = live.iter().any(|r| has(r, "app") && r.get("nameOk") == Some(&Json::Bool(false)));
        let (state, detail) = if self.session().is_none() {
            let key = if self.held() { "forget_login" } else if self.rejoin_mode() { "deleted" } else { "login_needed" };
            (State::Wait, t.get(key).into())
        } else if held {
            (State::Wait, t.get("forget_login").into())
        } else if net {
            let number = live.iter().find_map(|r| field(r, "rid")).map(|rid| format!(" ({})", t.fill("err_no", &[&rid])));
            (State::Error, format!("{}{}", t.get("partial"), number.unwrap_or_default()))
        } else if live.is_empty() && !gone.is_empty() {
            (State::Wait, t.get("deleted").into())
        } else if others && !linked_here {
            (State::Error, t.get("other_soul").into())
        } else if name_taken {
            (State::Error, t.get("taken").into())
        } else if others {
            (State::Wait, format!("{} {}", t.get("app"), t.get("two_souls")))
        } else if linked_here {
            (State::Ok, format!("{} {}", t.get("app"), t.get("reload")))
        } else if !souls.is_empty() {
            (State::Wait, t.get("pending").into())
        } else {
            (State::Wait, t.get(if broken > 0 { "unreadable" } else { "nosoul" }).into())
        };
        self.last_sync = Some(Instant::now());
        if net {
            self.failed();
        } else {
            (self.fails, self.retry_at) = (0, None);
        }
        // „Bitte im Browser anmelden“ bzw. „Einen Moment“ bleibt stehen
        if !(self.signing || self.data_busy) {
            self.set_status(state, status, detail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_or_addon_needs_an_update() {
        let check = |latest, addon, needs_app| {
            let (app, addon) = outdated("2.1.1", latest, addon, needs_app);
            (app.unwrap_or_default(), addon.unwrap_or_default())
        };
        let is = |app: &str, addon: &str| (app.to_string(), addon.to_string());
        assert_eq!(check(None, None, None), is("", ""));
        assert_eq!(check(Some("0.3.0"), Some("99.0.0"), Some("2.1.1")), is("", ""));
        assert_eq!(check(None, Some(crate::NEEDS_ADDON), None), is("", ""));
        assert_eq!(check(None, Some("2.1.0"), None), is("", "2.1.0"));
        assert_eq!(check(None, Some("99.0.0"), Some("2.1.2")), is("2.1.2", ""));
        assert_eq!(check(Some("2.10.0"), Some("99.0.0"), Some("2.1.2")), is("2.10.0", ""));
        assert_eq!(check(Some("kaputt"), Some("9"), Some("x")), is("", ""));
    }

    #[test]
    fn only_real_newer_versions_are_offered() {
        assert!(version("0.10.0") > version("0.9.9") && version("1.0") > version("0.3.0"));
        for bad in ["", "1", "1.2.3.4.5", "1.x", "12345.0", "1..2", "-1.0"] {
            assert_eq!(version(bad), None, "{bad}");
        }
    }

    #[test]
    fn list_keeps_the_newest() {
        assert_eq!(newest(vec!["a".into(), "b".into(), "c".into()], 2), ["b", "c"]);
        assert_eq!(newest(vec!["a".into()], 2), ["a"]);
    }
}
