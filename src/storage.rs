//! Where pages live on disk.
//!
//! Every page is one plain `.txt` file inside the notes folder
//! (`~/MyTXT` unless the `MYTXT_DIR` environment variable says otherwise).
//! Sub-pages (step 2) will live in a folder named after their parent page.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The page created the first time My TXT opens an empty notes folder.
pub const HOME_PAGE: &str = "Home";

const WELCOME: &str = "Welcome to My TXT.\n\n\
Every page is a plain .txt file in your notes folder.\n\
Use the + button to add a page, and Ctrl+S to save.\n";

/// The notes folder and the pages in it.
pub struct Notebook {
    root: PathBuf,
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
    pub fn page_path(&self, name: &str) -> PathBuf {
        self.root.join(format!("{name}.txt"))
    }

    /// Names of all pages in the notes folder, sorted alphabetically (ignoring case).
    pub fn pages(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let path = entry?.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("txt") {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if !stem.starts_with('.') {
                    names.push(stem.to_string());
                }
            }
        }
        names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
        Ok(names)
    }

    pub fn read(&self, name: &str) -> io::Result<String> {
        let bytes = fs::read(self.page_path(name))?;
        // Accept files written by other editors even if they are not valid UTF-8.
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Saves a page. Writes to a temporary file first, so a crash never leaves half a page.
    pub fn write(&self, name: &str, text: &str) -> io::Result<()> {
        let path = self.page_path(name);
        let tmp = self.root.join(format!(".{name}.txt.tmp"));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &path)
    }

    /// Creates a new, empty page and returns its cleaned-up name.
    pub fn create(&self, name: &str) -> io::Result<String> {
        let name = valid_page_name(name)?;
        let path = self.page_path(&name);
        let exists = path.exists()
            || self.pages()?.iter().any(|p| p.to_lowercase() == name.to_lowercase());
        if exists {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("A page called \"{name}\" already exists"),
            ));
        }
        self.write(&name, "")?;
        Ok(name)
    }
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
    if name.contains(['/', '\\', '\0']) {
        return bad("A page name can't contain / or \\");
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
        let files: Vec<_> = fs::read_dir(nb.root()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(files.len(), 2, "{files:?}");
    }

    #[test]
    fn pages_are_listed_alphabetically_ignoring_case() {
        let (_dir, nb) = notebook();
        for n in ["zebra", "Apple", "mango"] {
            nb.create(n).unwrap();
        }
        assert_eq!(nb.pages().unwrap(), vec!["Apple", "Home", "mango", "zebra"]);
    }

    #[test]
    fn other_files_are_ignored() {
        let (_dir, nb) = notebook();
        fs::write(nb.root().join("photo.png"), "x").unwrap();
        fs::write(nb.root().join(".hidden.txt"), "x").unwrap();
        fs::create_dir(nb.root().join("folder.txt")).unwrap();
        assert_eq!(nb.pages().unwrap(), vec!["Home"]);
    }

    #[test]
    fn create_trims_the_name_and_makes_an_empty_page() {
        let (_dir, nb) = notebook();
        assert_eq!(nb.create("  Ideas  ").unwrap(), "Ideas");
        assert_eq!(nb.read("Ideas").unwrap(), "");
    }

    #[test]
    fn create_refuses_a_duplicate_even_with_different_case() {
        let (_dir, nb) = notebook();
        nb.create("Ideas").unwrap();
        nb.write("Ideas", "keep me").unwrap();
        let err = nb.create("ideas").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(nb.read("Ideas").unwrap(), "keep me");
    }

    #[test]
    fn bad_names_are_refused() {
        for bad in ["", "   ", ".secret", "a/b", "a\\b", &"x".repeat(201)] {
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
}
