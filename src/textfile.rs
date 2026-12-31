//! Opening and saving any .txt file on the computer, not just pages in the notes folder.
//!
//! Inside the window a page is named by its id, such as `Recipes/Soups`. A file from
//! outside the notes folder is named by its full path instead, such as
//! `/home/john/Documents/list.txt`. Page ids never start with `/`, so the two can't mix.
//!
//! Files written by other programs are not always UTF-8. A file that isn't is read
//! as Latin-1 (the older Western European encoding), and saved back the same way,
//! so opening and saving it never scrambles its letters.

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

/// How a file's text is stored on disk, so it can be saved back the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    /// UTF-8, the normal encoding on Linux.
    #[default]
    Utf8,
    /// UTF-8 starting with the invisible "byte order mark" that some Windows programs add.
    Utf8Bom,
    /// Latin-1 (ISO-8859-1): one byte per letter.
    Latin1,
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// True if `id` is the full path of a file outside the notes folder.
pub fn is_external(id: &str) -> bool {
    id.starts_with('/')
}

/// Turns the bytes of a file into text. Fails for files that are not text
/// (pictures, programs, documents from word processors).
pub fn decode(bytes: &[u8]) -> io::Result<(String, Encoding)> {
    // Text files don't contain zero bytes; nearly every other kind of file does.
    if bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            if crate::docx::looks_like_document(bytes) {
                "this is not a plain text file. To bring in a Word document, choose Page, then Import files"
            } else {
                "this is not a plain text file"
            },
        ));
    }
    if let Some(rest) = bytes.strip_prefix(BOM) {
        if let Ok(text) = std::str::from_utf8(rest) {
            return Ok((text.to_string(), Encoding::Utf8Bom));
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok((text.to_string(), Encoding::Utf8)),
        Err(_) => Ok((bytes.iter().map(|&b| b as char).collect(), Encoding::Latin1)),
    }
}

/// Turns text back into bytes. Text that no longer fits in Latin-1 (for example
/// after typing an emoji) is saved as UTF-8; the encoding actually used is returned.
pub fn encode(text: &str, encoding: Encoding) -> (Vec<u8>, Encoding) {
    match encoding {
        Encoding::Latin1 if text.chars().all(|c| (c as u32) < 256) => {
            (text.chars().map(|c| c as u8).collect(), Encoding::Latin1)
        }
        Encoding::Utf8Bom => {
            let mut out = BOM.to_vec();
            out.extend_from_slice(text.as_bytes());
            (out, Encoding::Utf8Bom)
        }
        _ => (text.as_bytes().to_vec(), Encoding::Utf8),
    }
}

/// Reads a text file (the program itself reads the bytes first, to remember them).
#[cfg(test)]
pub fn read(path: &Path) -> io::Result<(String, Encoding)> {
    decode(&fs::read(path)?)
}

/// True if the file can be changed by this user (it may not exist yet).
pub fn is_writable(path: &Path) -> bool {
    if path.exists() {
        fs::OpenOptions::new().append(true).open(path).is_ok()
    } else {
        true
    }
}

/// Saves a text file from anywhere on the computer, and returns the encoding used.
///
/// Like pages, it is written to a temporary file first and then moved into place,
/// so a crash never leaves half a file. The file keeps its permissions, and if
/// `path` is a shortcut (symbolic link), the file it points to is the one saved.
/// In a folder where new files can't be made, the file is written directly.
pub fn write(path: &Path, text: &str, encoding: Encoding) -> io::Result<Encoding> {
    let (bytes, used) = encode(text, encoding);
    write_bytes(path, &bytes)?;
    Ok(used)
}

/// The bytes of a file, or `None` if there is no such file.
pub fn read_if_exists(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// What happened when a file was saved with [`save_checked`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    /// The text is on disk. `bytes` is what the file now holds.
    Saved { bytes: Vec<u8>, encoding: Encoding },
    /// Another program changed the file, so nothing was written.
    ChangedOnDisk,
}

/// Saves a file, unless another program has changed it.
///
/// `known` is what the file held when Ward's TXT last read or saved it (`None` if there
/// was no file). If the file now holds something else, it is left alone.
/// A file that has been deleted meanwhile is simply made again.
pub fn save_checked(path: &Path, text: &str, encoding: Encoding, known: Option<&[u8]>) -> io::Result<SaveOutcome> {
    let (bytes, encoding) = encode(text, encoding);
    let on_disk = read_if_exists(path)?;
    if on_disk.as_deref() == Some(bytes.as_slice()) {
        return Ok(SaveOutcome::Saved { bytes, encoding }); // already there
    }
    if on_disk.is_some() && on_disk.as_deref() != known {
        return Ok(SaveOutcome::ChangedOnDisk);
    }
    write_bytes(path, &bytes)?;
    Ok(SaveOutcome::Saved { bytes, encoding })
}

