# Ward's TXT

> **Alpha:** The main features work, but so far only the author has used it, so expect bugs and changes.
> Ward's TXT backs up your notes every day they change. Keep an extra copy on another drive too (Page → Backups…).

A plain-text notes editor for Sparky Linux. Every page is a `.txt` file in
your notes folder (`~/MyTXT`), so your notes stay readable in any editor.

Ward's TXT was called My TXT before version 0.5.23. The notes folder is still `~/MyTXT`
and the command and package are still `my-txt`, so nothing you already have needs to move.

## Support Ward's TXT

Ward's TXT is free. If you find it useful, you can buy me a coffee at
**https://ko-fi.com/futureflow** (there is also a heart **Donate** button in the toolbar).

## Help

The full guide to every feature is in [HELP.md](HELP.md). In the program,
click the **Help** button or press **F1** to read it. When a feature is added,
HELP.md is updated too (`cargo test` checks that every keyboard shortcut and
every setting is described there).

## Pages and sub-pages

A page's sub-pages live in a folder with the same name beside it:

    ~/MyTXT/Recipes.txt
    ~/MyTXT/Recipes/Soups.txt
    ~/MyTXT/Recipes/Soups/Tomato.txt

A link to another page is written in the text as `[[Page name]]`.
Clicking a link opens a sub-page with that name, or else a page beside
this one, or else a top-level page. If none exists, it makes a new sub-page.

## Bookmarks

A bookmark marks a place inside a page, and you can link to it from any page:

- **Bookmark → Place a bookmark here…** (Ctrl+B) puts `{#Name}` at the cursor.
- **Bookmark → Link to a bookmark…** (Ctrl+K) lists the bookmarks in all your
  pages and puts a link to the one you pick, `[[#Name]]`, at the cursor.

Clicking the link opens the page at that place. The link still works after the
page is renamed, or after the bookmark is moved to another page.

## Titles and text sizes

- **Title** makes the line a title (Ctrl+1), heading (Ctrl+2) or small heading (Ctrl+3),
  or normal text again (Ctrl+0). In the file such a line starts with `# `, `## ` or `### `.
- **Size** makes the highlighted words any size from 6 to 72 points, or a step
  bigger (Ctrl+>) or smaller (Ctrl+<). In the file they are written `{size 24}like this{/size}`.

These marks, and `{#bookmarks}`, are kept out of sight. **Ctrl+M** (or **Show marks** in Settings) shows them, small and gray.

## Rename and delete pages

Use the **Page** button, or right-click a page in the list:

- **Rename page…** (F2) renames the page. Its sub-pages move with it, and
  every `[[link]]` to it in your other pages is updated to the new name.
- **Delete page…** deletes the page and all its sub-pages, after asking.
  They are moved to the hidden `.trash` folder inside your notes folder
  (`~/MyTXT/.trash`), in a folder named by date and time, so you can get
  them back by moving the files back by hand.
- **Empty trash…** deletes everything in `.trash` for good, after asking.

## Backups

Ward's TXT backs up all your notes by itself, once on every day they have changed, to
`~/MyTXT-backups`. Each backup is a normal .zip file named by date and time, with your
pages in it as `.txt` files. **Page → Backups…** shows them, and there you can:

- choose a folder on another drive that gets a copy of each backup (if the drive is not
  connected, the newest one is copied later),
- make one right now, and
- **Restore…** one. Your notes as they are then are backed up first and moved to the trash.

You choose how many are kept: at first the newest 14 and one a month for 12 months.
Older ones are deleted when a new one is made, or never, if you switch that off.

## Spell check

Misspelled words get a red wavy underline. Right-click one to pick a
suggestion or to **Add to dictionary**. Your added words are kept in
`~/.config/my-txt/words.txt` (one word per line, which you can edit).

Settings has a **Spell check** switch and a **Spelling language** list.
Ward's TXT uses the same Hunspell dictionaries as LibreOffice and Firefox.
English (US) is installed with the .deb when possible; for other languages
install their package, for example:

    sudo apt install hunspell-en-gb hunspell-de-de hunspell-fr

Words inside `[[links]]`, `{#bookmarks}` and `{size 24}` marks, web addresses, and words with numbers are not checked.

## Open other .txt files

The **Open** button (Ctrl+O) opens any text file on your computer, not just
pages in `~/MyTXT`. You can also right-click a .txt file in your file manager
and choose **Open With → Ward's TXT**, or run `my-txt path/to/file.txt`.
The file is edited and saved where it is. A file inside your notes folder
opens as that page.

Older Latin-1 files are saved back the same way, inside or outside `~/MyTXT`,
so letters like é are kept.

## Import .txt files and Word documents as pages

