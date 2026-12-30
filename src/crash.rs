//! Abstürze festhalten: Rust-Panics gleich im Protokoll, harte Abstürze (z. B. im Grafiktreiber) in crash.txt, die beim
//! nächsten Start ins Protokoll wandert. Aufrufstellen stehen als "Modul+Abstand"; `tools/stelle.py` macht daraus mit
//! der .pdb desselben Baus Datei und Zeile.

use std::ffi::c_void;
use std::fmt::{self, Write as _};
use std::fs::{self, File};
use std::io::Write as _;
use std::panic;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, RtlCaptureStackBackTrace, SetUnhandledExceptionFilter};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
};

use crate::log;

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
static FILE: OnceLock<File> = OnceLock::new();

/// Text im Stapelspeicher: nach einem harten Absturz ist auf den Heap kein Verlass mehr.
struct Fixed {
    bytes: [u8; 4096],
    used: usize,
}

impl fmt::Write for Fixed {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.used + text.len();
        self.bytes.get_mut(self.used..end).ok_or(fmt::Error)?.copy_from_slice(text.as_bytes());
        self.used = end;
        Ok(())
    }
}

/// "Modul+Abstand", unabhängig davon, wohin Windows das Programm geladen hat.
fn place(out: &mut impl fmt::Write, address: *const c_void) -> fmt::Result {
    let mut module: HMODULE = null_mut();
    let mut path = [0u16; 260];
    // SAFETY: die Adresse wird nur nachgeschlagen, der Puffer trägt seine Länge.
    let length = unsafe {
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        GetModuleHandleExW(flags, address.cast(), &mut module);
        if module.is_null() { 0 } else { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) as usize }
    };
    let name = path[..length].rsplit(|&c| c == u16::from(b'\\')).next().unwrap_or_default();
    for c in char::decode_utf16(name.iter().copied()) {
        out.write_char(c.unwrap_or('?'))?;
    }
    write!(out, "+0x{:x}", address.addr() - module.addr())
}

fn stack(out: &mut impl fmt::Write) -> fmt::Result {
    let mut frames = [null_mut(); 40];
    // SAFETY: der Puffer fasst so viele Einträge wie angegeben.
    let count = unsafe { RtlCaptureStackBackTrace(1, frames.len() as u32, frames.as_mut_ptr(), null_mut()) };
    for &frame in &frames[..usize::from(count)] {
        out.write_char(' ')?;
        place(out, frame)?;
    }
    Ok(())
}

unsafe extern "system" fn hard_crash(info: *const EXCEPTION_POINTERS) -> i32 {
    let mut text = Fixed { bytes: [0; 4096], used: 0 };
    // SAFETY: Windows übergibt gültige Zeiger auf den Fehler.
    let record = unsafe { &*(*info).ExceptionRecord };
    // Reicht der Platz nicht, bleibt der Anfang.
    let _ = write!(text, "0x{:08x} in ", record.ExceptionCode)
        .and_then(|()| place(&mut text, record.ExceptionAddress))
        .and_then(|()| text.write_str(" |"))
        .and_then(|()| stack(&mut text));
    if let Some(mut file) = FILE.get() {
        let _ = file.write_all(&text.bytes[..text.used]);
    }
    EXCEPTION_CONTINUE_SEARCH
}

fn catch_in(folder: &Path) {
    let file = folder.join("crash.txt");
    if let Some(last) = fs::read(&file).ok().filter(|text| !text.is_empty()) {
        log::critical(format!("Harter Absturz beim letzten Mal: {}", String::from_utf8_lossy(&last)));
    }
    let _ = fs::create_dir_all(folder);
    if let Ok(file) = File::create(file) {
        let _ = FILE.set(file);
        // SAFETY: die Funktion lebt so lange wie das Programm.
        unsafe { SetUnhandledExceptionFilter(Some(hard_crash)) };
    }
}

/// Beim Start aufrufen, in jedem Prozess nur einmal.
pub fn catch() {
    panic::set_hook(Box::new(|info| {
        let mut calls = String::new();
        let _ = stack(&mut calls);
        let thread = std::thread::current();
        log::critical(format!("Absturz ({}): {info} |{calls}", thread.name().unwrap_or("Hintergrund")));
    }));
    catch_in(&log::folder());
}
