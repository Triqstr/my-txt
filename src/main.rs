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
}
