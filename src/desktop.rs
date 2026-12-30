//! Windows-Einbindung: Hell/Dunkel, Autostart, zweiter Start, laufendes WoW, Links öffnen.
//!
//! Autostart: ein Eintrag unter HKEY_CURRENT_USER\...\Run (nur für den eigenen Benutzer, keine Admin-Rechte). Die App
//! startet dann mit --tray direkt im Infobereich.

use std::env;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE, RECT, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::System::Threading::{CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForMultipleObjects};
use windows_sys::Win32::UI::Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MB_ICONERROR,
    MB_OK, MessageBoxW, SM_CXSMICON, SPI_GETWORKAREA, SW_SHOWNORMAL, SendMessageW, SystemParametersInfoW, WM_SETICON,
};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_NAME: &str = "SoulscraftCompanion";
const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Wow.exe, WowClassic.exe, Testclients (WowT, WowB), Wow-64.exe; nicht WowUp.exe oder WowVoiceProxy.exe
static WOW_EXE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^wow(?:classic)?[tb]?(?:-(?:64|arm64))?\.exe$").expect("fester Ausdruck"));
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]+)""#).expect("fester Ausdruck"));

/// Nullterminierter UTF-16-Text für Windows.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn folder_from(variable: &str) -> Option<PathBuf> {
    env::var_os(variable).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Ordner der Einstellungen, auch bei der früheren Python-Fassung dieser App.
pub fn roaming_data() -> PathBuf {
    folder_from("APPDATA").or_else(|| folder_from("USERPROFILE")).unwrap_or_default().join("SoulscraftApp")
}

/// Ordner für Protokoll und Sicherungen.
pub fn local_data() -> PathBuf {
    folder_from("LOCALAPPDATA").map_or_else(roaming_data, |f| f.join("SoulscraftApp"))
}

/// Hat Windows für Apps den dunklen Modus eingestellt?
pub fn system_prefers_dark() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(PERSONALIZE_KEY)
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
        .is_ok_and(|light| light == 0)
}

/// Eigene Kennung für die Taskleiste. Muss vor dem ersten Fenster laufen.
pub fn set_app_id() {
    let id = wide("YippUndYapp.Soulscraft.Companion");
    // SAFETY: nullterminierter Text.
    unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}

/// Nutzbare Bildschirmhöhe ohne Taskleiste, in Bildpunkten.
pub fn work_height() -> Option<f32> {
    let mut area = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: `area` ist der Puffer, den SPI_GETWORKAREA erwartet.
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0) };
    (ok != 0).then_some((area.bottom - area.top) as f32)
}