/// Saves bytes exactly as they are, through a temporary file (see [`write`]).
pub fn write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.my-txt.tmp"));
    let atomic = (|| -> io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        if let Ok(meta) = fs::metadata(&target) {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        fs::rename(&tmp, &target)
    })();
    if let Err(e) = atomic {
        let _ = fs::remove_file(&tmp);
        // Writing directly empties the file first, so never do that when the disk is
        // full or failing: the old text would be lost and the new text not saved.
        if !matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::InvalidFilename) {
            return Err(e);
        }
        fs::write(&target, bytes)?;
    }
    Ok(())
}

/// If `path` is a page inside the notes folder `root`, its page id
/// (`~/MyTXT/Recipes/Soups.txt` -> `Recipes/Soups`). Opening such a file opens the page.
pub fn page_id_in(root: &Path, path: &Path) -> Option<String> {
    let root = fs::canonicalize(root).ok()?;
    let path = fs::canonicalize(path).ok()?;
    if path.extension().and_then(|e| e.to_str()) != Some("txt") {
        return None;
    }
    let rel = path.strip_prefix(&root).ok()?.with_extension("");
    let mut parts = Vec::new();
    for c in rel.components() {
        match c {
            Component::Normal(p) => {
                let p = p.to_str()?;
                if p.starts_with('.') {
                    return None; // hidden folders such as .trash are not pages
                }
                parts.push(p.to_string());
            }
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// A `[[Name]]` link in a file outside the notes folder: the file `Name.txt`
/// in the same folder, if there is one (upper/lower case ignored).
pub fn sibling_link(from: &Path, name: &str) -> Option<PathBuf> {
    let dir = from.parent()?;
    let wanted = format!("{}.txt", name.trim()).to_lowercase();
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.to_lowercase()) == Some(wanted.clone()))
        .collect();
    found.sort();
    found.into_iter().next()
}

/// The window title for an outside file: `list.txt (/home/john/Documents)`.
pub fn display_name(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match path.parent() {
        Some(dir) => format!("{name} ({})", dir.display()),
        None => name,
    }
}

/// The list of files kept open as tabs: one full path per line.
/// Lines that aren't full paths, and repeats, are skipped.
pub fn load_open_list(path: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in fs::read_to_string(path).unwrap_or_default().lines() {
        let line = line.trim_end_matches('\r');
        if is_external(line) && !out.iter().any(|o| o == line) {
            out.push(line.to_string());
        }
    }
    out
}

/// Saves the list of files kept open as tabs.
pub fn save_open_list(path: &Path, files: &[String]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut text = files.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    fs::write(path, text)
}

/// The short name shown on a file's tab: `list.txt`.
pub fn tab_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ids_and_paths_do_not_mix() {
        assert!(is_external("/home/john/list.txt"));
        assert!(!is_external("Recipes/Soups"));
        assert!(!is_external("Home"));
    }

    #[test]
    fn utf8_files_read_and_save_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("café.txt");
        fs::write(&path, "Crème brûlée\r\nline 2\n").unwrap();
        let (text, enc) = read(&path).unwrap();
        assert_eq!(text, "Crème brûlée\r\nline 2\n");
        assert_eq!(enc, Encoding::Utf8);
        write(&path, &text, enc).unwrap();
        assert_eq!(fs::read(&path).unwrap(), "Crème brûlée\r\nline 2\n".as_bytes());
    }

    #[test]
    fn windows_files_keep_their_byte_order_mark() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("win.txt");
        fs::write(&path, b"\xEF\xBB\xBFHello").unwrap();
        let (text, enc) = read(&path).unwrap();
        assert_eq!(text, "Hello");
        assert_eq!(enc, Encoding::Utf8Bom);
        write(&path, "Hello there", enc).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFHello there");
    }

    #[test]
    fn latin1_files_are_read_and_saved_as_latin1() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.txt");
        fs::write(&path, b"caf\xE9 na\xEFve").unwrap();
        let (text, enc) = read(&path).unwrap();
        assert_eq!(text, "café naïve");
        assert_eq!(enc, Encoding::Latin1);
        let used = write(&path, "café naïve!", enc).unwrap();
        assert_eq!(used, Encoding::Latin1);
        assert_eq!(fs::read(&path).unwrap(), b"caf\xE9 na\xEFve!");
        // An emoji doesn't fit in Latin-1, so the file becomes UTF-8.
        let used = write(&path, "café 🙂", enc).unwrap();
        assert_eq!(used, Encoding::Utf8);
        assert_eq!(fs::read_to_string(&path).unwrap(), "café 🙂");
    }

    #[test]
    fn save_refuses_to_overwrite_another_programs_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("list.txt");
        fs::write(&path, "one").unwrap();
        let known = fs::read(&path).unwrap();
        fs::write(&path, "one, from the other program").unwrap();
        let out = save_checked(&path, "one, from Ward's TXT", Encoding::Utf8, Some(&known)).unwrap();
        assert_eq!(out, SaveOutcome::ChangedOnDisk);
        assert_eq!(fs::read_to_string(&path).unwrap(), "one, from the other program");
    }

    #[test]
    fn save_works_when_nobody_else_changed_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("list.txt");
        fs::write(&path, "one").unwrap();
        let mut known = fs::read(&path).unwrap();
        // Several saves in a row, each knowing what the one before wrote.
        for text in ["one two", "one two three", "caf\u{e9}"] {
            match save_checked(&path, text, Encoding::Utf8, Some(&known)).unwrap() {
                SaveOutcome::Saved { bytes, .. } => known = bytes,
                other => panic!("{other:?}"),
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn save_notices_a_file_that_appeared_or_disappeared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("list.txt");
        // There was no file when the page was opened, but another program made one.
        fs::write(&path, "theirs").unwrap();
        assert_eq!(save_checked(&path, "mine", Encoding::Utf8, None).unwrap(), SaveOutcome::ChangedOnDisk);
        // The file was deleted: saving makes it again, so the text isn't lost.
        fs::remove_file(&path).unwrap();
        save_checked(&path, "mine", Encoding::Utf8, Some(b"theirs")).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        // The other program wrote exactly the same text: nothing to ask about.
        let out = save_checked(&path, "mine", Encoding::Utf8, Some(b"old")).unwrap();
        assert!(matches!(out, SaveOutcome::Saved { .. }));
    }

    #[test]
    fn pictures_and_programs_are_refused() {
        assert!(decode(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").is_err());
        assert!(decode(b"plain text").is_ok());
        assert!(decode(b"").is_ok());
    }

    #[test]
    fn saving_keeps_permissions_and_follows_shortcuts() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.txt");
        fs::write(&real, "one").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("link.txt");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, "two", Encoding::Utf8).unwrap();
        assert_eq!(fs::read_to_string(&real).unwrap(), "two");
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        // No temporary file is left behind.
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 2);
    }

    #[test]
    fn new_files_can_be_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        assert!(is_writable(&path));
        write(&path, "hello", Encoding::Utf8).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello");
        assert!(is_writable(&path));
    }

    #[test]
    fn files_in_the_notes_folder_open_as_pages() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("MyTXT");
        fs::create_dir_all(root.join("Recipes/.trash")).unwrap();
        fs::write(root.join("Home.txt"), "").unwrap();
        fs::write(root.join("Recipes/Soups.txt"), "").unwrap();
        fs::write(root.join("Recipes/.trash/Old.txt"), "").unwrap();
        fs::write(dir.path().join("Elsewhere.txt"), "").unwrap();
        assert_eq!(page_id_in(&root, &root.join("Home.txt")).as_deref(), Some("Home"));
        assert_eq!(page_id_in(&root, &root.join("Recipes/Soups.txt")).as_deref(), Some("Recipes/Soups"));
        assert_eq!(page_id_in(&root, &root.join("Recipes/.trash/Old.txt")), None);
        assert_eq!(page_id_in(&root, &dir.path().join("Elsewhere.txt")), None);
        assert_eq!(page_id_in(&root, &root.join("Recipes/../Home.txt")).as_deref(), Some("Home"));
    }

    #[test]
    fn links_in_outside_files_open_files_beside_them() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Shopping.txt"), "").unwrap();
        let from = dir.path().join("list.txt");
        assert_eq!(sibling_link(&from, "shopping"), Some(dir.path().join("Shopping.txt")));
        assert_eq!(sibling_link(&from, "Missing"), None);
    }

    #[test]
    fn display_name_shows_file_and_folder() {
        assert_eq!(display_name(Path::new("/home/john/Documents/list.txt")), "list.txt (/home/john/Documents)");
    }

    #[test]
    fn open_tabs_are_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("cfg/.open-files");
        assert!(load_open_list(&list).is_empty());
        let files = vec!["/home/john/a.txt".to_string(), "/home/john/My Notes/b.txt".to_string()];
        save_open_list(&list, &files).unwrap();
        assert_eq!(load_open_list(&list), files);
        fs::write(&list, "/x/a.txt\r\nnot a path\n/x/a.txt\n\n/x/b.txt").unwrap();
        assert_eq!(load_open_list(&list), vec!["/x/a.txt".to_string(), "/x/b.txt".to_string()]);
        save_open_list(&list, &[]).unwrap();
        assert!(load_open_list(&list).is_empty());
    }

    #[test]
    fn tabs_show_the_file_name() {
        assert_eq!(tab_name("/home/john/Documents/list.txt"), "list.txt");
    }
}
