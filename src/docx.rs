//! Reading Word documents (.docx), such as the ones Google Docs makes.
//!
//! A .docx file is a .zip holding XML files. This takes out the text, the headings, the
//! bookmarks and the links, and leaves the looks behind (fonts, colours, pictures).
//! Turning the result into a page is done in import.rs.

use std::collections::HashMap;
use std::io::{self, Cursor, Read};

use roxmltree::{Document as Xml, Node, ParsingOptions};

/// The most one XML file inside a .docx may unpack to, so a broken or nasty file can't fill the memory.
const MAX_XML: u64 = 200 * 1024 * 1024;
/// How deep things may be nested inside each other in a document.
const MAX_DEPTH: usize = 400;

/// Where a link in a document goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A bookmark in the same document, by its raw name.
    Place(String),
    /// A web address (or another file).
    Url(String),
}

/// A bit of a document. Lines end with `\n` inside the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Link(String, Target),
    /// A bookmark, by its raw name, such as `bookmark=id.x7k2` or `Oven_times`.
    Mark(String),
    /// The start of a line that is a heading: 1 for a title, 2 for a heading, 3 for a small heading.
    Heading(u8),
}

/// What was read from a .docx file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub pieces: Vec<Piece>,
    /// How many pictures were left out.
    pub pictures: usize,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

/// True if a file has to be read as a document instead of as plain text.
/// These two starts are used by .zip files (.docx is one) and by old Word files.
pub fn looks_like_document(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"\xD0\xCF\x11\xE0")
}

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;
/// Link number -> (web address or file, kind).
type Rels = HashMap<String, (String, String)>;

/// Reads a .docx file.
pub fn read(bytes: &[u8]) -> io::Result<Document> {
    if bytes.starts_with(b"\xD0\xCF\x11\xE0") {
        return Err(bad(
            "it is an old Word file (.doc) or has a password. Save it as .docx without a password, then import that",
        ));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad("the file is damaged"))?;
    let main = rels(&mut zip, "")?
        .into_values()
        .find(|(_, kind)| kind.ends_with("/officeDocument"))
        .map(|(target, _)| target.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "word/document.xml".to_string());
    let body = match part(&mut zip, &main)? {
        Some(text) if main.ends_with(".xml") && main.starts_with("word/") => text,
        _ if part(&mut zip, "content.xml")?.is_some() => {
            return Err(bad("it is a LibreOffice file. Open it in LibreOffice, save it as .docx, then import that"));
        }
        _ => return Err(bad(
            "it is not a Word document. If it is a .zip file, extract it first, then import the files in it",
        )),
    };
    let numbering = part(&mut zip, "word/numbering.xml")?.unwrap_or_default();
    let styles = part(&mut zip, "word/styles.xml")?.unwrap_or_default();
    let mut reader = Reader {
        lists: Lists::read(&numbering, &styles),
        rels: rels(&mut zip, &main)?,
        ..Default::default()
    };
    let xml = parse(&body)?;
    reader.children(xml.root_element(), 0);
    reader.fields.clear();

    // Footnotes and endnotes go at the end, under the numbers they have in the text.
    let wanted = std::mem::take(&mut reader.notes);
    if !wanted.is_empty() {
        reader.text("\n");
        for (kind, file) in [("footnote", "word/footnotes.xml"), ("endnote", "word/endnotes.xml")] {
            if !wanted.iter().any(|(k, _)| *k == kind) {
                continue;
            }
            let Some(text) = part(&mut zip, file)? else { continue };
            reader.rels = rels(&mut zip, file)?;
            let xml = parse(&text)?;
            for (n, (_, id)) in wanted.iter().enumerate().filter(|(_, (k, _))| *k == kind) {
                let note = xml.root_element().children().find(|c| is(*c, kind) && attr(*c, "id") == Some(id));
                if let Some(note) = note {
                    reader.text(&format!("[{}] ", n + 1));
                    reader.children(note, 0);
                    reader.fields.clear();
                }
            }
        }
    }
    let mut pieces = reader.pieces;
    pieces.extend(reader.waiting.into_iter().map(Piece::Mark));
    // A page ends with one line break, not with a row of empty lines.
    while let Some(Piece::Text(last)) = pieces.last_mut() {
        last.truncate(last.trim_end_matches('\n').len());
        if !last.is_empty() {
            break;
        }
        pieces.pop();
    }
    if !pieces.is_empty() {
        pieces.push(Piece::Text("\n".into()));
    }
    Ok(Document { pieces, pictures: reader.pictures })
}

/// One of the files inside the .docx, or `None` if it isn't there.
fn part(zip: &mut Zip, name: &str) -> io::Result<Option<String>> {
    let file = match zip.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(_) => return Err(bad("the file is damaged, or it has a password")),
    };
    let mut out = Vec::new();
    file.take(MAX_XML + 1).read_to_end(&mut out).map_err(|_| bad("the file is damaged"))?;
    if out.len() as u64 > MAX_XML {
        return Err(bad("the document is too big"));
    }
    let text = String::from_utf8(out).map_err(|_| bad("the document is not in a form Ward's TXT can read"))?;
    Ok(Some(text.trim_start_matches('\u{feff}').to_string()))
}

fn parse(text: &str) -> io::Result<Xml<'_>> {
    let options = ParsingOptions { allow_dtd: false, ..Default::default() };
    Xml::parse_with_options(text, options).map_err(|_| bad("the document is damaged"))
}

