//! The Ward's TXT window: page list on the left, the page text on the right.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gtk4 as gtk;
use gtk::gio;
use gtk::glib;
use gtk::pango;
use gtk::prelude::*;

use crate::autocopy;
use crate::backup::{self, Backup, CopyOutcome, Keep, Outcome};
use crate::bookmarks;
use crate::find;
use crate::format;
use crate::help::{self, DONATE_URL};
use crate::settings::{self, FontParts, Settings};
use crate::spell::{self, Speller};
use crate::storage::{self, LoadedPage, Notebook, HOME_PAGE};
use crate::sync;
use crate::textfile::{self, Encoding, SaveOutcome};
use crate::updater::{self, CheckResult};

const APP_ID: &str = "io.github.Triqstr.MyTXT";

/// How long after a change the page is saved by itself. The clock starts at the first
/// change that isn't saved yet, so while you keep typing it saves again and again.
const AUTOSAVE_DELAY: Duration = Duration::from_millis(1500);

/// How many pages the Back button remembers.
const HISTORY_LIMIT: usize = 50;

/// How soon after the start Ward's TXT looks if a backup is due, and how often after that.
const FIRST_BACKUP_CHECK: Duration = Duration::from_secs(3);
const BACKUP_CHECK: Duration = Duration::from_secs(10 * 60);

/// How long Back up now can't be clicked after it has said what it did.
const BACK_UP_AGAIN: Duration = Duration::from_millis(1500);

/// True while a backup is being made or put back, so there is only one at a time.
static BACKUP_BUSY: AtomicBool = AtomicBool::new(false);

/// What the window is showing right now.
struct State {
    notebook: Notebook,
    /// The page in the editor (its id, such as `Recipes/Soups`), or for a file from
    /// outside the notes folder, its full path (such as `/home/john/list.txt`).
    current: Option<String>,
    /// How the open page or file is stored on disk, so it is saved back the same way.
    encoding: Encoding,
    /// What the open file held when we last read or saved it (`None`: no file yet).
    /// If the file holds something else, another program has changed it.
    on_disk: Option<Vec<u8>>,
    /// True when the editor has changes that are not saved yet.
    dirty: bool,
    /// True while we fill the editor from a file, so that doesn't count as a change.
    loading: bool,
    /// True while an autosave is waiting to happen.
    autosave_pending: bool,
    /// Pages visited before this one, for the Back button.
    history: Vec<String>,
}

/// The Find and replace bar above the text.
struct FindBar {
    bar: gtk::Grid,
    query: gtk::Entry,
    with: gtk::Entry,
    match_case: gtk::CheckButton,
    whole_words: gtk::CheckButton,
    count: gtk::Label,
    previous: gtk::Button,
    next: gtk::Button,
    replace: gtk::Button,
    replace_all: gtk::Button,
    close: gtk::Button,
    /// Yellow behind every place where the words are.
    tag: gtk::TextTag,
    /// Orange behind the one that is highlighted now.
    current_tag: gtk::TextTag,
    /// Those places, in order. Empty while the bar is closed.
    matches: RefCell<Vec<find::Match>>,
    /// The match we went to last: (start, end). Highlighting words in a box of the bar takes
    /// the highlight off the page (GTK allows only one), so that can't be relied on.
    went_to: Cell<(i32, i32)>,
    /// Where typing in the Find box starts looking.
    from: Cell<i32>,
    /// How many of the newest changes were made by Replace, so Ctrl+Z in the bar takes those back.
    replaced: Cell<u32>,
}

struct Ui {
    window: gtk::ApplicationWindow,
    list: gtk::ListBox,
    text_view: gtk::TextView,
    buffer: gtk::TextBuffer,
    link_tag: gtk::TextTag,
    /// Colour for bookmarks, written {#Name}.
    bookmark_tag: gtk::TextTag,
    /// Small and gray, for the `#` of a title and for {size 24} and {/size}.
    marker_tag: gtk::TextTag,
    /// Takes marks out of sight. They stay in the text.
    hidden_tag: gtk::TextTag,
    /// True while Ward's TXT itself changes the text (also for Undo), so that is done exactly as asked.
    own_edit: Cell<bool>,
    /// The looks of titles, headings and small headings: for the whole line (bold, with
    /// some room above it), and for its words (bigger).
    heading_tags: [(gtk::TextTag, gtk::TextTag); 3],
    /// Red wavy underline for misspelled words.
    spell_tag: gtk::TextTag,
    /// The loaded dictionary, when spell check is on and one is installed.
    speller: RefCell<Option<Speller>>,
    /// True while the "changed by another program" question is showing.
    conflict_open: Cell<bool>,
    /// True while a spelling re-check is waiting to happen.
    spell_pending: std::cell::Cell<bool>,
    /// The misspelled word that was right-clicked: (start, end, word).
    spell_target: RefCell<Option<(i32, i32, String)>>,
    /// Where the text was last clicked: the start (or end) for Ctrl+click / Alt+click selecting.
    select_mark: gtk::TextMark,
    /// The Open file window while it is showing (GTK closes it if nothing holds on to it).
    #[allow(deprecated)]
    file_chooser: RefCell<Option<gtk::FileChooserNative>>,
    /// The page shown by the last import, and the page it was put under (`None`: the top).
    last_import: RefCell<Option<(String, Option<String>)>>,
    /// Files from outside the notes folder that stay open as tabs until closed.
    open_files: RefCell<Vec<String>>,
    /// Where that list is kept between runs.
    open_files_path: std::path::PathBuf,
    /// The row of tabs above the text, and the strip that holds it (hidden when empty).
    tabs_box: gtk::Box,
    tabs_bar: gtk::ScrolledWindow,
    /// Pages whose sub-pages are folded away in the page list.
    collapsed: RefCell<std::collections::HashSet<String>>,
    /// True while `select_mark` counts: from a plain click until the next key press.
    mark_active: Cell<bool>,
    /// The day of the last look at whether a backup was due, such as `2026-12-28`.
    backup_checked: RefCell<String>,
    /// True once a window has told about a backup that went wrong, so it doesn't keep coming back.
    backup_trouble_told: Cell<bool>,
    /// Shows the newest facts, and a message, in the Backups window while it is open.
    backups_refresh: RefCell<Option<Rc<dyn Fn(&str)>>>,
    /// Answers your phone while phone sync is on (see sync.rs).
    phone_server: RefCell<Option<sync::Server>>,
    /// Why phone sync could not start, or empty.
    phone_trouble: RefCell<String>,
    /// When a phone last got the notes since Ward's TXT started, in words, or empty.
    phone_last: RefCell<String>,
    /// Shows the newest facts in the Phone sync window while it is open.
    phone_refresh: RefCell<Option<Rc<dyn Fn()>>>,
    /// True once dark mode has been set (on or off) by Ward's TXT.
    dark_applied: std::cell::Cell<bool>,
    search: gtk::SearchEntry,
    find: FindBar,
    back_button: gtk::Button,
    status: gtk::Label,
    state: RefCell<State>,
    settings: RefCell<Settings>,
    settings_path: std::path::PathBuf,
    /// The CSS that sets the fonts.
    css: gtk::CssProvider,
}

