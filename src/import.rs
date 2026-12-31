//! Importing files as pages: plain text files as they are, and Word documents
//! (.docx, which Google Docs can make) with their headings, bookmarks and links turned into those of Ward's TXT.
//!
//! Bookmarks in a document have hidden names. In a page a bookmark needs a name you can
//! read, so it is named after the words it stands in front of: a bookmark at the heading
//! "Oven times" becomes `{#Oven times}`, and links to it become `[[#Oven times]]`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::bookmarks;
use crate::docx::{self, Document, Piece, Target};
use crate::storage::{join_id, link_text, link_text_showing, page_name_for_file, page_title, LoadedPage, Notebook};
use crate::textfile::{self, SaveOutcome};

/// A file that was imported as a page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Imported {
    /// The new page's id.
    pub id: String,
    /// True if the page is numbered, such as "List (2)", because "List" was taken.
    pub numbered: bool,
    /// How many bookmarks of a Word document were turned into Ward's TXT bookmarks.
    pub bookmarks: usize,
    /// How many links of a Word document were turned into Ward's TXT links.
    pub links: usize,
    /// How many pictures of a Word document were left out.
    pub pictures: usize,
    /// How many links to places in documents could not be turned into Ward's TXT links.
    pub lost_links: usize,
}

enum Content {
    Text(Vec<u8>),
    Word(Document),
}

/// A file that has been read and given a page name, but not saved yet.
struct Plan {
    page: Imported,
    /// The name of the document, without `.docx`.
    title: String,
    content: Content,
}

impl Notebook {
    /// Copies one file into the notes folder as a new page. See [`Notebook::import_all`].
    #[cfg(test)]
    pub fn import(&self, parent: Option<&str>, file: &Path) -> io::Result<Imported> {
        self.import_all(parent, &[file.to_path_buf()]).remove(0)
    }

    /// Copies files into the notes folder as new pages under `parent` (or at the top if
    /// `None`), named after the files. The answers are in the same order as the files.
    ///
    /// The files themselves are not changed. The copy of a text file is exact, so its
    /// encoding is kept. An existing page is never replaced: if the name is taken, the
    /// new page gets a number. Links between Word documents work if the documents are
    /// imported together; [`Notebook::link_imported_pages`] makes the ones to and from
    /// documents that were imported at another time.
    pub fn import_all(&self, parent: Option<&str>, files: &[PathBuf]) -> Vec<io::Result<Imported>> {
        // First read everything, so that links from one document to another can be made.
        let mut taken = HashSet::new();
        let plans: Vec<io::Result<Plan>> = files.iter().map(|f| self.plan(parent, f, &mut taken)).collect();
        let documents: Vec<(&Plan, &Document)> = plans
            .iter()
            .flatten()
            .filter_map(|p| match &p.content {
                Content::Word(d) => Some((p, d)),
                Content::Text(_) => None,
            })
            .collect();
        let names = if documents.is_empty() {
            Names::default()
        } else {
            let mut used: Vec<String> =
                self.bookmarks().unwrap_or_default().into_iter().map(|p| p.bookmark.name).collect();
            for plan in plans.iter().flatten() {
                if let Content::Text(bytes) = &plan.content {
                    let text = textfile::decode(bytes).map(|(t, _)| t).unwrap_or_default();
                    used.extend(bookmarks::find(&text).into_iter().map(|b| b.name));
                }
            }
            let mut wanted = HashSet::new();
            for text in self.pages().unwrap_or_default().iter().filter_map(|p| self.read(p).ok()) {
                wanted.extend(addresses(&text).into_iter().filter_map(|a| a.place));
            }
            Names::choose(&documents, used, wanted)
        };
        let mut number = 0;
        let mut out = Vec::new();
        for plan in &plans {
            out.push(match plan {
                Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
                Ok(plan) => {
                    let mut page = plan.page.clone();
                    let saved = match &plan.content {
                        Content::Text(bytes) => self.add_page(&page.id, bytes),
                        Content::Word(doc) => {
                            let text = names.page_text(number, doc, &mut page);
                            number += 1;
                            self.add_page(&page.id, text.as_bytes())
                        }
                    };
                    saved.map(|()| page)
                }
            });
        }
        // The pages are saved. Without this list, only links that are made later get harder.
        if let Err(e) = self.remember_places(&names) {
            eprintln!("Ward's TXT: could not write {PLACES_FILE}: {e}");
        }
        out
    }

    /// Adds the bookmarks that were just imported to the list of places.
    fn remember_places(&self, names: &Names) -> io::Result<()> {
        let mut new: Vec<String> =
            names.anywhere.iter().map(|(key, (name, _))| format!("{key}\t{name}\n")).collect();
        if new.is_empty() {
            return Ok(());
        }
        new.sort();
        let path = self.root().join(PLACES_FILE);
        let old = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        textfile::write_bytes(&path, (old + &new.concat()).as_bytes())
    }