/// The list of links that belongs to a file inside the .docx (`""`: to the .docx itself).
fn rels(zip: &mut Zip, of: &str) -> io::Result<Rels> {
    let (dir, file) = of.rsplit_once('/').map_or(("", of), |(d, f)| (d, f));
    let slash = if dir.is_empty() { "" } else { "/" };
    let Some(text) = part(zip, &format!("{dir}{slash}_rels/{file}.rels"))? else { return Ok(Rels::new()) };
    let xml = parse(&text)?;
    let get = |n: Node, name: &str| n.attribute(name).unwrap_or_default().to_string();
    Ok(xml
        .root_element()
        .children()
        .filter(Node::is_element)
        .map(|n| (get(n, "Id"), (get(n, "Target"), get(n, "Type"))))
        .collect())
}

/// True for an element of the Word language itself, such as `<w:p>`.
fn is_word(n: Node) -> bool {
    n.is_element()
        && n.tag_name().namespace().is_some_and(|ns| ns.contains("/wordprocessingml/") && ns.ends_with("/main"))
}

fn is(n: Node, name: &str) -> bool {
    is_word(n) && n.tag_name().name() == name
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(*c, name))
}

/// The value of `w:name="..."` (or `r:name`), whatever is in front of the colon.
fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

/// `<w:name w:val="...">` inside `n`.
fn val<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(|c| attr(c, "val"))
}

/// A field, such as a link or a page number made by Word.
#[derive(Default)]
struct Field {
    code: String,
    /// True once the code is over and the text it shows has started.
    showing: bool,
}

impl Field {
    /// The words of the code; text in quotes is one word.
    fn words(&self) -> Vec<String> {
        let mut words = Vec::new();
        for (i, chunk) in self.code.split('"').enumerate() {
            if i % 2 == 1 {
                words.push(chunk.to_string());
            } else {
                words.extend(chunk.split_whitespace().map(str::to_string));
            }
        }
        words
    }

    fn is(&self, kind: &str) -> bool {
        self.code.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case(kind))
    }

    /// Where a HYPERLINK field goes: `HYPERLINK "address"` or `HYPERLINK \l "bookmark"`.
    /// A cross-reference you can click, `REF bookmark \h`, is a link as well.
    fn target(&self) -> Option<Target> {
        if self.is("REF") {
            let words = self.words();
            let place = words.get(1).filter(|w| !w.starts_with('\\'))?;
            return words.iter().any(|w| w == "\\h").then(|| Target::Place(place.clone()));
        }
        if !self.is("HYPERLINK") {
            return None;
        }
        let (mut url, mut place) = (None, None);
        let mut words = self.words().into_iter().skip(1);
        while let Some(word) = words.next() {
            match word.as_str() {
                "\\l" => place = words.next(),
                "\\o" | "\\t" => drop(words.next()), // the tip and the window, not the address
                w if w.starts_with('\\') => {}
                _ => url = url.or(Some(word)),
            }
        }
        join_target(url, place)
    }
}

fn join_target(url: Option<String>, place: Option<String>) -> Option<Target> {
    match (url.filter(|u| !u.is_empty()), place.filter(|p| !p.is_empty())) {
        (Some(url), Some(place)) => Some(Target::Url(format!("{url}#{place}"))),
        (Some(url), None) => match url.strip_prefix('#') {
            Some(place) => Some(Target::Place(place.to_string())),
            None => Some(Target::Url(url)),
        },
        (None, place) => place.map(Target::Place),
    }
}

#[derive(Default)]
struct Reader {
    pieces: Vec<Piece>,
    /// Bookmarks that stand between paragraphs; they go into the next one.
    waiting: Vec<String>,
    rels: Rels,
    lists: Lists,
    fields: Vec<Field>,
    /// Where the `<w:hyperlink>` being read goes.
    link: Option<Target>,
    /// True inside a table row with several cells, which becomes one line.
    in_row: bool,
    in_paragraph: bool,
    /// Text boxes in the paragraph being read; they go after it.
    boxes: Vec<Piece>,
    /// Footnotes (kind and number) met so far.
    notes: Vec<(&'static str, String)>,
    pictures: usize,
}

impl Reader {
    fn children(&mut self, n: Node, depth: usize) {
        if depth < MAX_DEPTH {
            for c in n.children() {
                self.node(c, depth + 1);
            }
        }
    }

