//! The My TXT window: page list on the left, the page text on the right.

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use crate::storage::{Notebook, HOME_PAGE};

const APP_ID: &str = "io.github.Triqstr.MyTXT";

/// What the window is showing right now.
struct State {
    notebook: Notebook,
    /// The page in the editor.
    current: Option<String>,
    /// True when the editor has changes that are not saved yet.
    dirty: bool,
    /// True while we fill the editor from a file, so that doesn't count as a change.
    loading: bool,
}

struct Ui {
    window: gtk::ApplicationWindow,
    list: gtk::ListBox,
    buffer: gtk::TextBuffer,
    status: gtk::Label,
    state: RefCell<State>,
}

pub fn run() -> ExitCode {
    let app = gtk::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_window);
    if app.run() == glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_window(app: &gtk::Application) {
    // Only one window: a second launch just brings the first one forward.
    if let Some(win) = app.active_window() {
        win.present();
        return;
    }

    let root = Notebook::default_root();
    let notebook = match Notebook::open(&root) {
        Ok(nb) => nb,
        Err(e) => {
            eprintln!("My TXT: can't open notes folder {}: {e}", root.display());
            app.quit();
            return;
        }
    };

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("My TXT")
        .default_width(900)
        .default_height(600)
        .build();

    // Header bar: "+" (new page) on the left, Save on the right.
    let header = gtk::HeaderBar::new();
    let new_button = gtk::MenuButton::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("New page")
        .build();
    let save_button = gtk::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Save (Ctrl+S)")
        .action_name("win.save")
        .build();
    header.pack_start(&new_button);
    header.pack_end(&save_button);
    window.set_titlebar(Some(&header));

    // The "New page" popup: a name box and a Create button.
    let name_entry = gtk::Entry::builder().placeholder_text("Page name").build();
    let create_button = gtk::Button::with_label("Create");
    create_button.add_css_class("suggested-action");
    let popover_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    popover_box.append(&name_entry);
    popover_box.append(&create_button);
    let popover = gtk::Popover::builder().child(&popover_box).build();
    new_button.set_popover(Some(&popover));

    // Left: list of pages.
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.add_css_class("navigation-sidebar");
    let list_scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_width(180)
        .build();

    // Right: the page text.
    let text_view = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(12)
        .right_margin(12)
        .top_margin(12)
        .bottom_margin(12)
        .build();
    let buffer = text_view.buffer();
    let text_scroll = gtk::ScrolledWindow::builder()
        .child(&text_view)
        .hexpand(true)
        .vexpand(true)
        .build();

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_start_child(Some(&list_scroll));
    paned.set_end_child(Some(&text_scroll));
    paned.set_resize_start_child(false);
    paned.set_shrink_start_child(false);
    paned.set_position(220);

    // Bottom: one line for messages.
    let status = gtk::Label::builder()
        .xalign(0.0)
        .margin_start(8)
        .margin_end(8)
        .margin_top(4)
        .margin_bottom(4)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
    vbox.append(&paned);
    vbox.append(&status);
    window.set_child(Some(&vbox));

    let ui = Rc::new(Ui {
        window: window.clone(),
        list: list.clone(),
        buffer: buffer.clone(),
        status: status.clone(),
        state: RefCell::new(State { notebook, current: None, dirty: false, loading: false }),
    });

    // Typing marks the page as changed.
    {
        let ui = ui.clone();
        buffer.connect_changed(move |_| {
            let mut st = ui.state.borrow_mut();
            if !st.loading && !st.dirty {
                st.dirty = true;
                drop(st);
                ui.update_title();
            }
        });
    }

    // Picking a page in the list saves the old one and opens the new one.
    {
        let ui = ui.clone();
        list.connect_row_selected(move |_, row| {
            if let Some(name) = row.map(|r| r.widget_name().to_string()) {
                ui.open_page(&name);
            }
        });
    }

    // Save: button and Ctrl+S.
    let save_action = gio::SimpleAction::new("save", None);
    {
        let ui = ui.clone();
        save_action.connect_activate(move |_, _| {
            ui.save();
        });
    }
    window.add_action(&save_action);
    app.set_accels_for_action("win.save", &["<Control>s"]);

    // New page: Create button or Enter in the name box.
    let create = {
        let ui = ui.clone();
        let entry = name_entry.clone();
        let popover = popover.clone();
        move || {
            let wanted = entry.text().to_string();
            let created = ui.state.borrow().notebook.create(&wanted);
            match created {
                Ok(name) => {
                    entry.set_text("");
                    popover.popdown();
                    ui.reload_list(Some(&name));
                    ui.set_status(&format!("Created \"{name}\""));
                }
                Err(e) => ui.set_status(&e.to_string()),
            }
        }
    };
    {
        let create = create.clone();
        create_button.connect_clicked(move |_| create());
    }
    name_entry.connect_activate(move |_| create());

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

    ui.reload_list(Some(HOME_PAGE));
    ui.set_status(&format!("Notes folder: {}", ui.state.borrow().notebook.root().display()));
    window.present();
}