thread_local! {
    /// The window's state, once the window is made (there is only ever one window).
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

pub fn run() -> ExitCode {
    // HANDLES_OPEN: `my-txt file.txt`, and "Open With Ward's TXT" in the file manager,
    // open that file. If Ward's TXT is already running, the file opens in that window.
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_activate(build_window);
    app.connect_open(|app, files, _| {
        build_window(app);
        let Some(ui) = UI.with(|u| u.borrow().clone()) else { return };
        for file in files {
            match file.path() {
                Some(path) => ui.open_file(&path),
                None => ui.set_status(&format!("Only files on this computer can be opened ({})", file.uri())),
            }
        }
    });
    if app.run() == glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// A small popup with a text box and a button, used for "New page" and "Add link".
fn name_popover(placeholder: &str, button_label: &str) -> (gtk::Popover, gtk::Entry, gtk::Button) {
    let entry = gtk::Entry::builder().placeholder_text(placeholder).width_chars(24).build();
    let button = gtk::Button::with_label(button_label);
    button.add_css_class("suggested-action");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&entry);
    row.append(&button);
    let popover = gtk::Popover::builder().child(&row).build();
    (popover, entry, button)
}

fn build_window(app: &gtk::Application) {
    // The icon installed by the .deb (my-txt.svg, renamed to the app id).
    // GTK is running by now, which this call needs.
    gtk::Window::set_default_icon_name(APP_ID);

    // Only one window: a second launch just brings the first one forward.
    if let Some(win) = app.active_window() {
        win.present();
        return;
    }

    let root = Notebook::default_root();
    let notebook = match Notebook::open(&root) {
        Ok(nb) => nb,
        Err(e) => {
            eprintln!("Ward's TXT: can't open notes folder {}: {e}", root.display());
            app.quit();
            return;
        }
    };

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Ward's TXT")
        .default_width(1000)
        .default_height(650)
        .build();

    // ---- Toolbar ----
    // Left: Back, New page, Open file, Title, Size, Add link, Bookmark, Page.   Right: Search, Save, Donate, Help, Settings.
    // It sits inside the window (not in the title bar), so it stays visible in full screen
    // and the desktop's own title bar shows the page name.
    let toolbar = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(6)
        .margin_end(6)
        .build();
    let settings_button = gtk::Button::builder()
        .icon_name("preferences-system-symbolic")
        .tooltip_text("Settings (Ctrl+,)")
        .action_name("win.settings")
        .build();
    let back_button = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text("Back (Alt+Left)")
        .action_name("win.back")
        .sensitive(false)
        .build();
    let new_button = gtk::MenuButton::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("New top-level page")
        .build();
    let title_button = gtk::MenuButton::builder()
        .label("Title")
        .tooltip_text("Make this line a title or heading (Ctrl+1, Ctrl+2, Ctrl+3), or normal text (Ctrl+0)")
        .build();
    let size_button = gtk::MenuButton::builder()
        .label("Size")
        .tooltip_text("Change the size of the highlighted text")
        .build();
    let link_button = gtk::MenuButton::builder()
        .label("Add link")
        .tooltip_text("Add a link to a sub-page (Ctrl+L)")
        .build();
    let bookmark_button = gtk::MenuButton::builder()
        .label("Bookmark")
        .tooltip_text("Mark a place in this page (Ctrl+B), or link to a marked place (Ctrl+K)")
        .build();
    let open_button = gtk::Button::builder()
        .icon_name("document-open-symbolic")
        .tooltip_text("Open any .txt file on your computer (Ctrl+O)")
        .action_name("win.open-file")
        .build();
    let page_button = gtk::MenuButton::builder()
        .label("Page")
        .tooltip_text("Rename or delete this page, find and replace, import files, backups, phone sync, or empty the trash")
        .build();
    let save_button = gtk::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Save now (Ctrl+S). Pages also save by themselves as you type.")
        .action_name("win.save")
        .build();
    // Donate: a heart and the word, so it is easy to see.
    let donate_content = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    donate_content.append(&gtk::Image::from_icon_name("emblem-favorite-symbolic"));
    donate_content.append(&gtk::Label::new(Some("Donate")));
    let donate_button = gtk::Button::builder()
        .child(&donate_content)
        .tooltip_text(format!("Support Ward's TXT: opens {DONATE_URL} in your web browser"))
        .action_name("win.donate")
        .build();
    donate_button.add_css_class("mytxt-donate");
    let help_button = gtk::Button::builder()
        .label("Help")
        .tooltip_text("Help for every feature (F1)")
        .action_name("win.help")
        .build();
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search all pages (Ctrl+F)")
        // May get narrower than it likes to be, so the toolbar still fits a small window.
        .width_chars(8)
        .max_width_chars(24)
        .build();
    let spacer = gtk::Box::builder().hexpand(true).build();
    for w in [
        back_button.upcast_ref::<gtk::Widget>(),
        new_button.upcast_ref(),
        open_button.upcast_ref(),
        title_button.upcast_ref(),
        size_button.upcast_ref(),
        link_button.upcast_ref(),
        bookmark_button.upcast_ref(),
        page_button.upcast_ref(),
        spacer.upcast_ref(),
        search.upcast_ref(),
        save_button.upcast_ref(),
        donate_button.upcast_ref(),
        help_button.upcast_ref(),
        settings_button.upcast_ref(),
    ] {
        toolbar.append(w);
    }

    let (new_popover, new_entry, new_create) = name_popover("New page name", "Create");
    new_button.set_popover(Some(&new_popover));
    let (link_popover, link_entry, link_add) = name_popover("Sub-page name", "Add link");

    // "Page" menu: rename or delete the page that is open, import files, backups, phone sync, and empty the trash.
    let page_menu = gio::Menu::new();
    page_menu.append(Some("Rename page…"), Some("win.rename-page"));
    page_menu.append(Some("Delete page…"), Some("win.delete-page"));
    let find_section = gio::Menu::new();
    find_section.append(Some("Find and replace…"), Some("win.find-replace"));
    page_menu.append_section(None, &find_section);
    let import_section = gio::Menu::new();
    import_section.append(Some("Import files (.txt, Word)…"), Some("win.import-files"));
    page_menu.append_section(None, &import_section);
    let backup_section = gio::Menu::new();
    backup_section.append(Some("Backups…"), Some("win.backups"));
    backup_section.append(Some("Phone sync…"), Some("win.phone-sync"));
    page_menu.append_section(None, &backup_section);
    // In its own part of the menu, because it isn't about the open page.
    let trash_section = gio::Menu::new();
    trash_section.append(Some("Empty trash…"), Some("win.empty-trash"));
    page_menu.append_section(None, &trash_section);
    page_button.set_menu_model(Some(&page_menu));
    link_button.set_popover(Some(&link_popover));
    let bookmark_menu = gio::Menu::new();
    bookmark_menu.append(Some("Place a bookmark here…"), Some("win.place-bookmark"));
    bookmark_menu.append(Some("Link to a bookmark…"), Some("win.link-bookmark"));
    bookmark_button.set_menu_model(Some(&bookmark_menu));

    // "Title" and "Size" menus: how the line or the highlighted text looks.
    let title_menu = gio::Menu::new();
    title_menu.append(Some("Title"), Some("win.title"));
    title_menu.append(Some("Heading"), Some("win.heading"));
    title_menu.append(Some("Small heading"), Some("win.small-heading"));
    title_menu.append(Some("Normal text"), Some("win.normal-text"));
    let marks_section = gio::Menu::new();
    marks_section.append(Some("Show or hide marks"), Some("win.show-marks"));
    title_menu.append_section(None, &marks_section);
    title_button.set_menu_model(Some(&title_menu));
    let size_menu = gio::Menu::new();
    let step_section = gio::Menu::new();
    step_section.append(Some("Bigger"), Some("win.text-bigger"));
    step_section.append(Some("Smaller"), Some("win.text-smaller"));
    step_section.append(Some("Normal size"), Some("win.text-normal-size"));
    size_menu.append_section(None, &step_section);
    let points_section = gio::Menu::new();
    for size in [8, 10, 12, 14, 18, 24, 32, 48, 72] {
        points_section.append(Some(&size.to_string()), Some(&format!("win.text-size({size})")));
    }
    points_section.append(Some("Other size…"), Some("win.text-other-size"));
    size_menu.append_section(None, &points_section);
    size_button.set_menu_model(Some(&size_menu));

    // ---- Left: list of pages ----
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.add_css_class("navigation-sidebar");
    let list_scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_width(200)
        .build();

    // ---- Right: the page text ----
    let text_view = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        // Wider than the right margin: GTK lets the divider beside the page list be
        // grabbed up to about 15 pixels into the text, which would swallow clicks
        // at the very start of a line.
        .left_margin(24)
        .right_margin(12)
        .top_margin(12)
        .bottom_margin(12)
        .build();
    text_view.add_css_class("mytxt-editor");
    let buffer = text_view.buffer();
    let link_tag = gtk::TextTag::builder()
        .name("link")
        .foreground("#3584e4")
        .underline(pango::Underline::Single)
        .build();
    buffer.tag_table().add(&link_tag);
    // An orange that can be read on both the light and the dark background.
    let bookmark_tag = gtk::TextTag::builder().name("bookmark").foreground("#d9660a").weight(700).build();
    buffer.tag_table().add(&bookmark_tag);
    // Titles and headings. The words and the markers get their size from different tags,
    // because GTK multiplies the sizes of tags that overlap.
    let heading_tags = [1, 2, 3].map(|level| {
        let line = gtk::TextTag::builder().weight(700).pixels_above_lines(10 - 2 * i32::from(level)).build();
        let words = gtk::TextTag::builder().scale(format::heading_scale(level)).build();
        buffer.tag_table().add(&line);
        buffer.tag_table().add(&words);
        (line, words)
    });
    let marker_tag = gtk::TextTag::builder().name("marker").foreground("#8a8f98").scale(0.6).weight(400).build();
    buffer.tag_table().add(&marker_tag);
    let hidden_tag = gtk::TextTag::builder().name("hidden").invisible(true).build();
    buffer.tag_table().add(&hidden_tag);
    let spell_tag = gtk::TextTag::builder()
        .name("misspelled")
        .underline(pango::Underline::Error)
        .underline_rgba(&gtk::gdk::RGBA::new(0.88, 0.11, 0.14, 1.0))
        .build();
    buffer.tag_table().add(&spell_tag);
    // Black on yellow can be read in dark mode too.
    let found_tag = gtk::TextTag::builder().name("found").background("#f9e27d").foreground("#000000").build();
    buffer.tag_table().add(&found_tag);
    let current_tag = gtk::TextTag::builder().name("found-now").background("#ff8c1a").foreground("#000000").build();
    buffer.tag_table().add(&current_tag);
    let select_mark = buffer.create_mark(Some("mytxt-select-mark"), &buffer.start_iter(), true);
    let text_scroll = gtk::ScrolledWindow::builder()
        .child(&text_view)
        .hexpand(true)
        .vexpand(true)
        .build();

    // Tabs for opened .txt files, above the text. Hidden while no file is open.
    let tabs_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    tabs_box.set_margin_start(4);
    tabs_box.set_margin_end(4);
    tabs_box.set_margin_top(4);
    tabs_box.set_margin_bottom(4);
    let tabs_bar = gtk::ScrolledWindow::builder()
        .child(&tabs_box)
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .visible(false)
        .build();
    let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
    right.append(&tabs_bar);
    let find_bar = find_bar(found_tag, current_tag);
    right.append(&find_bar.bar);
    right.append(&text_scroll);

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_start_child(Some(&list_scroll));
    paned.set_end_child(Some(&right));
    paned.set_resize_start_child(false);
    paned.set_shrink_start_child(false);
    paned.set_position(240);

    // ---- Bottom: one line for messages ----
    let status = gtk::Label::builder()
        .xalign(0.0)
        .margin_start(8)
        .margin_end(8)
        .margin_top(4)
        .margin_bottom(4)
        .ellipsize(pango::EllipsizeMode::End)
        .build();

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
    vbox.append(&toolbar);
    vbox.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    vbox.append(&paned);
    vbox.append(&status);
    window.set_child(Some(&vbox));

    let ui = Rc::new(Ui {
        window: window.clone(),
        list: list.clone(),
        text_view: text_view.clone(),
        buffer: buffer.clone(),
        link_tag,
        bookmark_tag,
        marker_tag,
        hidden_tag,
        own_edit: Cell::new(false),
        heading_tags,
        spell_tag,
        speller: RefCell::new(None),
        conflict_open: Cell::new(false),
        spell_pending: std::cell::Cell::new(false),
        spell_target: RefCell::new(None),
        select_mark,
        mark_active: Cell::new(false),
        file_chooser: RefCell::new(None),
        collapsed: RefCell::new(std::collections::HashSet::new()),
        last_import: RefCell::new(None),
        open_files: RefCell::new(Vec::new()),
        open_files_path: settings::config_path().with_file_name(".open-files"),
        tabs_box,
        tabs_bar,
        backup_checked: RefCell::new(String::new()),
        backup_trouble_told: Cell::new(false),
        backups_refresh: RefCell::new(None),
        phone_server: RefCell::new(None),
        phone_trouble: RefCell::new(String::new()),
        phone_last: RefCell::new(String::new()),
        phone_refresh: RefCell::new(None),
        dark_applied: std::cell::Cell::new(false),
        search: search.clone(),
        find: find_bar,
        back_button: back_button.clone(),
        status,
        state: RefCell::new(State {
            notebook,
            current: None,
            encoding: Encoding::Utf8,
            on_disk: None,
            dirty: false,
            loading: false,
            autosave_pending: false,
            history: Vec::new(),
        }),
        settings: RefCell::new(Settings::load(&settings::config_path())),
        settings_path: settings::config_path(),
        css: gtk::CssProvider::new(),
    });
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &ui.css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    // Write the settings file on first start, so it's there to find and edit.
    if !ui.settings_path.exists() {
        if let Err(e) = ui.settings.borrow().save(&ui.settings_path) {
            eprintln!("Ward's TXT: could not write {}: {e}", ui.settings_path.display());
        }
    }
    ui.apply_settings();
    ui.load_speller();

    // Typing: mark the page as changed, colour links, and save shortly afterwards.
    {
        let ui = ui.clone();
        buffer.connect_changed(move |_| {
            ui.highlight_links();
            ui.show_formatting();
            ui.schedule_spell_check();
            if !ui.own_edit.get() {
                ui.find.replaced.set(0); // Ctrl+Z is about something else now
            }
            ui.find_matches();
            let start_timer = {
                let mut st = ui.state.borrow_mut();
                if st.loading {
                    return;
                }
                st.dirty = true;
                let start = !st.autosave_pending;
                st.autosave_pending = true;
                start
            };
            ui.update_title();
            if start_timer {
                let ui = ui.clone();
                glib::timeout_add_local_once(AUTOSAVE_DELAY, move || {
                    ui.state.borrow_mut().autosave_pending = false;
                    ui.save();
                });
            }
        });
    }

    // While marks are out of sight, typing and deleting must not break them.
    // These run before GTK changes the text.
    {
        let ui = ui.clone();
        buffer.connect_local("insert-text", false, move |args| {
            let iter = args[1].get::<gtk::TextIter>().expect("insert-text has a place");
            let typed = args[2].get::<&str>().expect("insert-text has a text");
            if let Some(place) = ui.keep_marks_typing(&iter, typed) {
                set_iter_of_signal(&args[1], &place);
            }
            None
        });
    }
    {
        let ui = ui.clone();
        buffer.connect_local("delete-range", false, move |args| {
            let start = args[1].get::<gtk::TextIter>().expect("delete-range has a start");
            let end = args[2].get::<gtk::TextIter>().expect("delete-range has an end");
            if let Some(now) = ui.keep_marks_deleting(&start, &end) {
                // GTK goes on with both, so they have to be places in the text as it is now.
                set_iter_of_signal(&args[1], &now);
                set_iter_of_signal(&args[2], &now);
            }
            None
        });
    }
    // Undo and Redo put back exactly what was there.
    for signal in ["undo", "redo"] {
        for (after, busy) in [(false, true), (true, false)] {
            let ui = ui.clone();
            buffer.connect_local(signal, after, move |_| {
                ui.own_edit.set(busy);
                None
            });
        }
    }

    // Clicking a [[link]] opens that page.
    {
        let ui = ui.clone();
        let click = gtk::GestureClick::new();
        click.set_button(1);
        click.connect_released(move |gesture, _, x, y| {
            if ui.buffer.has_selection() {
                return; // The user was selecting text, not clicking.
            }
            let mods = gesture.current_event_state();
            if mods.intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK) {
                return; // Ctrl+click and Alt+click select text instead.
            }
            if let Some(name) = ui.link_at(x, y) {
                ui.follow_link(&name);
            }
        });
        text_view.add_controller(click);
    }

    ui.connect_find_bar();

    // Selecting with the mouse and Ctrl or Alt:
    //   click where the text starts, then Ctrl+click (or Ctrl+double-click) where it ends;
    //   or click where it ends, then Alt+click (or Alt+double-click) where it starts.
    // With no starting click, Ctrl selects from the left margin to the click,
    // and Alt from the click to the right margin.
    {
        let ui_click = ui.clone();
        let click = gtk::GestureClick::new();
        click.set_button(1);
        // Run before the text box's own clicking, so it doesn't move the cursor first.
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(move |gesture, _, x, y| {
            let ui = &ui_click;
            let mods = gesture.current_event_state();
            let ctrl = mods.contains(gtk::gdk::ModifierType::CONTROL_MASK);
            let alt = mods.contains(gtk::gdk::ModifierType::ALT_MASK);
            let (_, by) = ui.text_view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
            if ui.not_laid_out(by) {
                gesture.set_state(gtk::EventSequenceState::Claimed); // so GTK doesn't look there either
                return;
            }
            let iter = ui.iter_at_click(x, y);
            if ctrl == alt {
                // A plain click (or one with Shift): remember it as the mark.
                if !mods.intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK) {
                    ui.buffer.move_mark(&ui.select_mark, &iter);
                    ui.mark_active.set(true);
                }
                return;
            }
            gesture.set_state(gtk::EventSequenceState::Claimed);
            ui.select_with_mark(&iter, ctrl);
            ui.text_view.grab_focus();
        });
        text_view.add_controller(click);

        // Typing or moving with the keys forgets the mark (Ctrl, Alt and Shift themselves don't).
        let ui = ui.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            let modifier_key = [
                Key::Control_L, Key::Control_R, Key::Alt_L, Key::Alt_R, Key::Shift_L, Key::Shift_R,
                Key::Meta_L, Key::Meta_R, Key::Super_L, Key::Super_R, Key::ISO_Level3_Shift,
            ]
            .contains(&key);
            if !modifier_key {
                ui.mark_active.set(false);
            }
            if key == Key::Escape && ui.find.bar.is_visible() {
                ui.close_find_bar();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        text_view.add_controller(keys);
    }

    // "Copy highlighted text" (Settings): copy when the mouse button or key that
    // highlighted the text is let go. Text highlighted by Ward's TXT itself, such as a
    // search match, is not copied.
    {
        // Watches the raw button events, because dragging makes GTK's click gestures give up.
        let ui_mouse = ui.clone();
        let mouse = gtk::EventControllerLegacy::new();
        mouse.set_propagation_phase(gtk::PropagationPhase::Capture);
        mouse.connect_event(move |_, event| {
            let left_button_up = event.event_type() == gtk::gdk::EventType::ButtonRelease
                && event.downcast_ref::<gtk::gdk::ButtonEvent>().is_some_and(|b| b.button() == 1);
            if left_button_up {
                // Wait until the text box has finished with the click.
                let ui = ui_mouse.clone();
                glib::idle_add_local_once(move || ui.copy_highlighted());
            }
            glib::Propagation::Proceed
        });
        text_view.add_controller(mouse);

        let keys = gtk::EventControllerKey::new();
        // Run before the text box moves the cursor, to know what was highlighted until now.
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let before: Rc<Cell<Option<Option<(i32, i32)>>>> = Rc::new(Cell::new(None));
        {
            let (ui, before) = (ui.clone(), before.clone());
            keys.connect_key_pressed(move |_, key, _, mods| {
                let highlights = autocopy::key_highlights(
                    key.name().as_deref().unwrap_or(""),
                    mods.contains(gtk::gdk::ModifierType::CONTROL_MASK),
                    mods.contains(gtk::gdk::ModifierType::SHIFT_MASK),
                );
                before.set(highlights.then(|| ui.highlighted_range()));
                glib::Propagation::Proceed
            });
        }
        let ui = ui.clone();
        keys.connect_key_released(move |_, _, _, _| {
            let Some(was) = before.get() else { return };
            let now = ui.highlighted_range();
            if now != was {
                before.set(Some(now));
                ui.copy_highlighted();
            }
        });
        text_view.add_controller(keys);
    }

    // Right-click on a misspelled word: put suggestions at the top of the usual menu.
    {
        let actions = gio::SimpleActionGroup::new();
        let replace = gio::SimpleAction::new("replace", Some(glib::VariantTy::STRING));
        {
            let ui = ui.clone();
            replace.connect_activate(move |_, arg| {
                if let Some(word) = arg.and_then(|a| a.str()) {
                    ui.replace_target(word);
                }
            });
        }
        actions.add_action(&replace);
        let add = gio::SimpleAction::new("add", None);
        {
            let ui = ui.clone();
            add.connect_activate(move |_, _| ui.add_target_to_dictionary());
        }
        actions.add_action(&add);
        text_view.insert_action_group("spell", Some(&actions));

        let ui = ui.clone();
        let right_click = gtk::GestureClick::new();
        right_click.set_button(3);
        // Run before the text box builds its own menu.
        right_click.set_propagation_phase(gtk::PropagationPhase::Capture);
        right_click.connect_pressed(move |_, _, x, y| ui.prepare_spell_menu(x, y));
        text_view.add_controller(right_click);
    }

    // Show a pointing hand over links.
    {
        let ui = ui.clone();
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(move |_, x, y| {
            let cursor = if ui.link_at(x, y).is_some() { "pointer" } else { "text" };
            ui.text_view.set_cursor_from_name(Some(cursor));
        });
        text_view.add_controller(motion);
    }

    // Right-click on a page in the list: open it and show the Page menu there.
    {
        let menu_popover = gtk::PopoverMenu::from_model(Some(&page_menu));
        menu_popover.set_parent(&list);
        menu_popover.set_has_arrow(false);
        menu_popover.set_position(gtk::PositionType::Bottom);
        let list_ref = list.clone();
        let right_click = gtk::GestureClick::new();
        right_click.set_button(3);
        right_click.connect_pressed(move |_, _, x, y| {
            if let Some(row) = list_ref.row_at_y(y as i32) {
                list_ref.select_row(Some(&row));
                menu_popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                menu_popover.popup();
            }
        });
        list.add_controller(right_click);
    }

    // Clicking a page that has sub-pages folds them away, or shows them again.
    {
        let ui = ui.clone();
        list.connect_row_activated(move |_, row| {
            if !ui.search.text().trim().is_empty() {
                return; // search results are a flat list
            }
            let id = row.widget_name().to_string();
            let has_children = ui
                .state
                .borrow()
                .notebook
                .pages()
                .map(|p| p.iter().any(|c| storage::is_within(c, &id) && *c != id))
                .unwrap_or(false);
            if !has_children {
                return;
            }
            {
                let mut c = ui.collapsed.borrow_mut();
                if !c.remove(&id) {
                    c.insert(id);
                }
            }
            let ui = ui.clone();
            glib::idle_add_local_once(move || ui.reload_list());
        });
    }

    // Picking a page in the list opens it.
    {
        let ui = ui.clone();
        list.connect_row_selected(move |_, row| {
            let Some(id) = row.map(|r| r.widget_name().to_string()) else { return };
            ui.open_page(&id, true);
            let query = ui.search.text().to_string();
            if !query.trim().is_empty() {
                ui.select_text(query.trim());
            }
        });
    }

    // Search as you type; Escape clears the search.
    {
        let ui = ui.clone();
        search.connect_search_changed(move |s| {
            ui.reload_list();
            if s.text().trim().is_empty() {
                ui.set_status("");
            }
        });
    }
    {
        let ui = ui.clone();
        search.connect_stop_search(move |s| {
            s.set_text("");
            ui.text_view.grab_focus();
        });
    }

    // ---- Actions and keyboard shortcuts ----
    let add_action = |name: &str, accels: &[&str], f: Box<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| f());
        window.add_action(&action);
        app.set_accels_for_action(&format!("win.{name}"), accels);
    };
    {
        let ui = ui.clone();
        add_action("save", &["<Control>s"], Box::new(move || {
            ui.save();
        }));
    }
    {
        let ui = ui.clone();
        add_action("back", &["<Alt>Left"], Box::new(move || ui.go_back()));
    }
    {
        let search = search.clone();
        add_action("find", &["<Control>f"], Box::new(move || {
            search.grab_focus();
        }));
    }
    {
        let ui = ui.clone();
        add_action("find-replace", &["<Control>h"], Box::new(move || ui.open_find_bar()));
    }
    {
        let ui = ui.clone();
        add_action("find-next", &["F3"], Box::new(move || ui.find_again(true)));
    }
    {
        let ui = ui.clone();
        add_action("find-previous", &["<Shift>F3"], Box::new(move || ui.find_again(false)));
    }
    {
        let ui = ui.clone();
        add_action("open-file", &["<Control>o"], Box::new(move || ui.choose_file()));
    }
    {
        let ui = ui.clone();
        add_action("import-files", &["<Control>i"], Box::new(move || ui.ask_import()));
    }
    {
        let ui = ui.clone();
        add_action("close-file", &["<Control>w"], Box::new(move || {
            let current = ui.state.borrow().current.clone();
            match current {
                Some(id) if textfile::is_external(&id) => ui.close_tab(&id),
                _ => ui.set_status("Ctrl+W closes a .txt file you opened. Pages in your notes folder stay in the list."),
            }
        }));
    }
    {
        let link_button = link_button.clone();
        add_action("add-link", &["<Control>l"], Box::new(move || link_button.popup()));
    }
    {
        let ui = ui.clone();
        add_action("place-bookmark", &["<Control>b"], Box::new(move || ui.ask_place_bookmark()));
    }
    {
        let ui = ui.clone();
        add_action("link-bookmark", &["<Control>k"], Box::new(move || ui.ask_link_bookmark()));
    }
    {
        let ui = ui.clone();
        add_action("title", &["<Control>1"], Box::new(move || ui.make_heading(1)));
    }
    {
        let ui = ui.clone();
        add_action("heading", &["<Control>2"], Box::new(move || ui.make_heading(2)));
    }
    {
        let ui = ui.clone();
        add_action("small-heading", &["<Control>3"], Box::new(move || ui.make_heading(3)));
    }
    {
        let ui = ui.clone();
        add_action("normal-text", &["<Control>0"], Box::new(move || ui.make_heading(0)));
    }
    {
        let ui = ui.clone();
        add_action("show-marks", &["<Control>m"], Box::new(move || {
            let show = !ui.settings.borrow().show_marks;
            ui.show_marks(show);
        }));
    }
    {
        let ui = ui.clone();
        add_action("text-bigger", &["<Control>greater"], Box::new(move || ui.step_text_size(true)));
    }
    {
        let ui = ui.clone();
        add_action("text-smaller", &["<Control>less"], Box::new(move || ui.step_text_size(false)));
    }
    {
        let ui = ui.clone();
        add_action("text-normal-size", &[], Box::new(move || ui.set_text_size(None)));
    }
    {
        let ui = ui.clone();
        add_action("text-other-size", &[], Box::new(move || ui.ask_text_size("Size in points, from 6 to 72:")));
    }
    {
        // The sizes in the Size menu: one action, with the size as its value.
        let ui = ui.clone();
        let action = gio::SimpleAction::new("text-size", Some(glib::VariantTy::INT32));
        action.connect_activate(move |_, size| {
            ui.set_text_size(size.and_then(|s| s.get::<i32>()).map(|s| s as u32));
        });
        window.add_action(&action);
    }
    {
        let ui = ui.clone();
        add_action("rename-page", &["F2"], Box::new(move || ui.ask_rename()));
    }
    {
        let ui = ui.clone();
        add_action("delete-page", &[], Box::new(move || ui.ask_delete()));
    }
    {
        let ui = ui.clone();
        add_action("empty-trash", &[], Box::new(move || ui.ask_empty_trash()));
    }
    {
        let ui = ui.clone();
        add_action("backups", &[], Box::new(move || ui.show_backups()));
    }
    {
        let ui = ui.clone();
        add_action("phone-sync", &[], Box::new(move || ui.show_phone_sync()));
    }
    {
        let ui = ui.clone();
        add_action("settings", &["<Control>comma"], Box::new(move || ui.show_settings()));
    }
    {
        let ui = ui.clone();
        add_action("help", &["F1"], Box::new(move || ui.show_help()));
    }
    {
        let ui = ui.clone();
        add_action("donate", &[], Box::new(move || ui.open_donate_page()));
    }
    {
        let ui = ui.clone();
        add_action("fullscreen", &["F11"], Box::new(move || {
            if ui.window.is_fullscreen() {
                ui.window.unfullscreen();
            } else {
                ui.window.fullscreen();
            }
        }));
    }
    {
        let ui = ui.clone();
        add_action("zoom-in", &["<Control>plus", "<Control>equal", "<Control>KP_Add"], Box::new(move || ui.zoom(1)));
    }
    {
        let ui = ui.clone();
        add_action("zoom-out", &["<Control>minus", "<Control>KP_Subtract"], Box::new(move || ui.zoom(-1)));
    }

    // New top-level page: Create button or Enter.
    let create_page = {
        let ui = ui.clone();
        let entry = new_entry.clone();
        let popover = new_popover.clone();
        move || {
            let wanted = entry.text().to_string();
            let created = ui.state.borrow().notebook.create(None, &wanted);
            match created {
                Ok(id) => {
                    entry.set_text("");
                    popover.popdown();
                    ui.open_page(&id, true);
                    ui.text_view.grab_focus();
                    ui.set_status(&format!("Created \"{id}\""));
                }
                Err(e) => ui.set_status(&e.to_string()),
            }
        }
    };
    {
        let f = create_page.clone();
        new_create.connect_clicked(move |_| f());
    }
    new_entry.connect_activate(move |_| create_page());

    // Add link: makes a sub-page of the current page and puts [[name]] at the cursor.
    let add_link = {
        let ui = ui.clone();
        let entry = link_entry.clone();
        let popover = link_popover.clone();
        move || {
            let wanted = entry.text().to_string();
            match ui.add_link(&wanted) {
                Ok(msg) => {
                    entry.set_text("");
                    popover.popdown();
                    ui.text_view.grab_focus();
                    ui.set_status(&msg);
                }
                Err(e) => ui.set_status(&e.to_string()),
            }
        }
    };
    {
        let f = add_link.clone();
        link_add.connect_clicked(move |_| f());
    }
    link_entry.connect_activate(move |_| add_link());

    // Coming back from another program: show the page as that program left it.
    {
        let ui = ui.clone();
        window.connect_is_active_notify(move |w| {
            if w.is_active() {
                ui.reload_if_changed();
            }
        });
    }

    // Never lose typing: save when the window closes.
    {
        let ui = ui.clone();
        window.connect_close_request(move |_| {
            if ui.save() {
                glib::Propagation::Proceed
            } else {
                // Saving failed: keep the window open so the text isn't lost.
                glib::Propagation::Stop
            }
        });
    }

    ui.open_page(HOME_PAGE, false);
    if ui.state.borrow().current.is_none() {
        // No Home page (the user deleted it): open the first page instead.
        let first = ui.state.borrow().notebook.pages().ok().and_then(|p| p.into_iter().next());
        if let Some(first) = first {
            ui.open_page(&first, false);
        }
    }
    // Bring back the tabs of files that were open last time (if they still exist).
    {
        let files: Vec<String> = textfile::load_open_list(&ui.open_files_path)
            .into_iter()
            .filter(|f| std::path::Path::new(f).is_file())
            .collect();
        *ui.open_files.borrow_mut() = files;
        ui.rebuild_tabs();
    }
    ui.set_status(&format!("Notes folder: {}", ui.state.borrow().notebook.root().display()));
    if ui.settings.borrow().start_maximized {
        window.maximize();
    }
    if ui.settings.borrow().start_fullscreen {
        window.fullscreen();
    }
    window.present();
    ui.text_view.grab_focus();
    UI.with(|u| *u.borrow_mut() = Some(ui.clone()));

    // Phone sync, if it was left on.
    ui.run_phone_sync();
    let trouble = ui.phone_trouble.borrow().clone();
    if !trouble.is_empty() {
        ui.set_status(&trouble);
    }

    // Automatic backups: soon after the start, and now and then after that, for when
    // Ward's TXT stays open overnight or the drive for the extra copy is connected later.
    {
        let ui = ui.clone();
        glib::timeout_add_local_once(FIRST_BACKUP_CHECK, move || ui.back_up(false));
    }
    let ui = ui.clone();
    glib::timeout_add_local(BACKUP_CHECK, move || {
        ui.back_up(false);
        glib::ControlFlow::Continue
    });
}

