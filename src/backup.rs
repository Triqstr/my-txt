//! Dated backups of the whole notes folder, and putting one back.
//!
//! A backup is one ordinary .zip file, such as `MyTXT 2026-12-28 16.30.05.zip`, holding
//! every page. It is kept in a folder beside the notes folder (`~/MyTXT-backups`), not
//! inside it, so backups are not copied to the phone with the notes. Each one can also be
//! copied to a second folder, such as one on another drive that isn't always connected.
//!
//! The date and time in a name are the computer's local time. They are handed in by the
//! window, which knows the time zone.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use zip::write::SimpleFileOptions;

use crate::storage::TRASH_DIR;

/// How many backups to keep. Both numbers are the user's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keep {
    /// The newest ones. At least 1 is always kept, also if this says 0.
    pub newest: usize,
    /// The last one of this many months that have one.
    pub months: usize,
}

impl Keep {
    /// The most backups there can be. The last one of the newest month is the newest
    /// backup of all, so it is not counted twice.
    pub fn at_most(self) -> usize {
        self.newest.max(1) + self.months.saturating_sub(1)
    }
}

/// A backup that is still being written has this at the end of its name.
const PART: &str = ".part";

/// While a backup is put back, its pages wait in a folder in the notes folder with this name.
const RESTORING_DIR: &str = ".restoring";

/// Turns a file's date into local (year, month, day, hour, minute, second).
pub type LocalTime = fn(SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)>;

/// One backup file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    /// When it was made: `2026-12-28 16.30.05`.
    pub stamp: String,
    pub size: u64,
}

impl Backup {
    pub fn day(&self) -> &str {
        &self.stamp[..10]
    }
    fn month(&self) -> &str {
        &self.stamp[..7]
    }
}

/// What came of asking for a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Made, with this many files in it. `skipped` could not be read and are not in it.
    Made { backup: Backup, files: usize, skipped: Vec<String> },
    /// The newest backup already holds exactly these notes.
    Unchanged(Backup),
}

/// What came of copying the newest backup to the second folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyOutcome {
    Copied,
    AlreadyThere,
    /// The folder isn't there, most likely because its drive isn't connected.
    NotConnected,
    /// There is no backup to copy yet.
    NothingToCopy,
}

/// The name of the folder for backups of `root`: `MyTXT-backups` for `MyTXT`.
pub fn folder_name(root: &Path) -> String {
    format!("{}-backups", notes_name(root))
}

/// Where backups are kept: beside the notes folder.
pub fn default_folder(root: &Path) -> PathBuf {
    root.parent().unwrap_or(Path::new("/")).join(folder_name(root))
}

fn notes_name(root: &Path) -> String {
    root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "MyTXT".into())
}

fn error(kind: io::ErrorKind, message: impl Into<String>) -> io::Error {
    io::Error::new(kind, message.into())
}

/// The folder to use when the user picks `chosen` for the second copies: a folder of our own
/// in it, which is made now and never again. So when a drive isn't connected and only the
/// empty place where it belongs is left, nothing is written there by mistake.
pub fn prepare_copy_folder(root: &Path, chosen: &Path) -> io::Result<PathBuf> {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let ours = folder_name(root);
    let dest = if chosen.file_name().is_some_and(|n| n.to_string_lossy() == ours) {
        chosen.to_path_buf()
    } else {
        chosen.join(&ours)
    };
    if real(chosen).starts_with(real(root)) {
        return Err(error(
            io::ErrorKind::InvalidInput,
            "That folder is inside your notes folder. Choose one somewhere else, best on another drive.",
        ));
    }
    if real(&dest) == real(&default_folder(root)) {
        return Err(error(
            io::ErrorKind::InvalidInput,
            "Your backups are already kept there. Choose another folder, best on another drive.",
        ));
    }
    if !dest.is_dir() {
        fs::create_dir(&dest)?;
    }
    Ok(dest)
}

/// True for `2026-12-28 16.30.05`.
fn is_stamp(s: &str) -> bool {
    s.len() == 19
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b' ',
            13 | 16 => b == b'.',
            _ => b.is_ascii_digit(),
        })
}

