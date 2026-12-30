//! World of Soulscraft Begleit-App.
//!
//! Ablauf (nach jedem /reload oder Logout, wenn WoW die Speicherdatei schreibt):
//!   1. SavedVariables lesen (nur lesen, nie ausführen): eigene Seele + bekannte Einträge anderer
//!   2. hochladen (nur angemeldet): eigener Eintrag, Einträge der Koop-Partner, Besitz-Nachweis
//!   3. Bestenliste + Bekanntmachung holen und als ServerData.lua in den Addon-Ordner legen
//!
//! Der geheime Schlüssel der Seele verlässt den PC nie. Für die Erstbindung geht ein Glied der eigenen Kette mit,
//! das 1024 Versionen in der Zukunft liegt und darum noch nie im Spiel gezeigt wurde.

pub mod app;
pub mod board;
pub mod crash;
pub mod desktop;
pub mod folders;
pub mod log;
pub mod login;
pub mod lua;
pub mod net;
pub mod reports;
pub mod run;
pub mod saves;
pub mod sync;
pub mod texts;
pub mod theme;
pub mod tray;
pub mod ui;
pub mod update;

/// Eigene Nummer der App, unabhängig von der des Addons.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Älteste Addon-Version, mit der diese App arbeitet. Das Addon nennt seine App-Version als `## X-Needs-App` in der .toc.
pub const NEEDS_ADDON: &str = "2.1.1";
