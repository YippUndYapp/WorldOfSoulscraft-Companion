//! Beide Arten von Abstürzen in einem eigenen Prozess auslösen und im Protokoll wiederfinden.

use std::process::Command;
use std::{env, fs};

use companion::crash;

const KIND: &str = "SOULSCRAFT_CRASH_TEST";

#[test]
fn crashes_reach_the_log() {
    match env::var(KIND).as_deref() {
        Ok("panic") => {
            crash::catch();
            panic!("Testfehler");
        }
        Ok("hard") => {
            crash::catch();
            // SAFETY: keine, der Absturz ist der Zweck.
            unsafe { std::ptr::without_provenance_mut::<u8>(8).write_volatile(1) };
        }
        Ok(_) => return crash::catch(),
        Err(_) => {}
    }
    let folder = env::temp_dir().join(format!("soulscraft_crash_{}", std::process::id()));
    let run = |kind: &str| {
        let exe = env::current_exe().unwrap();
        let status = Command::new(exe).arg("crashes_reach_the_log").env(KIND, kind).env("LOCALAPPDATA", &folder).output().unwrap().status;
        let text = fs::read_to_string(folder.join(r"SoulscraftApp\logs\app.log")).unwrap_or_default();
        (status.success(), text)
    };
    let (fine, text) = run("panic");
    assert!(!fine && text.contains("Testfehler") && text.contains(".exe+0x"), "{text}");
    let (fine, text) = run("hard");
    assert!(!fine && !text.contains("Harter Absturz"));
    let (fine, text) = run("next");
    let line = text.lines().last().unwrap();
    assert!(fine && line.contains("Harter Absturz") && line.contains("0xc0000005 in crash-") && line.matches("+0x").count() > 3, "{text}");
    run("next");
    assert_eq!(run("next").1.matches("Harter Absturz").count(), 1);
    fs::remove_dir_all(folder).unwrap();
}
