// Without the window, most of the page code has no caller outside the tests.
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

mod autocopy;
mod backup;
mod bookmarks;
mod docx;
mod find;
mod format;
mod help;
mod import;
mod settings;
mod spell;
mod storage;
mod sync;
mod textfile;
mod updater;

#[cfg(feature = "gui")]
mod gui;

#[cfg(feature = "gui")]
fn main() -> std::process::ExitCode {
    gui::run()
}

#[cfg(not(feature = "gui"))]
fn main() {
    eprintln!("Ward's TXT was built without its window (the \"gui\" feature).");
    eprintln!("Notes folder: {}", storage::Notebook::default_root().display());
    eprintln!("Settings file: {}", settings::config_path().display());
    eprintln!("Version {}", updater::CURRENT_VERSION);
}
