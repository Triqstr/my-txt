//! Where pages live on disk.
//!
//! Every page is one plain `.txt` file inside the notes folder
//! (`~/MyTXT` unless the `MYTXT_DIR` environment variable says otherwise).
//! A page's sub-pages live in a folder with the same name beside it:
//!
//! ```text
//! ~/MyTXT/Recipes.txt
//! ~/MyTXT/Recipes/Soups.txt
//! ~/MyTXT/Recipes/Soups/Tomato.txt
//! ```
//!
//! Inside the program a page is named by its path without `.txt`,
//! for example `Recipes/Soups/Tomato`. That name is called its id.
//!
//! A link to another page is written in the text as `[[Page name]]`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The page created the first time My TXT opens an empty notes folder.
pub const HOME_PAGE: &str = "Home";

const WELCOME: &str = "Welcome to My TXT.\n\n\
Every page is a plain .txt file in your notes folder.\n\
Use the + button to add a page, and Add link to add a sub-page.\n\
Links look like this: [[Example]]. Click one to open it.\n";

/// The notes folder and the pages in it.
pub struct Notebook {
    root: PathBuf,
}

/// A `[[link]]` found in a page's text. Positions count characters, not bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Position of the first `[`.
    pub start: usize,
    /// Position just after the last `]`.
    pub end: usize,
    /// The page name between the brackets.
    pub name: String,
}

/// A page that matches a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub page: String,
    /// The first line that contains the search words, or empty if only the name matched.
    pub line: String,
}

