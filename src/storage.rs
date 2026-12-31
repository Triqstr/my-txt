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

use crate::format;
use crate::textfile::{self, Encoding, SaveOutcome};

/// The page created the first time Ward's TXT opens an empty notes folder.
pub const HOME_PAGE: &str = "Home";

const WELCOME: &str = "Welcome to Ward's TXT.\n\n\
Every page is a plain .txt file in your notes folder.\n\
Use the + button to add a page, and Add link to add a sub-page.\n\
Links look like this: [[Example]]. Click one to open it.\n";

/// The notes folder and the pages in it.
pub struct Notebook {
    root: PathBuf,
}

/// A page as it was read from disk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadedPage {
    pub text: String,
    /// How the text is stored in the file.
    pub encoding: Encoding,
    /// Exactly what the file held, or `None` if the page has no file yet.
    pub bytes: Option<Vec<u8>>,
}

/// A `[[link]]` found in a page's text. Positions count characters, not bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Position of the first `[`.
    pub start: usize,
    /// Position just after the last `]`.
    pub end: usize,
    /// The page name between the brackets, or `#` and the name of a bookmark.
    pub name: String,
    /// Where the words are that are shown for it: `[[Name]]`, `[[#Name]]` or `[[#Name|words]]`.
    pub words: (usize, usize),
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

pub fn join_id(parent: Option<&str>, name: &str) -> String {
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
    pub fn find_child(&self, parent: Option<&str>, name: &str) -> io::Result<Option<String>> {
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
        self.load(id).map(|page| page.text)
    }

    /// Reads a page together with how it is stored, so it can be saved back the same way.
    /// Fails for a file that is not plain text.
    pub fn load(&self, id: &str) -> io::Result<LoadedPage> {
        match textfile::read_if_exists(&self.page_path(id))? {
            Some(bytes) => {
                let (text, encoding) = textfile::decode(&bytes)?;
                Ok(LoadedPage { text, encoding, bytes: Some(bytes) })
            }
            None if self.children_dir(id).is_dir() => Ok(LoadedPage::default()),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "there is no such page")),
        }
    }

    /// Saves a new page (or replaces one) as UTF-8.
    pub fn write(&self, id: &str, text: &str) -> io::Result<()> {
        self.write_as(id, text, Encoding::Utf8)
    }

    /// Saves a page in the given encoding. Writes to a temporary file first, so a crash
    /// never leaves half a page.
    fn write_as(&self, id: &str, text: &str, encoding: Encoding) -> io::Result<()> {
        self.make_folder_for(id)?;
        textfile::write(&self.page_path(id), text, encoding).map(|_| ())
    }

    /// Saves an open page, unless another program has changed its file since `known`
    /// was read or saved (see [`textfile::save_checked`]).
    pub fn save(&self, id: &str, text: &str, encoding: Encoding, known: Option<&[u8]>) -> io::Result<SaveOutcome> {
        self.make_folder_for(id)?;
        textfile::save_checked(&self.page_path(id), text, encoding, known)
    }

    pub fn make_folder_for(&self, id: &str) -> io::Result<()> {
        match self.page_path(id).parent() {
            Some(dir) => fs::create_dir_all(dir),
            None => Ok(()),
        }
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
        // Documents often have special spaces between words, which look like normal ones.
        let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let query = plain(query);
        let mut hits = Vec::new();
        if query.is_empty() {
            return Ok(hits);
        }
        for id in self.pages()? {
            let text = format::without_size_markers(&self.read(&id).unwrap_or_default());
            let line = text.lines().find(|l| plain(l).contains(&query));
            let name_matches = plain(page_title(&id)).contains(&query);
            if line.is_some() || name_matches {
                let line = line.map(|l| shorten(format::without_heading_marker(l.trim()), 80)).unwrap_or_default();
                hits.push(SearchHit { page: id, line });
            }
        }
        Ok(hits)
    }
}

