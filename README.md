# My TXT

A plain-text notes editor for Sparky Linux. Every page is a `.txt` file in
your notes folder (`~/MyTXT`), so your notes stay readable in any editor.

## Pages and sub-pages

A page's sub-pages live in a folder with the same name beside it:

    ~/MyTXT/Recipes.txt
    ~/MyTXT/Recipes/Soups.txt
    ~/MyTXT/Recipes/Soups/Tomato.txt

A link to another page is written in the text as `[[Page name]]`.
Clicking a link opens a sub-page with that name, or else a page beside
this one, or else a top-level page. If none exists, it makes a new sub-page.

## Status

Step 3 of 4: sub-pages, links, autosave, search, Back, and Settings
(fonts, dark mode, start maximized or full screen).
Coming next: a .deb package and an update checker.

## Settings

The Settings button (or Ctrl+,) lets you pick the font and size for your
text, a separate font for the menus and page list, dark mode, and whether
My TXT starts maximized or full screen. They are saved in `~/.config/my-txt/settings.conf`.
When `MYTXT_DIR` is set for testing, settings go in that folder instead
(as `.settings.conf`), so testing never changes your real settings.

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

- Ctrl+S: save now (pages also save by themselves 1.5 seconds after you stop typing)
- Ctrl+L: add a link to a sub-page at the cursor
- Ctrl+F: search all pages (Escape clears the search)
- Alt+Left: go back to the previous page
- Ctrl+Plus / Ctrl+Minus: bigger or smaller text
- F11: full screen on or off
- Ctrl+,: Settings (Escape closes it)