/// The date and time in the name of a backup of `root`, or `None` for any other file.
fn stamp_in<'a>(root: &Path, name: &'a str) -> Option<&'a str> {
    let stamp = name.strip_prefix(&notes_name(root))?.strip_prefix(' ')?.strip_suffix(".zip")?;
    is_stamp(stamp).then_some(stamp)
}

/// The backups of `root` in a folder, newest first. No folder means no backups.
pub fn list(root: &Path, folder: &Path) -> io::Result<Vec<Backup>> {
    let mut found = Vec::new();
    let entries = match fs::read_dir(folder) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stamp) = name.to_str().and_then(|n| stamp_in(root, n)) else { continue };
        match entry.metadata() {
            Ok(m) if m.is_file() => {
                found.push(Backup { path: entry.path(), stamp: stamp.to_string(), size: m.len() })
            }
            _ => {}
        }
    }
    found.sort_by(|a, b| b.stamp.cmp(&a.stamp));
    Ok(found)
}

/// Something in the notes folder that belongs in a backup.
struct Item {
    /// Its place in the notes folder, with `/` between the parts.
    name: String,
    path: PathBuf,
    is_dir: bool,
}

/// Not notes: the trash, the leftovers of a restore, and (when testing with `MYTXT_DIR`)
/// the settings, which are then kept in the notes folder.
fn left_out(top_name: &str) -> bool {
    top_name == TRASH_DIR
        || top_name.starts_with(RESTORING_DIR)
        || top_name.starts_with(".settings.conf")
        || top_name == ".open-files"
}

/// Everything in the notes folder that belongs in a backup, in a fixed order, and the
/// folders that could not be read.
fn notes_in(root: &Path) -> io::Result<(Vec<Item>, Vec<String>)> {
    fn walk(dir: &Path, prefix: &str, above: &mut Vec<PathBuf>, out: &mut Vec<Item>, skipped: &mut Vec<String>) -> io::Result<()> {
        // A shortcut (symlink) to a folder further up would go round forever.
        let real = fs::canonicalize(dir)?;
        if above.contains(&real) {
            return Ok(());
        }
        let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
        entries.sort_by_key(|e| e.file_name());
        above.push(real);
        for entry in entries {
            let part = entry.file_name().to_string_lossy().into_owned();
            if (prefix.is_empty() && left_out(&part)) || part.ends_with(".my-txt.tmp") {
                continue;
            }
            let name = format!("{prefix}{part}");
            let path = entry.path();
            if path.is_dir() {
                out.push(Item { name: name.clone(), path: path.clone(), is_dir: true });
                if walk(&path, &format!("{name}/"), above, out, skipped).is_err() {
                    skipped.push(name);
                }
            } else if path.is_file() {
                out.push(Item { name, path, is_dir: false });
            }
        }
        above.pop();
        Ok(())
    }
    let (mut out, mut skipped) = (Vec::new(), Vec::new());
    walk(root, "", &mut Vec::new(), &mut out, &mut skipped)?;
    Ok((out, skipped))
}

type Archive = zip::ZipArchive<BufReader<fs::File>>;

fn open_archive(path: &Path) -> io::Result<Archive> {
    zip::ZipArchive::new(BufReader::new(fs::File::open(path)?))
        .map_err(|e| error(io::ErrorKind::InvalidData, format!("the backup is damaged ({e})")))
}