    /// Turns addresses of Google documents that an import left in the pages into links, when
    /// the bookmark they go to is in the notes by now. So documents that link to each other
    /// can be imported one by one, in any order. Gives the pages that changed, and how many
    /// links each got.
    pub fn link_imported_pages(&self) -> io::Result<HashMap<String, usize>> {
        // Name in small letters -> how it is written, or `None` if two places have that name.
        let mut there: HashMap<String, Option<String>> = HashMap::new();
        for place in self.bookmarks()? {
            let name = place.bookmark.name;
            there.entry(name.to_lowercase()).and_modify(|n| *n = None).or_insert(Some(name));
        }
        let find = |name: &str| there.get(&name.to_lowercase()).cloned().flatten();
        let list = fs::read_to_string(self.root().join(PLACES_FILE)).unwrap_or_default();
        let mut known: HashMap<&str, String> = HashMap::new();
        // The newest import comes last in the list, and counts.
        for (key, name) in list.lines().filter_map(|l| l.split_once('\t')) {
            if let Some(name) = find(name) {
                known.insert(key, name);
            }
        }

        let mut done = HashMap::new();
        for page in self.pages()? {
            let Ok(LoadedPage { text, encoding, bytes }) = self.load(&page) else { continue };
            let mut out = String::new();
            let mut at = 0;
            let mut count = 0;
            for a in addresses(&text) {
                let Some(key) = &a.place else { continue };
                // By the list; or a bookmark that has the code as its name, as versions up to
                // 0.5.12 made them; or the one bookmark that is named like the link.
                let words = &text[a.words.clone()];
                let Some(name) = known.get(key.as_str()).cloned().or_else(|| find(key)).or_else(|| find(words)) else {
                    continue;
                };
                out.push_str(&text[at..a.words.start]);
                out.push_str(&link_text_showing(&name, words));
                at = a.whole.end;
                count += 1;
            }
            if count == 0 {
                continue;
            }
            out.push_str(&text[at..]);
            // If another program changes the page just now, it is left alone.
            if let SaveOutcome::Saved { .. } = self.save(&page, &out, encoding, bytes.as_deref())? {
                done.insert(page, count);
            }
        }
        Ok(done)
    }

    fn add_page(&self, id: &str, bytes: &[u8]) -> io::Result<()> {
        self.make_folder_for(id)?;
        textfile::write_bytes(&self.page_path(id), bytes)
    }

    /// Reads a file and picks the name of its page. `taken` holds the names (in lower
    /// case) already picked for the other files.
    fn plan(&self, parent: Option<&str>, file: &Path, taken: &mut HashSet<String>) -> io::Result<Plan> {
        if let Some(id) = textfile::page_id_in(self.root(), file) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("it is already your page \"{}\"", id.replace('/', " › ")),
            ));
        }
        if let Some(p) = parent {
            if !self.page_path(p).is_file() && !self.children_dir(p).is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("the page \"{}\" is no longer there", page_title(p)),
                ));
            }
        }
        if file.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::IsADirectory,
                "it is a folder. Go into it in the file picker and select the files there",
            ));
        }
        let bytes = fs::read(file)?;
        let word = docx::looks_like_document(&bytes);
        let content = if word {
            Content::Word(docx::read(&bytes)?)
        } else {
            textfile::decode(&bytes)?; // refuses files that are not text
            Content::Text(bytes)
        };
        let title = page_name_for_file(file, word)?;
        let mut name = title.clone();
        let mut n = 2;
        while taken.contains(&name.to_lowercase()) || self.find_child(parent, &name)?.is_some() {
            name = format!("{title} ({n})");
            n += 1;
        }
        taken.insert(name.to_lowercase());
        let page = Imported { id: join_id(parent, &name), numbered: n > 2, ..Default::default() };
        Ok(Plan { page, title, content })
    }
}

/// The hidden file in the notes folder that says which Google Docs bookmark became which
/// Ward's TXT bookmark. A line is the code from Google Docs, a tab and the name.
const PLACES_FILE: &str = ".imported-bookmarks";

/// The address of a Google document in the text of a page. Positions count bytes.
struct Address {
    /// The address, with the ( ) around it.
    whole: Range<usize>,
    /// The words in front of it on its line, which an import takes from the link.
    words: Range<usize>,
    /// The [`key`] of the bookmark or heading it goes to, if it goes to one.
    place: Option<String>,
}

/// Every address of a Google document that is written the way an import does: `words (address)`,
/// or only the address.
fn addresses(text: &str) -> Vec<Address> {
    let mut out: Vec<Address> = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("https://docs.google.com/document/").map(|p| from + p) {
        let end = text[start..].find(|c: char| c.is_whitespace() || "()[]<>\"".contains(c)).map_or(text.len(), |p| start + p);
        from = end;
        let in_brackets = text[..start].ends_with('(') && text[end..].starts_with(')');
        let whole = if in_brackets { start - 1..end + 1 } else { start..end };
        let line = text[..whole.start].rfind(['\n', '\t', ']', '}']).map_or(0, |p| p + 1);
        let line = out.last().map_or(line, |a| line.max(a.whole.end));
        let before = &text[line..whole.start];
        let words = before.trim().trim_start_matches(['#', '-', '•', '*', ' ']);
        let words_end = line + before.trim_end().len();
        let words = if in_brackets { words_end.saturating_sub(words.len()).max(line)..words_end } else { whole.start..whole.start };
        out.push(Address { whole, words, place: google_place(&text[start..end]).flatten().map(str::to_string) });
    }
    out
}

/// True for bookmark names made up by a program, which mean nothing to a reader:
/// `bookmark=id.x7k2`, `kix.3f9`, `_heading=h.gjdgxs`, `_Toc123`, `OLE_LINK1`, `3rgka5wkwlx8`.
fn is_code_name(raw: &str) -> bool {
    raw.starts_with('_')
        || raw.contains('=')
        || ["id.", "kix.", "h.", "OLE_LINK"].iter().any(|p| raw.starts_with(p))
        || is_bare_code(raw)
}