/// The computer's date and time now, as it is used in the name of a backup.
fn backup_stamp() -> String {
    glib::DateTime::now_local()
        .and_then(|t| t.format("%Y-%m-%d %H.%M.%S"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// The local date and time of a file.
fn local_time(t: std::time::SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let t = glib::DateTime::from_unix_local(secs).ok()?;
    Some((
        t.year() as u16,
        t.month() as u8,
        t.day_of_month() as u8,
        t.hour() as u8,
        t.minute() as u8,
        t.second() as u8,
    ))
}

/// A backup's date for people: `Monday 28 December 2026, 16:30:05`. With the seconds, so
/// two backups made right after each other can be told apart.
fn backup_date(b: &Backup) -> String {
    let n = |range: std::ops::Range<usize>| b.stamp[range].parse::<i32>().unwrap_or(0);
    glib::DateTime::from_local(n(0..4), n(5..7), n(8..10), n(11..13), n(14..16), n(17..19).into())
        .and_then(|t| t.format("%A %-d %B %Y, %H:%M:%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| b.stamp.clone())
}

/// Called by phone sync, on a thread of its own, when a phone has got the notes.
fn phone_synced(synced: sync::Synced) {
    glib::MainContext::default().invoke(move || {
        let Some(ui) = UI.with(|u| u.borrow().clone()) else { return };
        let when = glib::DateTime::now_local().and_then(|t| t.format("%A %-d %B, %H:%M")).unwrap_or_default();
        *ui.phone_last.borrow_mut() = match synced.read {
            0 => format!("{when} (nothing had changed)"),
            1 => format!("{when} (1 page was new or changed)"),
            n => format!("{when} ({n} pages were new or changed)"),
        };
        ui.set_status("Your phone has your newest notes");
        ui.refresh_phone_sync();
    });
}

/// `1 file`, `2 files`.
fn count_files(n: usize) -> String {
    if n == 1 { "1 file".to_string() } else { format!("{n} files") }
}

/// A path with the home folder written as `~`.
fn short_path(path: &Path) -> String {
    match std::env::var_os("HOME").and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// What a round of backing up did.
struct BackupReport {
    /// `None` if no backup was due.
    made: Option<Outcome>,
    /// `None` if there is no second folder.
    copied: Option<std::io::Result<CopyOutcome>>,
}

/// Makes a backup if `due` says so, copies the newest one to the second folder, and
/// deletes backups that are too old. Runs beside the window, because it can take a while.
///
/// `keep` says how many to keep; `None` keeps them all.
fn back_up_now(
    root: &Path,
    second: Option<&Path>,
    stamp: &str,
    due: bool,
    keep: Option<Keep>,
) -> std::io::Result<BackupReport> {
    let tidy = |folder: &Path| {
        if let Some(keep) = keep {
            let _ = backup::tidy(root, folder, keep);
        }
    };
    let folder = backup::default_folder(root);
    let made = if due { Some(backup::make(root, &folder, stamp, local_time)?) } else { None };
    // Old backups only go once there is a new, complete one. If they can't be deleted
    // now, they are next time.
    if matches!(&made, Some(Outcome::Made { skipped, .. }) if skipped.is_empty()) {
        tidy(&folder);
    }
    let copied = second.map(|s| {
        let result = backup::copy_newest(root, &folder, s);
        if matches!(result, Ok(CopyOutcome::Copied)) {
            tidy(s);
        }
        result
    });
    Ok(BackupReport { made, copied })
}

/// The Find and replace bar, closed.
fn find_bar(tag: gtk::TextTag, current_tag: gtk::TextTag) -> FindBar {
    let entry = |tip: &str| gtk::Entry::builder().hexpand(true).width_chars(10).tooltip_text(tip).build();
    // Clicking a button leaves the cursor in the box, so Enter and Escape go on working.
    let button = |words: &str, tip: &str| {
        gtk::Button::builder().label(words).tooltip_text(tip).focus_on_click(false).build()
    };
    let icon = |name: &str, tip: &str| {
        gtk::Button::builder().icon_name(name).tooltip_text(tip).focus_on_click(false).build()
    };
    let check = |words: &str, tip: &str| {
        gtk::CheckButton::builder().label(words).tooltip_text(tip).focus_on_click(false).build()
    };
    let label = |words: &str| gtk::Label::builder().label(words).xalign(0.0).build();
    let f = FindBar {
        bar: gtk::Grid::builder()
            .row_spacing(4)
            .column_spacing(6)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(6)
            .visible(false)
            .build(),
        query: entry("What to look for in this page. Enter goes to the next place, Shift+Enter to the one before."),
        with: entry("What to put in its place. Leave it empty to take the words out."),
        match_case: check("Match case", "Only find words with the same upper and lower case letters"),
        whole_words: check("Whole words", "Don't find it inside a longer word"),
        // Always as wide, so the buttons stay where they are.
        count: gtk::Label::builder().xalign(0.0).width_chars(13).build(),
        previous: icon("go-up-symbolic", "The one before (Shift+F3)"),
        next: icon("go-down-symbolic", "The next one (F3)"),
        replace: button("Replace", "Replace this one and go to the next"),
        replace_all: button("Replace all", "Replace every one in this page"),
        close: icon("window-close-symbolic", "Close (Escape)"),
        tag,
        current_tag,
        matches: RefCell::new(Vec::new()),
        went_to: Cell::new((0, 0)),
        from: Cell::new(0),
        replaced: Cell::new(0),
    };
    let row = |parts: &[&gtk::Widget]| {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for part in parts {
            row.append(*part);
        }
        row
    };
    let space = gtk::Box::builder().hexpand(true).build();
    let find_row = row(&[
        f.previous.upcast_ref(),
        f.next.upcast_ref(),
        f.count.upcast_ref(),
        space.upcast_ref(),
        f.close.upcast_ref(),
    ]);
    let replace_row = row(&[
        f.replace.upcast_ref(),
        f.replace_all.upcast_ref(),
        f.match_case.upcast_ref(),
        f.whole_words.upcast_ref(),
    ]);
    f.bar.attach(&label("Find"), 0, 0, 1, 1);
    f.bar.attach(&f.query, 1, 0, 1, 1);
    f.bar.attach(&find_row, 2, 0, 1, 1);
    f.bar.attach(&label("Replace with"), 0, 1, 1, 1);
    f.bar.attach(&f.with, 1, 1, 1, 1);
    f.bar.attach(&replace_row, 2, 1, 1, 1);
    f
}

/// Moves the place that GTK passed to an insert-text or delete-range signal.
/// The Rust wrapper only hands out copies of it.
fn set_iter_of_signal(arg: &glib::Value, place: &gtk::TextIter) {
    use glib::translate::ToGlibPtr;
    assert!(arg.is::<gtk::TextIter>());
    // SAFETY: the value holds a pointer to GTK's own iter, which lives as long as the
    // signal, and GTK expects handlers that change the text to set it.
    unsafe {
        let iter = glib::gobject_ffi::g_value_get_boxed(arg.to_glib_none().0);
        gtk::ffi::gtk_text_iter_assign(iter.cast(), place.to_glib_none().0);
    }
}

/// Scrolls a list so its picked row is in view (after a moment, once the rows have their size).
fn show_selected_row(list: &gtk::ListBox) {
    let list = list.clone();
    glib::timeout_add_local_once(Duration::from_millis(100), move || {
        let Some(row) = list.selected_row() else { return };
        let Some(scroll) = list.ancestor(gtk::ScrolledWindow::static_type()) else { return };
        let Some(scroll) = scroll.downcast_ref::<gtk::ScrolledWindow>() else { return };
        if let Some(b) = row.compute_bounds(&list) {
            let adj = scroll.vadjustment();
            let (top, bottom) = (f64::from(b.y()), f64::from(b.y() + b.height()));
            if top < adj.value() || bottom > adj.value() + adj.page_size() {
                adj.set_value(top - adj.page_size() / 2.0);
            }
        }
    });
}

/// Asks GTK for its dark (or normal) style.
///
/// GTK 4.20 and newer use the "gtk-interface-color-scheme" setting and warn about the
/// older "gtk-application-prefer-dark-theme". This program is built to run on older
/// GTK too, so the newer setting is looked up by name while running.
fn set_dark_style(dark: bool) {
    let Some(gs) = gtk::Settings::default() else { return };
    if gtk::check_version(4, 20, 0).is_none() {
        if let Some(pspec) = gs.find_property("gtk-interface-color-scheme") {
            let value = glib::EnumClass::with_type(pspec.value_type())
                .and_then(|class| class.to_value_by_nick(if dark { "dark" } else { "default" }));
            if let Some(value) = value {
                gs.set_property_from_value("gtk-interface-color-scheme", &value);
                return;
            }
        }
    }
    gs.set_gtk_application_prefer_dark_theme(dark);
}

/// The system's normal font, such as "Cantarell 11".
fn system_font() -> String {
    gtk::Settings::default()
        .and_then(|s| s.gtk_font_name())
        .map(|f| f.to_string())
        .unwrap_or_else(|| "Sans 11".to_string())
}

/// Splits a font name such as "DejaVu Sans Mono Bold 12" into its parts.
fn font_parts(font: &str) -> FontParts {
    use glib::translate::IntoGlib;
    let desc = pango::FontDescription::from_string(font);
    let size = desc.size();
    FontParts {
        family: desc.family().map(|f| f.to_string()).unwrap_or_else(|| "Sans".to_string()),
        size_pt: (size > 0 && !desc.is_size_absolute()).then(|| size as f64 / pango::SCALE as f64),
        weight: desc.weight().into_glib(),
        italic: matches!(desc.style(), pango::Style::Italic | pango::Style::Oblique),
    }
}

impl Ui {
    /// Fills the left-hand list: all pages as a tree, or search results while searching.
    fn reload_list(&self) {
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let query = self.search.text().to_string();
        let current = self.state.borrow().current.clone();
        let mut to_select = None;

        if query.trim().is_empty() {
            let pages = self.state.borrow().notebook.pages();
            let pages = match pages {
                Ok(p) => p,
                Err(e) => {
                    self.set_status(&format!("Can't read the notes folder: {e}"));
                    return;
                }
            };
            let collapsed = self.collapsed.borrow().clone();
            for (i, id) in pages.iter().enumerate() {
                // Hide sub-pages of a folded page (top-level pages are always listed).
                if collapsed.iter().any(|c| storage::is_within(id, c) && id != c) {
                    continue;
                }
                let has_children = pages.get(i + 1).is_some_and(|next| storage::is_within(next, id) && next != id);
                let arrow = match (has_children, collapsed.contains(id)) {
                    (false, _) => "   ",
                    (true, false) => "▾ ",
                    (true, true) => "▸ ",
                };
                let label = gtk::Label::builder()
                    .label(format!("{arrow}{}", storage::page_title(id)))
                    .xalign(0.0)
                    .ellipsize(pango::EllipsizeMode::End)
                    .margin_start(16 * storage::depth(id) as i32)
                    .tooltip_text(id.as_str())
                    .build();
                let row = gtk::ListBoxRow::builder().child(&label).build();
                row.set_widget_name(id);
                self.list.append(&row);
                if current.as_deref() == Some(id.as_str()) {
                    to_select = Some(row);
                }
            }
        } else {
            let hits = self.state.borrow().notebook.search(&query);
            let hits = match hits {
                Ok(h) => h,
                Err(e) => {
                    self.set_status(&format!("Search failed: {e}"));
                    return;
                }
            };
            for hit in &hits {
                let title = gtk::Label::builder()
                    .label(hit.page.replace('/', " › "))
                    .xalign(0.0)
                    .ellipsize(pango::EllipsizeMode::Start)
                    .build();
                title.add_css_class("heading");
                let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                col.append(&title);
                if !hit.line.is_empty() {
                    let line = gtk::Label::builder()
                        .label(hit.line.as_str())
                        .xalign(0.0)
                        .ellipsize(pango::EllipsizeMode::End)
                        .build();
                    line.add_css_class("dim-label");
                    col.append(&line);
                }
                let row = gtk::ListBoxRow::builder().child(&col).build();
                row.set_widget_name(&hit.page);
                self.list.append(&row);
            }
            let n = hits.len();
            self.set_status(&match n {
                0 => "No pages match".to_string(),
                1 => "1 page matches".to_string(),
                _ => format!("{n} pages match"),
            });
        }
        if let Some(row) = to_select {
            self.list.select_row(Some(&row));
        }
    }

    /// Saves the current page (if changed) and shows page `id` in the editor.
    /// `remember` puts the old page on the Back list.
    fn open_page(self: &Rc<Self>, id: &str, remember: bool) {
        if self.state.borrow().current.as_deref() == Some(id) {
            return;
        }
        if !self.save() {
            return; // Don't leave a page whose changes couldn't be saved.
        }
        let external = textfile::is_external(id);
        let LoadedPage { text, encoding, bytes } = match self.load(id) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(&format!("Can't open \"{id}\": {e}"));
                return;
            }
        };
        {
            let mut st = self.state.borrow_mut();
            if remember {
                if let Some(old) = st.current.take() {
                    st.history.push(old);
                    if st.history.len() > HISTORY_LIMIT {
                        st.history.remove(0);
                    }
                }
            }
            st.loading = true;
            st.current = Some(id.to_string());
            st.encoding = encoding;
            st.on_disk = bytes;
            st.dirty = false;
        }
        self.buffer.set_text(&text);
        self.buffer.place_cursor(&self.buffer.start_iter());
        self.mark_active.set(false);
        self.state.borrow_mut().loading = false;
        // A file this user may not change opens read-only, so typing can't be lost.
        let writable = !external || textfile::is_writable(std::path::Path::new(id));
        self.text_view.set_editable(writable);
        self.find.from.set(0);
        self.find_matches();
        if external {
            self.add_tab(id);
            let mut msg = format!("Opened {id}. It stays in the tabs above the text until you close it (×).");
            if !writable {
                msg.push_str(" (read-only: you don't have permission to change it)");
            } else if encoding == Encoding::Latin1 {
                msg.push_str(" (Latin-1 text; it is saved back the same way)");
            }
            self.set_status(&msg);
        }
        self.update_title();
        self.rebuild_tabs();
        self.back_button.set_sensitive(!self.state.borrow().history.is_empty());
        // Unfold the pages above this one, so it shows (and stays picked) in the list.
        {
            let mut collapsed = self.collapsed.borrow_mut();
            let mut up = storage::parent_id(id);
            while let Some(p) = up {
                collapsed.remove(p);
                up = storage::parent_id(p);
            }
        }
        self.reload_list();
    }

    /// Keeps an opened file in the tabs (and remembers it for next time).
    fn add_tab(&self, path: &str) {
        let added = {
            let mut files = self.open_files.borrow_mut();
            if files.iter().any(|f| f == path) {
                false
            } else {
                files.push(path.to_string());
                true
            }
        };
        if added {
            self.save_tabs();
        }
    }

    fn save_tabs(&self) {
        let result = textfile::save_open_list(&self.open_files_path, &self.open_files.borrow());
        if let Err(e) = result {
            eprintln!("Ward's TXT: could not write {}: {e}", self.open_files_path.display());
        }
    }

    /// Redraws the tabs: one per opened file, the one being edited highlighted.
    fn rebuild_tabs(self: &Rc<Self>) {
        while let Some(child) = self.tabs_box.first_child() {
            self.tabs_box.remove(&child);
        }
        let current = self.state.borrow().current.clone();
        let files = self.open_files.borrow().clone();
        for path in &files {
            let open = gtk::Button::builder()
                .label(textfile::tab_name(path))
                .tooltip_text(path.as_str())
                .build();
            if current.as_deref() == Some(path.as_str()) {
                open.add_css_class("suggested-action");
            }
            let close = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .tooltip_text("Close this file (Ctrl+W). It stays on your computer.")
                .build();
            let tab = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            tab.add_css_class("linked");
            tab.append(&open);
            tab.append(&close);
            self.tabs_box.append(&tab);
            {
                let ui = self.clone();
                let path = path.clone();
                open.connect_clicked(move |_| {
                    if std::path::Path::new(&path).is_file() {
                        ui.open_page(&path, true);
                        ui.text_view.grab_focus();
                    } else {
                        ui.set_status(&format!("{path} is no longer there, so its tab was closed"));
                        ui.close_tab(&path);
                    }
                });
            }
            {
                let ui = self.clone();
                let path = path.clone();
                close.connect_clicked(move |_| ui.close_tab(&path));
            }
        }
        self.tabs_bar.set_visible(!files.is_empty());
    }

    /// The × on a tab (or Ctrl+W): saves the file, removes its tab, and if it was
    /// being edited, shows the tab beside it or the page you were on before.
    fn close_tab(self: &Rc<Self>, path: &str) {
        let is_current = self.state.borrow().current.as_deref() == Some(path);
        if is_current && !self.save() {
            return; // Keep it open: its changes couldn't be saved.
        }
        let next_tab = {
            let mut files = self.open_files.borrow_mut();
            let pos = files.iter().position(|f| f == path);
            if let Some(i) = pos {
                files.remove(i);
            }
            pos.and_then(|i| files.get(i).or_else(|| i.checked_sub(1).and_then(|j| files.get(j))).cloned())
        };
        self.save_tabs();
        self.state.borrow_mut().history.retain(|h| h != path);
        if is_current {
            let next = next_tab.or_else(|| {
                let st = self.state.borrow();
                st.history.iter().rev().find(|h| !textfile::is_external(h)).cloned()
            });
            let next = next.unwrap_or_else(|| HOME_PAGE.to_string());
            // The file is saved, so leave it without saving again.
            self.state.borrow_mut().current = None;
            self.open_page(&next, false);
            if self.state.borrow().current.is_none() {
                let first = self.state.borrow().notebook.pages().ok().and_then(|p| p.into_iter().next());
                if let Some(first) = first {
                    self.open_page(&first, false);
                }
            }
            self.back_button.set_sensitive(!self.state.borrow().history.is_empty());
        }
        self.rebuild_tabs();
        self.set_status(&format!("Closed {}", textfile::tab_name(path)));
    }

    /// After following a link: show only that page's branch in the list.
    /// Every top-level page stays listed; other pages' sub-pages are folded away.
    fn focus_branch(&self, id: &str) {
        let pages = self.state.borrow().notebook.pages().unwrap_or_default();
        {
            let mut collapsed = self.collapsed.borrow_mut();
            collapsed.clear();
            for (i, p) in pages.iter().enumerate() {
                let has_children = pages.get(i + 1).is_some_and(|n| storage::is_within(n, p) && n != p);
                // Keep open: the page's parents, the page itself, and its own sub-pages.
                let keep = storage::is_within(id, p) || storage::is_within(p, id);
                if has_children && !keep {
                    collapsed.insert(p.clone());
                }
            }
        }
        self.reload_list();
    }

    /// A small question window: a message, an optional text box, and Cancel / OK.
    /// `on_ok` gets the text box's text (empty if there is none).
    fn ask(
        &self,
        title: &str,
        message: &str,
        entry_text: Option<&str>,
        ok_label: &str,
        destructive: bool,
        on_ok: impl Fn(String) + 'static,
    ) {
        let win = gtk::Window::builder()
            .title(title)
            .transient_for(&self.window)
            .modal(true)
            .resizable(false)
            .build();
        let col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let label = gtk::Label::builder().label(message).xalign(0.0).wrap(true).max_width_chars(50).build();
        col.append(&label);
        let entry = entry_text.map(|t| {
            let e = gtk::Entry::builder().text(t).activates_default(true).build();
            col.append(&e);
            e
        });
        let cancel = gtk::Button::with_label("Cancel");
        let ok = gtk::Button::with_label(ok_label);
        ok.add_css_class(if destructive { "destructive-action" } else { "suggested-action" });
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&cancel);
        buttons.append(&ok);
        col.append(&buttons);
        win.set_child(Some(&col));
        if !destructive {
            win.set_default_widget(Some(&ok));
        }
        {
            let win = win.clone();
            cancel.connect_clicked(move |_| win.close());
        }
        {
            let win = win.clone();
            let entry = entry.clone();
            ok.connect_clicked(move |_| {
                let text = entry.as_ref().map(|e| e.text().to_string()).unwrap_or_default();
                win.close();
                on_ok(text);
            });
        }
        let keys = gtk::EventControllerKey::new();
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);
        win.present();
        match entry {
            Some(e) => {
                e.grab_focus();
                e.select_region(0, -1);
            }
            None => {
                cancel.grab_focus(); // Enter on a delete question means Cancel
            }
        }
    }

    /// "Rename page…": asks for the new name.
    fn ask_rename(self: &Rc<Self>) {
        let Some(id) = self.state.borrow().current.clone() else { return };
        if textfile::is_external(&id) {
            self.set_status("Rename works on pages in your notes folder. Rename other files in your file manager.");
            return;
        }
        let ui = self.clone();
        self.ask(
            "Rename page",
            &format!("New name for \"{}\":", storage::page_title(&id)),
            Some(storage::page_title(&id)),
            "Rename",
            false,
            move |name| ui.rename_current(&name),
        );
    }

    fn rename_current(self: &Rc<Self>, new_name: &str) {
        let Some(id) = self.state.borrow().current.clone() else { return };
        if !self.save() {
            return;
        }
        let result = self.state.borrow().notebook.rename(&id, new_name);
        let (new_id, links) = match result {
            Ok(r) => r,
            Err(e) => {
                self.set_status(&e.to_string());
                return;
            }
        };
        // Point the editor and the Back list at the new names.
        {
            let mut st = self.state.borrow_mut();
            st.history = st.history.iter().map(|h| storage::moved_id(h, &id, &new_id)).collect();
            st.current = None;
        }
        // Reopen, because links in this page may have been updated.
        let cursor = self.buffer.cursor_position();
        self.open_page(&new_id, false);
        self.buffer.place_cursor(&self.buffer.iter_at_offset(cursor));
        self.set_status(&match links {
            0 => format!("Renamed to \"{}\"", storage::page_title(&new_id)),
            1 => format!("Renamed to \"{}\" and updated 1 link", storage::page_title(&new_id)),
            n => format!("Renamed to \"{}\" and updated {n} links", storage::page_title(&new_id)),
        });
    }

    /// "Delete page…": asks first, saying how many sub-pages go with it.
    fn ask_delete(self: &Rc<Self>) {
        let Some(id) = self.state.borrow().current.clone() else { return };
        if textfile::is_external(&id) {
            self.set_status("Delete works on pages in your notes folder. Delete other files in your file manager.");
            return;
        }
        let subs = self.state.borrow().notebook.subtree(&id).map(|t| t.len().saturating_sub(1)).unwrap_or(0);
        let title = storage::page_title(&id);
        let message = match subs {
            0 => format!("Delete \"{title}\"?"),
            1 => format!("Delete \"{title}\" and its 1 sub-page?"),
            n => format!("Delete \"{title}\" and its {n} sub-pages?"),
        };
        let message = format!(
            "{message}\n\nIt will be moved to the .trash folder inside your notes folder, \
             so you can get it back by hand if you need to."
        );
        let ui = self.clone();
        self.ask("Delete page", &message, None, "Delete", true, move |_| ui.delete_current());
    }

    fn delete_current(self: &Rc<Self>) {
        let Some(id) = self.state.borrow().current.clone() else { return };
        // Save first, so the trash has the latest text.
        if !self.save() {
            return;
        }
        let result = self.state.borrow().notebook.delete(&id);
        if let Err(e) = result {
            self.set_status(&format!("Could not delete \"{id}\": {e}"));
            return;
        }
        {
            let mut st = self.state.borrow_mut();
            st.current = None;
            st.dirty = false;
            st.history.retain(|h| !storage::is_within(h, &id));
        }
        // Open the parent page, the previous page, or the first page left.
        let next = {
            let st = self.state.borrow();
            let pages = st.notebook.pages().unwrap_or_default();
            storage::parent_id(&id)
                .map(str::to_string)
                .or_else(|| st.history.last().cloned())
                .filter(|p| pages.contains(p))
                .or_else(|| pages.first().cloned())
        };
        let next = match next {
            Some(n) => n,
            None => {
                // That was the last page: start again with an empty Home page.
                let made = self.state.borrow().notebook.write(HOME_PAGE, "");
                if let Err(e) = made {
                    self.set_status(&format!("Could not create a new Home page: {e}"));
                }
                HOME_PAGE.to_string()
            }
        };
        self.open_page(&next, false);
        self.back_button.set_sensitive(!self.state.borrow().history.is_empty());
        self.set_status(&format!("Deleted \"{}\" (moved to .trash)", storage::page_title(&id)));
    }

    /// "Empty trash…": asks first, saying how many files will be gone for good.
    fn ask_empty_trash(self: &Rc<Self>) {
        let trash = match self.state.borrow().notebook.trash() {
            Ok(t) => t,
            Err(e) => {
                self.set_status(&format!("Can't look in the trash: {e}"));
                return;
            }
        };
        if trash.files == 0 {
            self.set_status("The trash is already empty");
            return;
        }
        let files = if trash.files == 1 { "1 file".to_string() } else { format!("{} files", trash.files) };
        let message = format!(
            "Delete {files} in the Ward's TXT trash for good?\n\n\
             These are pages you deleted, and texts you chose not to keep. \
             You can't get them back afterwards. Your other pages are not touched."
        );
        let ui = self.clone();
        self.ask("Empty trash", &message, None, "Empty trash", true, move |_| ui.empty_trash(&trash, &files));
    }

    fn empty_trash(self: &Rc<Self>, trash: &storage::Trash, files: &str) {
        // A file in the trash can be open in a tab (with Ctrl+O). Close it first,
        // so Ward's TXT isn't left editing a file that is gone.
        let folder = self.state.borrow().notebook.root().join(storage::TRASH_DIR);
        let folder = std::fs::canonicalize(&folder).unwrap_or(folder);
        let in_trash = |f: &String| std::path::Path::new(f).starts_with(&folder);
        let open: Vec<String> = self.open_files.borrow().iter().filter(|f| in_trash(f)).cloned().collect();
        for file in &open {
            self.close_tab(file);
            if self.open_files.borrow().contains(file) {
                return; // It couldn't be saved; the message line or a question says why.
            }
        }
        let result = self.state.borrow().notebook.empty_trash(trash);
        self.set_status(&match result {
            Ok(()) => format!("Trash emptied ({files} deleted)"),
            Err(e) => format!("Some of the trash could not be deleted: {e}"),
        });
    }

    /// Where the notes are.
    fn notes_folder(&self) -> PathBuf {
        self.state.borrow().notebook.root().to_path_buf()
    }

    /// The folder on another drive that gets a copy of each backup, if one was chosen.
    fn second_backup_folder(&self) -> Option<PathBuf> {
        let folder = self.settings.borrow().backup_copy_folder.clone();
        (!folder.is_empty()).then(|| PathBuf::from(folder))
    }

    /// How many backups to keep, or `None` to keep them all.
    fn backups_to_keep(&self) -> Option<Keep> {
        let s = self.settings.borrow();
        s.delete_old_backups.then_some(Keep {
            newest: s.keep_newest_backups as usize,
            months: s.keep_monthly_backups as usize,
        })
    }

    /// Makes a backup beside the window, so typing can go on. `asked`: someone clicked Back
    /// up now, so do it now and say what came of it. Otherwise only when one is due: once a
    /// day, if the notes changed since the last one.
    fn back_up(self: &Rc<Self>, asked: bool) {
        if !asked && !self.settings.borrow().auto_backup {
            return;
        }
        if asked && !self.save() {
            return;
        }
        if BACKUP_BUSY.swap(true, Ordering::SeqCst) {
            if asked {
                self.set_status("A backup is already being made");
            }
            return;
        }
        let root = self.notes_folder();
        let second = self.second_backup_folder();
        let keep = self.backups_to_keep();
        let stamp = backup_stamp();
        let today = stamp.get(..10).unwrap_or_default().to_string();
        let looked = !today.is_empty() && *self.backup_checked.borrow() == today;
        if asked {
            self.set_status("Backing up your notes…");
        }
        // Keeps Ward's TXT going until the backup is done, also if the window is closed meanwhile.
        let hold = self.window.application().map(|a| a.hold());
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let day = today.clone();
            let result = gio::spawn_blocking(move || {
                let due = asked || {
                    let all = backup::list(&root, &backup::default_folder(&root))?;
                    !looked && !all.iter().any(|b| b.day() == day)
                };
                back_up_now(&root, second.as_deref(), &stamp, due, keep)
            })
            .await
            .unwrap_or_else(|_| Err(std::io::Error::other("the backup stopped unexpectedly")));
            BACKUP_BUSY.store(false, Ordering::SeqCst);
            if result.is_ok() {
                *ui.backup_checked.borrow_mut() = today;
            }
            ui.report_backup(result, asked);
            let refresh = ui.backups_refresh.borrow().clone();
            if let Some(refresh) = refresh {
                refresh(&ui.status.text());
            }
            drop(hold);
        });
    }

    /// Says what a round of backing up did. Trouble gets a window of its own, once.
    fn report_backup(&self, result: std::io::Result<BackupReport>, asked: bool) {
        let folder = short_path(&backup::default_folder(&self.notes_folder()));
        let second = self.second_backup_folder().map(|s| short_path(&s)).unwrap_or_default();
        let mut said = Vec::new();
        let mut trouble = Vec::new();
        match result {
            Err(e) => trouble.push(format!("Your notes could not be backed up to {folder}: {e}")),
            Ok(report) => {
                match report.made {
                    Some(Outcome::Made { files, skipped, .. }) => {
                        said.push(format!("Backed up your notes ({}) to {folder}", count_files(files)));
                        if !skipped.is_empty() {
                            let names: Vec<String> = skipped.iter().take(10).map(|n| format!("• {n}")).collect();
                            let more = skipped.len().saturating_sub(10);
                            let more = if more > 0 { format!("\n• and {more} more") } else { String::new() };
                            trouble.push(format!(
                                "A backup was made, but these could not be read and are not in it:\n{}{more}",
                                names.join("\n")
                            ));
                        }
                    }
                    Some(Outcome::Unchanged(b)) if asked => {
                        said.push(format!(
                            "Your notes are already backed up: they are the same as in the newest backup, of {}",
                            backup_date(&b)
                        ));
                    }
                    _ => {}
                }
                match report.copied {
                    Some(Ok(CopyOutcome::Copied)) => said.push(format!("Copied the newest backup to {second}")),
                    Some(Ok(CopyOutcome::NotConnected)) if !said.is_empty() => {
                        said.push("The drive for the extra copy is not connected".to_string());
                    }
                    Some(Err(e)) => trouble.push(format!("The extra copy could not be made in {second}: {e}")),
                    _ => {}
                }
            }
        }
        // Someone who just changed such a file would think the change was backed up.
        let open = self.state.borrow().current.clone().filter(|id| textfile::is_external(id));
        if let Some(file) = open.filter(|_| asked) {
            said.push(format!(
                "The file you have open, {}, is NOT in the backups, because it is not in your notes folder. \
                 To include it, make it a page with Import files (Ctrl+I)",
                short_path(Path::new(&file))
            ));
        }
        if !trouble.is_empty() {
            self.set_status(trouble[0].lines().next().unwrap_or_default());
            if asked || !self.backup_trouble_told.replace(true) {
                self.tell("Backup", &trouble.join("\n\n"));
            }
        } else if !said.is_empty() {
            self.set_status(&said.join(". "));
        }
    }

    /// "Backups…": where the backups are, the extra copy, Back up now, and putting one back.
    fn show_backups(self: &Rc<Self>) {
        let win = gtk::Window::builder()
            .title("Backups")
            .transient_for(&self.window)
            .modal(true)
            .default_width(560)
            .build();
        let grid = gtk::Grid::builder()
            .row_spacing(12)
            .column_spacing(18)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let label = |text: &str| gtk::Label::builder().label(text).xalign(0.0).yalign(0.0).build();
        let wrapped = || {
            gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .max_width_chars(44)
                .hexpand(true)
                .build()
        };
        let root = self.notes_folder();
        let folder = backup::default_folder(&root);

        let auto = gtk::Switch::builder()
            .active(self.settings.borrow().auto_backup)
            .halign(gtk::Align::Start)
            .tooltip_text("A backup of all your notes on every day they changed")
            .build();
        {
            let ui = self.clone();
            auto.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.auto_backup = on);
                ui.back_up(false);
            });
        }
        grid.attach(&label("Automatic backups"), 0, 0, 1, 1);
        grid.attach(&auto, 1, 0, 1, 1);

        // Where they are.
        let place = wrapped();
        place.set_text(&short_path(&folder));
        let open = gtk::Button::builder().label("Open folder").halign(gtk::Align::Start).build();
        {
            let ui = self.clone();
            let folder = folder.clone();
            open.connect_clicked(move |_| {
                let uri = gio::File::for_path(&folder).uri();
                if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE) {
                    ui.tell("Backups", &format!("Could not open {}: {e}", folder.display()));
                }
            });
        }
        let place_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        place_box.append(&place);
        place_box.append(&open);
        grid.attach(&label("Kept in"), 0, 1, 1, 1);
        grid.attach(&place_box, 1, 1, 1, 1);

        // The extra copy.
        let second_place = wrapped();
        let choose = gtk::Button::with_label("Choose folder…");
        let stop = gtk::Button::with_label("Stop extra copies");
        let second_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        second_buttons.append(&choose);
        second_buttons.append(&stop);
        let second_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        second_box.append(&second_place);
        second_box.append(&second_buttons);
        grid.attach(&label("Extra copy"), 0, 2, 1, 1);
        grid.attach(&second_box, 1, 2, 1, 1);
        {
            let ui = self.clone();
            let win = win.clone();
            choose.connect_clicked(move |_| ui.choose_second_backup_folder(&win));
        }
        {
            let ui = self.clone();
            stop.connect_clicked(move |_| {
                ui.change_settings(|s| s.backup_copy_folder.clear());
                let refresh = ui.backups_refresh.borrow().clone();
                if let Some(refresh) = refresh {
                    refresh("There will be no more extra copies. The ones already made stay.");
                }
            });
        }

        // How many to keep. Nothing is deleted while the numbers are being changed, only
        // when the next backup is made, so passing a low number on the way does no harm.
        let delete_old = gtk::Switch::builder()
            .active(self.settings.borrow().delete_old_backups)
            .halign(gtk::Align::Start)
            .tooltip_text("Off: every backup is kept until you delete it yourself")
            .build();
        let number = |value: u32, lowest: u32| {
            let spin = gtk::SpinButton::with_range(lowest.into(), settings::MAX_BACKUPS.into(), 1.0);
            spin.set_value(value.into());
            spin
        };
        let newest = number(self.settings.borrow().keep_newest_backups, 1);
        let monthly = number(self.settings.borrow().keep_monthly_backups, 0);
        let numbers = gtk::Box::new(gtk::Orientation::Vertical, 6);
        for (before, spin, after) in [
            ("Keep the newest", &newest, "backups"),
            ("and one a month for", &monthly, "months"),
        ] {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            line.append(&gtk::Label::builder().label(before).xalign(0.0).width_chars(18).build());
            line.append(spin);
            line.append(&gtk::Label::new(Some(after)));
            numbers.append(&line);
        }
        let keep_text = wrapped();
        keep_text.add_css_class("dim-label");
        let show_keep: Rc<dyn Fn()> = {
            let ui = self.clone();
            let (numbers, keep_text) = (numbers.clone(), keep_text.clone());
            Rc::new(move || {
                let keep = ui.backups_to_keep();
                numbers.set_sensitive(keep.is_some());
                keep_text.set_text(&match keep.map(Keep::at_most) {
                    Some(1) => "Only the newest backup is kept. Older ones go when the next one is made.".to_string(),
                    Some(n) => format!("That is {n} backups at most. Older ones go when the next one is made."),
                    None => "Every backup is kept. Now and then, check that the drive has room.".to_string(),
                });
            })
        };
        show_keep();
        {
            let (ui, show_keep) = (self.clone(), show_keep.clone());
            delete_old.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.delete_old_backups = on);
                show_keep();
            });
        }
        {
            let (ui, show_keep) = (self.clone(), show_keep.clone());
            newest.connect_value_changed(move |n| {
                let n = n.value_as_int() as u32;
                ui.change_settings(|s| s.keep_newest_backups = n);
                show_keep();
            });
        }
        monthly.connect_value_changed({
            let ui = self.clone();
            move |n| {
                let n = n.value_as_int() as u32;
                ui.change_settings(|s| s.keep_monthly_backups = n);
                show_keep();
            }
        });
        let keep_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        keep_box.append(&delete_old);
        keep_box.append(&numbers);
        keep_box.append(&keep_text);
        grid.attach(&label("Delete old backups"), 0, 3, 1, 1);
        grid.attach(&keep_box, 1, 3, 1, 1);

        // The backups there are.
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_valign(gtk::Align::Start);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(150)
            .has_frame(true)
            .vexpand(true)
            .build();
        grid.attach(&scroll, 0, 4, 2, 1);

        // What the last click did (the message line of the main window may be covered).
        let said = wrapped();
        grid.attach(&said, 0, 5, 2, 1);

        let now = gtk::Button::with_label("Back up now");
        {
            let ui = self.clone();
            now.connect_clicked(move |b| {
                b.set_sensitive(false); // until a moment after the refresh when it is done
                ui.back_up(true);
                if !BACKUP_BUSY.load(Ordering::SeqCst) {
                    // It could not start, because the open page was not saved. Say why here too.
                    b.set_sensitive(true);
                    let refresh = ui.backups_refresh.borrow().clone();
                    if let Some(refresh) = refresh {
                        refresh(&ui.status.text());
                    }
                }
            });
        }
        let close = gtk::Button::with_label("Close");
        close.add_css_class("suggested-action");
        {
            let win = win.clone();
            close.connect_clicked(move |_| win.close());
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&now);
        buttons.append(&close);
        grid.attach(&buttons, 0, 6, 2, 1);

        let refresh: Rc<dyn Fn(&str)> = {
            let ui = Rc::downgrade(self);
            let (win, list, now, open) = (win.clone(), list.clone(), now.clone(), open.clone());
            Rc::new(move |message: &str| {
                let Some(ui) = ui.upgrade() else { return };
                said.set_text(message);
                if message.is_empty() {
                    now.set_sensitive(!BACKUP_BUSY.load(Ordering::SeqCst));
                } else {
                    // Wait a moment, so a second click doesn't replace "Backed up your notes"
                    // before it can be read.
                    let now = now.clone();
                    glib::timeout_add_local_once(BACK_UP_AGAIN, move || {
                        now.set_sensitive(!BACKUP_BUSY.load(Ordering::SeqCst));
                    });
                }
                open.set_sensitive(folder.is_dir());
                let second = ui.second_backup_folder();
                stop.set_visible(second.is_some());
                second_place.set_text(&match &second {
                    None => "None yet. Choose a folder on another drive, so your notes are safe if this one breaks."
                        .to_string(),
                    Some(s) if s.is_dir() => short_path(s),
                    Some(s) => format!(
                        "{}\nNot connected now. The newest backup is copied when the drive is there again.",
                        short_path(s)
                    ),
                });
                while let Some(row) = list.row_at_index(0) {
                    list.remove(&row);
                }
                let all = match backup::list_both(&root, &folder, second.as_deref()) {
                    Ok(all) => all,
                    Err(e) => {
                        list.append(&gtk::Label::new(Some(&format!("The backups can't be read: {e}"))));
                        return;
                    }
                };
                if all.is_empty() {
                    list.append(&gtk::Label::builder().label("No backups yet").margin_top(12).build());
                }
                for b in all {
                    let mut text = format!("{}  ({})", backup_date(&b), backup::size_text(b.size));
                    if !b.path.starts_with(&folder) {
                        text.push_str("\nOnly in the extra copy");
                    }
                    let line = gtk::Box::builder()
                        .orientation(gtk::Orientation::Horizontal)
                        .spacing(12)
                        .margin_top(4)
                        .margin_bottom(4)
                        .margin_start(8)
                        .margin_end(8)
                        .build();
                    line.append(&gtk::Label::builder().label(&text).xalign(0.0).hexpand(true).build());
                    let put_back = gtk::Button::builder().label("Restore…").valign(gtk::Align::Center).build();
                    {
                        let (ui, win) = (ui.clone(), win.clone());
                        put_back.connect_clicked(move |_| {
                            win.close();
                            ui.ask_restore(b.clone());
                        });
                    }
                    line.append(&put_back);
                    list.append(&line);
                }
            })
        };
        refresh("");
        *self.backups_refresh.borrow_mut() = Some(refresh);
        {
            let ui = self.clone();
            win.connect_close_request(move |_| {
                ui.backups_refresh.borrow_mut().take();
                // Back to the text, so typing goes on there and not in the toolbar.
                ui.text_view.grab_focus();
                glib::Propagation::Proceed
            });
        }

        // Escape closes the window.
        let keys = gtk::EventControllerKey::new();
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);
        win.set_child(Some(&grid));
        win.present();
        close.grab_focus();
    }

    /// The file that holds the connection code for the phone.
    fn phone_code_path(&self) -> PathBuf {
        sync::code_path(&self.settings_path)
    }

    /// Starts or stops answering the phone, as the setting says.
    fn run_phone_sync(&self) {
        self.phone_server.borrow_mut().take(); // stops it, and frees the port for the new one
        self.phone_trouble.borrow_mut().clear();
        if self.settings.borrow().phone_sync {
            let started = sync::load_code(&self.phone_code_path())
                .and_then(|code| sync::Server::start(&self.notes_folder(), &code, sync::PORT, phone_synced));
            match started {
                Ok(server) => *self.phone_server.borrow_mut() = Some(server),
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                    *self.phone_trouble.borrow_mut() = format!(
                        "Phone sync could not start: another program, or a second Ward's TXT, is using port {}.",
                        sync::PORT
                    );
                }
                Err(e) => *self.phone_trouble.borrow_mut() = format!("Phone sync could not start: {e}"),
            }
        }
        self.refresh_phone_sync();
    }

    fn refresh_phone_sync(&self) {
        let refresh = self.phone_refresh.borrow().clone();
        if let Some(refresh) = refresh {
            refresh();
        }
    }

    /// "Phone sync…": the switch, and the code to type on the phone.
    fn show_phone_sync(self: &Rc<Self>) {
        let win = gtk::Window::builder()
            .title("Phone sync")
            .transient_for(&self.window)
            .modal(true)
            .default_width(520)
            .build();
        let grid = gtk::Grid::builder()
            .row_spacing(12)
            .column_spacing(18)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let label = |text: &str| gtk::Label::builder().label(text).xalign(0.0).yalign(0.0).build();
        let wrapped = |text: &str| {
            gtk::Label::builder().label(text).xalign(0.0).wrap(true).max_width_chars(46).hexpand(true).build()
        };

        let on = gtk::Switch::builder()
            .active(self.settings.borrow().phone_sync)
            .halign(gtk::Align::Start)
            .tooltip_text("Give your notes to the Ward's TXT app on your phone when it asks")
            .build();
        {
            let ui = self.clone();
            on.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.phone_sync = on);
                ui.run_phone_sync();
            });
        }
        grid.attach(&label("Sync with my phone"), 0, 0, 1, 1);
        // Keeps the switch in its place when the rows under it come and go.
        grid.child_at(0, 0).expect("just added").set_size_request(170, -1);
        grid.attach(&on, 1, 0, 1, 1);

        let code = gtk::Label::builder().xalign(0.0).selectable(true).build();
        code.add_css_class("title-1");
        code.add_css_class("monospace");
        let new_code = gtk::Button::builder()
            .label("New code…")
            .halign(gtk::Align::Start)
            .tooltip_text("If your phone is lost, or someone else has seen the code")
            .build();
        {
            let ui = self.clone();
            new_code.connect_clicked(move |_| {
                let after = ui.clone();
                ui.ask(
                    "New connection code",
                    "A phone that has the old code can't get your notes any more. \
                     Type the new code on your own phone to connect it again.",
                    None,
                    "Make a new code",
                    false,
                    move |_| {
                        if let Err(e) = sync::change_code(&after.phone_code_path()) {
                            after.tell("Phone sync", &format!("Could not save a new code: {e}"));
                        }
                        after.run_phone_sync();
                    },
                );
            });
        }
        let code_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        code_box.append(&code);
        code_box.append(&new_code);
        let code_label = label("Connection code");
        grid.attach(&code_label, 0, 1, 1, 1);
        grid.attach(&code_box, 1, 1, 1, 1);

        let address = gtk::Label::builder().xalign(0.0).selectable(true).build();
        let address_label = label("This computer's address");
        grid.attach(&address_label, 0, 2, 1, 1);
        grid.attach(&address, 1, 2, 1, 1);

        let last = wrapped("");
        let last_label = label("Last sync");
        grid.attach(&last_label, 0, 3, 1, 1);
        grid.attach(&last, 1, 3, 1, 1);

        // The first thing to try when the phone can't get through.
        let command = format!("sudo ufw allow {}", sync::PORT);
        let firewall_text = wrapped("If this computer has the ufw firewall, let the phone in once with this command in a terminal:");
        let command_label = gtk::Label::builder().label(&command).xalign(0.0).selectable(true).build();
        command_label.add_css_class("monospace");
        let copy = gtk::Button::with_label("Copy");
        {
            let command = command.clone();
            copy.connect_clicked(move |b| {
                b.clipboard().set_text(&command);
                b.set_label("Copied");
            });
        }
        let command_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        command_row.append(&command_label);
        command_row.append(&copy);
        let firewall = gtk::Box::new(gtk::Orientation::Vertical, 6);
        firewall.append(&firewall_text);
        firewall.append(&command_row);
        let firewall_label = label("Phone can't connect?");
        grid.attach(&firewall_label, 0, 4, 1, 1);
        grid.attach(&firewall, 1, 4, 1, 1);

        let note = wrapped("");
        note.add_css_class("dim-label");
        grid.attach(&note, 0, 5, 2, 1);

        let close = gtk::Button::builder().label("Close").halign(gtk::Align::End).build();
        {
            let win = win.clone();
            close.connect_clicked(move |_| win.close());
        }
        grid.attach(&close, 0, 6, 2, 1);

        let refresh: Rc<dyn Fn()> = {
            let ui = Rc::downgrade(self);
            Rc::new(move || {
                let Some(ui) = ui.upgrade() else { return };
                let running = ui.phone_server.borrow().is_some();
                for w in [
                    code_label.upcast_ref::<gtk::Widget>(),
                    code_box.upcast_ref(),
                    address_label.upcast_ref(),
                    address.upcast_ref(),
                    last_label.upcast_ref(),
                    last.upcast_ref(),
                    firewall_label.upcast_ref(),
                    firewall.upcast_ref(),
                ] {
                    w.set_visible(running);
                }
                let trouble = ui.phone_trouble.borrow().clone();
                if !trouble.is_empty() {
                    note.set_text(&trouble);
                } else if running {
                    code.set_text(&sync::load_code(&ui.phone_code_path()).unwrap_or_default());
                    address.set_text(&match sync::own_address() {
                        Some(ip) => ip.to_string(),
                        None => "Not connected to a network".to_string(),
                    });
                    let when = ui.phone_last.borrow().clone();
                    last.set_text(if when.is_empty() { "Not since Ward's TXT was started" } else { &when });
                    note.set_text(
                        "On your phone, open Ward's TXT, tap Connect to my computer and type the code. You do that once. \
                         After that, the phone gets your newest notes each time you open Ward's TXT on it. Tap Sync now in \
                         its menu to update them while it is open. Both have to be on the same network (Wi-Fi), with \
                         Ward's TXT open on this computer.\n\n\
                         The notes go straight from this computer to the phone, encrypted. The phone only reads them.",
                    );
                } else {
                    note.set_text(
                        "Switch this on to see your notes on your Android phone without copying them by hand. \
                         It needs the Ward's TXT app, version 0.2.0 or newer, on the phone.",
                    );
                }
            })
        };
        refresh();
        *self.phone_refresh.borrow_mut() = Some(refresh);
        {
            let ui = self.clone();
            win.connect_close_request(move |_| {
                ui.phone_refresh.borrow_mut().take();
                ui.text_view.grab_focus();
                glib::Propagation::Proceed
            });
        }

        // Escape closes the window.
        let keys = gtk::EventControllerKey::new();
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);
        win.set_child(Some(&grid));
        win.present();
        close.grab_focus();
    }

    /// Picks the folder for the extra copies, and makes the first copy.
    #[allow(deprecated)] // see pick_files
    fn choose_second_backup_folder(self: &Rc<Self>, parent: &gtk::Window) {
        let chooser = gtk::FileChooserNative::new(
            Some("Folder for the extra copy"),
            Some(parent),
            gtk::FileChooserAction::SelectFolder,
            Some("_Choose"),
            Some("_Cancel"),
        );
        let ui = self.clone();
        chooser.connect_response(move |chooser, response| {
            let chosen = chooser.file().and_then(|f| f.path());
            chooser.destroy();
            ui.file_chooser.borrow_mut().take();
            let Some(chosen) = chosen.filter(|_| response == gtk::ResponseType::Accept) else { return };
            match backup::prepare_copy_folder(&ui.notes_folder(), &chosen) {
                Ok(dest) => {
                    ui.change_settings(|s| s.backup_copy_folder = dest.display().to_string());
                    let refresh = ui.backups_refresh.borrow().clone();
                    if let Some(refresh) = refresh {
                        refresh("");
                    }
                    ui.back_up(true);
                }
                Err(e) => ui.tell("Extra copy", &format!("{} can't be used: {e}", chosen.display())),
            }
        });
        chooser.show();
        *self.file_chooser.borrow_mut() = Some(chooser);
    }

    /// "Restore…": asks first.
    fn ask_restore(self: &Rc<Self>, b: Backup) {
        let message = format!(
            "Put all your notes back as they were on {}?\n\n\
             This replaces every page, also the ones you changed or added since then. \
             Ward's TXT first makes a backup of your notes as they are now, and moves those pages \
             to the trash, so you can still get them back.",
            backup_date(&b)
        );
        let ui = self.clone();
        self.ask("Restore a backup", &message, None, "Restore", true, move |_| ui.restore_backup(b.clone()));
    }

    fn restore_backup(self: &Rc<Self>, b: Backup) {
        if !self.save() {
            return;
        }
        if BACKUP_BUSY.swap(true, Ordering::SeqCst) {
            self.set_status("A backup is being made just now. Try again in a moment.");
            return;
        }
        // Nothing can be typed while the pages are being replaced.
        let wait = gtk::Window::builder()
            .title("Restore a backup")
            .transient_for(&self.window)
            .modal(true)
            .resizable(false)
            .deletable(false)
            .child(
                &gtk::Label::builder()
                    .label("Putting your notes back…")
                    .margin_top(24)
                    .margin_bottom(24)
                    .margin_start(36)
                    .margin_end(36)
                    .build(),
            )
            .build();
        wait.connect_close_request(|_| glib::Propagation::Stop);
        wait.present();
        let root = self.notes_folder();
        let trash = self.state.borrow().notebook.new_trash_folder();
        let stamp = backup_stamp();
        let date = backup_date(&b);
        let hold = self.window.application().map(|a| a.hold());
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                backup::make(&root, &backup::default_folder(&root), &stamp, local_time).map_err(|e| {
                    std::io::Error::new(e.kind(), format!("your notes as they are now could not be backed up first ({e})"))
                })?;
                backup::restore(&root, &b.path, &trash)
            })
            .await
            .unwrap_or_else(|_| Err(std::io::Error::other("it stopped unexpectedly")));
            BACKUP_BUSY.store(false, Ordering::SeqCst);
            wait.destroy();
            match result {
                Ok(files) => {
                    ui.show_restored_notes();
                    ui.text_view.grab_focus();
                    ui.set_status(&format!("Restored your notes of {date} ({})", count_files(files)));
                }
                Err(e) => ui.tell("Restore a backup", &format!("The backup was not restored: {e}\n\nYour notes are as they were.")),
            }
            drop(hold);
        });
    }

    /// After a restore: shows the open page as it is now, or another one if it is gone.
    fn show_restored_notes(self: &Rc<Self>) {
        let pages = self.state.borrow().notebook.pages().unwrap_or_default();
        let current = {
            let mut st = self.state.borrow_mut();
            st.history.retain(|h| textfile::is_external(h) || pages.contains(h));
            if st.current.as_deref().is_some_and(textfile::is_external) {
                None // A file from outside the notes folder is not touched by a restore.
            } else {
                st.dirty = false;
                Some(st.current.take())
            }
        };
        if let Some(old) = current {
            let next = old
                .filter(|p| pages.contains(p))
                .or_else(|| pages.iter().find(|p| *p == HOME_PAGE).cloned())
                .or_else(|| pages.first().cloned());
            if let Some(next) = next {
                self.open_page(&next, false);
            }
        }
        self.back_button.set_sensitive(!self.state.borrow().history.is_empty());
        self.reload_list();
    }

    fn go_back(self: &Rc<Self>) {
        if !self.save() {
            return; // Stay here, and keep the Back list as it is.
        }
        let prev = self.state.borrow_mut().history.pop();
        if let Some(prev) = prev {
            self.open_page(&prev, false);
            self.back_button.set_sensitive(!self.state.borrow().history.is_empty());
        }
    }

    /// Reads a page, or a file from outside the notes folder.
    fn load(&self, id: &str) -> std::io::Result<LoadedPage> {
        if textfile::is_external(id) {
            let bytes = std::fs::read(id)?;
            let (text, encoding) = textfile::decode(&bytes)?;
            Ok(LoadedPage { text, encoding, bytes: Some(bytes) })
        } else {
            self.state.borrow().notebook.load(id)
        }
    }

    /// What the file of a page (or outside file) holds right now.
    fn bytes_on_disk(&self, id: &str) -> std::io::Result<Option<Vec<u8>>> {
        if textfile::is_external(id) {
            textfile::read_if_exists(std::path::Path::new(id))
        } else {
            textfile::read_if_exists(&self.state.borrow().notebook.page_path(id))
        }
    }

    /// All the text, with the marks that are out of sight. (GTK leaves those out when the
    /// last argument of `text` is false, so that must never be used for saving.)
    fn editor_text(&self) -> String {
        self.buffer.text(&self.buffer.start_iter(), &self.buffer.end_iter(), true).to_string()
    }

    /// Saves the current page if it has changes. Returns false if it was not saved:
    /// saving failed, or another program changed the file and the user must choose.
    fn save(self: &Rc<Self>) -> bool {
        let (id, dirty) = {
            let st = self.state.borrow();
            (st.current.clone(), st.dirty)
        };
        let Some(id) = id else { return true };
        if !dirty {
            return true;
        }
        let text = self.editor_text();
        let result = {
            let st = self.state.borrow();
            let known = st.on_disk.as_deref();
            if textfile::is_external(&id) {
                textfile::save_checked(std::path::Path::new(&id), &text, st.encoding, known)
            } else {
                st.notebook.save(&id, &text, st.encoding, known)
            }
        };
        match result {
            Ok(SaveOutcome::Saved { bytes, encoding }) => {
                {
                    let mut st = self.state.borrow_mut();
                    st.on_disk = Some(bytes);
                    st.encoding = encoding;
                    st.dirty = false;
                }
                self.update_title();
                self.set_status(&format!("Saved \"{id}\""));
                true
            }
            Ok(SaveOutcome::ChangedOnDisk) => {
                self.set_status(&format!("Not saved: another program changed \"{id}\""));
                self.ask_which_version(&id);
                false
            }
            Err(e) => {
                self.set_status(&format!("Could not save \"{id}\": {e}"));
                false
            }
        }
    }

    /// If another program changed the open file and there is nothing unsaved here,
    /// shows the new text.
    fn reload_if_changed(&self) {
        let id = {
            let st = self.state.borrow();
            match &st.current {
                Some(id) if !st.dirty => id.clone(),
                _ => return, // With unsaved typing, saving asks what to do instead.
            }
        };
        match self.bytes_on_disk(&id) {
            Ok(Some(now)) if self.state.borrow().on_disk.as_ref() != Some(&now) => {}
            _ => return, // the same as before, or gone (then typing here makes it again)
        }
        if self.show_disk_version(&id) {
            self.set_status(&format!("Another program changed \"{id}\"; showing the new text"));
        }
    }

    /// Puts what is on disk in the editor, with the cursor where it was.
    fn show_disk_version(&self, id: &str) -> bool {
        let page = match self.load(id) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(&format!("Another program changed \"{id}\", but it can't be opened: {e}"));
                return false;
            }
        };
        let cursor = self.buffer.cursor_position();
        {
            let mut st = self.state.borrow_mut();
            st.loading = true;
            st.encoding = page.encoding;
            st.on_disk = page.bytes;
            st.dirty = false;
        }
        self.buffer.set_text(&page.text);
        self.buffer.place_cursor(&self.buffer.iter_at_offset(cursor.min(self.buffer.char_count())));
        self.mark_active.set(false);
        self.state.borrow_mut().loading = false;
        self.update_title();
        let view = self.text_view.clone();
        let mark = self.buffer.get_insert();
        glib::idle_add_local_once(move || view.scroll_to_mark(&mark, 0.1, false, 0.0, 0.0));
        true
    }

    /// The page has unsaved typing and another program changed its file: asks which
    /// text to keep. The other one goes to .trash, so neither is ever lost.
    fn ask_which_version(self: &Rc<Self>, id: &str) {
        if self.conflict_open.replace(true) {
            return; // already asking
        }
        let name = if textfile::is_external(id) {
            textfile::display_name(std::path::Path::new(id))
        } else {
            id.replace('/', " › ")
        };
        let win = gtk::Window::builder()
            .title("Changed by another program")
            .transient_for(&self.window)
            .modal(true)
            .resizable(false)
            .build();
        let col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let message = format!(
            "Another program changed \"{name}\" while you were typing in it here.\n\n\
             Keep my text: the page as you see it here.\n\
             Use the other text: the file as the other program left it. Ward's TXT saves \
             while you type, so it can include the first part of what you typed.\n\n\
             The text you don't keep is put in the .trash folder inside your notes \
             folder, so you can still get it back. Until you choose, your newest \
             typing is not saved."
        );
        col.append(&gtk::Label::builder().label(message).xalign(0.0).wrap(true).max_width_chars(50).build());
        let later = gtk::Button::with_label("Not now");
        let theirs = gtk::Button::with_label("Use the other text");
        let mine = gtk::Button::with_label("Keep my text");
        mine.add_css_class("suggested-action");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&later);
        buttons.append(&theirs);
        buttons.append(&mine);
        col.append(&buttons);
        win.set_child(Some(&col));
        {
            let ui = self.clone();
            win.connect_close_request(move |_| {
                ui.conflict_open.set(false);
                glib::Propagation::Proceed
            });
        }
        {
            let win = win.clone();
            later.connect_clicked(move |_| win.close());
        }
        for (button, keep_mine) in [(&mine, true), (&theirs, false)] {
            let (ui, win, id) = (self.clone(), win.clone(), id.to_string());
            button.connect_clicked(move |_| {
                win.close();
                ui.keep_version(&id, keep_mine);
            });
        }
        let keys = gtk::EventControllerKey::new();
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);
        win.present();
        // You may still be typing when this appears, so a stray Space or Enter means "Not now".
        later.grab_focus();
    }

    /// Carries out the answer to `ask_which_version`.
    fn keep_version(self: &Rc<Self>, id: &str, keep_mine: bool) {
        if self.state.borrow().current.as_deref() != Some(id) {
            return;
        }
        // Look again: the file may have changed once more while the question was showing.
        let theirs = match self.bytes_on_disk(id) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(&format!("Can't read \"{id}\": {e}"));
                return;
            }
        };
        let Some(theirs) = theirs else {
            self.save(); // deleted meanwhile, so only the text here is left
            return;
        };
        let not_kept = if keep_mine {
            theirs.clone()
        } else {
            if let Err(e) = textfile::decode(&theirs) {
                self.set_status(&format!("The other text can't be opened: {e}"));
                return;
            }
            textfile::encode(&self.editor_text(), self.state.borrow().encoding).0
        };
        let copy = self.state.borrow().notebook.keep_copy(id, &not_kept);
        let copy = match copy {
            Ok(c) => c,
            Err(e) => {
                self.set_status(&format!("Nothing was changed, because a copy could not be made in .trash: {e}"));
                return;
            }
        };
        let done = if keep_mine {
            self.state.borrow_mut().on_disk = Some(theirs);
            self.save()
        } else {
            self.show_disk_version(id)
        };
        if done {
            self.reload_list();
            self.set_status(&format!("Done. The text you didn't keep is in {}", copy.display()));
        }
    }

    /// Loads (or unloads) the dictionary to match the settings, then re-checks the page.
    fn load_speller(&self) {
        let (on, chosen) = {
            let s = self.settings.borrow();
            (s.spell_check, s.spell_language.clone())
        };
        let speller = if on {
            let langs = spell::available_languages();
            let env_lang = std::env::var("LANG").ok();
            match spell::pick_language(&chosen, &langs, env_lang.as_deref()) {
                Some(lang) => match Speller::load(&lang, &spell::personal_path()) {
                    Ok(sp) => Some(sp),
                    Err(e) => {
                        self.set_status(&e);
                        None
                    }
                },
                None => {
                    self.set_status("Spell check: no dictionary installed (sudo apt install hunspell-en-us)");
                    None
                }
            }
        } else {
            None
        };
        *self.speller.borrow_mut() = speller;
        self.check_spelling();
    }

    /// Re-checks spelling shortly after typing stops, so typing stays smooth.
    fn schedule_spell_check(self: &Rc<Self>) {
        if self.spell_pending.replace(true) {
            return;
        }
        let ui = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(400), move || {
            ui.spell_pending.set(false);
            ui.check_spelling();
        });
    }

    /// Underlines every misspelled word in the page.
    fn check_spelling(&self) {
        let (start, end) = self.buffer.bounds();
        self.buffer.remove_tag(&self.spell_tag, &start, &end);
        let speller = self.speller.borrow();
        let Some(sp) = speller.as_ref() else { return };
        let text = self.buffer.text(&start, &end, true);
        for w in sp.misspelled(&text) {
            let a = self.buffer.iter_at_offset(w.start as i32);
            let b = self.buffer.iter_at_offset(w.end as i32);
            self.buffer.apply_tag(&self.spell_tag, &a, &b);
        }
    }

    /// Before the right-click menu opens: if the click is on a misspelled word,
    /// add its suggestions and "Add to dictionary" to the menu.
    fn prepare_spell_menu(&self, x: f64, y: f64) {
        *self.spell_target.borrow_mut() = None;
        self.text_view.set_extra_menu(None::<&gio::MenuModel>);
        let speller = self.speller.borrow();
        let Some(sp) = speller.as_ref() else { return };
        let (bx, by) = self.text_view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let Some(iter) = self.text_at(bx, by) else { return };
        if !iter.has_tag(&self.spell_tag) {
            return;
        }
        let offset = iter.offset() as usize;
        let text = self.buffer.text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        let Some(word) = spell::words(&text).into_iter().find(|w| w.start <= offset && offset < w.end) else {
            return;
        };
        let menu = gio::Menu::new();
        let suggestions = gio::Menu::new();
        let found = sp.suggest(&word.text);
        if found.is_empty() {
            suggestions.append(Some("(no suggestions)"), Some("spell.none"));
        }
        for s in &found {
            let item = gio::MenuItem::new(Some(s), None);
            item.set_action_and_target_value(Some("spell.replace"), Some(&s.to_variant()));
            suggestions.append_item(&item);
        }
        menu.append_section(None, &suggestions);
        let extra = gio::Menu::new();
        extra.append(Some(&format!("Add “{}” to dictionary", word.text)), Some("spell.add"));
        menu.append_section(None, &extra);
        self.text_view.set_extra_menu(Some(&menu));
        *self.spell_target.borrow_mut() = Some((word.start as i32, word.end as i32, word.text));
    }

    /// Replaces the right-clicked word with a suggestion.
    fn replace_target(&self, replacement: &str) {
        let Some((start, end, word)) = self.spell_target.borrow_mut().take() else { return };
        let mut a = self.buffer.iter_at_offset(start);
        let mut b = self.buffer.iter_at_offset(end);
        if self.buffer.text(&a, &b, true) != word {
            return; // the text changed since the menu opened
        }
        self.buffer.begin_user_action();
        self.own_edit.set(true);
        self.buffer.delete(&mut a, &mut b);
        self.buffer.insert(&mut a, replacement);
        self.own_edit.set(false);
        self.buffer.end_user_action();
    }

    /// Adds the right-clicked word to your own word list.
    fn add_target_to_dictionary(&self) {
        let Some((_, _, word)) = self.spell_target.borrow_mut().take() else { return };
        let result = match self.speller.borrow_mut().as_mut() {
            Some(sp) => sp.add(&word),
            None => return,
        };
        match result {
            Ok(()) => self.set_status(&format!("Added “{word}” to your dictionary")),
            Err(e) => self.set_status(&format!("Could not add “{word}”: {e}")),
        }
        self.check_spelling();
    }

    /// Colours every [[link]] and {#bookmark} in the editor.
    fn highlight_links(&self) {
        let (start, end) = self.buffer.bounds();
        self.buffer.remove_tag(&self.link_tag, &start, &end);
        self.buffer.remove_tag(&self.bookmark_tag, &start, &end);
        let text = self.buffer.text(&start, &end, true);
        for link in storage::find_links(&text) {
            let a = self.buffer.iter_at_offset(link.start as i32);
            let b = self.buffer.iter_at_offset(link.end as i32);
            self.buffer.apply_tag(&self.link_tag, &a, &b);
        }
        for mark in bookmarks::find(&text) {
            let a = self.buffer.iter_at_offset(mark.start as i32);
            let b = self.buffer.iter_at_offset(mark.end as i32);
            self.buffer.apply_tag(&self.bookmark_tag, &a, &b);
        }
    }

    /// Shows titles, headings and sizes as they should look, and their markers small and gray.
    fn show_formatting(&self) {
        let text = if self.shows_formatting() { self.editor_text() } else { String::new() };
        let sizes = format::find_sizes(&text);
        let headings = format::headings_after(&text, &sizes);

        let mut markers: Vec<(usize, usize)> =
            sizes.iter().flat_map(|s| [(s.start, s.text), (s.text_end, s.end)]).collect();
        // The # of a title that has no words yet stays big, so the cursor shows the size.
        markers.extend(headings.iter().filter(|h| h.text < h.end).map(|h| (h.marker, h.text)));
        markers.sort_unstable();
        self.set_tagged(&self.marker_tag, &markers);
        let hidden = if self.marks_hidden() { format::marks(&text) } else { Vec::new() };
        self.set_tagged(&self.hidden_tag, &hidden);

        // The words of a heading, without the parts that have a size of their own.
        let mut own_size: Vec<(usize, usize)> = sizes.iter().map(|s| (s.start, s.end)).collect();
        own_size.extend(&markers);
        own_size.sort_unstable();
        for (i, (line_tag, words_tag)) in self.heading_tags.iter().enumerate() {
            let mut lines = Vec::new();
            let mut words = Vec::new();
            for h in headings.iter().filter(|h| usize::from(h.level) == i + 1) {
                lines.push((h.start, h.end));
                let mut at = h.start;
                let first = own_size.partition_point(|&(_, end)| end <= h.start);
                for &(from, to) in own_size[first..].iter().take_while(|&&(from, _)| from < h.end) {
                    if from > at {
                        words.push((at, from));
                    }
                    at = at.max(to);
                }
                if at < h.end {
                    words.push((at, h.end));
                }
            }
            self.set_tagged(line_tag, &lines);
            self.set_tagged(words_tag, &words);
        }

        let table = self.buffer.tag_table();
        for size in format::MIN_SIZE..=format::MAX_SIZE {
            let places: Vec<(usize, usize)> =
                sizes.iter().filter(|s| s.size == size && s.text < s.text_end).map(|s| (s.text, s.text_end)).collect();
            let name = format!("size-{size}");
            let tag = match table.lookup(&name) {
                Some(tag) => tag,
                None if places.is_empty() => continue,
                None => {
                    let tag = gtk::TextTag::builder().name(name).size_points(f64::from(size)).build();
                    table.add(&tag);
                    tag
                }
            };
            self.set_tagged(&tag, &places);
        }
    }

    /// Puts `tag` on exactly these places (in order). Text that already has it right is left
    /// alone: changing the size of text makes GTK lay it out again, which could make a long page jump.
    fn set_tagged(&self, tag: &gtk::TextTag, places: &[(usize, usize)]) {
        let mut now = Vec::new();
        let mut iter = self.buffer.start_iter();
        while iter.starts_tag(Some(tag)) || iter.forward_to_tag_toggle(Some(tag)) {
            if !iter.starts_tag(Some(tag)) {
                break;
            }
            let start = iter.offset() as usize;
            iter.forward_to_tag_toggle(Some(tag));
            now.push((start, iter.offset() as usize));
        }
        let at = |pos: usize| self.buffer.iter_at_offset(pos as i32);
        for place in now.iter().filter(|p| places.binary_search(p).is_err()) {
            self.buffer.remove_tag(tag, &at(place.0), &at(place.1));
        }
        for place in places.iter().filter(|p| now.binary_search(p).is_err()) {
            self.buffer.apply_tag(tag, &at(place.0), &at(place.1));
        }
    }

    /// True if the marks of titles, sizes and bookmarks are out of sight in this text.
    fn marks_hidden(&self) -> bool {
        !self.settings.borrow().show_marks && self.shows_formatting()
    }

    /// Shows the marks, or takes them out of sight, from now on.
    fn show_marks(&self, show: bool) {
        self.change_settings(|s| s.show_marks = show);
        self.show_formatting();
        self.find_matches();
        self.set_status(if show {
            "Marks are shown. Ctrl+M hides them again."
        } else {
            "Marks are hidden. Ctrl+M shows them."
        });
    }

    /// Before text is typed or pasted at `iter`: a better place, out of the way of hidden marks.
    fn keep_marks_typing(&self, iter: &gtk::TextIter, typed: &str) -> Option<gtk::TextIter> {
        if self.own_edit.get() || self.state.borrow().loading || !self.marks_hidden() {
            return None;
        }
        let at = iter.offset();
        let to = format::typing_position(&self.editor_text(), at as usize, typed) as i32;
        if to == at {
            return None;
        }
        let place = self.buffer.iter_at_offset(to);
        // The cursor goes along, or the next letter would be typed in front of this one.
        if to > at && self.buffer.cursor_position() == at {
            self.buffer.place_cursor(&place);
        }
        Some(place)
    }

    /// Before text is deleted: deletes what `format::deletion` says instead, if that is
    /// different, and gives the place where that was.
    fn keep_marks_deleting(&self, start: &gtk::TextIter, end: &gtk::TextIter) -> Option<gtk::TextIter> {
        if self.own_edit.get() || self.state.borrow().loading || !self.marks_hidden() {
            return None;
        }
        let (a, b) = (start.offset() as usize, end.offset() as usize);
        let cursor = self.buffer.cursor_position() as usize;
        let text = self.editor_text();
        // Only marks are highlighted, which can't be seen: there is nothing to delete.
        let nothing = self.buffer.has_selection() && format::only_marks(&text, a, b);
        let plan = if nothing { None } else { format::deletion(&text, a, b, cursor) };
        if plan.as_ref().is_some_and(|p| (p.start, p.end) == (a, b) && p.put_back.is_empty()) {
            return None;
        }
        self.buffer.stop_signal_emission_by_name("delete-range");
        let mut now = *start;
        if let Some(plan) = plan {
            let was = self.own_edit.replace(true);
            let mut from = self.buffer.iter_at_offset(plan.start as i32);
            let mut to = self.buffer.iter_at_offset(plan.end as i32);
            self.buffer.begin_user_action();
            self.buffer.delete(&mut from, &mut to);
            self.buffer.insert(&mut from, &plan.put_back);
            self.buffer.end_user_action();
            self.own_edit.set(was);
            now = from;
        }
        // Marks that were highlighted along with the words may still be there.
        self.buffer.place_cursor(&now);
        Some(now)
    }

    /// Titles and sizes are for pages and .txt or .md files. In other files, such as a script,
    /// a # at the start of a line means something else.
    fn shows_formatting(&self) -> bool {
        match &self.state.borrow().current {
            Some(id) if textfile::is_external(id) => {
                let ending = std::path::Path::new(id).extension().map(|e| e.to_string_lossy().to_lowercase());
                matches!(ending.as_deref(), Some("txt" | "text" | "md"))
            }
            _ => true,
        }
    }

    /// Makes the text in the editor `new`, by replacing only the part that is different, as one
    /// step for Undo. Returns false if it was the same already.
    fn change_text(&self, new: &str) -> bool {
        let (a, b): (Vec<char>, Vec<char>) = (self.editor_text().chars().collect(), new.chars().collect());
        if a == b {
            return false;
        }
        let same_start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let same_end = a[same_start..].iter().rev().zip(b[same_start..].iter().rev()).take_while(|(x, y)| x == y).count();
        let mut from = self.buffer.iter_at_offset(same_start as i32);
        let mut to = self.buffer.iter_at_offset((a.len() - same_end) as i32);
        self.own_edit.set(true);
        self.buffer.begin_user_action();
        self.buffer.delete(&mut from, &mut to);
        self.buffer.insert(&mut from, &b[same_start..b.len() - same_end].iter().collect::<String>());
        self.buffer.end_user_action();
        self.own_edit.set(false);
        true
    }

    /// Changes the look of the highlighted text (or the text at the cursor) with one of the
    /// functions in format.rs. Returns false if this text can't be changed.
    fn change_look(&self, change: impl FnOnce(&str, usize, usize) -> format::Edited) -> bool {
        if self.page_to_edit().is_none() {
            return false;
        }
        if !self.shows_formatting() {
            self.set_status("Titles and sizes work in your pages and in .txt files");
            return false;
        }
        let old = self.editor_text();
        let cursor = self.buffer.cursor_position();
        let (start, end) = self.highlighted_range().unwrap_or((cursor, cursor));
        let new = change(&old, start as usize, end as usize);

        self.change_text(&new.text);
        self.buffer.select_range(
            &self.buffer.iter_at_offset(new.end as i32),
            &self.buffer.iter_at_offset(new.start as i32),
        );
        self.mark_active.set(false);
        // Once the menu has closed, go on typing where you were.
        let view = self.text_view.clone();
        glib::idle_add_local_once(move || {
            view.grab_focus();
            view.scroll_mark_onscreen(&view.buffer().get_insert());
        });
        true
    }

    /// The "Title" menu: a title (1), heading (2), small heading (3) or normal text (0).
    fn make_heading(&self, level: u8) {
        if self.change_look(|text, start, end| format::set_heading(text, start, end, level)) {
            self.set_status(match level {
                1 => "Title. Press Enter to go on with normal text on the next line.",
                2 => "Heading. Press Enter to go on with normal text on the next line.",
                3 => "Small heading. Press Enter to go on with normal text on the next line.",
                _ => "Normal text",
            });
        }
    }

    /// The "Size" menu: this size in points, or the normal size.
    fn set_text_size(&self, size: Option<u32>) {
        if self.change_look(|text, start, end| format::set_size(text, start, end, size)) {
            self.set_status(&match size {
                Some(size) => format!("Size {size}. To go back: Size, then Normal size."),
                None => "Normal size".to_string(),
            });
        }
    }

    /// "Bigger" and "Smaller" in the "Size" menu.
    fn step_text_size(&self, bigger: bool) {
        let (_, normal) = self.editor_font();
        if self.change_look(|text, start, end| format::step_size(text, start, end, bigger, normal)) {
            self.set_status(if bigger { "Bigger" } else { "Smaller" });
        }
    }

    /// "Other size…": asks for a size.
    fn ask_text_size(self: &Rc<Self>, message: &str) {
        if self.page_to_edit().is_none() {
            return;
        }
        let ui = self.clone();
        self.ask("Text size", message, Some("16"), "Set size", false, move |typed| match format::parse_size(&typed) {
            Some(size) => ui.set_text_size(Some(size)),
            None => ui.ask_text_size("That size can't be used. Type a whole number from 6 to 72:"),
        });
    }

    /// The name of the link under the mouse at (x, y), if there is one.
    fn link_at(&self, x: f64, y: f64) -> Option<String> {
        let (bx, by) = self.text_view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let iter = self.text_at(bx, by)?;
        if !iter.has_tag(&self.link_tag) {
            return None;
        }
        let offset = iter.offset() as usize;
        let text = self.buffer.text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        storage::find_links(&text)
            .into_iter()
            .find(|l| l.start <= offset && offset < l.end)
            .map(|l| l.name)
    }

    /// The whole text in the editor and the page it belongs to, for placing something in it.
    /// `None` (with a message) if this text can't be changed.
    fn page_to_edit(&self) -> Option<String> {
        let id = self.state.borrow().current.clone();
        if id.is_none() {
            self.set_status("Open a page first");
        } else if !self.text_view.is_editable() {
            self.set_status("This file is read-only");
            return None;
        }
        id
    }

    /// Puts text at `pos`, or just after the link, bookmark or # that `pos` is inside.
    fn insert_whole(&self, pos: i32, new: &str) {
        let at = bookmarks::insert_position(&self.editor_text(), pos.max(0) as usize);
        let mut iter = self.buffer.iter_at_offset(at as i32);
        self.own_edit.set(true);
        self.buffer.begin_user_action();
        self.buffer.insert(&mut iter, new);
        self.buffer.end_user_action();
        self.own_edit.set(false);
        self.buffer.place_cursor(&iter);
        self.text_view.grab_focus();
    }

    /// "Place a bookmark here…" (Ctrl+B): asks for its name.
    fn ask_place_bookmark(self: &Rc<Self>) {
        let Some(page) = self.page_to_edit() else { return };
        if textfile::is_external(&page) {
            self.set_status("Bookmarks work in pages in your notes folder. Import this file as a page (Ctrl+I) to put one in it.");
            return;
        }
        // The bookmark goes at the cursor, or in front of the highlighted text.
        let (pos, name) = match self.buffer.selection_bounds() {
            Some((a, b)) => (a.offset(), bookmarks::suggested_name(&self.buffer.text(&a, &b, false))),
            None => (self.buffer.cursor_position(), String::new()),
        };
        self.ask_bookmark_name(page, pos, "Name for the bookmark at the cursor:", &name);
    }

    fn ask_bookmark_name(self: &Rc<Self>, page: String, pos: i32, message: &str, name: &str) {
        let ui = self.clone();
        self.ask("Place a bookmark", message, Some(name), "Place", false, move |wanted| {
            if let Err(e) = ui.place_bookmark(&page, pos, &wanted) {
                // Ask again, so the name can be corrected.
                ui.ask_bookmark_name(page.clone(), pos, &format!("{e}.\n\nName for the bookmark at the cursor:"), &wanted);
            }
        });
    }

    fn place_bookmark(self: &Rc<Self>, page: &str, pos: i32, wanted: &str) -> std::io::Result<()> {
        let name = bookmarks::valid_name(wanted)?;
        // Save first, so a bookmark typed a moment ago is found too.
        if !self.save() || self.state.borrow().current.as_deref() != Some(page) {
            return Ok(()); // the reason is already on the message line
        }
        // One name, one place: otherwise a link wouldn't know where to go.
        if let Some(taken) = self.state.borrow().notebook.find_bookmark(page, &name)? {
            return Err(std::io::Error::other(format!(
                "There is already a bookmark called \"{}\", on the page \"{}\"",
                taken.bookmark.name,
                taken.page.replace('/', " › ")
            )));
        }
        self.insert_whole(pos, &bookmarks::marker_text(&name));
        if self.save() {
            let seen = if self.marks_hidden() { " It is out of sight; Ctrl+M shows it." } else { "" };
            self.set_status(&format!("Placed the bookmark \"{name}\".{seen} To link to it from any page: Bookmark, then Link to a bookmark (Ctrl+K)."));
        }
        Ok(())
    }

    /// "Link to a bookmark…" (Ctrl+K): pick one from all pages; a link to it goes at the cursor.
    fn ask_link_bookmark(self: &Rc<Self>) {
        let Some(from) = self.page_to_edit() else { return };
        if !self.save() {
            return;
        }
        let places = match self.state.borrow().notebook.bookmarks() {
            Ok(p) => p,
            Err(e) => {
                self.set_status(&format!("Can't read the notes folder: {e}"));
                return;
            }
        };
        if places.is_empty() {
            self.tell(
                "Link to a bookmark",
                "There are no bookmarks yet.\n\nClick the place in a page you want to link to, then choose Bookmark, Place a bookmark here (Ctrl+B).",
            );
            return;
        }
        let win = gtk::Window::builder()
            .title("Link to a bookmark")
            .transient_for(&self.window)
            .modal(true)
            .default_width(420)
            .default_height(420)
            .build();
        let col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        col.append(&gtk::Label::builder().label("Which bookmark should the link go to?").xalign(0.0).build());
        let find = gtk::SearchEntry::builder().placeholder_text("Find a bookmark or page").build();
        col.append(&find);

        // One row for each bookmark, in the same order as `places`.
        let list = gtk::ListBox::new();
        list.set_activate_on_single_click(false);
        for place in &places {
            let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            row.set_margin_start(6);
            let name = gtk::Label::builder()
                .label(place.bookmark.name.as_str())
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .build();
            name.add_css_class("heading");
            row.append(&name);
            let page = gtk::Label::builder()
                .label(format!("on {}", place.page.replace('/', " › ")))
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::Start)
                .build();
            page.add_css_class("dim-label");
            row.append(&page);
            list.append(&gtk::ListBoxRow::builder().child(&row).build());
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .has_frame(true)
            .build();
        col.append(&scroll);
        let cancel = gtk::Button::with_label("Cancel");
        let ok = gtk::Button::with_label("Add link");
        ok.add_css_class("suggested-action");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&cancel);
        buttons.append(&ok);
        col.append(&buttons);
        win.set_child(Some(&col));
        {
            let ok = ok.clone();
            list.connect_row_selected(move |_, row| ok.set_sensitive(row.is_some()));
        }
        list.select_row(list.row_at_index(0).as_ref());

        // Typing in the find box leaves only the matching bookmarks, with the first one picked.
        let texts: Rc<Vec<String>> = Rc::new(
            places.iter().map(|p| format!("{}\n{}", p.bookmark.name, p.page.replace('/', " › ")).to_lowercase()).collect(),
        );
        {
            let (find, texts) = (find.clone(), texts.clone());
            list.set_filter_func(move |row| {
                let words = find.text().trim().to_lowercase();
                texts.get(row.index() as usize).is_some_and(|t| t.contains(&words))
            });
        }
        {
            let list = list.clone();
            find.connect_changed(move |find| {
                list.invalidate_filter();
                let words = find.text().trim().to_lowercase();
                let first = texts.iter().position(|t| t.contains(&words));
                list.select_row(first.and_then(|i| list.row_at_index(i as i32)).as_ref());
            });
        }

        // Add link button, Enter in the find box, or double-click (or Enter) on a bookmark.
        let pos = self.buffer.cursor_position();
        let go = {
            let (ui, win, list) = (self.clone(), win.clone(), list.clone());
            move || {
                let Some(place) = list.selected_row().and_then(|r| places.get(r.index() as usize)) else { return };
                win.close();
                ui.link_to_bookmark(&from, pos, place);
            }
        };
        {
            let go = go.clone();
            ok.connect_clicked(move |_| go());
        }
        {
            let go = go.clone();
            find.connect_activate(move |_| go());
        }
        list.connect_row_activated(move |_, _| go());
        {
            let win = win.clone();
            cancel.connect_clicked(move |_| win.close());
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);
        win.present();
        find.grab_focus();
    }

    /// Puts a link to `place` in the page `from`.
    fn link_to_bookmark(self: &Rc<Self>, from: &str, pos: i32, place: &bookmarks::Place) {
        if self.state.borrow().current.as_deref() != Some(from) {
            return;
        }
        let name = &place.bookmark.name;
        // If the same name was typed in two places, the link could go to the other one.
        let goes_to = self.state.borrow().notebook.find_bookmark(from, name).ok().flatten();
        if goes_to.is_some_and(|p| p.page != place.page || p.bookmark.start != place.bookmark.start) {
            self.tell(
                "Link to a bookmark",
                &format!("There is more than one bookmark called \"{name}\", so a link would go to a different one. Give one of them another name first."),
            );
            return;
        }
        self.insert_whole(pos, &storage::link_text(&bookmarks::link_name(name)));
        if self.save() {
            self.set_status(&format!("Linked to the bookmark \"{name}\" on \"{}\"", place.page.replace('/', " › ")));
        }
    }

    /// Opens the page a bookmark is on and shows that place.
    fn go_to_bookmark(self: &Rc<Self>, from: &str, name: &str) {
        // A bookmark typed in this text comes first (this also covers opened files).
        let here = bookmarks::find_named(&self.editor_text(), name);
        if here.is_none() {
            let found = self.state.borrow().notebook.find_bookmark(from, name);
            match found {
                Ok(Some(place)) => {
                    self.open_page(&place.page, true);
                    if self.state.borrow().current.as_deref() != Some(place.page.as_str()) {
                        return; // the reason is already on the message line
                    }
                    self.focus_branch(&place.page);
                }
                Ok(None) => {
                    self.set_status(&format!("There is no bookmark called \"{name}\". It may have been deleted or renamed."));
                    return;
                }
                Err(e) => {
                    self.set_status(&format!("Can't read the notes folder: {e}"));
                    return;
                }
            }
        }
        let Some(mark) = here.or_else(|| bookmarks::find_named(&self.editor_text(), name)) else { return };
        self.buffer.place_cursor(&self.buffer.iter_at_offset(mark.end as i32));
        self.mark_active.set(false);
        self.text_view.grab_focus();
        self.set_status(&format!("Bookmark \"{}\"", mark.name));
        // Near the top of the window, once the page has been laid out.
        let view = self.text_view.clone();
        let cursor = self.buffer.get_insert();
        glib::idle_add_local_once(move || view.scroll_to_mark(&cursor, 0.0, true, 0.0, 0.1));
    }

    /// Opens the page a link points to, creating it as a sub-page if it doesn't exist yet.
    fn follow_link(self: &Rc<Self>, name: &str) {
        let Some(from) = self.state.borrow().current.clone() else { return };
        // Save first, so the link itself is on disk before we leave the page.
        if !self.save() {
            return;
        }
        if let Some(bookmark) = bookmarks::linked_bookmark(name) {
            // A page whose own name starts with # keeps its links.
            let page = self.state.borrow().notebook.resolve_link(&from, name);
            if !matches!(page, Ok((_, true))) {
                self.go_to_bookmark(&from, bookmark);
                return;
            }
        }
        if textfile::is_external(&from) {
            // In a file from outside the notes folder, [[Name]] opens Name.txt beside it,
            // or else a top-level page called Name.
            if let Some(path) = textfile::sibling_link(std::path::Path::new(&from), name) {
                self.open_file(&path);
                return;
            }
            let top = self.state.borrow().notebook.resolve_link(storage::HOME_PAGE, name);
            match top {
                Ok((id, true)) => self.open_page(&id, true),
                _ => self.set_status(&format!("There is no {name}.txt beside this file, and no page called \"{name}\"")),
            }
            return;
        }
        let resolved = self.state.borrow().notebook.resolve_link(&from, name);
        let (id, exists) = match resolved {
            Ok(r) => r,
            Err(e) => {
                self.set_status(&e.to_string());
                return;
            }
        };
        if !exists {
            let made = self.state.borrow().notebook.write(&id, "");
            if let Err(e) = made {
                self.set_status(&format!("Could not create \"{id}\": {e}"));
                return;
            }
        }
        self.open_page(&id, true);
        if self.state.borrow().current.as_deref() == Some(id.as_str()) {
            self.focus_branch(&id);
        }
        if !exists {
            self.set_status(&format!("Created new sub-page \"{id}\""));
        }
    }

    /// The "Add link" button: links to an existing page with that name, or makes a new sub-page.
    fn add_link(self: &Rc<Self>, wanted: &str) -> std::io::Result<String> {
        let name = storage::valid_page_name(wanted)?;
        let Some(current) = self.state.borrow().current.clone() else {
            return Err(std::io::Error::other("Open a page first"));
        };
        if textfile::is_external(&current) {
            return Err(std::io::Error::other(
                "Sub-pages can only be added to pages in your notes folder. You can still type [[Name]] to link to Name.txt beside this file.",
            ));
        }
        let (id, exists) = self.state.borrow().notebook.resolve_link(&current, &name)?;
        if let (false, Some(bookmark)) = (exists, bookmarks::linked_bookmark(&name)) {
            // "#Name" means a bookmark, so don't make a page called that.
            self.save();
            let Some(place) = self.state.borrow().notebook.find_bookmark(&current, bookmark)? else {
                return Err(std::io::Error::other(format!("There is no bookmark called \"{bookmark}\"")));
            };
            let link = bookmarks::link_name(&place.bookmark.name);
            self.insert_whole(self.buffer.cursor_position(), &storage::link_text(&link));
            self.save();
            return Ok(format!("Linked to the bookmark \"{}\"", place.bookmark.name));
        }
        if !exists {
            self.state.borrow().notebook.create(Some(&current), &name)?;
        }
        self.insert_whole(self.buffer.cursor_position(), &storage::link_text(&name));
        self.save();
        self.reload_list();
        Ok(if exists {
            format!("Linked to \"{id}\"")
        } else {
            format!("Created sub-page \"{id}\". Click the link to open it.")
        })
    }

    /// Opens a file from anywhere on the computer. A .txt file inside the notes
    /// folder opens as that page, so it keeps its links and sub-pages.
    fn open_file(self: &Rc<Self>, path: &std::path::Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if path.is_dir() {
            self.set_status(&format!("{} is a folder, not a file", path.display()));
            return;
        }
        let page = textfile::page_id_in(self.state.borrow().notebook.root(), &path);
        match page {
            Some(id) => self.open_page(&id, true),
            None => match path.to_str() {
                Some(p) => self.open_page(p, true),
                None => self.set_status("Ward's TXT can't open files whose names aren't valid text"),
            },
        }
        self.window.present();
    }

    /// The Open button (Ctrl+O): pick a file to open.
    fn choose_file(self: &Rc<Self>) {
        let ui = self.clone();
        self.pick_files("Open a text file", "_Open", false, move |paths| {
            for path in paths {
                ui.open_file(&path);
                ui.text_view.grab_focus();
            }
        });
    }

    /// Shows the file picker, and hands the chosen files to `on_files`.
    #[allow(deprecated)] // FileChooserNative still works, and runs on the older GTK of Debian 12.
    fn pick_files(
        self: &Rc<Self>,
        title: &str,
        accept_label: &str,
        several: bool,
        on_files: impl Fn(Vec<std::path::PathBuf>) + 'static,
    ) {
        let chooser = gtk::FileChooserNative::new(
            Some(title),
            Some(&self.window),
            gtk::FileChooserAction::Open,
            Some(accept_label),
            Some("_Cancel"),
        );
        chooser.set_select_multiple(several);
        // Several files are picked for an import, which can also read Word documents.
        let text = gtk::FileFilter::new();
        text.set_name(Some(if several { "Text and Word files" } else { "Text files" }));
        text.add_mime_type("text/plain");
        text.add_pattern("*.txt");
        if several {
            text.add_pattern("*.docx");
            text.add_pattern("*.DOCX");
        }
        chooser.add_filter(&text);
        let all = gtk::FileFilter::new();
        all.set_name(Some("All files"));
        all.add_pattern("*");
        chooser.add_filter(&all);
        // Start in the folder of the file that is open, or in the home folder.
        let current = self.state.borrow().current.clone();
        let start = current
            .filter(|c| textfile::is_external(c))
            .and_then(|c| std::path::Path::new(&c).parent().map(|p| p.to_path_buf()))
            .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from));
        if let Some(dir) = start {
            let _ = chooser.set_current_folder(Some(&gio::File::for_path(dir)));
        }
        let ui = self.clone();
        chooser.connect_response(move |chooser, response| {
            let files = chooser.files();
            chooser.destroy();
            ui.file_chooser.borrow_mut().take();
            if response == gtk::ResponseType::Accept {
                let paths: Vec<_> = (0..files.n_items())
                    .filter_map(|i| files.item(i).and_downcast::<gio::File>().and_then(|f| f.path()))
                    .collect();
                if !paths.is_empty() {
                    on_files(paths);
                }
            }
        });
        chooser.show();
        *self.file_chooser.borrow_mut() = Some(chooser);
    }

    /// "Import files (.txt, Word)…" (Ctrl+I): pick files, then the page they go under.
    fn ask_import(self: &Rc<Self>) {
        let ui = self.clone();
        self.pick_files("Import text or Word files as pages", "_Next", true, move |paths| ui.ask_import_place(paths));
    }

    /// Second step of an import: choose the page (heading) the new pages go under.
    fn ask_import_place(self: &Rc<Self>, paths: Vec<std::path::PathBuf>) {
        let pages = match self.state.borrow().notebook.pages() {
            Ok(p) => p,
            Err(e) => {
                self.set_status(&format!("Can't read the notes folder: {e}"));
                return;
            }
        };
        let win = gtk::Window::builder()
            .title("Import files")
            .transient_for(&self.window)
            .modal(true)
            .default_width(420)
            .default_height(480)
            .build();
        let col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let what = match paths.as_slice() {
            [one] => format!("Put \"{}\" under which page?", textfile::tab_name(&one.to_string_lossy())),
            many => format!("Put these {} files under which page?", many.len()),
        };
        col.append(&gtk::Label::builder().label(what).xalign(0.0).wrap(true).max_width_chars(50).build());
        let find = gtk::SearchEntry::builder().placeholder_text("Find a page").build();
        col.append(&find);

        // The first row is the top of the list; the others are your pages, indented as in the page list.
        // A row's widget name is its page id, or empty for the top.
        let list = gtk::ListBox::new();
        list.set_activate_on_single_click(false);
        let add_row = |id: &str, text: &str, indent: usize| {
            let label = gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .margin_start(6 + 18 * indent as i32)
                .margin_top(4)
                .margin_bottom(4)
                .ellipsize(pango::EllipsizeMode::End)
                .build();
            let row = gtk::ListBoxRow::builder().child(&label).build();
            row.set_widget_name(id);
            list.append(&row);
            row
        };
        let top = add_row("", "Top of the list (not under a page)", 0);
        // Start on the open page. Right after an import, start on the same heading as last
        // time instead, so files imported one by one don't end up under each other.
        let mut current = self.state.borrow().current.clone();
        if let Some((page, parent)) = &*self.last_import.borrow() {
            if current.as_ref() == Some(page) {
                current = parent.clone();
            }
        }
        let mut chosen = top;
        for id in &pages {
            let row = add_row(id, storage::page_title(id), storage::depth(id));
            if current.as_deref() == Some(id.as_str()) {
                chosen = row;
            }
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .has_frame(true)
            .build();
        col.append(&scroll);

        let place = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::Start).build();
        col.append(&place);
        let cancel = gtk::Button::with_label("Cancel");
        let ok = gtk::Button::with_label("Import");
        ok.add_css_class("suggested-action");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&cancel);
        buttons.append(&ok);
        col.append(&buttons);
        win.set_child(Some(&col));

        {
            let (place, ok) = (place.clone(), ok.clone());
            list.connect_row_selected(move |_, row| {
                ok.set_sensitive(row.is_some());
                place.set_text(&match row.map(|r| r.widget_name()) {
                    None => "No page matches".to_string(),
                    Some(id) if id.is_empty() => "Goes at the top of the list".to_string(),
                    Some(id) => format!("Goes under: {}", id.replace('/', " › ")),
                });
            });
        }
        list.select_row(Some(&chosen));

        // Typing in the find box leaves only the matching pages, with the first one picked.
        {
            let find = find.clone();
            list.set_filter_func(move |row| {
                let words = find.text().trim().to_lowercase();
                let id = row.widget_name();
                words.is_empty() || storage::page_title(&id).to_lowercase().contains(&words)
            });
        }
        {
            let list = list.clone();
            find.connect_changed(move |find| {
                list.invalidate_filter();
                let words = find.text().trim().to_lowercase();
                if words.is_empty() {
                    return;
                }
                let matches = |id: &str| storage::page_title(id).to_lowercase().contains(&words);
                if list.selected_row().is_some_and(|r| matches(&r.widget_name())) {
                    return;
                }
                let mut i = 0;
                let mut first = None;
                while let Some(row) = list.row_at_index(i) {
                    if matches(&row.widget_name()) {
                        first = Some(row);
                        break;
                    }
                    i += 1;
                }
                list.select_row(first.as_ref());
            });
        }

        // Import button, Enter in the find box, or double-click (or Enter) on a page.
        let go = {
            let (ui, win, list) = (self.clone(), win.clone(), list.clone());
            move || {
                let Some(row) = list.selected_row() else { return };
                let id = row.widget_name().to_string();
                win.close();
                ui.import_files(&paths, (!id.is_empty()).then_some(id.as_str()));
            }
        };
        {
            let go = go.clone();
            ok.connect_clicked(move |_| go());
        }
        {
            let go = go.clone();
            find.connect_activate(move |_| go());
        }
        list.connect_row_activated(move |_, _| go());
        {
            let win = win.clone();
            cancel.connect_clicked(move |_| win.close());
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);
        win.present();
        find.grab_focus();
        show_selected_row(&list);
    }

    /// Imports the files, shows the first new page, and says what happened.
    fn import_files(self: &Rc<Self>, paths: &[std::path::PathBuf], parent: Option<&str>) {
        let mut made = Vec::new();
        // What went wrong comes first in the message, then new names, then the rest.
        let (mut failed, mut renamed, mut notes) = (Vec::new(), Vec::new(), Vec::new());
        let (mut marks, mut links) = (0, 0);
        // Links may be made in the open page too, so its newest typing has to be in the file.
        if !self.save() {
            return; // the reason is already on the message line
        }
        let results = self.state.borrow().notebook.import_all(parent, paths);
        // Links to and from documents that were imported before.
        let linked = self.state.borrow().notebook.link_imported_pages();
        let mut linked = linked.unwrap_or_else(|e| {
            notes.push(format!("Links to documents you imported before could not be made: {e}."));
            Default::default()
        });
        for (path, result) in paths.iter().zip(results) {
            let name = textfile::tab_name(&path.to_string_lossy());
            match result {
                Ok(mut page) => {
                    let late = linked.remove(&page.id).unwrap_or(0);
                    page.links += late;
                    page.lost_links = page.lost_links.saturating_sub(late);
                    if page.numbered {
                        let title = storage::page_title(&page.id);
                        renamed.push(format!("{name} became \"{title}\", because that name was already used here."));
                    }
                    let count = |n: usize, one: &str, more: &str| {
                        if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
                    };
                    if page.lost_links > 0 {
                        let what = count(page.lost_links, "link", "links");
                        notes.push(format!("{name}: {what} to a place or document that was not found. The words are kept."));
                    }
                    if page.pictures > 0 {
                        notes.push(format!("{name}: {} left out.", count(page.pictures, "picture was", "pictures were")));
                    }
                    marks += page.bookmarks;
                    links += page.links;
                    made.push(page.id);
                }
                Err(e) => failed.push(format!("{name} was not imported: {e}.")),
            }
        }
        if let Some(first) = made.first() {
            *self.last_import.borrow_mut() = Some((first.clone(), parent.map(str::to_string)));
            self.search.set_text(""); // so the page list shows the new pages
            self.open_page(first, true);
            self.reload_list();
            show_selected_row(&self.list);
            self.text_view.grab_focus();
        }
        // What is left are links in pages that were there already, perhaps the open one.
        self.reload_if_changed();
        let mut mended: Vec<(String, usize)> = linked.into_iter().collect();
        mended.sort();
        for (page, n) in mended {
            let what = if n == 1 { "1 web address is a link".to_string() } else { format!("{n} web addresses are links") };
            notes.push(format!("In your page \"{}\", {what} now.", page.replace('/', " › ")));
        }
        let place = match parent {
            Some(p) => format!("under \"{}\"", p.replace('/', " › ")),
            None => "at the top of the list".to_string(),
        };
        let mut summary = match made.len() {
            0 => "Nothing was imported".to_string(),
            1 => format!("Imported \"{}\" {place}", storage::page_title(&made[0])),
            n => format!("Imported {n} files {place}"),
        };
        if marks + links > 0 {
            let s = |n: usize| if n == 1 { "" } else { "s" };
            summary.push_str(&format!(", with {marks} bookmark{} and {links} link{}", s(marks), s(links)));
        }
        match failed.len() {
            0 => {}
            1 => summary.push_str(". 1 file was NOT imported"),
            n => summary.push_str(&format!(". {n} files were NOT imported")),
        }
        self.set_status(&summary);
        let parts: Vec<String> = [failed, renamed, notes].iter().filter(|p| !p.is_empty()).map(|p| p.join("\n")).collect();
        if !parts.is_empty() {
            self.tell("Import files", &format!("{summary}.\n\n{}", parts.join("\n\n")));
        }
    }

    /// A small window with a message and an OK button. A long message can be scrolled.
    fn tell(&self, title: &str, message: &str) {
        let win = gtk::Window::builder()
            .title(title)
            .transient_for(&self.window)
            .modal(true)
            .resizable(false)
            .build();
        let col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let text = gtk::Label::builder().label(message).xalign(0.0).yalign(0.0).wrap(true).max_width_chars(50).build();
        let scroll = gtk::ScrolledWindow::builder()
            .child(&text)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .max_content_height(400)
            .build();
        col.append(&scroll);
        let ok = gtk::Button::builder().label("OK").halign(gtk::Align::End).build();
        col.append(&ok);
        win.set_child(Some(&col));
        {
            let win = win.clone();
            ok.connect_clicked(move |_| win.close());
        }
        win.present();
        ok.grab_focus();
    }

    /// The letter at a place in the text box, if there is one.
    fn text_at(&self, bx: i32, by: i32) -> Option<gtk::TextIter> {
        if self.not_laid_out(by) { None } else { self.text_view.iter_at_location(bx, by) }
    }

    /// True just after the text has changed, if GTK doesn't know yet which line is at `by`.
    /// It then takes a line that is higher up, and asking for the place in it can end the
    /// whole program: GTK counts the hidden marks too, and runs off the end of a line.
    fn not_laid_out(&self, by: i32) -> bool {
        let (line, _) = self.text_view.line_at_y(by);
        let mut end = line;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        // Not `iter_location`: that has no height behind a hidden mark.
        let (bottom, _) = self.text_view.cursor_locations(Some(&end));
        // Below the last line is fine: there is no other line to run into.
        by > bottom.y() + bottom.height() && line.line() + 1 < self.buffer.line_count()
    }

    /// The place in the text nearest to a click at (x, y), also when the click is
    /// past the end of a line, on an empty line, or below the last line.
    fn iter_at_click(&self, x: f64, y: f64) -> gtk::TextIter {
        use glib::translate::{ToGlibPtr, ToGlibPtrMut, Uninitialized};
        let (bx, by) = self.text_view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        // GTK always fills in the nearest place; the Rust wrapper only hands it back
        // when the click is right on a letter, so ask GTK directly.
        unsafe {
            let mut iter = gtk::TextIter::uninitialized();
            gtk::ffi::gtk_text_view_get_iter_at_location(
                self.text_view.to_glib_none().0,
                iter.to_glib_none_mut().0,
                bx,
                by,
            );
            iter
        }
    }

    /// Ctrl+click or Alt+click at `at`: selects from the mark (the last plain click)
    /// to there. Ctrl selects back to a mark before `at`, or to the left margin;
    /// Alt selects on to a mark after `at`, or to the right margin.
    fn select_with_mark(&self, at: &gtk::TextIter, ctrl: bool) {
        let mark = self.mark_active.get().then(|| self.buffer.iter_at_mark(&self.select_mark));
        let (start, end) = if ctrl {
            let start = match mark {
                Some(m) if m.offset() < at.offset() => m,
                _ => {
                    let mut line_start = *at;
                    self.text_view.backward_display_line_start(&mut line_start);
                    line_start
                }
            };
            (start, *at)
        } else {
            let end = match mark {
                Some(m) if m.offset() > at.offset() => m,
                _ => {
                    let mut line_end = *at;
                    self.text_view.forward_display_line_end(&mut line_end);
                    line_end
                }
            };
            (*at, end)
        };
        // The cursor goes where you clicked; the other end stays put.
        if ctrl {
            self.buffer.select_range(&end, &start);
        } else {
            self.buffer.select_range(&start, &end);
        }
    }

    /// Where the highlighted text starts and ends, if any is highlighted.
    fn highlighted_range(&self) -> Option<(i32, i32)> {
        self.buffer.selection_bounds().map(|(start, end)| (start.offset(), end.offset()))
    }

    /// Copies the highlighted text, when "Copy highlighted text" is on in Settings.
    fn copy_highlighted(&self) {
        if !self.settings.borrow().copy_on_highlight {
            return;
        }
        let Some((start, end)) = self.buffer.selection_bounds() else { return };
        let text = self.buffer.text(&start, &end, false);
        if autocopy::worth_copying(&text) {
            self.buffer.copy_clipboard(&self.text_view.clipboard());
            self.set_status(&autocopy::copied_message(&text));
        }
    }

    /// What the boxes and buttons of the Find and replace bar do.
    fn connect_find_bar(self: &Rc<Self>) {
        let f = &self.find;
        {
            let ui = self.clone();
            f.query.connect_changed(move |_| {
                ui.find.replaced.set(0);
                ui.look_from_start();
            });
        }
        for check in [&f.match_case, &f.whole_words] {
            let ui = self.clone();
            check.connect_toggled(move |_| ui.look_from_start());
        }
        {
            let ui = self.clone();
            f.with.connect_changed(move |_| ui.find.replaced.set(0));
        }
        {
            let ui = self.clone();
            f.query.connect_activate(move |_| ui.go_to_match(true));
        }
        {
            let ui = self.clone();
            f.with.connect_activate(move |_| ui.replace_match());
        }
        for (button, forward) in [(&f.previous, false), (&f.next, true)] {
            let ui = self.clone();
            button.connect_clicked(move |_| ui.go_to_match(forward));
        }
        {
            let ui = self.clone();
            f.replace.connect_clicked(move |_| ui.replace_match());
        }
        {
            let ui = self.clone();
            f.replace_all.connect_clicked(move |_| ui.replace_all());
        }
        {
            let ui = self.clone();
            f.close.connect_clicked(move |_| ui.close_find_bar());
        }
        {
            // "3 of 12" follows the highlighted text.
            let ui = self.clone();
            self.buffer.connect_mark_set(move |buffer, _, mark| {
                if *mark == buffer.get_insert() || *mark == buffer.selection_bound() {
                    ui.show_match_count();
                }
            });
        }
        let ui = self.clone();
        let keys = gtk::EventControllerKey::new();
        // Before the boxes see the key: Ctrl+Z would undo typing in the box instead of the replacing.
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, mods| {
            use gtk::gdk::{Key, ModifierType};
            let ctrl = mods.contains(ModifierType::CONTROL_MASK);
            let shift = mods.contains(ModifierType::SHIFT_MASK);
            let replaced = ui.find.replaced.get();
            if key == Key::Escape {
                ui.close_find_bar();
            } else if matches!(key, Key::Return | Key::KP_Enter) && shift {
                ui.go_to_match(false);
            } else if key == Key::z && ctrl && replaced > 0 {
                ui.find.replaced.set(replaced - 1);
                ui.buffer.undo();
                ui.show_cursor();
                ui.set_status("Took the last replacing back");
            } else {
                return glib::Propagation::Proceed;
            }
            glib::Propagation::Stop
        });
        f.bar.add_controller(keys);
    }

    /// "Find and replace…" (Ctrl+H). Highlighted words are what to look for.
    fn open_find_bar(&self) {
        let f = &self.find;
        let was_open = f.bar.is_visible();
        f.bar.set_visible(true);
        let selected = self.buffer.selection_bounds();
        f.from.set(self.find_place().0);
        let words = selected
            .map(|(start, end)| self.buffer.text(&start, &end, !self.marks_hidden()).to_string())
            .filter(|w| !w.trim().is_empty() && !w.contains('\n'));
        match words {
            Some(words) if words != f.query.text() => f.query.set_text(&words), // this looks for it too
            _ if !was_open => self.look_from_start(),
            _ => {}
        }
        f.query.grab_focus(); // this highlights what is in the box, so typing replaces it
    }

    fn close_find_bar(&self) {
        self.find.bar.set_visible(false);
        self.find_matches();
        self.text_view.grab_focus();
    }

    /// F3 and Shift+F3, which also work while the bar is closed.
    fn find_again(&self, forward: bool) {
        if self.find.query.text().is_empty() {
            self.open_find_bar();
            return;
        }
        if !self.find.bar.is_visible() {
            self.find.bar.set_visible(true);
            self.find_matches();
        }
        self.go_to_match(forward);
    }

    /// Finds the words again after the text or the choices have changed, and colours them.
    fn find_matches(&self) {
        let f = &self.find;
        let query = f.query.text();
        let matches = if f.bar.is_visible() && !query.is_empty() {
            let options = find::Options { match_case: f.match_case.is_active(), whole_words: f.whole_words.is_active() };
            find::find(&self.editor_text(), &query, options, self.marks_hidden(), self.shows_formatting())
        } else {
            Vec::new()
        };
        let mut places: Vec<(usize, usize)> = Vec::new();
        for &(start, end) in matches.iter().flat_map(|m| &m.pieces) {
            match places.last_mut() {
                Some(last) if last.1 == start => last.1 = end, // GTK sees tags side by side as one
                _ => places.push((start, end)),
            }
        }
        self.set_tagged(&f.tag, &places);
        *f.matches.borrow_mut() = matches;
        self.show_match_count();
    }

    /// The highlighted text, or else the match we went to if the cursor is still there,
    /// or else just the cursor.
    fn find_place(&self) -> (i32, i32) {
        let cursor = self.buffer.cursor_position();
        let went_to = self.find.went_to.get();
        self.highlighted_range().unwrap_or(if went_to.1 == cursor { went_to } else { (cursor, cursor) })
    }

    /// Which of the matches we are at, if we are at one.
    fn current_match(&self) -> Option<usize> {
        let (start, end) = self.find_place();
        let matches = self.find.matches.borrow();
        let i = matches.partition_point(|m| m.start() < start as usize);
        matches.get(i).filter(|m| (m.start(), m.end()) == (start as usize, end as usize)).map(|_| i)
    }

    /// "3 of 12" beside the Find box. The buttons only work when there is something to do.
    fn show_match_count(&self) {
        let f = &self.find;
        let current = self.current_match();
        let place = current.map(|i| (f.matches.borrow()[i].start(), f.matches.borrow()[i].end()));
        self.set_tagged(&f.current_tag, place.as_slice());
        if !f.bar.is_visible() {
            return;
        }
        let total = f.matches.borrow().len();
        f.count.set_text(&match (total, current) {
            (0, _) if f.query.text().is_empty() => String::new(),
            (0, _) => "Not found".to_string(),
            (_, Some(i)) => format!("{} of {total}", i + 1),
            (_, None) => format!("{total} found"),
        });
        for button in [&f.previous, &f.next] {
            button.set_sensitive(total > 0);
        }
        for button in [&f.replace, &f.replace_all] {
            button.set_sensitive(total > 0 && self.text_view.is_editable());
        }
    }

    /// While typing in the Find box: goes to the first place from where the cursor was.
    fn look_from_start(&self) {
        self.find_matches();
        let from = self.find.from.get() as usize;
        let i = self.find.matches.borrow().partition_point(|m| m.start() < from);
        let total = self.find.matches.borrow().len();
        if total > 0 {
            self.select_match(if i < total { i } else { 0 });
        }
    }

    fn select_match(&self, i: usize) {
        let place = self.find.matches.borrow().get(i).map(|m| (m.start() as i32, m.end() as i32));
        let Some((start, end)) = place else { return };
        self.find.went_to.set((start, end));
        self.buffer.select_range(&self.buffer.iter_at_offset(end), &self.buffer.iter_at_offset(start));
        self.show_match_count();
        self.mark_active.set(false);
        self.show_cursor();
    }

    /// Scrolls to the cursor, once GTK has laid out the text.
    fn show_cursor(&self) {
        let view = self.text_view.clone();
        let mark = self.buffer.get_insert();
        glib::idle_add_local_once(move || view.scroll_to_mark(&mark, 0.1, false, 0.0, 0.0));
    }

    /// Goes to the next place, or the one before. After the last one it starts again at the top.
    fn go_to_match(&self, forward: bool) {
        let (start, end) = self.find_place();
        let (next, wrapped) = {
            let matches = self.find.matches.borrow();
            let total = matches.len();
            if total == 0 {
                if !self.find.query.text().is_empty() {
                    self.set_status(&format!("\"{}\" is not in this page", self.find.query.text()));
                }
                return;
            }
            if forward {
                let i = matches.partition_point(|m| m.start() < end as usize);
                if i < total { (i, false) } else { (0, true) }
            } else {
                match matches.partition_point(|m| m.end() <= start as usize) {
                    0 => (total - 1, true),
                    i => (i - 1, false),
                }
            }
        };
        self.select_match(next);
        self.find.from.set(self.find.went_to.get().0);
        self.set_status(match (wrapped, forward) {
            (true, true) => "Reached the end of the page; went on from the top",
            (true, false) => "Reached the top of the page; went on from the end",
            _ => "",
        });
    }

    /// Replace: the highlighted place, and then goes to the next one.
    fn replace_match(&self) {
        if self.page_to_edit().is_none() {
            return;
        }
        let Some(i) = self.current_match() else {
            self.go_to_match(true); // first show which one it will be
            return;
        };
        let one = [self.find.matches.borrow()[i].clone()];
        let done = find::replace(&self.editor_text(), &one, &self.find.with.text(), self.shows_formatting());
        if done.count == 0 {
            self.go_to_match(true);
            self.set_status("Left that one alone: it is part of a link's name or a mark");
            return;
        }
        let after = done.position(one[0].end());
        self.put_replaced(&done, after);
        if self.find.matches.borrow().is_empty() {
            self.set_status("Replaced. That was the last one.");
        } else {
            self.go_to_match(true);
            if self.status.text().is_empty() {
                self.set_status("Replaced");
            }
        }
    }

    /// Replace all: every place in this page, as one step for Undo.
    fn replace_all(&self) {
        if self.page_to_edit().is_none() {
            return;
        }
        let matches = self.find.matches.borrow().clone();
        let done = find::replace(&self.editor_text(), &matches, &self.find.with.text(), self.shows_formatting());
        if done.count > 0 {
            let cursor = done.position(self.buffer.cursor_position() as usize);
            self.put_replaced(&done, cursor);
        }
        self.set_status(&find::replaced_message(done.count, done.left));
    }

    /// Puts the text after replacing in the editor, with the cursor at `cursor`.
    fn put_replaced(&self, done: &find::Replaced, cursor: usize) {
        if self.change_text(&done.text) {
            self.find.replaced.set(self.find.replaced.get() + 1);
        }
        self.find.went_to.set((0, 0)); // the text there is different now
        self.buffer.place_cursor(&self.buffer.iter_at_offset(cursor as i32));
        self.mark_active.set(false);
        self.show_cursor();
    }

    /// Selects the first place `query` appears in the page and scrolls to it.
    fn select_text(&self, query: &str) {
        let found = self
            .buffer
            .start_iter()
            .forward_search(query, gtk::TextSearchFlags::CASE_INSENSITIVE, None);
        if let Some((start, end)) = found {
            self.buffer.select_range(&start, &end);
            let view = self.text_view.clone();
            let mark = self.buffer.get_insert();
            glib::idle_add_local_once(move || view.scroll_to_mark(&mark, 0.1, false, 0.0, 0.0));
        }
    }

    /// Window title: "Recipes › Soups – Ward's TXT", with a * when there are unsaved changes.
    fn update_title(&self) {
        let st = self.state.borrow();
        let title = match &st.current {
            Some(id) => {
                let path = if textfile::is_external(id) {
                    textfile::display_name(std::path::Path::new(id))
                } else {
                    id.replace('/', " › ")
                };
                let star = if st.dirty { "*" } else { "" };
                format!("{star}{path} – Ward's TXT")
            }
            None => "Ward's TXT".to_string(),
        };
        self.window.set_title(Some(&title));
    }

    fn set_status(&self, msg: &str) {
        self.status.set_text(msg);
    }

    /// Puts the current settings into effect: fonts and dark mode.
    fn apply_settings(&self) {
        let s = self.settings.borrow();
        // The heart on the Donate button is red, so the button is easy to find.
        let mut css = String::from("button.mytxt-donate image { color: #e01b24; }\n");
        if !s.interface_font.is_empty() {
            css.push_str(&settings::font_css("window", &font_parts(&s.interface_font)));
        }
        if !s.editor_font.is_empty() {
            css.push_str(&settings::font_css("textview.mytxt-editor", &font_parts(&s.editor_font)));
        } else if !s.interface_font.is_empty() {
            // Keep the typing area on the system font when only the interface font is changed.
            css.push_str(&settings::font_css("textview.mytxt-editor", &font_parts(&system_font())));
        }
        self.css.load_from_data(&css);
        // Leave GTK's colours alone until dark mode has been switched on once,
        // so the system's own choice is kept.
        if s.dark_mode || self.dark_applied.get() {
            set_dark_style(s.dark_mode);
            self.dark_applied.set(true);
        }
    }

    /// Changes a setting, saves it to disk and puts it into effect.
    fn change_settings(&self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings.borrow_mut());
        let result = self.settings.borrow().save(&self.settings_path);
        if let Err(e) = result {
            self.set_status(&format!("Could not save settings: {e}"));
        }
        self.apply_settings();
    }

    /// The font for typed text, and its size in points.
    fn editor_font(&self) -> (pango::FontDescription, f64) {
        let chosen = self.settings.borrow().editor_font.clone();
        let desc = pango::FontDescription::from_string(&if chosen.is_empty() { system_font() } else { chosen });
        let size = if desc.size() > 0 { desc.size() as f64 / pango::SCALE as f64 } else { 11.0 };
        (desc, size)
    }

    /// Ctrl+Plus / Ctrl+Minus: make the typing font bigger or smaller.
    fn zoom(&self, steps: i32) {
        let (mut desc, size) = self.editor_font();
        let new_size = settings::zoom(size, steps);
        desc.set_size((new_size * pango::SCALE as f64) as i32);
        let font = desc.to_string();
        self.change_settings(|s| s.editor_font = font);
        self.set_status(&format!("Text size {new_size} pt"));
    }

    /// The Settings window.
    /// Opens the Ko-fi page in the web browser.
    fn open_donate_page(&self) {
        match gio::AppInfo::launch_default_for_uri(DONATE_URL, None::<&gio::AppLaunchContext>) {
            Ok(()) => self.set_status("Thank you! The donate page is opening in your web browser."),
            Err(e) => self.set_status(&format!("Could not open a web browser ({e}). The donate page is {DONATE_URL}")),
        }
    }

    /// Shows the help (HELP.md) in its own window.
    fn show_help(self: &Rc<Self>) {
        let win = gtk::Window::builder()
            .title("Ward's TXT Help")
            .transient_for(&self.window)
            .default_width(680)
            .default_height(720)
            .build();
        let view = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .left_margin(18)
            .right_margin(18)
            .top_margin(14)
            .bottom_margin(14)
            .build();
        let buffer = view.buffer();
        let title = gtk::TextTag::builder()
            .name("title")
            .weight(700)
            .scale(1.6)
            .pixels_below_lines(6)
            .build();
        let heading = gtk::TextTag::builder()
            .name("heading")
            .weight(700)
            .scale(1.25)
            .pixels_above_lines(8)
            .pixels_below_lines(4)
            .build();
        let bullet = gtk::TextTag::builder()
            .name("bullet")
            .left_margin(36)
            .indent(-16)
            .build();
        // Lines that start with spaces belong to the bullet above them (like the folder example).
        let indented = gtk::TextTag::builder().name("indented").left_margin(52).build();
        for tag in [&title, &heading, &bullet, &indented] {
            buffer.tag_table().add(tag);
        }
        let mut end = buffer.end_iter();
        for line in help::parse(help::HELP_TEXT) {
            match line {
                help::Line::Title(t) => buffer.insert_with_tags(&mut end, t, &[&title]),
                help::Line::Heading(t) => buffer.insert_with_tags(&mut end, t, &[&heading]),
                help::Line::Bullet(t) => buffer.insert_with_tags(&mut end, &format!("•  {t}"), &[&bullet]),
                help::Line::Text(t) if t.starts_with(' ') => {
                    buffer.insert_with_tags(&mut end, t.trim_start(), &[&indented])
                }
                help::Line::Text(t) => buffer.insert(&mut end, t),
                help::Line::Blank => {}
            }
            buffer.insert(&mut end, "\n");
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&view)
            .hexpand(true)
            .vexpand(true)
            .build();

        let donate_content = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        donate_content.append(&gtk::Image::from_icon_name("emblem-favorite-symbolic"));
        donate_content.append(&gtk::Label::new(Some("Donate")));
        let donate = gtk::Button::builder().child(&donate_content).tooltip_text(DONATE_URL).build();
        donate.add_css_class("mytxt-donate");
        {
            let ui = self.clone();
            donate.connect_clicked(move |_| ui.open_donate_page());
        }
        let close = gtk::Button::with_label("Close");
        close.add_css_class("suggested-action");
        {
            let win = win.clone();
            close.connect_clicked(move |_| win.close());
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_margin_top(8);
        buttons.set_margin_bottom(8);
        buttons.set_margin_start(8);
        buttons.set_margin_end(8);
        let spacer = gtk::Box::builder().hexpand(true).build();
        buttons.append(&donate);
        buttons.append(&spacer);
        buttons.append(&close);

        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
        vbox.append(&scroll);
        vbox.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        vbox.append(&buttons);
        win.set_child(Some(&vbox));

        // Escape closes the Help window.
        let keys = gtk::EventControllerKey::new();
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);
        win.present();
    }

    fn show_settings(self: &Rc<Self>) {
        let win = gtk::Window::builder()
            .title("Settings")
            .transient_for(&self.window)
            .modal(true)
            .resizable(false)
            .build();

        let grid = gtk::Grid::builder()
            .row_spacing(12)
            .column_spacing(18)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let label = |text: &str| gtk::Label::builder().label(text).xalign(0.0).build();

        let current = self.settings.borrow().clone();
        let or_system = |f: &str| if f.is_empty() { system_font() } else { f.to_string() };

        // Font for the text you type.
        let editor_font = gtk::FontButton::new();
        editor_font.set_font(&or_system(&current.editor_font));
        editor_font.set_title("Font for your text");
        {
            let ui = self.clone();
            editor_font.connect_font_set(move |b| {
                let f = b.font().map(|f| f.to_string()).unwrap_or_default();
                ui.change_settings(|s| s.editor_font = f);
            });
        }
        grid.attach(&label("Text font and size"), 0, 0, 1, 1);
        grid.attach(&editor_font, 1, 0, 1, 1);

        // Font for menus, buttons and the page list.
        let interface_font = gtk::FontButton::new();
        interface_font.set_font(&or_system(&current.interface_font));
        interface_font.set_title("Font for menus and the page list");
        {
            let ui = self.clone();
            interface_font.connect_font_set(move |b| {
                let f = b.font().map(|f| f.to_string()).unwrap_or_default();
                ui.change_settings(|s| s.interface_font = f);
            });
        }
        grid.attach(&label("Menu and page list font"), 0, 1, 1, 1);
        grid.attach(&interface_font, 1, 1, 1, 1);

        // Dark mode.
        let dark = gtk::Switch::builder().active(current.dark_mode).halign(gtk::Align::Start).build();
        {
            let ui = self.clone();
            dark.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.dark_mode = on);
            });
        }
        grid.attach(&label("Dark mode"), 0, 2, 1, 1);
        grid.attach(&dark, 1, 2, 1, 1);

        // Start maximized.
        let maximized = gtk::Switch::builder()
            .active(current.start_maximized)
            .halign(gtk::Align::Start)
            .build();
        {
            let ui = self.clone();
            maximized.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.start_maximized = on);
            });
        }
        grid.attach(&label("Start maximized"), 0, 3, 1, 1);
        grid.attach(&maximized, 1, 3, 1, 1);

        // Start full screen.
        let fullscreen = gtk::Switch::builder()
            .active(current.start_fullscreen)
            .halign(gtk::Align::Start)
            .build();
        {
            let ui = self.clone();
            fullscreen.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.start_fullscreen = on);
            });
        }
        grid.attach(&label("Start full screen"), 0, 4, 1, 1);
        grid.attach(&fullscreen, 1, 4, 1, 1);

        // Spell check.
        let spell_switch = gtk::Switch::builder()
            .active(current.spell_check)
            .halign(gtk::Align::Start)
            .build();
        {
            let ui = self.clone();
            spell_switch.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.spell_check = on);
                ui.load_speller();
            });
        }
        grid.attach(&label("Spell check"), 0, 5, 1, 1);
        grid.attach(&spell_switch, 1, 5, 1, 1);

        let languages = spell::available_languages();
        if languages.is_empty() {
            let none = gtk::Label::builder()
                .label("No dictionaries installed.\nInstall one with: sudo apt install hunspell-en-us")
                .xalign(0.0)
                .selectable(true)
                .build();
            none.add_css_class("dim-label");
            grid.attach(&label("Spelling language"), 0, 6, 1, 1);
            grid.attach(&none, 1, 6, 1, 1);
        } else {
            let names: Vec<&str> = languages.iter().map(String::as_str).collect();
            let dropdown = gtk::DropDown::from_strings(&names);
            dropdown.set_halign(gtk::Align::Start);
            let in_use = self.speller.borrow().as_ref().map(|s| s.language.clone());
            if let Some(pos) = in_use.and_then(|l| languages.iter().position(|x| *x == l)) {
                dropdown.set_selected(pos as u32);
            }
            {
                let ui = self.clone();
                dropdown.connect_selected_notify(move |d| {
                    if let Some(lang) = languages.get(d.selected() as usize).cloned() {
                        ui.change_settings(|s| s.spell_language = lang);
                        ui.load_speller();
                    }
                });
            }
            grid.attach(&label("Spelling language"), 0, 6, 1, 1);
            grid.attach(&dropdown, 1, 6, 1, 1);
        }

        // Copy text as soon as it is highlighted.
        let auto_copy = gtk::Switch::builder()
            .active(current.copy_on_highlight)
            .halign(gtk::Align::Start)
            .tooltip_text("Text you highlight in a page is copied straight away, without Ctrl+C")
            .build();
        {
            let ui = self.clone();
            auto_copy.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.copy_on_highlight = on);
            });
        }
        grid.attach(&label("Copy highlighted text"), 0, 7, 1, 1);
        grid.attach(&auto_copy, 1, 7, 1, 1);

        // The marks of titles, sizes and bookmarks.
        let show_marks = gtk::Switch::builder()
            .active(current.show_marks)
            .halign(gtk::Align::Start)
            .tooltip_text("Show the # of titles, {size 24} and {#bookmarks} in the text (Ctrl+M)")
            .build();
        {
            let ui = self.clone();
            show_marks.connect_active_notify(move |sw| ui.show_marks(sw.is_active()));
        }
        grid.attach(&label("Show marks"), 0, 8, 1, 1);
        grid.attach(&show_marks, 1, 8, 1, 1);

        // Backups have a window of their own.
        let backups = gtk::Button::builder().label("Backups…").halign(gtk::Align::Start).build();
        {
            let ui = self.clone();
            let win = win.clone();
            backups.connect_clicked(move |_| {
                win.close();
                ui.show_backups();
            });
        }
        grid.attach(&label("Backups"), 0, 9, 1, 1);
        grid.attach(&backups, 1, 9, 1, 1);

        // So does phone sync.
        let phone = gtk::Button::builder().label("Phone sync…").halign(gtk::Align::Start).build();
        {
            let ui = self.clone();
            let win = win.clone();
            phone.connect_clicked(move |_| {
                win.close();
                ui.show_phone_sync();
            });
        }
        grid.attach(&label("Phone sync"), 0, 10, 1, 1);
        grid.attach(&phone, 1, 10, 1, 1);

        let hint = gtk::Label::builder()
            .label("F11 switches full screen on and off.\nCtrl+Plus and Ctrl+Minus change the text size.")
            .xalign(0.0)
            .build();
        hint.add_css_class("dim-label");
        grid.attach(&hint, 0, 11, 2, 1);

        // Updates.
        let update_status = gtk::Label::builder()
            .label(format!("You have version {}", updater::CURRENT_VERSION))
            .xalign(0.0)
            .wrap(true)
            .max_width_chars(40)
            .build();
        let check_button = gtk::Button::with_label("Check for updates");
        let install_button = gtk::Button::with_label("Install update");
        install_button.add_css_class("suggested-action");
        install_button.set_visible(false);
        let found: Rc<RefCell<Option<updater::Release>>> = Rc::new(RefCell::new(None));
        {
            let (status, install, found) = (update_status.clone(), install_button.clone(), found.clone());
            let ui = self.clone();
            check_button.connect_clicked(move |button| {
                let include_tests = ui.settings.borrow().test_updates;
                button.set_sensitive(false);
                status.set_text("Checking GitHub…");
                let (button, status, install, found) = (button.clone(), status.clone(), install.clone(), found.clone());
                glib::spawn_future_local(async move {
                    let result = gio::spawn_blocking(move || updater::check(include_tests))
                        .await
                        .unwrap_or_else(|_| Err("The check stopped unexpectedly".into()));
                    button.set_sensitive(true);
                    match result {
                        Ok(CheckResult::UpToDate { latest }) => {
                            status.set_text(&format!(
                                "You're up to date (version {}; newest on GitHub is {latest}).",
                                updater::CURRENT_VERSION
                            ));
                        }
                        Ok(CheckResult::NewVersion(release)) => {
                            let kind = if release.version.is_test() { "Test version" } else { "Version" };
                            status.set_text(&format!(
                                "{kind} {} is available (you have {}).",
                                release.tag,
                                updater::CURRENT_VERSION
                            ));
                            install.set_label(&format!("Install {}", release.tag));
                            install.set_visible(true);
                            *found.borrow_mut() = Some(release);
                        }
                        Err(e) => status.set_text(&e),
                    }
                });
            });
        }
        {
            let (status, check, found) = (update_status.clone(), check_button.clone(), found.clone());
            let ui = self.clone();
            install_button.connect_clicked(move |button| {
                let Some(release) = found.borrow().clone() else { return };
                ui.save();
                button.set_sensitive(false);
                check.set_sensitive(false);
                status.set_text(&format!("Downloading {}…", release.deb_name));
                let (button, check, status) = (button.clone(), check.clone(), status.clone());
                glib::spawn_future_local(async move {
                    let rel = release.clone();
                    let deb = gio::spawn_blocking(move || updater::download(&rel))
                        .await
                        .unwrap_or_else(|_| Err("The download stopped unexpectedly".into()));
                    let deb = match deb {
                        Ok(d) => d,
                        Err(e) => {
                            status.set_text(&e);
                            button.set_sensitive(true);
                            check.set_sensitive(true);
                            return;
                        }
                    };
                    status.set_text("Installing… enter your password in the box that appears.");
                    let path = deb.clone();
                    let result = gio::spawn_blocking(move || updater::install(&path))
                        .await
                        .unwrap_or_else(|_| Err("The install stopped unexpectedly".into()));
                    if let Some(dir) = deb.parent() {
                        let _ = std::fs::remove_dir_all(dir);
                    }
                    match result {
                        Ok(()) => {
                            status.set_text(&format!(
                                "Updated to {}. Close and reopen Ward's TXT to start using it.",
                                release.tag
                            ));
                            button.set_visible(false);
                        }
                        Err(e) => {
                            status.set_text(&e);
                            button.set_sensitive(true);
                        }
                    }
                    check.set_sensitive(true);
                });
            });
        }
        let update_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        update_buttons.append(&check_button);
        update_buttons.append(&install_button);
        grid.attach(&gtk::Separator::new(gtk::Orientation::Horizontal), 0, 12, 2, 1);
        grid.attach(&label("Updates"), 0, 13, 1, 1);
        grid.attach(&update_buttons, 1, 13, 1, 1);
        // Test versions: for trying out changes from Develop before they reach master.
        let tests = gtk::Switch::builder()
            .active(current.test_updates)
            .halign(gtk::Align::Start)
            .tooltip_text("Also offer test versions (GitHub pre-releases), such as v0.4.1-beta.1")
            .build();
        {
            let ui = self.clone();
            let install = install_button.clone();
            tests.connect_active_notify(move |sw| {
                let on = sw.is_active();
                ui.change_settings(|s| s.test_updates = on);
                install.set_visible(false); // the earlier answer may no longer apply
            });
        }
        grid.attach(&label("Get test versions"), 0, 14, 1, 1);
        grid.attach(&tests, 1, 14, 1, 1);
        grid.attach(&update_status, 0, 15, 2, 1);

        // Back to the system fonts.
        let reset = gtk::Button::with_label("Use system fonts");
        {
            let ui = self.clone();
            let (e, i) = (editor_font.clone(), interface_font.clone());
            reset.connect_clicked(move |_| {
                ui.change_settings(|s| {
                    s.editor_font.clear();
                    s.interface_font.clear();
                });
                e.set_font(&system_font());
                i.set_font(&system_font());
            });
        }
        let close = gtk::Button::with_label("Close");
        close.add_css_class("suggested-action");
        {
            let win = win.clone();
            close.connect_clicked(move |_| win.close());
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&reset);
        buttons.append(&close);
        grid.attach(&buttons, 0, 16, 2, 1);

        // Escape closes the Settings window.
        let keys = gtk::EventControllerKey::new();
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);

        win.set_child(Some(&grid));
        win.present();
    }
}
