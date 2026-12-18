// Without the window, most of the page code has no caller outside the tests.
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

mod settings;
mod storage;

#[cfg(feature = "gui")]
mod gui;

#[cfg(feature = "gui")]
fn main() -> std::process::ExitCode {
    gui::run()
}

#[cfg(not(feature = "gui"))]
fn main() {
    eprintln!("My TXT was built without its window (the \"gui\" feature).");
    eprintln!("Notes folder: {}", storage::Notebook::default_root().display());
    eprintln!("Settings file: {}", settings::config_path().display());
}