/// Reads until the buffer is full or the end is reached.
fn fill(from: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match from.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// True if the backup holds exactly what is in the notes folder now.
fn holds_the_same(backup: &Path, root: &Path) -> io::Result<bool> {
    let (items, skipped) = notes_in(root)?;
    let mut zip = open_archive(backup)?;
    if !skipped.is_empty() || zip.len() != items.len() {
        return Ok(false);
    }
    // First the names and sizes, which is quick, then the text itself.
    for item in &items {
        let wanted = if item.is_dir { format!("{}/", item.name) } else { item.name.clone() };
        let Ok(entry) = zip.by_name(&wanted) else { return Ok(false) };
        if !item.is_dir && entry.size() != fs::metadata(&item.path)?.len() {
            return Ok(false);
        }
    }
    let (mut a, mut b) = (vec![0; 64 * 1024], vec![0; 64 * 1024]);
    for item in items.iter().filter(|i| !i.is_dir) {
        let Ok(mut entry) = zip.by_name(&item.name) else { return Ok(false) };
        let mut file = fs::File::open(&item.path)?;
        loop {
            let (n, m) = (fill(&mut entry, &mut a)?, fill(&mut file, &mut b)?);
            if a[..n] != b[..m] {
                return Ok(false);
            }
            if n == 0 {
                break;
            }
        }
    }
    Ok(true)
}

/// Reads a whole backup back. Every file in it has a checksum, so damage shows up here.
fn check(path: &Path) -> io::Result<()> {
    let mut zip = open_archive(path)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(io::Error::from)?;
        io::copy(&mut entry, &mut io::sink())?;
    }
    Ok(())
}