/// A page name made from the name of a file: `Soup ideas.txt` -> `Soup ideas`.
/// Characters a page name can't have are swapped for similar ones.
/// `document` says that it is a Word document, so `.docx` is taken off too.
pub fn page_name_for_file(path: &Path, document: bool) -> io::Result<String> {
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // No other ending is taken off, so "notes.md" stays "notes.md".
    let stem = match file.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("txt") => stem,
        Some((stem, ext)) if document && ["docx", "docm", "dotx"].contains(&ext.to_lowercase().as_str()) => stem,
        _ => file.as_str(),
    };
    let swapped: String = stem
        .chars()
        .map(|c| match c {
            '[' => '(',
            ']' => ')',
            '\\' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut name = swapped.trim().trim_start_matches(['.', ' ']).to_string();
    // Leave room for a number such as " (2)" within the limit for page names.
    while name.len() > 190 {
        name.pop();
    }
    valid_page_name(&name)
}

/// The folder inside the notes folder where deleted pages go.
pub const TRASH_DIR: &str = ".trash";

/// What the trash held when it was looked at.
#[derive(Debug, Default)]
pub struct Trash {
    /// The things directly in the trash folder (one dated folder per delete).
    items: Vec<PathBuf>,
    /// How many files they hold altogether.
    pub files: usize,
}

/// How many files are in `path` (1 if it is a file). Links are counted, not followed.
fn count_files(path: &Path) -> io::Result<usize> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Ok(1);
    }
    let mut n = 0;
    for entry in fs::read_dir(path)? {
        n += count_files(&entry?.path())?;
    }
    Ok(n)
}

/// True if `id` is the page `top` or one of its sub-pages (at any depth).
pub fn is_within(id: &str, top: &str) -> bool {
    id == top || (id.starts_with(top) && id[top.len()..].starts_with('/'))
}

/// After `old` is renamed to `new`, the new id of page `id`.
pub fn moved_id(id: &str, old: &str, new: &str) -> String {
    if is_within(id, old) {
        format!("{new}{}", &id[old.len()..])
    } else {
        id.to_string()
    }
}