/// The last part of a page id: `Recipes/Soups` -> `Soups`.
pub fn page_title(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

/// The parent of a page id: `Recipes/Soups` -> `Some("Recipes")`.
pub fn parent_id(id: &str) -> Option<&str> {
    id.rsplit_once('/').map(|(parent, _)| parent)
}

/// How deep a page is: top-level pages are 0, their sub-pages 1, and so on.
pub fn depth(id: &str) -> usize {
    id.matches('/').count()
}

fn join_id(parent: Option<&str>, name: &str) -> String {
    match parent {
        Some(p) => format!("{p}/{name}"),
        None => name.to_string(),
    }
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

impl Notebook {
    /// The notes folder to use: `$MYTXT_DIR` if set, otherwise `~/MyTXT`.
    pub fn default_root() -> PathBuf {
        if let Some(dir) = std::env::var_os("MYTXT_DIR").filter(|d| !d.is_empty()) {
            return PathBuf::from(dir);
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        home.join("MyTXT")
    }

    /// Opens (and if needed creates) the notes folder. An empty folder gets a Home page.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let nb = Notebook { root: root.into() };
        fs::create_dir_all(&nb.root)?;
        if nb.pages()?.is_empty() {
            nb.write(HOME_PAGE, WELCOME)?;
        }
        Ok(nb)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The file a page is stored in.
    pub fn page_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.txt"))
    }

    /// The folder that holds a page's sub-pages.
    pub fn children_dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    /// Names (not ids) of the pages directly inside a folder, sorted.
    fn names_in(&self, dir: &Path) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(names),
            Err(e) => return Err(e),
        };
        for entry in entries {
            let path = entry?.path();
            let name = if path.is_dir() {
                path.file_name()
            } else if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("txt") {
                path.file_stem()
            } else {
                None
            };
            if let Some(name) = name.and_then(|n| n.to_str()) {
                if !is_hidden(name) && !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
        names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
        Ok(names)
    }

    /// Every page id, each page followed by its sub-pages (like a table of contents).
    pub fn pages(&self) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        self.walk(None, &mut out)?;
        Ok(out)
    }

    fn walk(&self, parent: Option<&str>, out: &mut Vec<String>) -> io::Result<()> {
        let dir = match parent {
            Some(p) => self.children_dir(p),
            None => self.root.clone(),
        };
        for name in self.names_in(&dir)? {
            let id = join_id(parent, &name);
            out.push(id.clone());
            self.walk(Some(&id), out)?;
        }
        Ok(())
    }

    /// Finds a page called `name` directly under `parent`, ignoring upper/lower case.
    /// Returns its real id.
    fn find_child(&self, parent: Option<&str>, name: &str) -> io::Result<Option<String>> {
        let dir = match parent {
            Some(p) => self.children_dir(p),
            None => self.root.clone(),
        };
        let lower = name.to_lowercase();
        Ok(self
            .names_in(&dir)?
            .into_iter()
            .find(|n| n.to_lowercase() == lower)
            .map(|n| join_id(parent, &n)))
    }

    /// Reads a page. A page that only has a sub-page folder (no file yet) reads as empty.
    pub fn read(&self, id: &str) -> io::Result<String> {
        match fs::read(self.page_path(id)) {
            // Accept files written by other editors even if they are not valid UTF-8.
            Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Err(e) if e.kind() == io::ErrorKind::NotFound && self.children_dir(id).is_dir() => {
                Ok(String::new())
            }
            Err(e) => Err(e),
        }
    }

    /// Saves a page. Writes to a temporary file first, so a crash never leaves half a page.
    pub fn write(&self, id: &str, text: &str) -> io::Result<()> {
        let path = self.page_path(id);
        let dir = path.parent().unwrap_or(&self.root).to_path_buf();
        fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!(".{}.txt.tmp", page_title(id)));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &path)
    }

    /// Creates a new, empty page under `parent` (or at the top if `None`) and returns its id.
    pub fn create(&self, parent: Option<&str>, name: &str) -> io::Result<String> {
        let name = valid_page_name(name)?;
        if let Some(existing) = self.find_child(parent, &name)? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("A page called \"{}\" already exists here", page_title(&existing)),
            ));
        }
        let id = join_id(parent, &name);
        self.write(&id, "")?;
        Ok(id)
    }

    /// Works out which page a `[[name]]` link on page `from` points to.
    ///
    /// It looks for, in order: a sub-page of `from`, a page beside `from`,
    /// and a top-level page. If none exists, the answer is a new sub-page of `from`
    /// (the caller creates it when the link is clicked).
    /// Returns the id and whether that page exists.
    pub fn resolve_link(&self, from: &str, name: &str) -> io::Result<(String, bool)> {
        let name = valid_page_name(name)?;
        if let Some(id) = self.find_child(Some(from), &name)? {
            return Ok((id, true));
        }
        if let Some(parent) = parent_id(from) {
            if let Some(id) = self.find_child(Some(parent), &name)? {
                return Ok((id, true));
            }
        }
        if let Some(id) = self.find_child(None, &name)? {
            return Ok((id, true));
        }
        Ok((join_id(Some(from), &name), false))
    }

    /// Pages whose name or text contains `query` (upper/lower case ignored).
    pub fn search(&self, query: &str) -> io::Result<Vec<SearchHit>> {
        let query = query.trim().to_lowercase();
        let mut hits = Vec::new();
        if query.is_empty() {
            return Ok(hits);
        }
        for id in self.pages()? {
            let text = self.read(&id).unwrap_or_default();
            let line = text.lines().find(|l| l.to_lowercase().contains(&query));
            let name_matches = page_title(&id).to_lowercase().contains(&query);
            if line.is_some() || name_matches {
                let line = line.map(|l| shorten(l.trim(), 80)).unwrap_or_default();
                hits.push(SearchHit { page: id, line });
            }
        }
        Ok(hits)
    }
}

fn shorten(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars).collect();
        format!("{cut}…")
    }
}