**Page → Import files…** (Ctrl+I) copies one or more .txt or .docx files into your
notes. You choose the page they go under, and each file's name becomes the
name of its page. The original files are not changed, and an existing page is
never replaced (a second `List` becomes `List (2)`).

Word documents, and Google Docs downloaded as .docx, keep their text, headings, lists,
tables, bookmarks and links. Title and Heading 1 become a title (`# `), Heading 2 a
heading (`## `), and deeper ones and Subtitle a small heading (`### `). A bookmark is named after the words it stands in
front of, such as `{#Oven times}`, and links to it become `[[#Oven times]]`.
Links from one document to a bookmark or heading in another work once both are
imported, together or one by one.
Pictures, comments and formatting are left out.

## Read your notes on an Android phone

`android/` holds a separate app, the Ward's TXT viewer. It shows your notes on an Android
phone (Android 7 or newer), with working `[[links]]` and `{#bookmarks}`, search and dark mode.
It only reads.

**Phone sync** brings the notes there over your own Wi-Fi: choose Page > Phone sync on the
computer, switch it on, and type the connection code on the phone once. After that the
phone gets what changed each time you open the app, while Ward's TXT is open on the computer.
It is off by default, encrypted, and goes straight from the computer to the phone without
the internet. `src/sync.rs` describes how it works. You can also copy the `MyTXT`
folder to the phone yourself and choose it in the app.

To build it on Debian or Ubuntu, without Android Studio:

    sudo apt install default-jdk-headless aapt dalvik-exchange zipalign apksigner android-sdk-platform-23
    android/build.sh    # makes android/build/my-txt-viewer-<version>.apk

If Google's Android tools are in `~/Android/Sdk`, the script uses those, and
`default-jdk-headless` is the only package you need.

To test it on the computer:

    sudo apt install nodejs default-jdk-headless libandroid-json-java
    android/test.sh

Android installs an update only if it is signed with the same key as the app already
on the phone. `android/build.sh` says how to give it that key. Never commit the key.

## If another program changes the same page

Ward's TXT checks the file before every save. If another program changed it:

- With nothing unsaved in Ward's TXT, it shows the new text when you come back to its window.
- With unsaved typing, it asks whether to **Keep my text** or **Use the other text**.
  The one you don't keep is put in `~/MyTXT/.trash`, so neither is lost.

## Selecting text with Ctrl and Alt

- Click where the text starts, then hold **Ctrl** and click (or double-click)
  where it ends.
- Or click where it ends, then hold **Alt** and click (or double-click) where it starts.
- With no starting click, **Ctrl**+double-click selects from the left margin
  to the click, and **Alt**+double-click from the click to the right margin.

## Find and replace

**Page → Find and replace…** (Ctrl+H) opens a bar above the text to find words in the
open page and change them, one at a time or all at once, with **Match case** and
**Whole words**. Ctrl+Z takes it back. Names in links are left alone, so links keep working.

## Copy text by highlighting it

Turn on **Copy highlighted text** in Settings, and text you highlight in a
page is copied as soon as you let go, without Ctrl+C. It is off to begin with.

## Project status

Version 0.5: sub-pages, links, bookmarks, autosave, search, find and replace, Back, Settings
(fonts, dark mode, start maximized or full screen), a .deb package with
an icon and menu entry, Check for updates, opening any .txt file,
importing .txt files and Word documents as pages, automatic backups,
Ctrl/Alt click selecting, and copying text by highlighting it.

Ward's TXT is **alpha**. I have used it every day for my own notes since I made it
in December 2026, but nobody else has tried it yet. A version number starting
with 0 means the app is not finished: features and settings may still change
from one version to the next.

### Goals before 1.0

- Done in December 2026: Check for updates installed a real new release (0.5.3) from start to finish.
- Have other people use it, and fix the serious bugs they find.

### Back up your notes

Ward's TXT makes backups in `~/MyTXT-backups` (see Backups above). That folder is on the same
drive as your notes, so also choose a folder on another drive for the extra copy.
Files you opened from other folders are not in the backups, so back those up separately.

### Report a bug

Open an issue at https://github.com/Triqstr/my-txt/issues. Say which version you
have (`dpkg -s my-txt` shows it), what you did, and what happened. Don't include private notes.

## How this was made

I am not a programmer by background. The code was written with the help of an
AI assistant (Claude, by Anthropic). I direct the design and test the app.
Bug reports and code reviews are welcome.

## Install

Ward's TXT runs on Sparky Linux and other Debian-based systems with GTK 4
(Sparky 8 / Debian 13 "trixie" or newer is recommended).

### Option 1: from a GitHub release (easiest)

1. Open https://github.com/Triqstr/my-txt/releases
2. Under the newest release, download `my-txt_<version>-1_amd64.deb`.
3. Install it. Either double-click the file and choose Install, or run:

       sudo apt install ~/Downloads/my-txt_*_amd64.deb

   `apt` also installs anything Ward's TXT needs (GTK 4, curl, pkexec, an English dictionary).