/// "YYYY-MM-DD HH.MM.SS UTC" for a time in seconds since 1970.
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Convert days since 1970-01-01 to a calendar date (Howard Hinnant's method).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}.{:02}.{:02} UTC",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Replaces the links in `text` whose positions are listed, with `[[new_name]]`.
fn replace_links(text: &str, links: &[Link], new_name: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for link in links {
        out.extend(&chars[pos..link.start]);
        out.push_str(&link_text(new_name));
        pos = link.end;
    }
    out.extend(&chars[pos..]);
    out
}

impl Notebook {
    /// The page and all its sub-pages, in list order.
    pub fn subtree(&self, id: &str) -> io::Result<Vec<String>> {
        Ok(self.pages()?.into_iter().filter(|p| is_within(p, id)).collect())
    }

    /// A folder name in `.trash` that isn't used yet, named by date and time,
    /// such as "2026-12-18 15.47.12 UTC". The folder is not made here.
    pub fn new_trash_folder(&self) -> PathBuf {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let trash = self.root.join(TRASH_DIR);
        let stamp = utc_stamp(secs);
        let mut dest = trash.join(&stamp);
        let mut n = 2;
        while dest.exists() {
            dest = trash.join(format!("{stamp} ({n})"));
            n += 1;
        }
        dest
    }

    /// Puts a copy of one version of a page (or of an outside file) in `.trash`, before
    /// the other version replaces it. Returns the file it was put in.
    pub fn keep_copy(&self, id: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let name = if textfile::is_external(id) {
            PathBuf::from(Path::new(id).file_name().unwrap_or_default())
        } else {
            PathBuf::from(format!("{id}.txt"))
        };
        let file = self.new_trash_folder().join(name);
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&file, bytes)?;
        Ok(file)
    }

    /// Deletes a page and all its sub-pages by moving them into the `.trash`
    /// folder inside the notes folder, so they can be got back by hand.
    /// Returns the folder they were moved to.
    pub fn delete(&self, id: &str) -> io::Result<PathBuf> {
        let file = self.page_path(id);
        let folder = self.children_dir(id);
        if !file.is_file() && !folder.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("There is no page \"{id}\"")));
        }
        let dest = self.new_trash_folder();
        // Keep the page's place in the tree, so it is clear where it came from.
        let dest_parent = match parent_id(id) {
            Some(p) => dest.join(p),
            None => dest.clone(),
        };
        fs::create_dir_all(&dest_parent)?;
        let title = page_title(id);
        if file.is_file() {
            fs::rename(&file, dest_parent.join(format!("{title}.txt")))?;
        }
        if folder.is_dir() {
            fs::rename(&folder, dest_parent.join(title))?;
        }
        // Tidy up: if the parent's sub-page folder is now empty, remove it.
        if let Some(parent) = parent_id(id) {
            let _ = fs::remove_dir(self.children_dir(parent)); // only succeeds when empty
        }
        Ok(dest)
    }

    /// What is in the trash right now. An empty list if there is no trash folder yet.
    pub fn trash(&self) -> io::Result<Trash> {
        let folder = self.root.join(TRASH_DIR);
        let mut trash = Trash::default();
        match fs::symlink_metadata(&folder) {
            Ok(m) if m.is_dir() => {}
            // A link could lead anywhere, so don't offer to delete what is behind it.
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{} is not a normal folder", folder.display()),
                ))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(trash),
            Err(e) => return Err(e),
        }
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            trash.files += count_files(&path)?;
            trash.items.push(path);
        }
        Ok(trash)
    }

    /// Deletes for good what `trash` lists, and nothing else: anything put in the trash
    /// after the list was made stays. If something can't be deleted, the rest still is,
    /// and the first error is returned.
    pub fn empty_trash(&self, trash: &Trash) -> io::Result<()> {
        let folder = self.root.join(TRASH_DIR);
        let mut result = Ok(());
        for item in &trash.items {
            if item.parent() != Some(folder.as_path()) {
                continue; // never delete outside the trash
            }
            let deleted = fs::symlink_metadata(item).and_then(|m| {
                // A link is removed itself; what it points to is left alone.
                if m.is_dir() { fs::remove_dir_all(item) } else { fs::remove_file(item) }
            });
            match deleted {
                Err(e) if e.kind() != io::ErrorKind::NotFound && result.is_ok() => result = Err(e),
                _ => {}
            }
        }
        result
    }

    /// Renames a page (its sub-pages move with it) and updates every `[[link]]`
    /// that pointed to it. Returns the new id and how many links were changed.
    pub fn rename(&self, id: &str, new_name: &str) -> io::Result<(String, usize)> {
        let name = valid_page_name(new_name)?;
        let parent = parent_id(id);
        let new_id = join_id(parent, &name);
        if new_id == id {
            return Ok((new_id, 0));
        }
        if let Some(existing) = self.find_child(parent, &name)? {
            if existing != id {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("A page called \"{}\" already exists here", page_title(&existing)),
                ));
            }
        }
        if !self.page_path(id).is_file() && !self.children_dir(id).is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("There is no page \"{id}\"")));
        }

        // Find the links to this page before anything moves.
        let mut fixes = Vec::new();
        for page in self.pages()? {
            let LoadedPage { text, encoding, .. } = match self.load(&page) {
                Ok(p) => p,
                // Not a text file, so it has no links. Leave it alone.
                Err(e) if e.kind() == io::ErrorKind::InvalidData => continue,
                Err(e) => return Err(e),
            };
            let to_fix: Vec<Link> = find_links(&text)
                .into_iter()
                .filter(|l| matches!(self.resolve_link(&page, &l.name), Ok((target, true)) if target == id))
                .collect();
            if !to_fix.is_empty() {
                fixes.push((page, replace_links(&text, &to_fix, &name), encoding, to_fix.len()));
            }
        }

        // Move the file and the sub-page folder.
        let (old_file, new_file) = (self.page_path(id), self.page_path(&new_id));
        let (old_dir, new_dir) = (self.children_dir(id), self.children_dir(&new_id));
        // A rename that only changes upper/lower case goes through a temporary name.
        let case_only = id.to_lowercase() == new_id.to_lowercase();
        let step = |from: &Path, to: &Path| -> io::Result<()> {
            if case_only {
                let tmp = from.with_file_name(format!(".renaming-{}", page_title(id)));
                fs::rename(from, &tmp)?;
                fs::rename(&tmp, to)
            } else {
                fs::rename(from, to)
            }
        };
        if old_file.is_file() {
            step(&old_file, &new_file)?;
        }
        if old_dir.is_dir() {
            step(&old_dir, &new_dir)?;
        }

        // Rewrite the pages that linked to it (they may have moved too).
        let mut changed = 0;
        for (page, text, encoding, count) in fixes {
            self.write_as(&moved_id(&page, id, &new_id), &text, encoding)?;
            changed += count;
        }
        Ok((new_id, changed))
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