    fn node(&mut self, n: Node, depth: usize) {
        if !n.is_element() {
            return;
        }
        if !is_word(n) {
            match n.tag_name().name() {
                // The same thing written twice, for new and for old versions of Word.
                "AlternateContent" => {
                    let pick = |name| n.children().find(|c| c.tag_name().name() == name);
                    if let Some(c) = pick("Choice").or_else(|| pick("Fallback")) {
                        self.children(c, depth);
                    }
                }
                "blip" | "imagedata" => self.pictures += 1,
                // A line across the page.
                "rect" if attr(n, "hr").is_some() => self.text("----------"),
                // The letters of a formula.
                "t" if n.tag_name().namespace().is_some_and(|ns| ns.ends_with("/math")) => {
                    self.text(n.text().unwrap_or_default());
                }
                _ => self.children(n, depth),
            }
            return;
        }
        match n.tag_name().name() {
            "p" => self.paragraph(n, depth),
            "tr" => self.row(n, depth),
            "t" => {
                let text = n.text().unwrap_or_default();
                let keep = n.attributes().any(|a| a.name() == "space" && a.value() == "preserve");
                let clean = text.replace(['\r', '\n'], " ");
                self.text(if keep { &clean } else { clean.trim_matches([' ', '\t']) });
            }
            "tab" | "ptab" => self.text("\t"),
            "br" | "cr" => self.line_break(),
            "noBreakHyphen" => self.text("-"),
            "bookmarkStart" => {
                if let Some(name) = attr(n, "name").filter(|s| !s.is_empty()) {
                    if self.in_paragraph {
                        self.pieces.push(Piece::Mark(name.to_string()));
                    } else {
                        self.waiting.push(name.to_string());
                    }
                }
            }
            "hyperlink" => {
                let url = attr(n, "id").and_then(|id| self.rels.get(id)).map(|(target, _)| target.clone());
                let target = join_target(url, attr(n, "anchor").map(str::to_string));
                let before = std::mem::replace(&mut self.link, target);
                self.children(n, depth);
                self.link = before;
            }
            "fldSimple" => {
                let code = attr(n, "instr").unwrap_or_default().to_string();
                self.fields.push(Field { code, showing: true });
                self.children(n, depth);
                self.fields.pop();
            }
            "fldChar" => match attr(n, "fldCharType") {
                Some("begin") => self.fields.push(Field::default()),
                Some("separate") => {
                    if let Some(f) = self.fields.last_mut() {
                        f.showing = true;
                    }
                }
                Some("end") => drop(self.fields.pop()),
                _ => {}
            },
            "instrText" => {
                if let Some(f) = self.fields.last_mut() {
                    f.code.push_str(n.text().unwrap_or_default());
                }
            }
            "footnoteReference" | "endnoteReference" => {
                let kind = if is(n, "footnoteReference") { "footnote" } else { "endnote" };
                if let Some(id) = attr(n, "id") {
                    self.notes.push((kind, id.to_string()));
                    self.text(&format!("[{}]", self.notes.len()));
                }
            }
            "txbxContent" => {
                let outer = std::mem::take(&mut self.pieces);
                let was = std::mem::replace(&mut self.in_paragraph, false);
                let boxes = std::mem::take(&mut self.boxes);
                self.children(n, depth);
                self.in_paragraph = was;
                self.boxes = boxes;
                let inner = std::mem::replace(&mut self.pieces, outer);
                self.boxes.extend(inner);
            }
            // Text that was deleted or moved away while changes were being tracked,
            // and settings, which hold no text.
            "del" | "moveFrom" | "pPr" | "rPr" | "tblPr" | "tblGrid" | "trPr" | "tcPr" | "sectPr" | "sdtPr" => {}
            _ => self.children(n, depth),
        }
    }

    fn paragraph(&mut self, n: Node, depth: usize) {
        // A table row becomes one line, so a heading in a cell can't have a line of its own.
        match self.lists.heading(n).filter(|_| !self.in_row && self.at_line_start()) {
            Some(level) => {
                let before = std::mem::take(&mut self.pieces);
                self.paragraph_text(n, depth);
                let line = std::mem::replace(&mut self.pieces, before);
                self.pieces.extend(heading_line(line, level));
            }
            None => self.paragraph_text(n, depth),
        }
        self.end_line();
        let boxes = std::mem::take(&mut self.boxes);
        self.pieces.extend(boxes);
    }

    fn at_line_start(&self) -> bool {
        match self.pieces.iter().rev().find(|p| !matches!(p, Piece::Mark(_))) {
            Some(Piece::Text(t)) => t.ends_with('\n'),
            other => other.is_none(),
        }
    }

    fn paragraph_text(&mut self, n: Node, depth: usize) {
        let outer = std::mem::replace(&mut self.in_paragraph, true);
        if let Some(prefix) = self.lists.prefix(n) {
            // A list mark is never part of a link that runs on from the line above.
            self.push_text(&prefix, None);
        }
        for name in std::mem::take(&mut self.waiting) {
            self.pieces.push(Piece::Mark(name));
        }
        self.children(n, depth);
        self.in_paragraph = outer;
    }

    /// A table row becomes one line, with a tab between its cells.
    /// A row with a single cell is just a frame around ordinary text.
    fn row(&mut self, n: Node, depth: usize) {
        let cells = n.descendants().filter(|c| is(*c, "tc"));
        let own = cells.filter(|c| c.ancestors().skip(1).find(|a| is(*a, "tr")) == Some(n));
        let own: Vec<Node> = own.collect();
        if own.len() < 2 {
            return self.children(n, depth);
        }
        let outer = std::mem::replace(&mut self.in_row, true);
        for (i, cell) in own.into_iter().enumerate() {
            if i > 0 {
                self.push_text("\t", None);
            }
            self.children(cell, depth);
            // The space that stands for the end of the cell's last line.
            if let Some(Piece::Text(t)) = self.pieces.last_mut() {
                if t.ends_with(' ') {
                    t.pop();
                }
            }
        }
        self.in_row = outer;
        self.end_line();
    }

    fn end_line(&mut self) {
        let end = if self.in_row { " " } else { "\n" };
        self.push_text(end, None);
    }

    /// A line break inside a paragraph. A link has to stay on one line.
    fn line_break(&mut self) {
        let one_line = self.in_row || self.current_link().is_some();
        self.text(if one_line { " " } else { "\n" });
    }