### Option 2: build it yourself from the source code

1. Install the build tools (one time):

       sudo apt install build-essential pkg-config libgtk-4-dev curl pkexec hunspell-en-us git

2. Install Rust from https://rustup.rs (one time; Debian's own Rust may be too old):

       curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

   Then close the terminal and open a new one.

3. Install the .deb builder (one time):

       cargo install cargo-deb

4. Get the code and build the package:

       git clone https://github.com/Triqstr/my-txt.git
       cd my-txt
       cargo deb --locked

5. Install it:

       sudo apt install ./target/debian/my-txt_*_amd64.deb

### After installing

- Start Ward's TXT from the applications menu (under Accessories or Utilities),
  or type `my-txt` in a terminal.
- Your notes are in `~/MyTXT`; your settings are in `~/.config/my-txt/settings.conf`.
- Updates: Settings → Check for updates.

### Uninstall

    sudo apt remove my-txt

This removes the program only. Your notes in `~/MyTXT`, your backups and your settings
are kept; delete those folders yourself if you want them gone.

## Updates

Settings → Check for updates looks at the releases on
https://github.com/Triqstr/my-txt/releases (the repository must be public).
If one is newer than the running version, Install downloads its .deb and
installs it; a box asks for your password.

There are two kinds of release:

- **Finished versions** (tags like `v0.4.1`), made from `master`.
  Everyone gets these.
- **Test versions** (tags like `v0.4.1-beta.1`, marked "Set as a pre-release"
  on GitHub), made from `Develop`. Only people who switch on
  Settings → Get test versions get these.

A test version always comes before the finished version with the same
numbers: 0.4.1-beta.1 → 0.4.1-beta.2 → 0.4.1. So a tester moves on to the
finished 0.4.1 automatically when it is published.

### Publishing a test version (from Develop)

1. On `Develop`, set `version` in Cargo.toml to a test version, such as
   `0.4.1-beta.1`, and run `cargo build`.
2. Build the .deb: `cargo deb --locked`
   (the file is named like `my-txt_0.4.1~beta.1-1_amd64.deb`).
3. Commit and push Develop, then tag and push the tag:
   `git tag v0.4.1-beta.1 -m "Test 0.4.1-beta.1"` and `git push origin v0.4.1-beta.1`.
4. On GitHub: Releases → Draft a new release → choose the tag → attach the
   .deb → tick **Set as a pre-release** → Publish.

### Publishing a finished version (from master)

1. On `Develop`, set `version` in Cargo.toml to the finished number, such as
   `0.4.1`, run `cargo build`, and commit.
2. Merge Develop into master and push master.
3. Build the .deb: `cargo deb --locked`.
4. Tag and push the tag: `git tag v0.4.1 -m "Release 0.4.1"` and `git push origin v0.4.1`.
5. On GitHub: Releases → Draft a new release → choose the tag → attach
   `target/debian/my-txt_0.4.1-1_amd64.deb` → leave "pre-release" unticked → Publish.

The tag must match the version in Cargo.toml, and the .deb file name must
end in `_amd64.deb`.

## Settings

The Settings button (or Ctrl+,) lets you pick the font and size for your
text, a separate font for the menus and page list, dark mode, and whether
Ward's TXT starts maximized or full screen. They are saved in `~/.config/my-txt/settings.conf`.
When `MYTXT_DIR` is set for testing, settings go in that folder instead
(as `.settings.conf`), so testing never changes your real settings.

## Build

    sudo apt install build-essential pkg-config libgtk-4-dev curl pkexec hunspell-en-us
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

- F1: Help
- Ctrl+S: save now (pages also save by themselves about every 1.5 seconds while you type)
- Ctrl+I: import .txt files and Word documents as pages
- Ctrl+L: add a link to a sub-page at the cursor
- Ctrl+B: place a bookmark at the cursor
- Ctrl+K: link to a bookmark
- F2: rename the page
- Ctrl+F: search all pages (Escape clears the search)
- Ctrl+H: find and replace in the open page (F3: next, Shift+F3: previous, Escape closes it)
- Alt+Left: go back to the previous page
- Ctrl+Plus / Ctrl+Minus: bigger or smaller text
- F11: full screen on or off
- Ctrl+,: Settings (Escape closes it)

## License

Ward's TXT is free and open source, under your choice of either:

- the MIT License ([LICENSE-MIT](LICENSE-MIT)), or
- the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)).

This is the usual licensing for Rust projects.

Unless you say otherwise, any contribution you submit for inclusion in
Ward's TXT is licensed under the same two licenses, without any extra terms.