/// Symbol in genau der gezeichneten Größe setzen: 24 px für die Taskleiste, klein für den Titel, je nach Skalierung.
pub fn set_window_icon(window: isize, scale: f32) {
    // SAFETY: lädt das Symbol 1 dieser Exe; Windows gibt es mit dem Prozess frei.
    unsafe {
        let module = GetModuleHandleW(null());
        for (which, size) in [(ICON_BIG, (24.0 * scale).round() as i32), (ICON_SMALL, GetSystemMetrics(SM_CXSMICON))] {
            let icon = LoadImageW(module, std::ptr::without_provenance(1), IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(window as HWND, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

/// Meldung ohne eigenes Fenster, wenn die Oberfläche nicht startet.
pub fn error_box(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    // SAFETY: nullterminierte Texte.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
}

/// Link oder Ordner mit dem Standardprogramm öffnen.
pub fn open(target: &str) {
    let (verb, target) = (wide("open"), wide(target));
    // SAFETY: nullterminierte Texte.
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// Windows-Fassung für Fehlerberichte.
pub fn windows_version() -> String {
    let mut info = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    // SAFETY: die Größe steht im ersten Feld.
    unsafe { RtlGetVersion(&mut info) };
    format!("Windows {}.{}.{}", info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
}

/// Läuft WoW? Im Zweifel ja.
pub fn wow_running() -> bool {
    // SAFETY: der Eintrag trägt seine Größe, der Griff wird geschlossen.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return true;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more && !found {
            let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            found = is_wow(&String::from_utf16_lossy(&entry.szExeFile[..length]));
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        found
    }
}

pub fn is_wow(exe: &str) -> bool {
    WOW_EXE.is_match(exe)
}

/// Eintrag im Autostart unter einem festen Namen.
pub struct Autostart {
    name: &'static str,
    command: String,
}

impl Autostart {
    pub fn new(name: &'static str) -> Self {
        let exe = env::current_exe().unwrap_or_default();
        Self { name, command: format!("\"{}\" --tray", exe.display()) }
    }

    fn value(&self) -> Option<String> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).ok()?.get_value(self.name).ok()
    }

    /// Nur wahr, wenn der Eintrag genau diese App startet (nicht eine andere Kopie).
    pub fn enabled(&self) -> bool {
        self.value().as_deref() == Some(&self.command)
    }

    /// Zeigt der Eintrag auf eine Datei, die es nicht mehr gibt (App verschoben)?
    pub fn stale(&self) -> bool {
        self.value().is_some_and(|v| v != self.command && !QUOTED.captures_iter(&v).all(|c| Path::new(&c[1]).is_file()))
    }

    pub fn set(&self, on: bool) -> std::io::Result<()> {
        // auf einem frischen Windows gibt es den Schlüssel noch nicht
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?;
        if on {
            return key.set_value(self.name, &self.command);
        }
        match key.delete_value(self.name) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Was ein weiterer Start von der laufenden App will.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wish {
    /// das Fenster nach vorne holen
    Show,
    /// beenden (`--quit`, vom Setup und beim Deinstallieren)
    Quit,
}

/// Signale an die laufende App. Solange es sie gibt, läuft sie.
pub struct Signals([HANDLE; 2]);

// SAFETY: Ereignis-Griffe dürfen aus jedem Thread benutzt werden.
unsafe impl Send for Signals {}

fn signal_name(name: &str, wish: Wish) -> Vec<u16> {
    wide(&format!("{name}_{wish:?}"))
}

/// false, wenn es das Signal nicht gibt.
fn send(name: &str, wish: Wish) -> bool {
    // SAFETY: nullterminierter Name; der Griff wird hier geschlossen.
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, signal_name(name, wish).as_ptr());
        if event.is_null() {
            return false;
        }
        SetEvent(event);
        CloseHandle(event);
        true
    }
}

fn running(name: &str) -> bool {
    // SAFETY: nullterminierter Name; der Griff wird hier geschlossen.
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, signal_name(name, Wish::Show).as_ptr());
        !event.is_null() && CloseHandle(event) != 0
    }
}

/// Beendet die laufende App. true, sobald keine mehr läuft.
pub fn quit_running(name: &str, patience: Duration) -> bool {
    let start = Instant::now();
    if !send(name, Wish::Quit) {
        return !running(name);
    }
    while running(name) {
        if start.elapsed() > patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

impl Signals {
    /// None: die App läuft schon und zeigt jetzt ihr Fenster. Anlegen und Prüfen ist ein Schritt, zwei schnelle Starts
    /// gewinnen nie beide.
    pub fn claim(name: &str) -> Option<Self> {
        // SAFETY: nullterminierte Namen; die Griffe bleiben bis zum Prozessende offen oder werden hier geschlossen.
        unsafe {
            let show = CreateEventW(null(), 0, 0, signal_name(name, Wish::Show).as_ptr());
            if !show.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(show);
                CloseHandle(show);
                return None;
            }
            Some(Self([show, CreateEventW(null(), 0, 0, signal_name(name, Wish::Quit).as_ptr())]))
        }
    }

    /// Wartet höchstens so lange auf den Wunsch eines weiteren Starts.
    pub fn wait(&self, time: Duration) -> Option<Wish> {
        if self.0.iter().any(|event| event.is_null()) {
            std::thread::sleep(time);
            return None;
        }
        // SAFETY: beide Griffe sind gültig.
        match unsafe { WaitForMultipleObjects(2, self.0.as_ptr(), 0, time.as_millis() as u32) } {
            WAIT_OBJECT_0 => Some(Wish::Show),
            n if n == WAIT_OBJECT_0 + 1 => Some(Wish::Quit),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wow_is_recognised_and_its_helpers_are_not() {
        for exe in ["Wow.exe", "WowClassic.exe", "WowT.exe", "WowB.exe", "Wow-64.exe", "Wow-ARM64.exe", "WowClassicT.exe"] {
            assert!(is_wow(exe), "{exe}");
        }
        for exe in ["WowUp.exe", "WowUp-CF.exe", "WowVoiceProxy.exe", "World of Warcraft Launcher.exe"] {
            assert!(!is_wow(exe), "{exe}");
        }
    }

    #[test]
    fn a_later_start_can_show_or_quit_the_app() {
        let name = "SoulscraftCompanionSignalTest";
        assert!(quit_running(name, Duration::ZERO));
        let app = Signals::claim(name).unwrap();
        assert!(Signals::claim(name).is_none());
        assert_eq!(app.wait(Duration::ZERO), Some(Wish::Show));
        assert!(!quit_running(name, Duration::ZERO));
        assert_eq!(app.wait(Duration::ZERO), Some(Wish::Quit));
        assert_eq!(app.wait(Duration::ZERO), None);
    }

    #[test]
    fn autostart_entry() {
        let entry = Autostart::new("SoulscraftCompanionTest");
        entry.set(true).unwrap();
        assert!(entry.enabled() && !entry.stale());
        let moved = Autostart { name: entry.name, command: "\"C:\\weg\\App.exe\" --tray".into() };
        moved.set(true).unwrap();
        assert!(!entry.enabled() && entry.stale());
        entry.set(false).unwrap();
        entry.set(false).unwrap();
        assert!(entry.value().is_none());
    }
}