    fn current_link(&self) -> Option<Target> {
        self.link.clone().or_else(|| self.fields.iter().rev().filter(|f| f.showing).find_map(Field::target))
    }

    /// Adds text at this point of the document, unless it is the code of a field or a
    /// page number, which means nothing on a page without pages.
    fn text(&mut self, text: &str) {
        if self.fields.iter().any(|f| !f.showing || f.is("PAGEREF") || f.is("PAGE")) {
            return;
        }
        let link = self.current_link();
        self.push_text(text, link);
    }

    fn push_text(&mut self, text: &str, link: Option<Target>) {
        if text.is_empty() {
            return;
        }
        let Some(target) = link else {
            match self.pieces.last_mut() {
                Some(Piece::Text(last)) => last.push_str(text),
                _ => self.pieces.push(Piece::Text(text.to_string())),
            }
            return;
        };
        // A link is often cut up, for example where part of it is bold. Put it together
        // again, with any bookmark inside it in front.
        let marks = self.pieces.iter().rev().take_while(|p| matches!(p, Piece::Mark(_))).count();
        let at = self.pieces.len() - marks;
        if let Some(Piece::Link(last, t)) = at.checked_sub(1).map(|i| &mut self.pieces[i]) {
            if *t == target {
                last.push_str(text);
                self.pieces[at - 1..].rotate_left(1);
                return;
            }
        }
        self.pieces.push(Piece::Link(text.to_string(), target));
    }
}

/// Puts the start of a heading in front of a paragraph's words, and keeps them on one line.
/// A paragraph without words, often used as an empty line, is not made a heading.
fn heading_line(line: Vec<Piece>, level: u8) -> Vec<Piece> {
    let has_words = |p: &Piece| matches!(p, Piece::Text(t) | Piece::Link(t, _) if !t.trim().is_empty());
    let (Some(first), Some(last)) = (line.iter().position(has_words), line.iter().rposition(has_words)) else {
        return line;
    };
    let mut before = String::new(); // line and page breaks in front of the words
    let mut out = Vec::new();
    for (i, piece) in line.into_iter().enumerate() {
        let Piece::Text(text) = piece else {
            out.push(piece);
            continue;
        };
        let start = if i <= first { text.len() - text.trim_start().len() } else { 0 };
        let end = if i >= last { text.trim_end().len().max(start) } else { text.len() };
        before.extend(text[..start].chars().filter(|c| *c == '\n'));
        let breaks: String = text[end..].chars().filter(|c| *c == '\n').collect();
        out.push(Piece::Text(text[start..end].replace('\n', " ") + &breaks));
    }
    out.retain(|p| !matches!(p, Piece::Text(t) if t.is_empty()));
    out.insert(0, Piece::Heading(level));
    if !before.is_empty() {
        out.insert(0, Piece::Text(before));
    }
    out
}

// ---- Styles and lists ----

/// What a paragraph style says about the paragraphs that use it.
#[derive(Default)]
struct Style {
    /// The number and level of the list it puts them in.
    list: Option<String>,
    level: Option<usize>,
    /// The heading it makes them: 1 to 3, as in [`Piece::Heading`].
    heading: Option<u8>,
    based_on: Option<String>,
}

/// The heading a built-in style stands for. Ward's TXT has three kinds, so deeper ones become the third.
/// These names are the same in every language Word is used in.
fn heading_named(style: &str) -> Option<u8> {
    match style.to_lowercase().as_str() {
        "title" => Some(1),
        "subtitle" => Some(3),
        name => {
            let number: u8 = name.strip_prefix("heading")?.trim_start().parse().ok()?;
            (1..=9).contains(&number).then_some(number.min(3))
        }
    }
}

/// The heading meant by an outline level, which counts from 0. Level 9 is ordinary text.
fn heading_outlined(ppr: Node) -> Option<u8> {
    let level: u8 = val(ppr, "outlineLvl")?.parse().ok()?;
    (level < 9).then_some((level + 1).min(3))
}

#[derive(Clone, Default)]
struct Level {
    format: String,
    /// What is shown, such as `%1.` or `%1.%2`.
    text: String,
    start: i64,
}

/// The paragraph styles of a document, and its numbered and bulleted lists.
#[derive(Default)]
struct Lists {
    levels: HashMap<String, HashMap<usize, Level>>,
    /// List number -> the list it is a copy of, and the numbers it starts again from.
    lists: HashMap<String, (String, HashMap<usize, i64>)>,
    styles: HashMap<String, Style>,
    counts: HashMap<String, HashMap<usize, i64>>,
    used: Vec<String>,
}

fn list_of(ppr: Node) -> (Option<String>, Option<usize>) {
    let Some(n) = child(ppr, "numPr") else { return (None, None) };
    (val(n, "numId").map(str::to_string), val(n, "ilvl").and_then(|v| v.parse().ok()))
}

impl Lists {
    /// Without a readable list of lists, the text still comes in, only without bullets.
    fn read(numbering: &str, styles: &str) -> Self {
        let mut out = Self::default();
        if let Ok(xml) = parse(numbering) {
            for n in xml.root_element().children() {
                if is(n, "abstractNum") {
                    let levels = n.children().filter(|c| is(*c, "lvl")).filter_map(|l| {
                        let level = Level {
                            format: val(l, "numFmt").unwrap_or("decimal").to_string(),
                            text: val(l, "lvlText").unwrap_or_default().to_string(),
                            start: val(l, "start").and_then(|v| v.parse().ok()).unwrap_or(1),
                        };
                        Some((attr(l, "ilvl")?.parse().ok()?, level))
                    });
                    out.levels.insert(attr(n, "abstractNumId").unwrap_or_default().into(), levels.collect());
                } else if is(n, "num") {
                    let restarts = n.children().filter(|c| is(*c, "lvlOverride")).filter_map(|o| {
                        Some((attr(o, "ilvl")?.parse().ok()?, val(o, "startOverride")?.parse().ok()?))
                    });
                    let of = val(n, "abstractNumId").unwrap_or_default().to_string();
                    out.lists.insert(attr(n, "numId").unwrap_or_default().into(), (of, restarts.collect()));
                }
            }
        }
        if let Ok(xml) = parse(styles) {
            for s in xml.root_element().children().filter(|c| is(*c, "style")) {
                let ppr = child(s, "pPr");
                let (list, level) = ppr.map(list_of).unwrap_or_default();
                let heading = val(s, "name").and_then(heading_named).or_else(|| heading_outlined(ppr?));
                let based_on = val(s, "basedOn").map(str::to_string);
                out.styles.insert(attr(s, "styleId").unwrap_or_default().into(), Style { list, level, heading, based_on });
            }
        }
        out
    }

