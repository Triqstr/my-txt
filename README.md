# My TXT

A plain-text notes editor for Sparky Linux. Every page is a `.txt` file in
your notes folder (`~/MyTXT`), so your notes stay readable in any editor.

## Status

Step 1 of 4: a page list, an editor, new pages, and saving.
Coming next: sub-pages and links, autosave, search, fonts, dark mode,
a .deb package and an update checker.

## Build

    sudo apt install build-essential pkg-config libgtk-4-dev
    cargo build

Rust comes from https://rustup.rs (Debian's own rustc may be too old).

## Run

    cargo run

To try it without touching your real notes, point it at a scratch folder:

    MYTXT_DIR=/tmp/mytxt-test ./target/debug/my-txt

## Test

    cargo test                          # with the window code
    cargo test --no-default-features    # storage only, no GTK needed
    cargo build --release --locked

## Keys

- Ctrl+S: save the page (it also saves when you switch pages or close the window)