/// Finds every `[[Page name]]` link in a text. A link must fit on one line.
pub fn find_links(text: &str) -> Vec<Link> {
    let chars: Vec<char> = text.chars().collect();
    let mut links = Vec::new();
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == '[' && chars[i + 1] == '[' {
            let mut j = i + 2;
            let mut closed = None;
            while j + 1 < chars.len() && chars[j] != '\n' {
                if chars[j] == ']' && chars[j + 1] == ']' {
                    closed = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(close) = closed {
                let inner: String = chars[i + 2..close].iter().collect();
                if let Ok(name) = valid_page_name(&inner) {
                    links.push(Link { start: i, end: close + 2, name });
                    i = close + 2;
                    continue;
                }
            }
        }
        i += 1;
    }
    links
}

/// The text to put in a page for a link to `name`.
pub fn link_text(name: &str) -> String {
    format!("[[{name}]]")
}

/// Checks that a page name can be used as a file name and returns it trimmed.
pub fn valid_page_name(name: &str) -> io::Result<String> {
    let name = name.trim();
    let bad = |msg: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, msg.to_string()));
    if name.is_empty() {
        return bad("The page name is empty");
    }
    if name.starts_with('.') {
        return bad("A page name can't start with a dot");
    }
    if name.contains(['/', '\\', '\0', '\n', '[', ']']) {
        return bad("A page name can't contain / \\ [ or ]");
    }
    if name.len() > 200 {
        return bad("The page name is too long");
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notebook() -> (tempfile::TempDir, Notebook) {
        let dir = tempfile::tempdir().unwrap();
        let nb = Notebook::open(dir.path().join("notes")).unwrap();
        (dir, nb)
    }

    // ---- Step 1: pages ----

    #[test]
    fn new_notes_folder_gets_a_home_page() {
        let (_dir, nb) = notebook();
        assert_eq!(nb.pages().unwrap(), vec!["Home"]);
        assert!(nb.read("Home").unwrap().contains("Welcome"));
    }

    #[test]
    fn existing_pages_are_not_overwritten_on_open() {
        let (_dir, nb) = notebook();
        nb.write("Home", "my own text").unwrap();
        let again = Notebook::open(nb.root()).unwrap();
        assert_eq!(again.read("Home").unwrap(), "my own text");
    }

    #[test]
    fn page_is_saved_as_plain_txt_file() {
        let (_dir, nb) = notebook();
        nb.write("Shopping", "milk\neggs\n").unwrap();
        let on_disk = fs::read_to_string(nb.root().join("Shopping.txt")).unwrap();
        assert_eq!(on_disk, "milk\neggs\n");
        assert_eq!(nb.read("Shopping").unwrap(), "milk\neggs\n");
    }

    #[test]
    fn saving_leaves_no_temporary_files() {
        let (_dir, nb) = notebook();
        nb.write("Notes", "abc").unwrap();
        nb.write("Notes/Sub", "abc").unwrap();
        let files: Vec<_> = fs::read_dir(nb.root()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(files.len(), 3, "{files:?}"); // Home.txt, Notes.txt, Notes/
        let sub: Vec<_> = fs::read_dir(nb.root().join("Notes")).unwrap().collect();
        assert_eq!(sub.len(), 1);
    }

    #[test]
    fn pages_are_listed_alphabetically_ignoring_case() {
        let (_dir, nb) = notebook();
        for n in ["zebra", "Apple", "mango"] {
            nb.create(None, n).unwrap();
        }
        assert_eq!(nb.pages().unwrap(), vec!["Apple", "Home", "mango", "zebra"]);
    }

    #[test]
    fn other_files_are_ignored() {
        let (_dir, nb) = notebook();
        fs::write(nb.root().join("photo.png"), "x").unwrap();
        fs::write(nb.root().join(".hidden.txt"), "x").unwrap();
        fs::create_dir(nb.root().join(".git")).unwrap();
        assert_eq!(nb.pages().unwrap(), vec!["Home"]);
    }

    #[test]
    fn create_trims_the_name_and_makes_an_empty_page() {
        let (_dir, nb) = notebook();
        assert_eq!(nb.create(None, "  Ideas  ").unwrap(), "Ideas");
        assert_eq!(nb.read("Ideas").unwrap(), "");
    }

    #[test]
    fn create_refuses_a_duplicate_even_with_different_case() {
        let (_dir, nb) = notebook();
        nb.create(None, "Ideas").unwrap();
        nb.write("Ideas", "keep me").unwrap();
        let err = nb.create(None, "ideas").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(nb.read("Ideas").unwrap(), "keep me");
    }

    #[test]
    fn bad_names_are_refused() {
        for bad in ["", "   ", ".secret", "..", "a/b", "a\\b", "a[b", "a]b", &"x".repeat(201)] {
            assert_eq!(valid_page_name(bad).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        }
        assert_eq!(valid_page_name("Trip to Paris 2027").unwrap(), "Trip to Paris 2027");
    }

    #[test]
    fn files_from_other_editors_with_bad_utf8_still_open() {
        let (_dir, nb) = notebook();
        fs::write(nb.root().join("Old.txt"), b"caf\xe9").unwrap();
        assert_eq!(nb.read("Old").unwrap(), "caf\u{fffd}");
    }

    // ---- Step 2: sub-pages ----

    #[test]
    fn sub_page_is_stored_in_a_folder_beside_its_parent() {
        let (_dir, nb) = notebook();
        nb.create(None, "Recipes").unwrap();
        let soups = nb.create(Some("Recipes"), "Soups").unwrap();
        let tomato = nb.create(Some(&soups), "Tomato").unwrap();
        assert_eq!(soups, "Recipes/Soups");
        assert_eq!(tomato, "Recipes/Soups/Tomato");
        assert!(nb.root().join("Recipes.txt").is_file());
        assert!(nb.root().join("Recipes/Soups.txt").is_file());
        assert!(nb.root().join("Recipes/Soups/Tomato.txt").is_file());
    }

    #[test]
    fn pages_list_each_page_followed_by_its_sub_pages() {
        let (_dir, nb) = notebook();
        nb.create(None, "Recipes").unwrap();
        nb.create(Some("Recipes"), "Soups").unwrap();
        nb.create(Some("Recipes/Soups"), "Tomato").unwrap();
        nb.create(Some("Recipes"), "Bread").unwrap();
        nb.create(None, "Work").unwrap();
        assert_eq!(
            nb.pages().unwrap(),
            vec!["Home", "Recipes", "Recipes/Bread", "Recipes/Soups", "Recipes/Soups/Tomato", "Work"]
        );
    }

    #[test]
    fn folder_without_a_txt_file_still_shows_as_a_page() {
        let (_dir, nb) = notebook();
        fs::create_dir(nb.root().join("Projects")).unwrap();
        fs::write(nb.root().join("Projects/Garden.txt"), "dig").unwrap();
        assert_eq!(nb.pages().unwrap(), vec!["Home", "Projects", "Projects/Garden"]);
        assert_eq!(nb.read("Projects").unwrap(), "");
        nb.write("Projects", "now it has text").unwrap();
        assert_eq!(nb.read("Projects").unwrap(), "now it has text");
    }

    #[test]
    fn same_name_is_allowed_under_different_parents() {
        let (_dir, nb) = notebook();
        nb.create(None, "Work").unwrap();
        nb.create(None, "Home stuff").unwrap();
        nb.create(Some("Work"), "Todo").unwrap();
        nb.create(Some("Home stuff"), "Todo").unwrap();
        assert!(nb.create(Some("Work"), "TODO").is_err());
    }

    #[test]
    fn id_helpers() {
        assert_eq!(page_title("Recipes/Soups/Tomato"), "Tomato");
        assert_eq!(page_title("Home"), "Home");
        assert_eq!(parent_id("Recipes/Soups"), Some("Recipes"));
        assert_eq!(parent_id("Home"), None);
        assert_eq!(depth("Home"), 0);
        assert_eq!(depth("Recipes/Soups/Tomato"), 2);
    }

    // ---- Step 2: links ----

    #[test]
    fn links_are_found_with_character_positions() {
        let text = "See [[Soups]] and [[ Bread ]].";
        let links = find_links(text);
        assert_eq!(
            links,
            vec![
                Link { start: 4, end: 13, name: "Soups".into() },
                Link { start: 18, end: 29, name: "Bread".into() },
            ]
        );
    }

    #[test]
    fn link_positions_count_characters_not_bytes() {
        // "é" and "→" are more than one byte each.
        let links = find_links("Café → [[Menu]]");
        assert_eq!(links, vec![Link { start: 7, end: 15, name: "Menu".into() }]);
    }

    #[test]
    fn broken_or_empty_links_are_ignored() {
        assert!(find_links("[[]] [[ ]] [[a/b]] [[open\nclose]] [[never closed").is_empty());
        // An extra [ in front is left as plain text and the rest is still a link.
        assert_eq!(find_links("[[[Name]]"), vec![Link { start: 1, end: 9, name: "Name".into() }]);
    }

    #[test]
    fn link_text_round_trips() {
        let t = link_text("My page");
        assert_eq!(find_links(&t)[0].name, "My page");
    }

    #[test]
    fn link_prefers_sub_page_then_sibling_then_top_level() {
        let (_dir, nb) = notebook();
        nb.create(None, "Recipes").unwrap();
        nb.create(Some("Recipes"), "Soups").unwrap();
        nb.create(Some("Recipes"), "Bread").unwrap();
        nb.create(None, "Shopping").unwrap();
        // Sub-page of the current page.
        assert_eq!(nb.resolve_link("Recipes", "soups").unwrap(), ("Recipes/Soups".into(), true));
        // Page beside the current page.
        assert_eq!(nb.resolve_link("Recipes/Soups", "Bread").unwrap(), ("Recipes/Bread".into(), true));
        // Top-level page.
        assert_eq!(nb.resolve_link("Recipes/Soups", "Shopping").unwrap(), ("Shopping".into(), true));
        // Unknown: becomes a new sub-page of the current page.
        assert_eq!(
            nb.resolve_link("Recipes/Soups", "Tomato").unwrap(),
            ("Recipes/Soups/Tomato".into(), false)
        );
    }

    #[test]
    fn link_cannot_escape_the_notes_folder() {
        let (_dir, nb) = notebook();
        assert!(nb.resolve_link("Home", "..").is_err());
        assert!(nb.resolve_link("Home", "../etc").is_err());
    }

    // ---- Step 2: search ----

    #[test]
    fn search_finds_text_and_page_names_ignoring_case() {
        let (_dir, nb) = notebook();
        nb.write("Recipes", "Things to cook").unwrap();
        nb.write("Recipes/Soups", "first line\nTomato soup with basil\nmore").unwrap();
        nb.write("Garden", "plant TOMATOES in May").unwrap();
        nb.write("Tomato plan", "nothing here").unwrap();
        let hits = nb.search("tomato").unwrap();
        assert_eq!(
            hits,
            vec![
                SearchHit { page: "Garden".into(), line: "plant TOMATOES in May".into() },
                SearchHit { page: "Recipes/Soups".into(), line: "Tomato soup with basil".into() },
                SearchHit { page: "Tomato plan".into(), line: "".into() },
            ]
        );
    }

    #[test]
    fn empty_search_finds_nothing() {
        let (_dir, nb) = notebook();
        assert!(nb.search("   ").unwrap().is_empty());
    }

    #[test]
    fn long_lines_are_shortened_in_search_results() {
        let (_dir, nb) = notebook();
        nb.write("Long", &format!("needle {}", "x".repeat(200))).unwrap();
        let hit = &nb.search("needle").unwrap()[0];
        assert_eq!(hit.line.chars().count(), 81);
        assert!(hit.line.ends_with('…'));
    }
}
