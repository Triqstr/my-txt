//! Importing files as pages: plain text files as they are, and Word documents
//! (.docx, which Google Docs can make) with their bookmarks and links turned into My TXT's.
//!
//! Bookmarks in a document have hidden names. In a page a bookmark needs a name you can
//! read, so it is named after the words it stands in front of: a bookmark at the heading
//! "Oven times" becomes `{#Oven times}`, and links to it become `[[#Oven times]]`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::bookmarks;
use crate::docx::{self, Document, Piece, Target};
use crate::storage::{join_id, link_text, page_name_for_file, page_title, Notebook};
use crate::textfile;

/// A file that was imported as a page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Imported {
    /// The new page's id.
    pub id: String,
    /// True if the page is numbered, such as "List (2)", because "List" was taken.
    pub numbered: bool,
    /// How many bookmarks of a Word document were turned into My TXT bookmarks.
    pub bookmarks: usize,
    /// How many links of a Word document were turned into My TXT links.
    pub links: usize,
    /// How many pictures of a Word document were left out.
    pub pictures: usize,
    /// How many links to places in documents could not be turned into My TXT links.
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
    /// imported together.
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
            Names::choose(&documents, used)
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
        out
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

/// True for bookmark names made up by a program, which mean nothing to a reader:
/// `bookmark=id.x7k2`, `kix.3f9`, `_heading=h.gjdgxs`, `_Toc123`, `OLE_LINK1`.
fn is_code_name(raw: &str) -> bool {
    raw.starts_with('_') || raw.contains('=') || ["id.", "kix.", "h.", "OLE_LINK"].iter().any(|p| raw.starts_with(p))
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
    Some(place.filter(|p| p.starts_with("bookmark=") || p.starts_with("heading=")).map(key))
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

/// The names given to the bookmarks of the Word documents that are imported together.
#[derive(Default)]
struct Names {
    /// For each document: a bookmark's raw name -> its name in the page.
    places: Vec<HashMap<String, String>>,
    /// [`key`] -> the name in the page, or `None` if two documents have it, as copies
    /// of a document do.
    anywhere: HashMap<String, Option<String>>,
    /// Document name -> page name, or `None` if there are two with this name.
    pages: HashMap<String, Option<String>>,
}

impl Names {
    fn choose(documents: &[(&Plan, &Document)], used: Vec<String>) -> Self {
        let mut used: HashSet<String> = used.iter().map(|n| n.to_lowercase()).collect();
        let mut wanted_anywhere = HashSet::new();
        for (_, doc) in documents {
            for piece in &doc.pieces {
                match piece {
                    // Bookmarks that were typed into the document as {#Name}.
                    Piece::Text(t) => used.extend(bookmarks::find(t).into_iter().map(|b| b.name.to_lowercase())),
                    Piece::Link(_, Target::Url(url)) => wanted_anywhere.extend(google_place(url).flatten()),
                    _ => {}
                }
            }
        }
        let mut out = Self::default();
        for (plan, doc) in documents {
            let page = page_title(&plan.page.id).to_string();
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
                            .and_modify(|other| {
                                if other.as_deref() != Some(name.as_str()) {
                                    *other = None;
                                }
                            })
                            .or_insert(Some(name.clone()));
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

    /// What a link becomes: the name inside `[[ ]]`. `None` if it can't be a My TXT link.
    fn link(&self, number: usize, text: &str, target: &Target) -> Option<String> {
        match target {
            Target::Place(raw) => self.place(number, raw).map(|n| bookmarks::link_name(n)),
            Target::Url(url) => match google_place(url)? {
                Some(place) => self.anywhere.get(place)?.as_ref().map(|n| bookmarks::link_name(n)),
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
                            // Don't say the same thing twice.
                            if words.to_lowercase() == name.trim_start_matches('#').to_lowercase() {
                                out.truncate(out.len() - words.len());
                            } else if !words.is_empty() {
                                out.push(' ');
                            }
                            out.push_str(&link_text(&name));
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
        assert_eq!(text, "My recipes\nSee the times [[#Oven times]] first.\n{#Oven times}Oven times:\nBack to [[#Oven times]]\n");
        assert_eq!((done.id.as_str(), done.bookmarks, done.links, done.lost_links), ("Doc", 1, 2, 0));
    }

    #[test]
    fn imported_links_open_the_imported_bookmarks() {
        let (dir, nb) = notebook();
        nb.write("Old", "{#Oven times}").unwrap(); // the name is taken, so the new one gets a number
        let body = p(&(mark("id.a1b2c3") + &r("Oven times"))) + &p(&to_mark("id.a1b2c3", "go"));
        let id = nb.import(Some("Home"), &save(&dir, "Bread.docx", &docx(&body, &[], &[]))).unwrap().id;
        assert_eq!(id, "Home/Bread");
        assert_eq!(nb.read(&id).unwrap(), "{#Oven times (2)}Oven times\ngo [[#Oven times (2)]]\n");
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
        assert_eq!(nb.read("A").unwrap(), "times [[#Oven times]], [[Bread book]], heading [[#Rolls]]\n");
        assert_eq!(nb.read("Bread book").unwrap(), "{#Oven times}Oven times\n{#Rolls}Rolls\n");
        assert_eq!((done[0].links, done[0].lost_links, done[1].bookmarks), (3, 0, 2));

        // Alone, the first document can't know where the others are, so the addresses stay.
        let alone = nb.import(Some("Home"), &files[0]).unwrap();
        assert_eq!((alone.links, alone.lost_links), (0, 3));
        assert!(nb.read("Home/A").unwrap().starts_with(&format!("times ({url}#bookmark=id.x7k2), ")));
    }

    #[test]
    fn a_bookmark_that_two_documents_have_is_not_guessed() {
        let (dir, nb) = notebook();
        let copy = docx(&p(&(mark("id.x7k2") + &r("Same"))), &[], &[]);
        let from = docx(&p(&to_url("r1", "go")), &[("r1", "https://docs.google.com/document/d/1/edit#bookmark=id.x7k2")], &[]);
        let files = [save(&dir, "One.docx", &copy), save(&dir, "Two.docx", &copy), save(&dir, "From.docx", &from)];
        let done: Vec<_> = nb.import_all(None, &files).into_iter().map(Result::unwrap).collect();
        assert_eq!((done[2].links, done[2].lost_links), (0, 1));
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
        assert_eq!(text, "to the oven [[#Oven times]] or 220 degrees [[#Oven times]]\n{#Oven times}220 degrees\n");
        assert_eq!((done.bookmarks, done.links, done.lost_links), (1, 2, 0));
    }

    #[test]
    fn a_table_of_contents_becomes_links_without_page_numbers() {
        let line = |t: &str, page: &str| p(&(to_mark("_h1", t) + &r("\t") + &to_mark("_h1", page)));
        let body = line("Soups", "3") + &p(&to_mark("_h1", "Soups\t3")) + &p(&(mark("_h1") + &r("Soups")));
        assert_eq!(page_of(&body, &[]).0, "[[#Soups]]\n[[#Soups]]\n{#Soups}Soups\n");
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
        assert_eq!((text.as_str(), done.bookmarks), ("{#Top}Top\nx [[#Top]] y [[#Top]]\n", 1));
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