/// True for a Google Docs code on its own, such as `3rgka5wkwlx8`, which is what is left when
/// another program has taken the `id.` off: one row of small letters with digits in between.
fn is_bare_code(raw: &str) -> bool {
    let only_small = raw.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let digit_inside = raw
        .trim_matches(|c: char| c.is_ascii_digit())
        .contains(|c: char| c.is_ascii_digit());
    (9..=16).contains(&raw.len()) && only_small && digit_inside
}

/// True for places programs mark by themselves, such as every heading. They are only
/// worth a bookmark if something links to them.
fn is_automatic(raw: &str) -> bool {
    raw.starts_with("OLE_LINK") || raw.starts_with('_') && !raw.starts_with("_bookmark=")
}

/// The part of a Google Docs name that is the same in the document and in web addresses:
/// `bookmark=id.x7k2` and `id.x7k2` -> `x7k2`, `_heading=h.gjdgxs` and `_gjdgxs` -> `gjdgxs`.
fn key(raw: &str) -> &str {
    let name = raw.trim_start_matches('_').rsplit('=').next().unwrap_or(raw);
    ["id.", "kix.", "h."].iter().find_map(|p| name.strip_prefix(p)).unwrap_or(name)
}

/// The place in a Google document that a web address points at:
/// `https://docs.google.com/document/d/1AbC/edit#bookmark=id.x7k2` -> `Some("x7k2")`.
/// The inner `None` is an address of the document as a whole.
fn google_place(url: &str) -> Option<Option<&str>> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    if !rest.starts_with("docs.google.com/document/") {
        return None;
    }
    let place = rest.split_once('#').map(|(_, p)| p);
    // In some addresses the = is written as %3D.
    let place = place.and_then(|p| p.strip_prefix("bookmark").or_else(|| p.strip_prefix("heading")));
    Some(place.and_then(|p| ["=", "%3D", "%3d"].iter().find_map(|sign| p.strip_prefix(sign))).map(key))
}

/// The start of `text` as a bookmark name, cut after a whole word.
fn name_from(text: &str) -> Option<String> {
    const LONGEST: usize = 40;
    let line = text.trim_start().split(['\n', '\t']).next().unwrap_or("");
    let mut name = bookmarks::suggested_name(line);
    if name.chars().count() > LONGEST {
        let cut: String = name.chars().take(LONGEST + 1).collect();
        name = match cut.rsplit_once(' ') {
            Some((words, _)) => words.to_string(),
            None => cut.chars().take(LONGEST).collect(),
        };
    }
    let name = name.trim_end_matches([' ', '.', ',', ':', ';', '-', '–', '—']);
    // Something with only signs in it, such as "***", is no name.
    name.chars().any(char::is_alphanumeric).then(|| bookmarks::valid_name(name).ok()).flatten()
}

