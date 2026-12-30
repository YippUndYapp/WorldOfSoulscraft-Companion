//! World of Soulscraft Begleit-App.

#![windows_subsystem = "windows"]

fn main() {
    companion::run::run(companion::app::Setup::default());
}