impl Ui {
    /// Fills the page list and selects `select` (or the first page).
    fn reload_list(&self, select: Option<&str>) {
        let pages = match self.state.borrow().notebook.pages() {
            Ok(p) => p,
            Err(e) => {
                self.set_status(&format!("Can't read the notes folder: {e}"));
                return;
            }
        };
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let mut to_select = None;
        for name in &pages {
            let label = gtk::Label::builder().label(name).xalign(0.0).build();
            let row = gtk::ListBoxRow::builder().child(&label).build();
            row.set_widget_name(name);
            self.list.append(&row);
            if Some(name.as_str()) == select {
                to_select = Some(row);
            }
        }
        let to_select = to_select.or_else(|| self.list.row_at_index(0));
        if let Some(row) = to_select {
            self.list.select_row(Some(&row));
        }
    }

    /// Saves the current page (if changed) and shows `name` in the editor.
    fn open_page(&self, name: &str) {
        if self.state.borrow().current.as_deref() == Some(name) {
            return;
        }
        self.save();
        let text = match self.state.borrow().notebook.read(name) {
            Ok(t) => t,
            Err(e) => {
                self.set_status(&format!("Can't open \"{name}\": {e}"));
                return;
            }
        };
        {
            let mut st = self.state.borrow_mut();
            st.loading = true;
            st.current = Some(name.to_string());
            st.dirty = false;
        }
        self.buffer.set_text(&text);
        self.buffer.place_cursor(&self.buffer.start_iter());
        self.state.borrow_mut().loading = false;
        self.update_title();
    }

    /// Saves the current page if it has changes. Returns false if saving failed.
    fn save(&self) -> bool {
        let (name, dirty) = {
            let st = self.state.borrow();
            (st.current.clone(), st.dirty)
        };
        let Some(name) = name else { return true };
        if !dirty {
            return true;
        }
        let text = self.buffer.text(&self.buffer.start_iter(), &self.buffer.end_iter(), false);
        let result = self.state.borrow().notebook.write(&name, &text);
        match result {
            Ok(()) => {
                self.state.borrow_mut().dirty = false;
                self.update_title();
                self.set_status(&format!("Saved \"{name}\""));
                true
            }
            Err(e) => {
                self.set_status(&format!("Could not save \"{name}\": {e}"));
                false
            }
        }
    }

    /// Window title: "Page – My TXT", with a * when there are unsaved changes.
    fn update_title(&self) {
        let st = self.state.borrow();
        let title = match &st.current {
            Some(name) if st.dirty => format!("*{name} – My TXT"),
            Some(name) => format!("{name} – My TXT"),
            None => "My TXT".to_string(),
        };
        self.window.set_title(Some(&title));
    }

    fn set_status(&self, msg: &str) {
        self.status.set_text(msg);
    }
}