/// Removes half-written backups, left when the computer went off or a drive was pulled out.
fn clear_parts(root: &Path, folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name.to_str().and_then(|n| n.strip_suffix(PART)).is_some_and(|n| stamp_in(root, n).is_some());
        if ours {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Runs `write` on a `.part` file, checks the result, and only then gives it its real name.
fn write_checked(target: &Path, write: impl FnOnce(fs::File) -> io::Result<()>) -> io::Result<()> {
    if target.exists() {
        return Err(error(io::ErrorKind::AlreadyExists, format!("{} is already there", target.display())));
    }
    let mut part = target.as_os_str().to_owned();
    part.push(PART);
    let part = PathBuf::from(part);
    let result = fs::File::create(&part)
        .and_then(write)
        .and_then(|()| check(&part))
        .and_then(|()| fs::rename(&part, target));
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

/// Makes a backup of `root` in `folder`, named by `stamp`, unless the newest one there
/// already holds the same.
pub fn make(root: &Path, folder: &Path, stamp: &str, local: LocalTime) -> io::Result<Outcome> {
    if !is_stamp(stamp) {
        return Err(error(io::ErrorKind::InvalidInput, "the computer's date can't be read"));
    }
    fs::create_dir_all(folder)?;
    clear_parts(root, folder);
    if let Some(newest) = list(root, folder)?.into_iter().next() {
        // If it can't be compared (it may be damaged), a new one is wanted all the more.
        if holds_the_same(&newest.path, root).unwrap_or(false) {
            return Ok(Outcome::Unchanged(newest));
        }
    }
    let target = folder.join(format!("{} {stamp}.zip", notes_name(root)));
    let (items, mut skipped) = notes_in(root)?;
    let mut files = 0;
    write_checked(&target, |file| {
        let mut zip = zip::ZipWriter::new(BufWriter::new(file));
        for item in &items {
            let mut options = SimpleFileOptions::default();
            let modified = fs::metadata(&item.path).and_then(|m| m.modified()).ok().and_then(local);
            if let Some((y, mo, d, h, mi, s)) = modified {
                if let Ok(t) = zip::DateTime::from_date_and_time(y, mo, d, h, mi, s) {
                    options = options.last_modified_time(t);
                }
            }
            if item.is_dir {
                zip.add_directory(item.name.as_str(), options).map_err(io::Error::from)?;
                continue;
            }
            // Read it first, so a page that can't be read doesn't spoil the backup.
            let bytes = match fs::read(&item.path) {
                Ok(b) => b,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue, // deleted a moment ago
                Err(_) => {
                    skipped.push(item.name.clone());
                    continue;
                }
            };
            let options = options.large_file(bytes.len() as u64 >= u64::from(u32::MAX));
            zip.start_file(item.name.as_str(), options).map_err(io::Error::from)?;
            zip.write_all(&bytes)?;
            files += 1;
        }
        let file = zip.finish().map_err(io::Error::from)?.into_inner().map_err(|e| e.into_error())?;
        file.sync_all()
    })?;
    let size = fs::metadata(&target)?.len();
    Ok(Outcome::Made { backup: Backup { path: target, stamp: stamp.to_string(), size }, files, skipped })
}

/// Copies the newest backup to the second folder, if it isn't there yet.
pub fn copy_newest(root: &Path, folder: &Path, second: &Path) -> io::Result<CopyOutcome> {
    if !second.is_dir() {
        return Ok(CopyOutcome::NotConnected);
    }
    let Some(newest) = list(root, folder)?.into_iter().next() else { return Ok(CopyOutcome::NothingToCopy) };
    if list(root, second)?.iter().any(|b| b.stamp == newest.stamp && b.size == newest.size) {
        return Ok(CopyOutcome::AlreadyThere);
    }
    clear_parts(root, second);
    let name = newest.path.file_name().unwrap_or_default();
    write_checked(&second.join(name), |mut to| {
        io::copy(&mut fs::File::open(&newest.path)?, &mut to)?;
        to.sync_all()
    })?;
    Ok(CopyOutcome::Copied)
}

/// Which backups may go. The list must be newest first.
fn too_old(backups: &[Backup], keep: Keep) -> Vec<&Backup> {
    let mut months = BTreeSet::new();
    let mut old = Vec::new();
    for (i, b) in backups.iter().enumerate() {
        // The first one met of a month is the newest of it.
        let of_month = months.len() < keep.months && months.insert(b.month());
        if i >= keep.newest.max(1) && !of_month {
            old.push(b);
        }
    }
    old
}

/// Deletes the backups that are more than `keep` allows. Only files with exactly the name
/// of a backup of these notes are ever touched.
pub fn tidy(root: &Path, folder: &Path, keep: Keep) -> io::Result<usize> {
    let all = list(root, folder)?;
    let old = too_old(&all, keep);
    for b in &old {
        fs::remove_file(&b.path)?;
    }
    Ok(old.len())
}

/// The backups in both folders, newest first, each once.
pub fn list_both(root: &Path, folder: &Path, second: Option<&Path>) -> io::Result<Vec<Backup>> {
    let mut all = BTreeMap::new();
    // The other drive first, so one that is in both places is read from the notes' own drive.
    for b in second.map(|s| list(root, s).unwrap_or_default()).unwrap_or_default() {
        all.insert(b.stamp.clone(), b);
    }
    for b in list(root, folder)? {
        all.insert(b.stamp.clone(), b);
    }
    Ok(all.into_values().rev().collect())
}

/// Puts a backup back: the notes folder then holds exactly the pages in it. The pages that
/// are there now are moved to `trash` (a new folder inside `.trash`), not deleted.
/// If anything goes wrong, the notes are left (or put back) as they were.
pub fn restore(root: &Path, backup: &Path, trash: &Path) -> io::Result<usize> {
    let staging = root.join(RESTORING_DIR);
    if staging.exists() {
        fs::remove_dir_all(&staging)?; // left by a restore that was cut off
    }
    let result = unpack(backup, &staging).and_then(|files| swap(root, &staging, trash).map(|()| files));
    let _ = fs::remove_dir_all(&staging);
    result
}

fn unpack(backup: &Path, staging: &Path) -> io::Result<usize> {
    let mut zip = open_archive(backup)?;
    fs::create_dir(staging)?;
    let mut files = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(io::Error::from)?;
        let name = entry.name().map_err(io::Error::from)?.into_owned();
        let parts: Vec<&str> = name.trim_end_matches('/').split('/').collect();
        if parts.iter().any(|p| matches!(*p, "" | "." | "..") || p.contains('\0')) {
            return Err(error(io::ErrorKind::InvalidData, format!("the backup has a wrong name in it ({name})")));
        }
        if left_out(parts[0]) {
            continue;
        }
        let path = staging.join(parts.join("/"));
        if entry.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Reading to the end also checks the file against its checksum.
        io::copy(&mut entry, &mut fs::File::create_new(&path)?)?;
        files += 1;
    }
    if files == 0 {
        return Err(error(io::ErrorKind::InvalidData, "there are no pages in this backup"));
    }
    Ok(files)
}

/// Moves what is in the notes folder to `trash`, and what is in `staging` to its place.
fn swap(root: &Path, staging: &Path, trash: &Path) -> io::Result<()> {
    fn names(dir: &Path) -> io::Result<Vec<std::ffi::OsString>> {
        fs::read_dir(dir)?.map(|e| e.map(|e| e.file_name())).collect()
    }
    let old: Vec<_> = names(root)?.into_iter().filter(|n| !left_out(&n.to_string_lossy())).collect();
    let new = names(staging)?;
    fs::create_dir_all(trash)?;
    let moves = old
        .iter()
        .map(|n| (root.join(n), trash.join(n)))
        .chain(new.iter().map(|n| (staging.join(n), root.join(n))));
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in moves {
        if let Err(e) = fs::rename(&from, &to) {
            for (from, to) in done.iter().rev() {
                let _ = fs::rename(to, from);
            }
            let _ = fs::remove_dir(trash); // only when empty
            return Err(e);
        }
        done.push((from, to));
    }
    let _ = fs::remove_dir(trash); // only when there was nothing to move
    Ok(())
}

/// A file size people can read: `850 KB`, `1.2 MB`.
pub fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..=999_999 => format!("{} KB", (b / 1e3).ceil()),
        1_000_000..=999_999_999 => format!("{:.1} MB", b / 1e6),
        _ => format!("{:.1} GB", b / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_time(_: SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)> {
        Some((2026, 12, 28, 16, 30, 4))
    }

    /// A notes folder with a few pages, and where its backups go.
    fn notes() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("MyTXT");
        put(&root, "Home.txt", b"Welcome");
        put(&root, "Recipes.txt", "Crème brûlée".as_bytes());
        put(&root, "Recipes/Soups/Tomato.txt", b"Tomatoes, salt");
        put(&root, "Old.txt", b"caf\xe9 in Latin-1");
        put(&root, ".imported-bookmarks", b"list");
        put(&root, ".trash/2026-12-01 10.00.00 UTC/Gone.txt", b"deleted page");
        let folder = default_folder(&root);
        (dir, root, folder)
    }

    fn put(root: &Path, name: &str, bytes: &[u8]) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Every file in a folder with what it holds, without the trash.
    fn contents(root: &Path) -> BTreeMap<String, Vec<u8>> {
        let (items, _) = notes_in(root).unwrap();
        items.into_iter().filter(|i| !i.is_dir).map(|i| (i.name, fs::read(i.path).unwrap())).collect()
    }

    fn made(o: Outcome) -> Backup {
        match o {
            Outcome::Made { backup, skipped, .. } => {
                assert!(skipped.is_empty(), "{skipped:?}");
                backup
            }
            other => panic!("no backup made: {other:?}"),
        }
    }

    fn backup(root: &Path, folder: &Path, stamp: &str) -> Backup {
        made(make(root, folder, stamp, no_time).unwrap())
    }

    fn fake(stamp: &str) -> Backup {
        Backup { path: PathBuf::from(stamp), stamp: stamp.into(), size: 1 }
    }

    #[test]
    fn backups_are_kept_beside_the_notes_folder_not_inside_it() {
        assert_eq!(default_folder(Path::new("/home/john/MyTXT")), Path::new("/home/john/MyTXT-backups"));
        assert_eq!(default_folder(Path::new("/tmp/mytxt-test")), Path::new("/tmp/mytxt-test-backups"));
    }

    #[test]
    fn a_backup_holds_every_page_and_nothing_from_the_trash() {
        let (_d, root, folder) = notes();
        let b = backup(&root, &folder, "2026-12-28 16.30.05");
        assert_eq!(b.path, folder.join("MyTXT 2026-12-28 16.30.05.zip"));
        let mut zip = open_archive(&b.path).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(
            names,
            [".imported-bookmarks", "Home.txt", "Old.txt", "Recipes.txt", "Recipes/", "Recipes/Soups/", "Recipes/Soups/Tomato.txt"]
        );
        let mut old = Vec::new();
        let mut entry = zip.by_name("Old.txt").unwrap();
        assert_eq!(entry.last_modified().unwrap().hour(), 16);
        entry.read_to_end(&mut old).unwrap();
        assert_eq!(old, b"caf\xe9 in Latin-1", "copied byte for byte");
    }

    #[test]
    fn no_new_backup_when_nothing_changed() {
        let (_d, root, folder) = notes();
        let first = backup(&root, &folder, "2026-12-28 10.00.00");
        put(&root, ".trash/x/More.txt", b"the trash doesn't count");
        assert_eq!(make(&root, &folder, "2026-12-29 10.00.00", no_time).unwrap(), Outcome::Unchanged(first));
        assert_eq!(list(&root, &folder).unwrap().len(), 1);
    }

    #[test]
    fn any_change_gives_a_new_backup() {
        let (_d, root, folder) = notes();
        backup(&root, &folder, "2026-12-01 10.00.00");
        put(&root, "Home.txt", b"welcomE"); // same length
        backup(&root, &folder, "2026-12-02 10.00.00");
        put(&root, "New.txt", b"");
        backup(&root, &folder, "2026-12-03 10.00.00");
        fs::rename(root.join("New.txt"), root.join("Now.txt")).unwrap();
        backup(&root, &folder, "2026-12-04 10.00.00");
        fs::create_dir(root.join("Empty page")).unwrap();
        backup(&root, &folder, "2026-12-05 10.00.00");
        fs::remove_file(root.join("Now.txt")).unwrap();
        backup(&root, &folder, "2026-12-06 10.00.00");
        let days: Vec<String> = list(&root, &folder).unwrap().iter().map(|b| b.day().to_string()).collect();
        assert_eq!(days, ["2026-12-06", "2026-12-05", "2026-12-04", "2026-12-03", "2026-12-02", "2026-12-01"]);
    }

    #[test]
    fn a_damaged_newest_backup_does_not_stop_a_new_one() {
        let (_d, root, folder) = notes();
        let b = backup(&root, &folder, "2026-12-28 10.00.00");
        let bytes = fs::read(&b.path).unwrap();
        fs::write(&b.path, &bytes[..bytes.len() / 2]).unwrap();
        backup(&root, &folder, "2026-12-29 10.00.00");
    }

    #[test]
    fn half_written_backups_are_cleared_away_and_other_files_are_not() {
        let (_d, root, folder) = notes();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("MyTXT 2026-12-27 10.00.00.zip.part"), b"half").unwrap();
        fs::write(folder.join("my film.zip.part"), b"not ours").unwrap();
        backup(&root, &folder, "2026-12-28 10.00.00");
        let mut names: Vec<_> = fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["MyTXT 2026-12-28 10.00.00.zip", "my film.zip.part"]);
    }

    #[test]
    fn a_shortcut_that_goes_round_in_circles_is_no_problem() {
        let (_d, root, folder) = notes();
        std::os::unix::fs::symlink(&root, root.join("Recipes/Round")).unwrap();
        backup(&root, &folder, "2026-12-28 10.00.00");
    }

    #[test]
    fn only_backups_of_these_notes_are_listed() {
        let (_d, root, folder) = notes();
        backup(&root, &folder, "2026-12-28 10.00.00");
        for name in ["MyTXT.zip", "MyTXT 2026-12-28.zip", "Other 2026-12-27 10.00.00.zip", "MyTXT 2026-12-27 10.00.00 (copy).zip", "MyTXT é026-12-27 10.00.0.zip"] {
            fs::write(folder.join(name), b"x").unwrap();
        }
        assert_eq!(list(&root, &folder).unwrap().len(), 1);
    }

    #[test]
    fn restore_brings_back_exactly_the_old_notes_and_keeps_the_new_ones_in_the_trash() {
        let (_d, root, folder) = notes();
        let before = contents(&root);
        let b = backup(&root, &folder, "2026-12-28 10.00.00");
        put(&root, "Home.txt", b"spoiled");
        put(&root, "Later.txt", b"made after the backup");
        fs::remove_dir_all(root.join("Recipes")).unwrap();
        let trash = root.join(".trash/now");
        assert_eq!(restore(&root, &b.path, &trash).unwrap(), 5);
        assert_eq!(contents(&root), before);
        assert_eq!(fs::read(trash.join("Home.txt")).unwrap(), b"spoiled");
        assert_eq!(fs::read(trash.join("Later.txt")).unwrap(), b"made after the backup");
        assert!(root.join(".trash/2026-12-01 10.00.00 UTC/Gone.txt").exists(), "the older trash stays");
        assert!(!root.join(RESTORING_DIR).exists());
    }

    #[test]
    fn a_damaged_backup_changes_nothing() {
        let (_d, root, folder) = notes();
        put(&root, "Long.txt", &(0..200_000u32).flat_map(|i| (i * 7919).to_le_bytes()).collect::<Vec<u8>>());
        let b = backup(&root, &folder, "2026-12-28 10.00.00");
        let mut bytes = fs::read(&b.path).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x55;
        fs::write(&b.path, bytes).unwrap();
        put(&root, "Home.txt", b"today");
        let before = contents(&root);
        assert!(restore(&root, &b.path, &root.join(".trash/now")).is_err());
        assert_eq!(contents(&root), before);
        assert!(!root.join(RESTORING_DIR).exists());
        assert!(!root.join(".trash/now").exists());
    }

    #[test]
    fn a_restore_that_fails_halfway_puts_everything_back() {
        let (_d, root, _) = notes();
        let before = contents(&root);
        let staging = root.join(RESTORING_DIR);
        put(&staging, "Home.txt", b"from the backup");
        let trash = root.join(".trash/now");
        // A folder with something in it is in the way of the last page to be moved out.
        put(&trash, "Recipes/in the way.txt", b"x");
        assert!(swap(&root, &staging, &trash).is_err());
        assert_eq!(contents(&root), before);
    }

    #[test]
    fn a_zip_that_points_outside_the_notes_folder_is_refused() {
        let (d, root, _) = notes();
        let evil = d.path().join("evil.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&evil).unwrap());
        zip.start_file("a/../../../evil.txt", SimpleFileOptions::default()).unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        let before = contents(&root);
        assert!(restore(&root, &evil, &root.join(".trash/now")).is_err());
        assert_eq!(contents(&root), before);
    }

    #[test]
    fn the_newest_backup_is_copied_to_the_other_drive_once() {
        let (d, root, folder) = notes();
        let drive = d.path().join("drive");
        fs::create_dir(&drive).unwrap();
        let second = prepare_copy_folder(&root, &drive).unwrap();
        assert_eq!(second, drive.join("MyTXT-backups"));
        assert_eq!(copy_newest(&root, &folder, &second).unwrap(), CopyOutcome::NothingToCopy);
        let b = backup(&root, &folder, "2026-12-28 10.00.00");
        assert_eq!(copy_newest(&root, &folder, &second).unwrap(), CopyOutcome::Copied);
        assert_eq!(copy_newest(&root, &folder, &second).unwrap(), CopyOutcome::AlreadyThere);
        assert_eq!(fs::read(second.join(b.path.file_name().unwrap())).unwrap(), fs::read(&b.path).unwrap());
        assert_eq!(list_both(&root, &folder, Some(&second)).unwrap(), [b], "listed once");
    }

    #[test]
    fn a_drive_that_is_not_connected_is_left_for_later() {
        let (d, root, folder) = notes();
        let drive = d.path().join("drive");
        fs::create_dir(&drive).unwrap();
        let second = prepare_copy_folder(&root, &drive).unwrap();
        backup(&root, &folder, "2026-12-28 10.00.00");
        // Not connected: the place where the drive belongs is there, but empty.
        fs::remove_dir(&second).unwrap();
        assert_eq!(copy_newest(&root, &folder, &second).unwrap(), CopyOutcome::NotConnected);
        assert!(!second.exists(), "nothing is written in the empty place");
        fs::create_dir(&second).unwrap();
        assert_eq!(copy_newest(&root, &folder, &second).unwrap(), CopyOutcome::Copied);
    }

    #[test]
    fn unsuitable_places_for_the_second_copy_are_refused() {
        let (d, root, folder) = notes();
        assert!(prepare_copy_folder(&root, &root).is_err());
        assert!(prepare_copy_folder(&root, &root.join("Recipes")).is_err());
        assert!(prepare_copy_folder(&root, d.path()).is_err(), "that is where the backups are already");
        assert!(prepare_copy_folder(&root, &folder).is_err());
        assert!(!root.join("Recipes/MyTXT-backups").exists());
    }

    #[test]
    fn choosing_the_backup_folder_itself_on_a_drive_works_too() {
        let (d, root, _) = notes();
        let there = d.path().join("drive/MyTXT-backups");
        fs::create_dir_all(&there).unwrap();
        assert_eq!(prepare_copy_folder(&root, &there).unwrap(), there);
        assert_eq!(prepare_copy_folder(&root, &d.path().join("drive")).unwrap(), there);
    }

    /// Two years with a backup on 28 days of each month, newest first.
    fn two_years() -> Vec<Backup> {
        let mut all = Vec::new();
        for year in [2025, 2026] {
            for month in 1..=12 {
                for day in 1..=28 {
                    all.push(fake(&format!("{year}-{month:02}-{day:02} 09.00.00")));
                }
            }
        }
        all.reverse();
        all
    }

    /// The days of the backups that stay.
    fn kept(all: &[Backup], newest: usize, months: usize) -> Vec<String> {
        let old = too_old(all, Keep { newest, months });
        all.iter().filter(|b| !old.contains(b)).map(|b| b.day().to_string()).collect()
    }

    #[test]
    fn two_years_of_daily_backups_keep_14_and_one_a_month() {
        let mut expected: Vec<String> = (15..=28).rev().map(|d| format!("2026-12-{d}")).collect();
        expected.extend((1..=11).rev().map(|m| format!("2026-{m:02}-28")));
        assert_eq!(kept(&two_years(), 14, 12), expected);
        assert_eq!(expected.len(), Keep { newest: 14, months: 12 }.at_most());
    }

    #[test]
    fn you_choose_how_many_are_kept() {
        let all = two_years();
        assert_eq!(kept(&all, 3, 0), ["2026-12-28", "2026-12-27", "2026-12-26"], "just the newest");
        assert_eq!(kept(&all, 1, 3), ["2026-12-28", "2026-11-28", "2026-10-28"]);
        assert_eq!(kept(&all, 999, 0).len(), all.len(), "fewer than allowed: all stay");
        for (newest, months) in [(1, 0), (1, 1), (5, 1), (40, 2), (10, 24)] {
            let n = kept(&all, newest, months).len();
            assert!(n <= Keep { newest, months }.at_most() && n >= newest, "{newest} and {months} gave {n}");
        }
    }

    #[test]
    fn the_newest_backup_always_stays() {
        assert_eq!(kept(&two_years(), 0, 0), ["2026-12-28"]);
    }

    #[test]
    fn tidying_deletes_only_old_backups() {
        let (_d, root, folder) = notes();
        fs::create_dir(&folder).unwrap();
        for m in 0..20 {
            fs::write(folder.join(format!("MyTXT 2026-12-28 10.{m:02}.00.zip")), b"x").unwrap();
        }
        fs::write(folder.join("holiday 2020.zip"), b"mine").unwrap();
        assert_eq!(tidy(&root, &folder, Keep { newest: 14, months: 12 }).unwrap(), 6);
        assert_eq!(list(&root, &folder).unwrap().len(), 14);
        assert!(folder.join("MyTXT 2026-12-28 10.19.00.zip").exists(), "the newest stays");
        assert!(folder.join("holiday 2020.zip").exists());
    }

    #[test]
    fn sizes_are_readable() {
        assert_eq!(size_text(200), "1 KB");
        assert_eq!(size_text(1_250_000), "1.2 MB");
        assert_eq!(size_text(2_000_000_000), "2.0 GB");
    }
}