/// True for the names Google Docs and browsers give to a second one of the same document:
/// "Copy of Cake" and "Cake (1)".
fn looks_like_a_copy(title: &str) -> bool {
    let number = title.strip_suffix(')').and_then(|t| t.rsplit_once('(')).map(|(_, n)| n);
    title.to_lowercase().starts_with("copy of ")
        || number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// The names given to the bookmarks of the Word documents that are imported together.
#[derive(Default)]
struct Names {
    /// For each document: a bookmark's raw name -> its name in the page.
    places: Vec<HashMap<String, String>>,
    /// [`key`] -> the name in the page, and whether that page looks like a copy. A copy of a
    /// Google document has the same keys as the original; links go to the original.
    anywhere: HashMap<String, (String, bool)>,
    /// Document name -> page name, or `None` if there are two with this name.
    pages: HashMap<String, Option<String>>,
}

impl Names {
    /// `used` holds the bookmark names there are already, and `wanted_anywhere` the [`key`]s that
    /// pages there are already have an address of.
    fn choose(documents: &[(&Plan, &Document)], used: Vec<String>, mut wanted_anywhere: HashSet<String>) -> Self {
        let mut used: HashSet<String> = used.iter().map(|n| n.to_lowercase()).collect();
        for (_, doc) in documents {
            for piece in &doc.pieces {
                match piece {
                    // Bookmarks that were typed into the document as {#Name}.
                    Piece::Text(t) => used.extend(bookmarks::find(t).into_iter().map(|b| b.name.to_lowercase())),
                    Piece::Link(_, Target::Url(url)) => {
                        wanted_anywhere.extend(google_place(url).flatten().map(str::to_string))
                    }
                    _ => {}
                }
            }
        }
        let mut out = Self::default();
        for (plan, doc) in documents {
            let page = page_title(&plan.page.id).to_string();
            let copy = looks_like_a_copy(&plan.title);
            out.pages.entry(plan.title.to_lowercase()).and_modify(|p| *p = None).or_insert(Some(page));

            let mut wanted: HashMap<&str, &str> = HashMap::new(); // key -> words of the first link to it
            for piece in &doc.pieces {
                if let Piece::Link(text, Target::Place(place)) = piece {
                    wanted.entry(key(place)).or_insert(text);
                }
            }
            let mut names = HashMap::new();
            let mut i = 0;
            while i < doc.pieces.len() {
                // Bookmarks at the same place become one.
                let marks: Vec<&str> = doc.pieces[i..]
                    .iter()
                    .map_while(|p| if let Piece::Mark(m) = p { Some(m.as_str()) } else { None })
                    .collect();
                if marks.is_empty() {
                    i += 1;
                    continue;
                }
                let linked = |m: &&str| wanted.contains_key(key(m)) || wanted_anywhere.contains(key(m));
                if marks.iter().any(|m| !is_automatic(m) || linked(m)) {
                    let base = marks
                        .iter()
                        .find(|m| !is_code_name(m))
                        .and_then(|m| name_from(&m.replace('_', " ")))
                        .or_else(|| name_from(&line_after(&doc.pieces, i + marks.len())))
                        .or_else(|| marks.iter().find_map(|m| name_from(wanted.get(key(m))?)))
                        .or_else(|| name_from(&line_before(&doc.pieces, i)))
                        .unwrap_or_else(|| "Bookmark".to_string());
                    let mut name = base.clone();
                    let mut n = 2;
                    while !used.insert(name.to_lowercase()) {
                        name = format!("{base} ({n})");
                        n += 1;
                    }
                    for mark in &marks {
                        names.insert(mark.to_string(), name.clone());
                        out.anywhere
                            .entry(key(mark).to_string())
                            .and_modify(|first| {
                                if first.1 && !copy {
                                    *first = (name.clone(), copy);
                                }
                            })
                            .or_insert((name.clone(), copy));
                    }
                }
                i += marks.len();
            }
            out.places.push(names);
        }
        out
    }

    /// The bookmark called `raw` in document `number`. Google Docs doesn't always write
    /// a name the same way in the bookmark and in the link, so look by key too.
    fn place(&self, number: usize, raw: &str) -> Option<&String> {
        let names = &self.places[number];
        names.get(raw).or_else(|| names.iter().find(|(m, _)| key(m) == key(raw)).map(|(_, name)| name))
    }

    /// What a link becomes: the name inside `[[ ]]`. `None` if it can't be a Ward's TXT link.
    fn link(&self, number: usize, text: &str, target: &Target) -> Option<String> {
        match target {
            Target::Place(raw) => self.place(number, raw).map(|n| bookmarks::link_name(n)),
            Target::Url(url) => match google_place(url)? {
                Some(place) => self.anywhere.get(place).map(|(n, _)| bookmarks::link_name(n)),
                // The address doesn't say which file it is, but Google Docs normally
                // shows the other document's name as the words of the link.
                None => self.pages.get(&text.trim().to_lowercase())?.clone(),
            },
        }
    }

    /// The text of the page made from document `number`. Counts what was turned into what.
    fn page_text(&self, number: usize, doc: &Document, page: &mut Imported) -> String {
        page.pictures = doc.pictures;
        let mut out = String::new();
        let mut last_mark: Option<&String> = None;
        let mut last_link: Option<&Target> = None;
        for piece in &doc.pieces {
            match piece {
                Piece::Text(text) => {
                    // The line of a table of contents ends with a tab and a page number.
                    // The number is gone, so the tab goes too.
                    if last_link.is_some() && text.starts_with('\n') {
                        out.truncate(out.trim_end_matches('\t').len());
                    }
                    out.push_str(text);
                    if text.trim_matches('\t') != "" {
                        last_link = None;
                    }
                    last_mark = None;
                }
                Piece::Heading(level) => {
                    out.push_str(&"#".repeat(usize::from(*level)));
                    out.push(' ');
                    last_mark = None;
                    last_link = None;
                }
                Piece::Mark(raw) => {
                    let name = self.places[number].get(raw);
                    if let Some(name) = name.filter(|n| last_mark != Some(*n)) {
                        out.push_str(&bookmarks::marker_text(name));
                        page.bookmarks += 1;
                        last_mark = Some(name);
                    }
                }
                Piece::Link(text, target) => {
                    last_mark = None;
                    let is_number = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
                    if last_link == Some(target) && is_number(text.trim()) {
                        continue; // the page number of a table of contents
                    }
                    last_link = Some(target);
                    let mut text = text.as_str();
                    if let (Target::Place(_), Some((words, end))) = (target, text.rsplit_once('\t')) {
                        if end.trim().is_empty() || is_number(end.trim()) {
                            text = words;
                        }
                    }
                    let words = text.trim();
                    let end = text.trim_end().len();
                    out.push_str(&text[..text.len() - text.trim_start().len()]);
                    out.push_str(words);
                    match self.link(number, words, target) {
                        Some(name) => {
                            let bookmark = bookmarks::linked_bookmark(&name).filter(|_| !words.contains('\n'));
                            if let Some(bookmark) = bookmark {
                                // The words of the link are what is shown for it.
                                out.truncate(out.len() - words.len());
                                out.push_str(&link_text_showing(bookmark, words));
                            } else {
                                // Don't say the same thing twice.
                                if words.to_lowercase() == name.trim_start_matches('#').to_lowercase() {
                                    out.truncate(out.len() - words.len());
                                } else if !words.is_empty() {
                                    out.push(' ');
                                }
                                out.push_str(&link_text(&name));
                            }
                            page.links += 1;
                        }
                        None => match target {
                            Target::Place(_) => page.lost_links += 1,
                            Target::Url(url) => {
                                if google_place(url).is_some() {
                                    page.lost_links += 1;
                                }
                                if !same_address(words, url) {
                                    let space = if words.is_empty() { "" } else { " " };
                                    out.push_str(&format!("{space}({url})"));
                                }
                            }
                        },
                    }
                    // `end` is 0 for a link with only spaces, which are already in.
                    if !words.is_empty() {
                        out.push_str(&text[end..]);
                    }
                }
            }
        }
        out
    }
}

/// True if the words of a link already show its address.
fn same_address(words: &str, url: &str) -> bool {
    let bare = |s: &str| {
        let s = s.trim().to_lowercase();
        let s = ["https://", "http://", "mailto:"].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(&s).to_string();
        s.trim_start_matches("www.").trim_end_matches('/').to_string()
    };
    bare(words) == bare(url)
}

/// The rest of the line from piece `i` on, or the next line with words on it.
fn line_after(pieces: &[Piece], i: usize) -> String {
    let mut out = String::new();
    for piece in &pieces[i..] {
        if let Piece::Text(t) | Piece::Link(t, _) = piece {
            out.push_str(t);
            if let Some((line, _)) = out.trim_start().split_once('\n') {
                return line.to_string();
            }
        }
    }
    out
}

/// The words on the same line in front of piece `i`.
fn line_before(pieces: &[Piece], i: usize) -> String {
    let mut out = String::new();
    for piece in pieces[..i].iter().rev() {
        if let Piece::Text(t) | Piece::Link(t, _) = piece {
            out.insert_str(0, t);
            if let Some((_, line)) = out.trim_end().rsplit_once('\n') {
                return line.to_string();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx::testing::*;

    fn notebook() -> (tempfile::TempDir, Notebook) {
        let dir = tempfile::tempdir().unwrap();
        let nb = Notebook::open(dir.path().join("MyTXT")).unwrap();
        (dir, nb)
    }

    fn save(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    /// Imports one document with this body and gives the page's text back.
    fn page_of(body: &str, links: &[(&str, &str)]) -> (String, Imported) {
        let (dir, nb) = notebook();
        let done = nb.import(None, &save(&dir, "Doc.docx", &docx(body, links, &[]))).unwrap();
        (nb.read(&done.id).unwrap(), done)
    }

    #[test]
    fn a_google_document_keeps_its_bookmarks_and_links() {
        let body = [
            p(&(mark("_heading=h.gjdgxs") + &r("My recipes"))),
            p(&(r("See ") + &to_mark("bookmark=id.x7k2", "the times") + &r(" first."))),
            p(&(mark("bookmark=id.x7k2") + &r("Oven times:"))),
            p(&(r("Back to ") + &to_mark("bookmark=id.x7k2", "Oven times"))),
        ].concat();
        let (text, done) = page_of(&body, &[]);
        assert_eq!(text, "My recipes\nSee [[#Oven times|the times]] first.\n{#Oven times}Oven times:\nBack to [[#Oven times]]\n");
        assert_eq!((done.id.as_str(), done.bookmarks, done.links, done.lost_links), ("Doc", 1, 2, 0));
    }

    #[test]
    fn a_bare_google_code_is_not_used_as_a_name() {
        let body = p(&(mark("3rgka5wkwlx8") + &r("Chocolate Cake"))) + &p(&to_mark("3rgka5wkwlx8", "the cake"));
        assert_eq!(page_of(&body, &[]).0, "{#Chocolate Cake}Chocolate Cake\n[[#Chocolate Cake|the cake]]\n");
        for code in ["3rgka5wkwlx8", "x7k2m9q4z1ab", "k1x2y3z4w5"] {
            assert!(is_code_name(code), "{code}");
        }
        for name in ["chapter2024", "2024recipes", "Oven_times", "chocolatecake", "step2b", "Part1ofthebook"] {
            assert!(!is_code_name(name), "{name}");
        }
    }

    #[test]
    fn documents_with_bare_google_codes_still_link_to_each_other() {
        let (dir, nb) = notebook();
        let url = "https://docs.google.com/document/d/1AbC/edit#bookmark=id.3rgka5wkwlx8";
        let a = save(&dir, "A.docx", &docx(&p(&to_url("r1", "cake")), &[("r1", url)], &[]));
        let b = save(&dir, "B.docx", &docx(&p(&(mark("3rgka5wkwlx8") + &r("Chocolate Cake"))), &[], &[]));
        nb.import_all(None, &[a, b]);
        assert_eq!(nb.read("A").unwrap(), "[[#Chocolate Cake|cake]]\n");
    }

    const CONTENTS: [(&str, &str); 2] = [
        ("r1", "https://docs.google.com/document/d/1LKl/edit?tab=t.0#bookmark=id.3rgka5wkwlx8"),
        ("r2", "https://docs.google.com/document/d/1KYq/edit?tab=t.0#bookmark=id.porx7v8tlj3c"),
    ];

    /// A table of contents and the two recipes it links to, as John's Google Docs have them.
    fn cookbook(dir: &tempfile::TempDir) -> [PathBuf; 3] {
        let contents = p(&to_url("r1", "Chocolate Cake")) + &p(&(to_url("r2", "No Churn") + &r(" is easy")));
        let recipe = |code: &str, name: &str| docx(&p(&(mark(code) + &r(name))), &[], &[]);
        [
            save(dir, "Contents.docx", &docx(&contents, &CONTENTS, &[])),
            save(dir, "Cake.docx", &recipe("3rgka5wkwlx8", "Chocolate Cake")),
            save(dir, "Ice.docx", &recipe("bookmark=id.porx7v8tlj3c", "Ice Cream No Churn")),
        ]
    }
    const LINKED: &str = "[[#Chocolate Cake]]\n[[#Ice Cream No Churn|No Churn]] is easy\n";

    #[test]
    fn a_table_of_contents_works_in_any_order_of_importing() {
        for order in [[0, 1, 2], [1, 2, 0], [1, 0, 2]] {
            let (dir, nb) = notebook();
            let files = cookbook(&dir);
            for i in order {
                nb.import(None, &files[i]).unwrap();
                nb.link_imported_pages().unwrap();
            }
            assert_eq!(nb.read("Contents").unwrap(), LINKED, "{order:?}");
        }
        let (dir, nb) = notebook();
        nb.import_all(None, &cookbook(&dir));
        assert_eq!(nb.read("Contents").unwrap(), LINKED, "together");
        assert!(nb.link_imported_pages().unwrap().is_empty(), "nothing left to do");
    }

    #[test]
    fn a_folder_or_a_bad_file_in_the_middle_does_not_stop_the_others() {
        let (dir, nb) = notebook();
        let [contents, cake, ice] = cookbook(&dir);
        let folder = dir.path().join("Recipes");
        fs::create_dir(&folder).unwrap();
        let bad = save(&dir, "Bad.docx", b"PK\x03\x04 not really");
        let done = nb.import_all(None, &[folder, contents, bad, cake, ice]);
        assert!(done[0].as_ref().unwrap_err().to_string().contains("it is a folder"));
        assert_eq!(done.iter().map(Result::is_ok).collect::<Vec<_>>(), [false, true, false, true, true]);
        assert_eq!(nb.read("Contents").unwrap(), LINKED);
    }

    #[test]
    fn links_go_to_the_original_when_a_copy_of_it_is_imported_too() {
        for copy in ["Copy of Cake.docx", "Cake (1).docx"] {
            let (dir, nb) = notebook();
            let [contents, cake, ice] = cookbook(&dir);
            let twin = dir.path().join(copy);
            fs::copy(&cake, &twin).unwrap();
            nb.import_all(None, &[twin.clone(), contents.clone(), cake, ice.clone()]);
            let text = nb.read("Contents").unwrap();
            let name = text.split("[[#").nth(1).unwrap().split(['|', ']']).next().unwrap();
            assert!(nb.read("Cake").unwrap().contains(&format!("{{#{name}}}")), "{copy}: {text}");

            let (_d, nb) = notebook();
            nb.import_all(None, &[twin, contents, ice]);
            assert_eq!(nb.read("Contents").unwrap(), LINKED, "only the copy is there");
        }
    }

    #[test]
    fn pages_imported_by_older_versions_are_linked_too() {
        let (_d, nb) = notebook();
        let line = |words: &str, i: usize| format!("- {words} ({})\n", CONTENTS[i].1);
        // 0.5.12 named bookmarks by their code; 0.5.13 by the words, without a list of codes.
        nb.write("Cake", "# {#3rgka5wkwlx8}Chocolate Cake").unwrap();
        nb.write("Ice", "# {#Ice Cream No Churn}Ice Cream No Churn").unwrap();
        nb.write("Contents", &(line("Chocolate Cake", 0) + &line("Ice Cream No Churn", 1))).unwrap();
        assert_eq!(nb.link_imported_pages().unwrap(), HashMap::from([("Contents".to_string(), 2)]));
        assert_eq!(nb.read("Contents").unwrap(), "- [[#3rgka5wkwlx8|Chocolate Cake]]\n- [[#Ice Cream No Churn]]\n");
    }

    #[test]
    fn only_the_words_of_an_address_become_the_link() {
        let (_d, nb) = notebook();
        let url = CONTENTS[0].1;
        nb.write("Cake", "{#3rgka5wkwlx8}Cake").unwrap();
        nb.write("Contents", &format!("[[#A]] Old ({url})\n# {{#Top}}Best ({url}) x ({url})\n{url}")).unwrap();
        nb.link_imported_pages().unwrap();
        let link = |words: &str| format!("[[#3rgka5wkwlx8{words}]]");
        let want = format!("[[#A]] {}\n# {{#Top}}{} {}\n{}", link("|Old"), link("|Best"), link("|x"), link(""));
        assert_eq!(nb.read("Contents").unwrap(), want);
    }

    #[test]
    fn addresses_that_lead_nowhere_in_the_notes_stay_as_they_are() {
        let (_d, nb) = notebook();
        let text = format!(
            "Other cake ({})\nTwin ({})\nCake (https://docs.google.com/document/d/1LKl/edit)\nCake (https://example.com/#bookmark=id.x)\n",
            CONTENTS[0].1, CONTENTS[1].1
        );
        nb.write("Contents", &text).unwrap();
        nb.write("A", "{#Cake} {#Twin}").unwrap();
        nb.write("B", "{#Twin}").unwrap();
        assert!(nb.link_imported_pages().unwrap().is_empty());
        assert_eq!(nb.read("Contents").unwrap(), text);
    }

    #[test]
    fn after_importing_again_and_deleting_the_old_page_links_go_to_the_new_one() {
        let (dir, nb) = notebook();
        let files = cookbook(&dir);
        nb.import(None, &files[1]).unwrap();
        nb.import(None, &files[1]).unwrap();
        nb.import(None, &files[0]).unwrap();
        nb.link_imported_pages().unwrap();
        assert!(nb.read("Contents").unwrap().starts_with("[[#Chocolate Cake (2)|Chocolate Cake]]\n"));

        let (dir, nb) = notebook();
        let files = cookbook(&dir);
        nb.import(None, &files[1]).unwrap();
        nb.import(None, &files[1]).unwrap();
        nb.delete("Cake (2)").unwrap();
        nb.import(None, &files[0]).unwrap();
        nb.link_imported_pages().unwrap();
        assert!(nb.read("Contents").unwrap().starts_with("[[#Chocolate Cake]]\n"));
    }

    #[test]
    fn a_heading_gets_its_bookmark_when_an_older_page_links_to_it() {
        let (dir, nb) = notebook();
        nb.write("Contents", "Rolls (https://docs.google.com/document/d/1/edit#heading%3Dh.q9w8)").unwrap();
        nb.import(None, &save(&dir, "Bread.docx", &docx(&p(&(mark("_heading=h.q9w8") + &r("Bread rolls"))), &[], &[]))).unwrap();
        nb.link_imported_pages().unwrap();
        assert_eq!(nb.read("Contents").unwrap(), "[[#Bread rolls|Rolls]]");
    }

    #[test]
    fn imported_links_open_the_imported_bookmarks() {
        let (dir, nb) = notebook();
        nb.write("Old", "{#Oven times}").unwrap(); // the name is taken, so the new one gets a number
        let body = p(&(mark("id.a1b2c3") + &r("Oven times"))) + &p(&to_mark("id.a1b2c3", "go"));
        let id = nb.import(Some("Home"), &save(&dir, "Bread.docx", &docx(&body, &[], &[]))).unwrap().id;
        assert_eq!(id, "Home/Bread");
        assert_eq!(nb.read(&id).unwrap(), "{#Oven times (2)}Oven times\n[[#Oven times (2)|go]]\n");
        let link = &crate::storage::find_links(&nb.read(&id).unwrap())[0].name.clone();
        let place = nb.find_bookmark(&id, bookmarks::linked_bookmark(link).unwrap()).unwrap().unwrap();
        assert_eq!((place.page.as_str(), place.bookmark.start), ("Home/Bread", 0));
    }

    #[test]
    fn links_between_documents_work_when_imported_together() {
        let (dir, nb) = notebook();
        let url = "https://docs.google.com/document/d/1AbC/edit";
        let a = docx(
            &p(&(to_url("r1", "times") + &r(", ") + &to_url("r2", "bread BOOK") + &r(", ") + &to_url("r3", "heading"))),
            &[("r1", &format!("{url}#bookmark=id.x7k2")), ("r2", url), ("r3", &format!("{url}?tab=t.0#heading=h.q9w8"))],
            &[],
        );
        let b = docx(&(p(&(mark("bookmark=id.x7k2") + &r("Oven times"))) + &p(&(mark("_q9w8") + &r("Rolls")))), &[], &[]);
        let files = [save(&dir, "A.docx", &a), save(&dir, "Bread book.docx", &b)];
        let done: Vec<_> = nb.import_all(None, &files).into_iter().map(Result::unwrap).collect();
        assert_eq!(nb.read("A").unwrap(), "[[#Oven times|times]], [[Bread book]], [[#Rolls|heading]]\n");
        assert_eq!(nb.read("Bread book").unwrap(), "{#Oven times}Oven times\n{#Rolls}Rolls\n");
        assert_eq!((done[0].links, done[0].lost_links, done[1].bookmarks), (3, 0, 2));

        // Alone, the first document can't know where the others are, so the addresses stay.
        let alone = nb.import(Some("Home"), &files[0]).unwrap();
        assert_eq!((alone.links, alone.lost_links), (0, 3));
        assert!(nb.read("Home/A").unwrap().starts_with(&format!("times ({url}#bookmark=id.x7k2), ")));
    }

    #[test]
    fn a_link_to_a_bookmark_that_two_documents_have_goes_to_the_first() {
        let (dir, nb) = notebook();
        let copy = docx(&p(&(mark("id.x7k2") + &r("Same"))), &[], &[]);
        let from = docx(&p(&to_url("r1", "go")), &[("r1", "https://docs.google.com/document/d/1/edit#bookmark=id.x7k2")], &[]);
        let files = [save(&dir, "One.docx", &copy), save(&dir, "Two.docx", &copy), save(&dir, "From.docx", &from)];
        let done: Vec<_> = nb.import_all(None, &files).into_iter().map(Result::unwrap).collect();
        assert_eq!((done[2].links, done[2].lost_links), (1, 0));
        assert_eq!(nb.read("From").unwrap(), "[[#Same|go]]\n");
        assert_eq!(nb.read("Two").unwrap(), "{#Same (2)}Same\n");
    }

    #[test]
    fn word_bookmarks_keep_the_names_people_gave_them() {
        let body = p(&(mark("_GoBack") + &r("a"))) + &p(&(mark("Shopping_list") + &r("Things to buy")))
            + &p(&(mark("OLE_LINK1") + &r("b")));
        assert_eq!(page_of(&body, &[]).0, "a\n{#Shopping list}Things to buy\nb\n");
    }

    /// What LibreOffice and ONLYOFFICE write for a bookmark called "Oven times" around some
    /// words, a link to it, and a cross-reference to it.
    #[test]
    fn libreoffice_and_onlyoffice_bookmarks_and_links_work() {
        let start = r#"<w:bookmarkStart w:id="1" w:name="Oven_times"/>"#;
        let reference = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> REF Oven_times \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>220 degrees</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
        let body = p(&(to_mark("Oven_times", "to the oven") + &r(" or ") + reference))
            + &p(&(start.to_string() + &r("220 degrees") + r#"<w:bookmarkEnd w:id="1"/>"#));
        let (text, done) = page_of(&body, &[]);
        assert_eq!(text, "[[#Oven times|to the oven]] or [[#Oven times|220 degrees]]\n{#Oven times}220 degrees\n");
        assert_eq!((done.bookmarks, done.links, done.lost_links), (1, 2, 0));
    }

    #[test]
    fn a_table_of_contents_becomes_links_without_page_numbers() {
        let line = |t: &str, page: &str| p(&(to_mark("_h1", t) + &r("\t") + &to_mark("_h1", page)));
        let body = line("Soups", "3") + &p(&to_mark("_h1", "Soups\t3")) + &p(&(mark("_h1") + &r("Soups")));
        assert_eq!(page_of(&body, &[]).0, "[[#Soups]]\n[[#Soups]]\n{#Soups}Soups\n");
    }

    #[test]
    fn headings_become_titles_that_links_still_find() {
        let h = |n: u8, inner: &str| p(&(format!(r#"<w:pPr><w:pStyle w:val="Heading{n}"/></w:pPr>"#) + inner));
        let body = [
            p(&to_mark("_h1", "Soups")),
            h(1, &(mark("_h1") + &r("Soups"))),
            p(&(mark("id.a") + &r(""))), // names itself after the heading below it, without its #
            h(2, &r("Tomato")),
            p(&to_mark("id.a", "back")),
            h(4, &(r("More ") + &to_mark("_h1", "soup"))),
        ].concat();
        let (text, done) = page_of(&body, &[]);
        assert_eq!(text, "[[#Soups]]\n# {#Soups}Soups\n{#Tomato}\n## Tomato\n[[#Tomato|back]]\n### More [[#Soups|soup]]\n");
        assert_eq!((done.bookmarks, done.links), (2, 3));
        let found: Vec<u8> = crate::format::find_headings(&text).iter().map(|h| h.level).collect();
        assert_eq!(found, [1, 2, 3]);
    }

    #[test]
    fn web_links_keep_their_address() {
        let body = p(&(to_url("r1", "my shop ") + &r("or ") + &to_url("r1", "www.a.org") + &r(" ") + &to_url("r2", "me@a.org")))
            + &p(&to_mark("nowhere", "gone"));
        let (text, done) = page_of(&body, &[("r1", "https://www.a.org/"), ("r2", "mailto:me@a.org")]);
        assert_eq!(text, "my shop (https://www.a.org/) or www.a.org me@a.org\ngone\n");
        assert_eq!((done.links, done.lost_links), (0, 1));
    }

    #[test]
    fn bookmarks_get_short_names_from_the_words_beside_them() {
        let name = |t: &str| name_from(t);
        assert_eq!(name("  Oven [very] hot:\nnext").as_deref(), Some("Oven very hot"));
        assert_eq!(name("The quick brown fox jumps over the lazy dog again").as_deref(), Some("The quick brown fox jumps over the lazy"));
        assert_eq!(name("*** "), None);
        assert_eq!(name(&"é".repeat(300)).unwrap().chars().count(), 40);
        // On an empty line: the next words. At the end of the text: the link to it, or the words before.
        assert_eq!(page_of(&(p(&mark("id.a")) + &p(&r("Next"))), &[]).0, "{#Next}\nNext\n");
        assert_eq!(page_of(&(p(&to_mark("id.a", "The end")) + &p(&mark("id.a"))), &[]).0, "[[#The end]]\n{#The end}\n");
        assert_eq!(page_of(&p(&(r("Last words") + &mark("id.a"))), &[]).0, "Last words{#Last words}\n");
        assert_eq!(page_of(&p(&mark("id.a")), &[]).0, "{#Bookmark}\n");
    }

    #[test]
    fn bookmarks_typed_into_a_document_stay_as_they_are() {
        let body = p(&r("{#Budget} and [[#Budget]]")) + &p(&(mark("id.a") + &r("Budget")));
        assert_eq!(page_of(&body, &[]).0, "{#Budget} and [[#Budget]]\n{#Budget (2)}Budget\n");
    }

    #[test]
    fn two_bookmarks_at_one_place_become_one() {
        let body = p(&(mark("_h1") + &mark("id.a") + &r("Top"))) + &p(&(to_mark("_h1", "x") + &r(" ") + &to_mark("id.a", "y")));
        let (text, done) = page_of(&body, &[]);
        assert_eq!((text.as_str(), done.bookmarks), ("{#Top}Top\n[[#Top|x]] [[#Top|y]]\n", 1));
    }

    #[test]
    fn files_imported_together_never_replace_each_other() {
        let (dir, nb) = notebook();
        let files = [
            save(&dir, "List.txt", b"caf\xe9"),
            save(&dir, "list.docx", &docx(&p(&r("two")), &[], &[])),
            save(&dir, "photo.txt", b"\x89PNG\0"),
            save(&dir, "old.doc", b"\xD0\xCF\x11\xE0\0\0"),
        ];
        let before = fs::read(&files[1]).unwrap();
        let done = nb.import_all(None, &files);
        assert_eq!(done[0].as_ref().unwrap().id, "List");
        assert_eq!(done[1].as_ref().unwrap().id, "list (2)");
        assert!(done[1].as_ref().unwrap().numbered);
        assert!(done[2].is_err() && done[3].is_err());
        assert_eq!(fs::read(nb.page_path("List")).unwrap(), b"caf\xe9");
        assert_eq!(nb.read("list (2)").unwrap(), "two\n");
        assert_eq!(nb.pages().unwrap(), ["Home", "List", "list (2)"]);
        assert_eq!(fs::read(&files[1]).unwrap(), before);
    }
}