/// Finds every `[[Page name]]`, `[[#Bookmark]]` and `[[#Bookmark|words to show]]` in a text.
/// A link must fit on one line.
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
                let inner = &chars[i + 2..close];
                let first = |from: usize| from + chars[from..close].iter().take_while(|c| **c == ' ').count();
                let mut name_end = close;
                let mut words = (i + 2, close);
                if chars[first(i + 2)] == '#' {
                    words.0 = i + 2 + inner.iter().take_while(|c| matches!(c, '#' | ' ')).count();
                    // Only for bookmarks: the name of a page may have a | in it.
                    if let Some(bar) = inner.iter().position(|c| *c == '|').map(|p| i + 2 + p) {
                        if first(bar + 1) < close {
                            name_end = bar;
                            words.0 = bar + 1;
                        }
                    }
                }
                let name: String = chars[i + 2..name_end].iter().collect();
                if let Ok(name) = valid_page_name(&name) {
                    links.push(Link { start: i, end: close + 2, name, words });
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

/// The text for a link to bookmark `name` that shows as `words`.
pub fn link_text_showing(name: &str, words: &str) -> String {
    let words = words.trim();
    if words.is_empty() || words.to_lowercase() == name.to_lowercase() {
        return link_text(&format!("#{name}"));
    }
    link_text(&format!("#{name}|{}", words.replace('[', "(").replace(']', ")")))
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
    use crate::import::Imported;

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

    // ---- Never lose text ----

    #[test]
    fn latin1_page_keeps_its_accents_when_edited() {
        let (_dir, nb) = notebook();
        let file = nb.root().join("Old.txt");
        fs::write(&file, b"caf\xe9").unwrap();
        let page = nb.load("Old").unwrap();
        assert_eq!(page.text, "caf\u{e9}");
        nb.save("Old", "caf\u{e9} cr\u{e8}me", page.encoding, page.bytes.as_deref()).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"caf\xe9 cr\xe8me");
        // A letter Latin-1 doesn't have turns the page into UTF-8, with every accent kept.
        let page = nb.load("Old").unwrap();
        nb.save("Old", "caf\u{e9} \u{1f642}", page.encoding, page.bytes.as_deref()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "caf\u{e9} \u{1f642}");
    }

    #[test]
    fn renaming_a_page_keeps_accents_in_latin1_pages_that_link_to_it() {
        let (_dir, nb) = notebook();
        nb.create(None, "Menu").unwrap();
        fs::write(nb.root().join("Old.txt"), b"caf\xe9 [[Menu]]").unwrap();
        assert_eq!(nb.rename("Menu", "Carte").unwrap(), ("Carte".into(), 1));
        assert_eq!(fs::read(nb.root().join("Old.txt")).unwrap(), b"caf\xe9 [[Carte]]");
    }

    #[test]
    fn a_file_that_is_not_text_is_not_opened_and_does_not_block_a_rename() {
        let (_dir, nb) = notebook();
        fs::write(nb.root().join("Odd.txt"), b"H\0i\0").unwrap();
        assert_eq!(nb.load("Odd").unwrap_err().kind(), io::ErrorKind::InvalidData);
        nb.rename("Home", "Start").unwrap();
        assert_eq!(fs::read(nb.root().join("Odd.txt")).unwrap(), b"H\0i\0");
    }

    #[test]
    fn page_changed_by_another_program_is_not_overwritten() {
        let (_dir, nb) = notebook();
        nb.write("Notes", "start").unwrap();
        let page = nb.load("Notes").unwrap();
        fs::write(nb.root().join("Notes.txt"), "start + theirs").unwrap();
        let out = nb.save("Notes", "start + mine", page.encoding, page.bytes.as_deref()).unwrap();
        assert_eq!(out, SaveOutcome::ChangedOnDisk);
        assert_eq!(nb.read("Notes").unwrap(), "start + theirs");
    }

    #[test]
    fn the_version_not_kept_goes_to_the_trash() {
        let (_dir, nb) = notebook();
        let a = nb.keep_copy("Recipes/Soups", b"caf\xe9").unwrap();
        let b = nb.keep_copy("Recipes/Soups", b"second").unwrap();
        let c = nb.keep_copy("/home/someone/list.txt", b"outside").unwrap();
        assert!(a.starts_with(nb.root().join(TRASH_DIR)) && a.ends_with("Recipes/Soups.txt"));
        assert_ne!(a, b);
        assert_eq!(fs::read(&a).unwrap(), b"caf\xe9");
        assert!(c.starts_with(nb.root().join(TRASH_DIR)) && c.ends_with("list.txt"));
        assert_eq!(nb.pages().unwrap(), vec!["Home"]); // copies are not pages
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
                Link { start: 4, end: 13, name: "Soups".into(), words: (6, 11) },
                Link { start: 18, end: 29, name: "Bread".into(), words: (20, 27) },
            ]
        );
    }

    #[test]
    fn link_positions_count_characters_not_bytes() {
        // "é" and "→" are more than one byte each.
        let links = find_links("Café → [[Menu]]");
        assert_eq!(links, vec![Link { start: 7, end: 15, name: "Menu".into(), words: (9, 13) }]);
    }

    #[test]
    fn broken_or_empty_links_are_ignored() {
        assert!(find_links("[[]] [[ ]] [[a/b]] [[open\nclose]] [[never closed").is_empty());
        // An extra [ in front is left as plain text and the rest is still a link.
        assert_eq!(find_links("[[[Name]]"), vec![Link { start: 1, end: 9, name: "Name".into(), words: (3, 7) }]);
    }

    #[test]
    fn a_link_to_a_bookmark_can_show_other_words() {
        let shown = |text: &str| {
            let link = find_links(text).remove(0);
            let words: String = text.chars().skip(link.words.0).take(link.words.1 - link.words.0).collect();
            (link.name, words)
        };
        let is = |name: &str, words: &str| (name.to_string(), words.to_string());
        assert_eq!(shown("é [[#Cake (2)|Chocolate Cake]]"), is("#Cake (2)", "Chocolate Cake"));
        assert_eq!(shown("[[#Oven times]]"), is("#Oven times", "Oven times"));
        assert_eq!(shown("[[A|B]]"), is("A|B", "A|B")); // a page name may have a | in it
        assert_eq!(link_text_showing("Cake (2)", " Best [old] cake "), "[[#Cake (2)|Best (old) cake]]");
        assert_eq!(link_text_showing("Cake", "cake"), "[[#Cake]]");
        assert_eq!(link_text_showing("Cake", ""), "[[#Cake]]");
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

    // ---- Rename and delete ----

    fn recipes(nb: &Notebook) {
        nb.write("Recipes", "My recipes: [[Soups]] and [[Bread]]").unwrap();
        nb.write("Recipes/Soups", "See [[Tomato]]. Back to [[Recipes]].").unwrap();
        nb.write("Recipes/Soups/Tomato", "Tomato soup").unwrap();
        nb.write("Recipes/Bread", "Also try [[Soups]]").unwrap();
        nb.write("Home", "Start: [[Recipes]] and [[recipes]]").unwrap();
    }

    #[test]
    fn is_within_matches_the_page_and_its_sub_pages_only() {
        assert!(is_within("Recipes", "Recipes"));
        assert!(is_within("Recipes/Soups/Tomato", "Recipes"));
        assert!(!is_within("Recipes2", "Recipes"));
        assert!(!is_within("Home", "Recipes"));
        assert_eq!(moved_id("Recipes/Soups", "Recipes", "Cooking"), "Cooking/Soups");
        assert_eq!(moved_id("Recipes2", "Recipes", "Cooking"), "Recipes2");
    }

    #[test]
    fn delete_moves_the_page_and_its_sub_pages_to_the_trash() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        let trash = nb.delete("Recipes/Soups").unwrap();
        assert_eq!(nb.pages().unwrap(), vec!["Home", "Recipes", "Recipes/Bread"]);
        assert!(trash.starts_with(nb.root().join(".trash")));
        assert_eq!(fs::read_to_string(trash.join("Recipes/Soups.txt")).unwrap(), "See [[Tomato]]. Back to [[Recipes]].");
        assert_eq!(fs::read_to_string(trash.join("Recipes/Soups/Tomato.txt")).unwrap(), "Tomato soup");
    }

    #[test]
    fn deleting_a_top_level_page_removes_its_whole_tree() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        assert_eq!(nb.subtree("Recipes").unwrap().len(), 4);
        nb.delete("Recipes").unwrap();
        assert_eq!(nb.pages().unwrap(), vec!["Home"]);
        assert!(!nb.root().join("Recipes").exists());
    }

    #[test]
    fn deleting_twice_keeps_both_copies_in_the_trash() {
        let (_dir, nb) = notebook();
        nb.write("Note", "first").unwrap();
        let a = nb.delete("Note").unwrap();
        nb.write("Note", "second").unwrap();
        let b = nb.delete("Note").unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read_to_string(a.join("Note.txt")).unwrap(), "first");
        assert_eq!(fs::read_to_string(b.join("Note.txt")).unwrap(), "second");
    }

    #[test]
    fn emptying_the_trash_deletes_it_all_and_leaves_the_pages() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        assert_eq!(nb.trash().unwrap().files, 0); // no trash folder yet
        nb.empty_trash(&nb.trash().unwrap()).unwrap();
        nb.delete("Recipes/Soups").unwrap(); // Soups and its sub-page Tomato
        nb.keep_copy("Home", b"other text").unwrap();
        let trash = nb.trash().unwrap();
        assert_eq!(trash.files, 3);
        nb.empty_trash(&trash).unwrap();
        assert_eq!(nb.trash().unwrap().files, 0);
        assert_eq!(fs::read_dir(nb.root().join(TRASH_DIR)).unwrap().count(), 0);
        assert_eq!(nb.pages().unwrap(), vec!["Home", "Recipes", "Recipes/Bread"]);
        assert_eq!(nb.read("Recipes").unwrap(), "My recipes: [[Soups]] and [[Bread]]");
        // The trash still works afterwards.
        nb.delete("Recipes/Bread").unwrap();
        assert_eq!(nb.trash().unwrap().files, 1);
    }

    #[test]
    fn what_is_trashed_after_the_question_is_not_deleted() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        nb.delete("Recipes/Bread").unwrap();
        let asked_about = nb.trash().unwrap();
        let later = nb.delete("Recipes/Soups").unwrap();
        nb.empty_trash(&asked_about).unwrap();
        assert_eq!(nb.trash().unwrap().files, 2);
        assert_eq!(fs::read_to_string(later.join("Recipes/Soups/Tomato.txt")).unwrap(), "Tomato soup");
    }

    #[test]
    #[cfg(unix)]
    fn emptying_the_trash_never_follows_links_out_of_it() {
        let (dir, nb) = notebook();
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep.txt"), "keep me").unwrap();
        nb.write("Note", "x").unwrap();
        let folder = nb.delete("Note").unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("link")).unwrap();
        std::os::unix::fs::symlink(&outside, nb.root().join(TRASH_DIR).join("link")).unwrap();
        nb.empty_trash(&nb.trash().unwrap()).unwrap();
        assert_eq!(fs::read_dir(nb.root().join(TRASH_DIR)).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(outside.join("keep.txt")).unwrap(), "keep me");
        // If .trash is itself a link, nothing is deleted.
        fs::remove_dir(nb.root().join(TRASH_DIR)).unwrap();
        std::os::unix::fs::symlink(&outside, nb.root().join(TRASH_DIR)).unwrap();
        assert!(nb.trash().is_err());
        assert_eq!(fs::read_to_string(outside.join("keep.txt")).unwrap(), "keep me");
    }

    #[test]
    fn trash_folders_are_named_by_date_and_time() {
        assert_eq!(utc_stamp(0), "1970-01-01 00.00.00 UTC");
        assert_eq!(utc_stamp(951_782_400), "2000-02-29 00.00.00 UTC");
        assert_eq!(utc_stamp(1_797_608_832), "2026-12-18 15.47.12 UTC");
    }

    #[test]
    fn deleting_the_last_sub_page_removes_the_empty_folder() {
        let (_dir, nb) = notebook();
        nb.write("Recipes", "x").unwrap();
        nb.write("Recipes/Soups", "y").unwrap();
        nb.delete("Recipes/Soups").unwrap();
        assert!(!nb.root().join("Recipes").exists());
        assert_eq!(nb.read("Recipes").unwrap(), "x");
    }

    #[test]
    fn deleting_a_missing_page_is_an_error() {
        let (_dir, nb) = notebook();
        assert_eq!(nb.delete("Nope").unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn rename_moves_the_file_and_the_sub_page_folder() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        let (new_id, _) = nb.rename("Recipes", "Cooking").unwrap();
        assert_eq!(new_id, "Cooking");
        assert_eq!(
            nb.pages().unwrap(),
            vec!["Cooking", "Cooking/Bread", "Cooking/Soups", "Cooking/Soups/Tomato", "Home"]
        );
        assert_eq!(nb.read("Cooking/Soups/Tomato").unwrap(), "Tomato soup");
    }

    #[test]
    fn rename_updates_links_everywhere_including_inside_the_moved_pages() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        let (_, changed) = nb.rename("Recipes", "Cooking").unwrap();
        assert_eq!(changed, 3); // two on Home ([[Recipes]] and [[recipes]]), one on Soups
        assert_eq!(nb.read("Home").unwrap(), "Start: [[Cooking]] and [[Cooking]]");
        assert_eq!(nb.read("Cooking/Soups").unwrap(), "See [[Tomato]]. Back to [[Cooking]].");
        // Links to other pages are left alone.
        assert_eq!(nb.read("Cooking").unwrap(), "My recipes: [[Soups]] and [[Bread]]");
    }

    #[test]
    fn rename_a_sub_page_updates_its_parent_and_siblings() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        let (new_id, changed) = nb.rename("Recipes/Soups", "Soups & Stews").unwrap();
        assert_eq!(new_id, "Recipes/Soups & Stews");
        assert_eq!(changed, 2);
        assert_eq!(nb.read("Recipes").unwrap(), "My recipes: [[Soups & Stews]] and [[Bread]]");
        assert_eq!(nb.read("Recipes/Bread").unwrap(), "Also try [[Soups & Stews]]");
        assert_eq!(nb.read("Recipes/Soups & Stews/Tomato").unwrap(), "Tomato soup");
    }

    #[test]
    fn links_with_accents_are_replaced_at_the_right_place() {
        let (_dir, nb) = notebook();
        nb.write("Café", "x").unwrap();
        nb.write("Home", "Été → [[Café]] ✓").unwrap();
        nb.rename("Café", "Coffee").unwrap();
        assert_eq!(nb.read("Home").unwrap(), "Été → [[Coffee]] ✓");
    }

    #[test]
    fn rename_refuses_a_name_that_is_taken() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        let err = nb.rename("Recipes/Soups", "bread").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(nb.read("Recipes/Soups/Tomato").unwrap(), "Tomato soup");
    }

    #[test]
    fn rename_can_change_only_upper_and_lower_case() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        let (new_id, _) = nb.rename("Recipes", "RECIPES").unwrap();
        assert_eq!(new_id, "RECIPES");
        assert!(nb.pages().unwrap().contains(&"RECIPES/Soups/Tomato".to_string()));
        assert_eq!(nb.read("Home").unwrap(), "Start: [[RECIPES]] and [[RECIPES]]");
    }

    #[test]
    fn rename_to_the_same_name_does_nothing() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        assert_eq!(nb.rename("Recipes", " Recipes ").unwrap(), ("Recipes".into(), 0));
    }

    #[test]
    fn rename_refuses_bad_names() {
        let (_dir, nb) = notebook();
        recipes(&nb);
        assert!(nb.rename("Recipes", "a/b").is_err());
        assert!(nb.rename("Recipes", "").is_err());
        assert!(nb.root().join("Recipes.txt").is_file());
    }

    #[test]
    fn trash_folder_is_not_shown_as_a_page() {
        let (_dir, nb) = notebook();
        nb.write("Old", "zebra crossing").unwrap();
        nb.delete("Old").unwrap();
        assert_eq!(nb.pages().unwrap(), vec!["Home"]);
        assert!(nb.search("zebra").unwrap().is_empty());
    }

    // ---- Import .txt files ----

    /// Makes a file outside the notes folder and returns its path.
    fn outside(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn import_makes_a_page_named_after_the_file_under_the_chosen_heading() {
        let (dir, nb) = notebook();
        nb.write("Recipes", "Things to cook").unwrap();
        nb.write("Recipes/Soups", "").unwrap();
        let file = outside(&dir, "Tomato soup.txt", b"basil\n");
        assert_eq!(nb.import(Some("Recipes"), &file).unwrap().id, "Recipes/Tomato soup");
        assert_eq!(nb.import(Some("Recipes/Soups"), &file).unwrap().id, "Recipes/Soups/Tomato soup");
        assert_eq!(nb.import(None, &file).unwrap().id, "Tomato soup");
        assert_eq!(nb.read("Recipes/Tomato soup").unwrap(), "basil\n");
        assert_eq!(
            nb.pages().unwrap(),
            vec!["Home", "Recipes", "Recipes/Soups", "Recipes/Soups/Tomato soup", "Recipes/Tomato soup", "Tomato soup"]
        );
        // The heading's own text and the original file are left as they were.
        assert_eq!(nb.read("Recipes").unwrap(), "Things to cook");
        assert_eq!(fs::read(&file).unwrap(), b"basil\n");
    }

    #[test]
    fn import_never_replaces_a_page() {
        let (dir, nb) = notebook();
        nb.write("Recipes", "").unwrap();
        nb.write("Recipes/list", "keep me").unwrap();
        let file = outside(&dir, "List.txt", b"new");
        let first = nb.import(Some("Recipes"), &file).unwrap();
        assert_eq!(first, Imported { id: "Recipes/List (2)".into(), numbered: true, ..Default::default() });
        assert_eq!(nb.import(Some("Recipes"), &file).unwrap().id, "Recipes/List (3)");
        assert_eq!(nb.read("Recipes/list").unwrap(), "keep me");
        assert!(!nb.import(None, &file).unwrap().numbered);
    }

    #[test]
    fn import_copies_the_file_exactly() {
        let (dir, nb) = notebook();
        for (name, bytes) in [
            ("latin.txt", &b"caf\xe9\r\n"[..]),
            ("bom.txt", &b"\xEF\xBB\xBFhello"[..]),
            ("empty.txt", &b""[..]),
        ] {
            let id = nb.import(None, &outside(&dir, name, bytes)).unwrap().id;
            assert_eq!(fs::read(nb.page_path(&id)).unwrap(), bytes, "{name}");
        }
        assert_eq!(nb.read("latin").unwrap(), "caf\u{e9}\r\n");
    }

    #[test]
    fn import_refuses_what_it_should_and_makes_no_page() {
        let (dir, nb) = notebook();
        let before = nb.pages().unwrap();
        let picture = outside(&dir, "photo.txt", b"\x89PNG\0\0");
        assert_eq!(nb.import(None, &picture).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(nb.import(None, &dir.path().join("missing.txt")).is_err());
        let good = outside(&dir, "good.txt", b"x");
        assert_eq!(nb.import(Some("Gone"), &good).unwrap_err().kind(), io::ErrorKind::NotFound);
        let page = nb.page_path("Home");
        assert_eq!(nb.import(None, &page).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(nb.pages().unwrap(), before);
    }

    #[test]
    fn import_brings_back_a_page_from_the_trash() {
        let (_dir, nb) = notebook();
        nb.write("Old", "precious").unwrap();
        let trash = nb.delete("Old").unwrap();
        assert_eq!(nb.import(Some("Home"), &trash.join("Old.txt")).unwrap().id, "Home/Old");
        assert_eq!(nb.read("Home/Old").unwrap(), "precious");
    }

    #[test]
    fn file_names_become_page_names() {
        for (file, page) in [
            ("Soup ideas.txt", "Soup ideas"),
            ("LOUD.TXT", "LOUD"),
            ("plan.v2.txt", "plan.v2"),
            ("notes.md", "notes.md"),
            ("README", "README"),
            ("list [old].txt", "list (old)"),
            (".hidden.txt", "hidden"),
            ("a\\b.txt", "a-b"),
            ("café.txt", "café"),
        ] {
            assert_eq!(page_name_for_file(Path::new(file), false).unwrap(), page, "{file}");
        }
        assert!(page_name_for_file(Path::new(".txt"), false).is_err());
        assert!(page_name_for_file(Path::new(&format!("{}.txt", "é".repeat(120))), false).unwrap().len() <= 190);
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
    fn search_shows_the_words_without_title_and_size_markers() {
        let (_dir, nb) = notebook();
        nb.write("Bread", "## Oven {size 24}times{/size}").unwrap();
        assert_eq!(nb.search("oven times").unwrap()[0].line, "Oven times");
        assert!(nb.search("size").unwrap().is_empty());
    }

    #[test]
    fn search_finds_words_with_special_spaces_between_them() {
        let (_dir, nb) = notebook();
        nb.write("Chocolate\u{a0}Cake", "Mix it").unwrap();
        nb.write("Ice", "Ice\u{a0} cream\tno churn").unwrap();
        assert_eq!(nb.search("chocolate cake").unwrap()[0].page, "Chocolate\u{a0}Cake");
        assert_eq!(nb.search("Ice cream no churn").unwrap()[0].page, "Ice");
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