    /// The heading a paragraph is, by its style or by its own outline level.
    fn heading(&self, paragraph: Node) -> Option<u8> {
        let ppr = child(paragraph, "pPr")?;
        let mut style = val(ppr, "pStyle");
        for _ in 0..10 {
            let Some(id) = style else { break };
            let Some(known) = self.styles.get(id) else {
                // The list of styles is missing or incomplete, so go by what the style is called.
                return heading_named(id).or_else(|| heading_outlined(ppr));
            };
            if known.heading.is_some() {
                return known.heading;
            }
            style = known.based_on.as_deref();
        }
        heading_outlined(ppr)
    }

    /// What stands in front of a paragraph that is in a list: `- `, `2. ` and so on.
    fn prefix(&mut self, paragraph: Node) -> Option<String> {
        let ppr = child(paragraph, "pPr")?;
        let (mut list, mut level) = list_of(ppr);
        let mut style = val(ppr, "pStyle").map(str::to_string);
        for _ in 0..10 {
            let Some(known) = style.as_ref().and_then(|s| self.styles.get(s)) else { break };
            list = list.or_else(|| known.list.clone());
            level = level.or(known.level);
            style = known.based_on.clone();
        }
        let (list, level) = (list?, level.unwrap_or(0).min(8));
        let (of, restarts) = self.lists.get(&list)?.clone();
        let levels = self.levels.get(&of)?;
        let this = levels.get(&level)?;
        let counts = self.counts.entry(of).or_default();
        if !self.used.contains(&list) {
            for (l, start) in restarts {
                counts.insert(l, start - 1);
            }
            self.used.push(list);
        }
        let start = |l: usize| levels.get(&l).map_or(1, |v| v.start);
        *counts.entry(level).or_insert(start(level).saturating_sub(1)) += 1;
        counts.retain(|l, _| *l <= level);

        let shown = match this.format.as_str() {
            "none" => return None,
            "bullet" => match this.text.trim() {
                t @ ("☐" | "☑" | "☒" | "✓" | "✔") => t.to_string(),
                _ => "-".to_string(),
            },
            _ => {
                let mut shown = this.text.clone();
                for l in 0..=level {
                    let format = levels.get(&l).map_or("decimal", |v| v.format.as_str());
                    let n = counts.get(&l).copied().unwrap_or(start(l));
                    shown = shown.replace(&format!("%{}", l + 1), &number(n, format));
                }
                shown
            }
        };
        (!shown.trim().is_empty()).then(|| format!("{}{} ", "  ".repeat(level), shown.trim()))
    }
}

/// A number as a list shows it: `3`, `c`, `III`.
fn number(n: i64, format: &str) -> String {
    let upper = format.starts_with("upper");
    let text = match format {
        "lowerLetter" | "upperLetter" if (1..=780).contains(&n) => {
            // After z comes aa, then bb.
            let letter = (b'a' + ((n - 1) % 26) as u8) as char;
            letter.to_string().repeat(((n - 1) / 26 + 1) as usize)
        }
        "lowerRoman" | "upperRoman" if (1..4000).contains(&n) => {
            let mut left = n;
            let mut out = String::new();
            for (value, letters) in [
                (1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"),
                (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i"),
            ] {
                while left >= value {
                    out.push_str(letters);
                    left -= value;
                }
            }
            out
        }
        "decimalZero" => format!("{n:02}"),
        _ => n.to_string(),
    };
    if upper { text.to_uppercase() } else { text }
}

/// Makes small .docx files for the tests.
#[cfg(test)]
pub mod testing {
    use std::io::Write;

    const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math""#;

    pub fn zip_of(files: &[(&str, String)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in files {
            zip.start_file(*name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// A .docx with this body. `links` are its web addresses, as (id, address);
    /// `more` are other files in it, as (name, outer element, contents).
    pub fn docx(body: &str, links: &[(&str, &str)], more: &[(&str, &str, &str)]) -> Vec<u8> {
        let rels = links.iter().map(|(id, url)| {
            format!(r#"<Relationship Id="{id}" Type="x/hyperlink" Target="{url}" TargetMode="External"/>"#)
        });
        let rels: String = rels.collect();
        let mut files = vec![
            ("word/document.xml", format!("<w:document {NS}><w:body>{body}</w:body></w:document>")),
            ("word/_rels/document.xml.rels", format!("<Relationships>{rels}</Relationships>")),
        ];
        for (name, outer, inner) in more {
            files.push((name, format!("<w:{outer} {NS}>{inner}</w:{outer}>")));
        }
        zip_of(&files)
    }

    /// A paragraph; plain text in it is wrapped the way Word does it.
    pub fn p(inner: &str) -> String {
        format!("<w:p>{inner}</w:p>")
    }

    pub fn r(text: &str) -> String {
        format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
    }

    /// A bookmark the way Google Docs writes it.
    pub fn mark(name: &str) -> String {
        format!(r#"<w:bookmarkStart w:colFirst="0" w:colLast="0" w:name="{name}" w:id="0"/><w:bookmarkEnd w:id="0"/>"#)
    }

    pub fn to_mark(name: &str, text: &str) -> String {
        format!(r#"<w:hyperlink w:anchor="{name}">{}</w:hyperlink>"#, r(text))
    }

    pub fn to_url(id: &str, text: &str) -> String {
        format!(r#"<w:hyperlink r:id="{id}">{}</w:hyperlink>"#, r(text))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn pieces(body: &str) -> Vec<Piece> {
        read(&docx(body, &[], &[])).unwrap().pieces
    }

    fn plain(doc: &Document) -> String {
        doc.pieces.iter().map(|p| match p {
            Piece::Text(t) | Piece::Link(t, _) => t.as_str(),
            Piece::Mark(_) => "",
            Piece::Heading(level) => ["", "# ", "## ", "### "][usize::from(*level)],
        }).collect()
    }

    fn text(body: &str) -> String {
        plain(&read(&docx(body, &[], &[])).unwrap())
    }

    fn link(text: &str, place: &str) -> Piece {
        Piece::Link(text.into(), Target::Place(place.into()))
    }

    #[test]
    fn each_paragraph_becomes_a_line() {
        let body = [
            p(&r("Café &amp; bread")),
            p(""),
            p(&(r("one ") + &r("two") + "<w:r><w:tab/><w:t>three</w:t><w:br/><w:t>four</w:t></w:r>")),
            p(""),
            p(""),
        ];
        assert_eq!(text(&body.concat()), "Café & bread\n\none two\tthree\nfour\n");
        assert_eq!(text(""), "");
    }

    #[test]
    fn bookmarks_and_links_are_found() {
        let body = p(&(mark("bookmark=id.abc") + &r("Oven times"))) + &p(&(r("See ") + &to_mark("bookmark=id.abc", "here")));
        assert_eq!(pieces(&body), vec![
            Piece::Mark("bookmark=id.abc".into()),
            Piece::Text("Oven times\nSee ".into()),
            link("here", "bookmark=id.abc"),
            Piece::Text("\n".into()),
        ]);
    }

    #[test]
    fn a_bookmark_between_paragraphs_goes_into_the_next_one() {
        let body = p(&r("a")) + &mark("x") + &p(&r("b")) + &mark("last");
        assert_eq!(pieces(&body), vec![
            Piece::Text("a\n".into()), Piece::Mark("x".into()), Piece::Text("b\n".into()),
            Piece::Mark("last".into()), Piece::Text("\n".into()),
        ]);
    }

    #[test]
    fn a_link_cut_into_pieces_is_put_together() {
        let body = p(&(to_mark("m", "Oven ") + &mark("inside") + &to_mark("m", "times")));
        assert_eq!(pieces(&body), vec![
            Piece::Mark("inside".into()), link("Oven times", "m"), Piece::Text("\n".into()),
        ]);
    }

    #[test]
    fn links_written_as_fields_are_found() {
        let field = |code: &str, shown: &str| format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{code}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
            r(shown));
        assert_eq!(pieces(&p(&field(r#" HYPERLINK \l "Oven times" "#, "go")))[0], link("go", "Oven times"));
        assert_eq!(
            pieces(&p(&field(r#" HYPERLINK "https://a.org/x" \o "tip" "#, "go")))[0],
            Piece::Link("go".into(), Target::Url("https://a.org/x".into()))
        );
        // Cross-references, as the Cross-reference button of Word, LibreOffice and ONLYOFFICE makes them.
        assert_eq!(pieces(&p(&field(r" REF Rolls \h ", "Rolls here")))[0], link("Rolls here", "Rolls"));
        assert_eq!(text(&p(&field(r" REF Rolls ", "Rolls here"))), "Rolls here\n");
        assert_eq!(pieces(&p(&field(r" REF Rolls ", "Rolls here")))[0], Piece::Text("Rolls here".into()));
        // Page numbers in a table of contents are left out; other fields keep what they show.
        assert_eq!(text(&p(&(r("a") + &field("PAGEREF _Toc1", "7") + &field("DATE", "May 4")))), "aMay 4\n");
    }

    #[test]
    fn deleted_text_and_second_copies_are_left_out() {
        let body = p(&(r("keep") + "<w:del><w:r><w:delText>gone</w:delText></w:r></w:del>" + "<w:ins><w:r><w:t>new</w:t></w:r></w:ins>"
            + "<mc:AlternateContent><mc:Choice><w:r><w:t>A</w:t></w:r></mc:Choice><mc:Fallback><w:r><w:t>B</w:t></w:r></mc:Fallback></mc:AlternateContent>"));
        assert_eq!(text(&body), "keepnewA\n");
    }

    #[test]
    fn a_table_row_becomes_a_line_with_tabs() {
        let cell = |inner: &str| format!("<w:tc><w:tcPr/>{inner}</w:tc>");
        let row = |cells: &[String]| format!("<w:tr>{}</w:tr>", cells.concat());
        let table = format!("<w:tbl>{}{}</w:tbl>",
            row(&[cell(&p(&r("Bread"))), cell(&(p(&r("220")) + &p(&r("degrees"))))]),
            row(&[cell(&p("")), cell(&p(&r("30 min")))]));
        assert_eq!(text(&(table + &p(&r("after")))), "Bread\t220 degrees\n\t30 min\nafter\n");
        // A table of one cell is only a frame.
        assert_eq!(text(&format!("<w:tbl>{}</w:tbl>", row(&[cell(&(p(&r("a")) + &p(&r("b"))))]))), "a\nb\n");
    }

    #[test]
    fn lists_keep_their_bullets_and_numbers() {
        let lvl = |i: usize, fmt: &str, text: &str| format!(
            r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/></w:lvl>"#);
        let numbering = format!(
            r#"<w:abstractNum w:abstractNumId="1">{}{}</w:abstractNum><w:abstractNum w:abstractNumId="2">{}</w:abstractNum>
            <w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="2"/></w:num>
            <w:num w:numId="3"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>"#,
            lvl(0, "decimal", "%1."), lvl(1, "lowerLetter", "%2)"), lvl(0, "bullet", "●"));
        let styles = r#"<w:style w:styleId="Base"><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style>
            <w:style w:styleId="Mine"><w:basedOn w:val="Base"/></w:style>"#;
        let item = |list: &str, level: &str, t: &str| p(&(format!(
            r#"<w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{list}"/></w:numPr></w:pPr>"#) + &r(t)));
        let body = [
            item("1", "0", "one"), item("1", "1", "sub"), item("1", "1", "sub"), item("1", "0", "two"),
            item("1", "1", "sub"), item("2", "0", "dot"), item("3", "0", "again"),
            p(&(r#"<w:pPr><w:pStyle w:val="Mine"/></w:pPr>"#.to_string() + &r("styled"))), item("9", "0", "unknown"),
        ].concat();
        let more = [("word/numbering.xml", "numbering", numbering.as_str()), ("word/styles.xml", "styles", styles)];
        assert_eq!(plain(&read(&docx(&body, &[], &more)).unwrap()),
            "1. one\n  a) sub\n  b) sub\n2. two\n  a) sub\n- dot\n1. again\n- styled\nunknown\n");
        assert_eq!([number(28, "upperLetter"), number(1994, "lowerRoman"), number(4, "decimalZero")], ["BB", "mcmxciv", "04"]);
    }

    /// A paragraph with this style.
    fn styled(style: &str, inner: &str) -> String {
        p(&(format!(r#"<w:pPr><w:pStyle w:val="{style}"/></w:pPr>"#) + inner))
    }

    /// A paragraph style, with whatever else is in it.
    fn style(id: &str, name: &str, inner: &str) -> String {
        format!(r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/>{inner}</w:style>"#)
    }

    fn text_with_styles(body: &str, styles: &str) -> String {
        plain(&read(&docx(body, &[], &[("word/styles.xml", "styles", styles)])).unwrap())
    }

    #[test]
    fn headings_are_found_by_the_name_of_their_style() {
        // The ids differ by program and language; the names are always the same.
        let styles = [
            style("Normal", "Normal", ""), style("Titel", "Title", ""), style("681", "Heading 1", ""),
            style("berschrift2", "heading 2", ""), style("H3", "heading 3", ""), style("H6", "heading 6", ""),
            style("Sub", "Subtitle", ""), style("Mine", "Chapter", r#"<w:basedOn w:val="berschrift2"/>"#),
            style("Toc", "toc 1", r#"<w:basedOn w:val="Normal"/>"#),
        ].concat();
        let body: String = ["Titel", "681", "berschrift2", "H3", "H6", "Sub", "Mine", "Toc", "Normal"]
            .iter().map(|id| styled(id, &r(id))).collect();
        assert_eq!(text_with_styles(&body, &styles),
            "# Titel\n# 681\n## berschrift2\n### H3\n### H6\n### Sub\n## Mine\nToc\nNormal\n");
        // Without a list of styles, the usual ids still say it.
        assert_eq!(text(&(styled("Heading2", &r("a")) + &styled("Title", &r("b")) + &styled("Quote", &r("c")))), "## a\n# b\nc\n");
    }

    #[test]
    fn headings_are_found_by_their_outline_level() {
        let level = |n: u8| format!(r#"<w:pPr><w:outlineLvl w:val="{n}"/></w:pPr>"#);
        let styles = style("Part", "My part", &level(1)) + &style("Body", "My body", &level(9));
        let body = styled("Part", &r("a")) + &styled("Body", &r("b")) + &p(&(level(0) + &r("c"))) + &p(&(level(9) + &r("d")));
        assert_eq!(text_with_styles(&body, &styles), "## a\nb\n# c\nd\n");
    }

    #[test]
    fn a_heading_is_one_line_with_words_on_it() {
        let h = |inner: &str| styled("Heading1", inner);
        let br = r#"<w:r><w:br/></w:r>"#;
        let page = r#"<w:r><w:br w:type="page"/></w:r>"#;
        // An empty heading is just an empty line, and a picture is not a heading.
        assert_eq!(text(&(h("") + &h(&r("  ")) + &h("<w:r><w:drawing><a:blip/></w:drawing></w:r>") + &p(&r("a")))), "\n  \n\na\n");
        assert_eq!(text(&h(&(r("Long") + br + &r("title")))), "# Long title\n");
        assert_eq!(text(&(p(&r("a")) + &h(&(page.to_string() + &r("  Next")))  + &p(&r("b")))), "a\n\n# Next\nb\n");
        assert_eq!(text(&(h(&(r("End") + page)) + &p(&r("b")))), "# End\n\nb\n");
        assert_eq!(text(&(h(&(r("See ") + &to_mark("m", "this") + br + &r("now"))))), "# See this now\n");
        // The heading comes first, then the bookmark at it.
        assert_eq!(pieces(&(mark("x") + &h(&(mark("y") + &r("Top"))))), vec![
            Piece::Heading(1), Piece::Mark("x".into()), Piece::Mark("y".into()), Piece::Text("Top".into()), Piece::Text("\n".into()),
        ]);
    }

    #[test]
    fn headings_in_tables_stay_ordinary_cells() {
        let cell = |t: &str| format!("<w:tc>{}</w:tc>", styled("Heading1", &r(t)));
        let row = |cells: &[&str]| format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cells.iter().map(|t| cell(t)).collect::<String>());
        assert_eq!(text(&(row(&["a", "b"]) + &row(&["framed"]))), "a\tb\n# framed\n");
    }

    #[test]
    fn numbered_headings_keep_their_numbers() {
        let lvl = |i: usize, text: &str| format!(r#"<w:lvl w:ilvl="{i}"><w:numFmt w:val="decimal"/><w:lvlText w:val="{text}"/></w:lvl>"#);
        let numbering = format!(r#"<w:abstractNum w:abstractNumId="1">{}{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num>"#,
            lvl(0, "%1."), lvl(1, "%1.%2"));
        let list = |i: u8| format!(r#"<w:pPr><w:numPr><w:ilvl w:val="{i}"/><w:numId w:val="1"/></w:numPr></w:pPr>"#);
        let styles = style("H1", "heading 1", &list(0)) + &style("H2", "heading 2", &list(1));
        let body = styled("H1", &r("Soups")) + &styled("H2", &r("Tomato")) + &styled("H2", "") + &styled("H1", &r("Bread"));
        let more = [("word/numbering.xml", "numbering", numbering.as_str()), ("word/styles.xml", "styles", styles.as_str())];
        assert_eq!(plain(&read(&docx(&body, &[], &more)).unwrap()), "# 1. Soups\n## 1.1 Tomato\n## 1.2\n# 2. Bread\n");
    }

    #[test]
    fn footnotes_go_at_the_end() {
        let body = p(&(r("Salt") + r#"<w:r><w:footnoteReference w:id="5"/></w:r>"# + &r("."))) + &p(&r("End"));
        let notes = format!(r#"<w:footnote w:id="0">{}</w:footnote><w:footnote w:id="5">{}</w:footnote>"#, p(&r("-")), p(&r("Sea salt")));
        let doc = read(&docx(&body, &[], &[("word/footnotes.xml", "footnotes", &notes)])).unwrap();
        assert_eq!(plain(&doc), "Salt[1].\nEnd\n\n[1] Sea salt\n");
    }

    #[test]
    fn pictures_are_counted_and_text_boxes_are_kept() {
        let body = p(&(r("a") + "<w:r><w:drawing><a:blip/></w:drawing></w:r><w:r><w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>boxed</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r>" + &r("b")))
            + &p(r#"<w:r><w:pict><v:rect o:hr="t"/></w:pict></w:r>"#);
        let doc = read(&docx(&body, &[], &[])).unwrap();
        assert_eq!((plain(&doc).as_str(), doc.pictures), ("ab\nboxed\n----------\n", 1));
    }

    #[test]
    fn other_files_are_refused_with_a_reason() {
        let why = |bytes: &[u8]| read(bytes).unwrap_err().to_string();
        assert!(why(b"\xD0\xCF\x11\xE0rest").contains("old Word file"));
        assert!(why(b"PK\x03\x04broken").contains("damaged"));
        assert!(why(&zip_of(&[("My doc.docx", "x".into())])).contains("extract it first"));
        assert!(why(&zip_of(&[("word/document.xml", "<w:document".into())])).contains("damaged"));
        assert!(why(&zip_of(&[("content.xml", "<x/>".into())])).contains("LibreOffice"));
        assert!(looks_like_document(&docx("", &[], &[])));
        assert!(!looks_like_document(b"PK is short for Peter"));
    }

    #[test]
    fn a_document_nested_far_too_deep_does_not_crash() {
        let deep = "<w:sdt>".repeat(900) + &p(&r("x")) + &"</w:sdt>".repeat(900);
        let _ = read(&docx(&(deep + &p(&r("after"))), &[], &[]));
    }
}
