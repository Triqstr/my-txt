//! Bookmarks: named places inside a page that can be linked to from any page.
//!
//! A bookmark is written in the text as `{#Name}`, and a link to it as `[[#Name]]`.
//! The link holds only the bookmark's name, not its page, so it keeps working when
//! the page is renamed or the bookmark is moved to another page.

use std::io;

use crate::format;
use crate::storage::{find_links, valid_page_name, Notebook};

/// A `{#Name}` found in a text. Positions count characters, not bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    /// Position of the `{`.
    pub start: usize,
    /// Position just after the `}`.
    pub end: usize,
    pub name: String,
}

/// A bookmark and the page it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub page: String,
    pub bookmark: Bookmark,
}

/// The text that marks a place.
pub fn marker_text(name: &str) -> String {
    format!("{{#{name}}}")
}

/// The name inside a `[[link]]` to a bookmark: `Oven times` -> `#Oven times`.
pub fn link_name(name: &str) -> String {
    format!("#{name}")
}

/// The bookmark a link name stands for: `#Oven times` -> `Oven times`.
/// `None` if the link is an ordinary link to a page.
pub fn linked_bookmark(link: &str) -> Option<&str> {
    let link = link.trim();
    link.starts_with('#').then(|| link.trim_start_matches(['#', ' ']))
}

/// Checks a bookmark name and returns it trimmed, without any `#` in front.
pub fn valid_name(name: &str) -> io::Result<String> {
    let name = name.trim().trim_start_matches(['#', ' ']).trim_end();
    let bad = |msg: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
    if name.is_empty() {
        return bad("The bookmark name is empty");
    }
    if name.contains(['{', '}', '[', ']', '/', '\\', '|']) || name.chars().any(char::is_control) {
        return bad("A bookmark name can't contain { } [ ] / | or \\");
    }
    // The name has to fit in a [[link]], which has the same limits as a page name.
    if valid_page_name(&link_name(name)).is_err() {
        return bad("The bookmark name is too long");
    }
    Ok(name.to_string())
}

/// A name to suggest for a bookmark, made from the highlighted text (its first line).
pub fn suggested_name(highlighted: &str) -> String {
    let line = highlighted.trim().lines().next().unwrap_or("");
    let clean: String = line
        .chars()
        .map(|c| if "{}[]/\\|".contains(c) || c.is_control() { ' ' } else { c })
        .take(60)
        .collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    words.join(" ").trim_start_matches(['#', ' ']).to_string()
}

/// Two names are the same bookmark if they differ only in upper and lower case.
fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Finds every `{#Name}` in a text. A bookmark must fit on one line, and
/// one inside a `[[link]]` doesn't count.
pub fn find(text: &str) -> Vec<Bookmark> {
    if !text.contains("{#") {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let links = find_links(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == '{' && chars[i + 1] == '#' {
            let stop = chars[i + 2..].iter().position(|c| matches!(c, '}' | '{' | '\n')).map(|p| i + 2 + p);
            if let Some(close) = stop.filter(|&p| chars[p] == '}') {
                let inner: String = chars[i + 2..close].iter().collect();
                let in_link = links.iter().any(|l| l.start <= i && i < l.end);
                if let (false, Ok(name)) = (in_link, valid_name(&inner)) {
                    out.push(Bookmark { start: i, end: close + 1, name });
                    i = close + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// The bookmark called `name` in a text (the first one, if there are more).
pub fn find_named(text: &str, name: &str) -> Option<Bookmark> {
    find(text).into_iter().find(|b| same_name(&b.name, name))
}

/// Where to put new text when the cursor is at `pos`: `pos` itself, or just after
/// the link, bookmark or size marker the cursor is in, so that isn't broken in two.
/// In a heading, it is never before the `#`, which has to stay at the start of the line.
pub fn insert_position(text: &str, pos: usize) -> usize {
    let links = find_links(text).into_iter().map(|l| (l.start, l.end));
    let marks = find(text).into_iter().map(|b| (b.start, b.end));
    let sizes = format::find_sizes(text);
    let size_marks = sizes.iter().flat_map(|s| [(s.start, s.text), (s.text_end, s.end)]);
    let headings = format::headings_after(text, &sizes);
    let pos = links.chain(marks).chain(size_marks).find(|&(start, end)| start < pos && pos < end).map_or(pos, |(_, end)| end);
    headings.iter().find(|h| h.start <= pos && pos < h.text).map_or(pos, |h| h.text)
}

impl Notebook {
    /// Every bookmark in every page, in the order of the page list.
    /// Pages that can't be read as text are left out.
    pub fn bookmarks(&self) -> io::Result<Vec<Place>> {
        let mut out = Vec::new();
        for page in self.pages()? {
            let Ok(text) = self.read(&page) else { continue };
            out.extend(find(&text).into_iter().map(|bookmark| Place { page: page.clone(), bookmark }));
        }
        Ok(out)
    }

    /// Finds the bookmark called `name` for a link on page `from`: on that page if it
    /// is there, otherwise on the first page that has it.
    pub fn find_bookmark(&self, from: &str, name: &str) -> io::Result<Option<Place>> {
        let mut places = self.bookmarks()?;
        places.retain(|p| same_name(&p.bookmark.name, name));
        let i = places.iter().position(|p| p.page == from).unwrap_or(0);
        Ok(places.into_iter().nth(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notebook() -> (tempfile::TempDir, Notebook) {
        let dir = tempfile::tempdir().unwrap();
        let nb = Notebook::open(dir.path()).unwrap();
        (dir, nb)
    }

    fn names(text: &str) -> Vec<String> {
        find(text).into_iter().map(|b| b.name).collect()
    }

    #[test]
    fn bookmarks_are_found_with_character_positions() {
        let found = find("Café {#Oven times} bread");
        assert_eq!(found, vec![Bookmark { start: 5, end: 18, name: "Oven times".into() }]);
        assert_eq!(names("{#a}{#b}\n{# c }"), ["a", "b", "c"]);
        assert_eq!(names("{#never closed {#Good}"), ["Good"]);
    }

    #[test]
    fn text_that_only_looks_like_a_bookmark_is_ignored() {
        assert!(find("{#} {# } {#open\nclose} {name} #name {#a/b} {#never closed").is_empty());
        assert!(find("[[#Link]] and [[{#in a link}]]").is_empty());
        assert!(find("").is_empty());
        assert!(find("{#").is_empty());
    }

    #[test]
    fn a_bookmark_and_its_link_match() {
        let name = valid_name("  #Oven times ").unwrap();
        assert_eq!(name, "Oven times");
        assert_eq!(names(&marker_text(&name)), ["Oven times"]);
        let text = crate::storage::link_text(&link_name(&name));
        assert_eq!(text, "[[#Oven times]]");
        assert_eq!(linked_bookmark(&find_links(&text)[0].name), Some("Oven times"));
        assert_eq!(linked_bookmark("Recipes"), None);
        assert_eq!(linked_bookmark("C# notes"), None);
    }

    #[test]
    fn bad_bookmark_names_are_refused() {
        for bad in ["", "  ", "#", "a}b", "a{b", "a]b", "a[b", "a/b", "a\\b", "a\nb"] {
            assert!(valid_name(bad).is_err(), "{bad:?} should be refused");
        }
        assert!(valid_name(&"x".repeat(199)).is_ok());
        assert!(valid_name(&"x".repeat(200)).is_err());
    }

    #[test]
    fn highlighted_text_becomes_a_usable_name() {
        assert_eq!(suggested_name("  Oven   times\nsecond line"), "Oven times");
        assert_eq!(suggested_name("# Bread/[rolls]"), "Bread rolls");
        assert_eq!(suggested_name(""), "");
        assert!(valid_name(&suggested_name(&"é".repeat(500))).is_ok());
    }

    #[test]
    fn a_link_finds_the_bookmark_from_any_page() {
        let (_d, nb) = notebook();
        nb.write("Recipes", "").unwrap();
        nb.write("Recipes/Soups", "").unwrap();
        nb.write("Recipes/Soups/Tomato", "Intro\n{#Blend it}\nEnd").unwrap();
        for from in ["Home", "Recipes", "Recipes/Soups/Tomato", "/home/john/list.txt"] {
            let place = nb.find_bookmark(from, "blend IT").unwrap().unwrap();
            assert_eq!((place.page.as_str(), place.bookmark.start), ("Recipes/Soups/Tomato", 6));
        }
        assert_eq!(nb.find_bookmark("Home", "Missing").unwrap(), None);
    }

    #[test]
    fn a_link_prefers_the_bookmark_on_its_own_page() {
        let (_d, nb) = notebook();
        nb.write("A", "{#Top}").unwrap();
        nb.write("B", "{#Top}").unwrap();
        assert_eq!(nb.find_bookmark("B", "Top").unwrap().unwrap().page, "B");
        assert_eq!(nb.find_bookmark("Home", "Top").unwrap().unwrap().page, "A");
    }

    #[test]
    fn renaming_the_page_keeps_links_to_its_bookmarks() {
        let (_d, nb) = notebook();
        nb.write("Recipes", "{#Oven times}").unwrap();
        nb.write("Home", "[[#Oven times]] [[Recipes]]").unwrap();
        nb.rename("Recipes", "Cooking").unwrap();
        assert_eq!(nb.read("Home").unwrap(), "[[#Oven times]] [[Cooking]]");
        assert_eq!(nb.find_bookmark("Home", "Oven times").unwrap().unwrap().page, "Cooking");
    }

    #[test]
    fn a_page_that_is_not_text_does_not_stop_the_list() {
        let (d, nb) = notebook();
        std::fs::write(d.path().join("Broken.txt"), b"a\0b").unwrap();
        nb.write("Good", "{#Here}").unwrap();
        let places = nb.bookmarks().unwrap();
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].page, "Good");
    }

    #[test]
    fn new_text_never_lands_inside_a_link_or_bookmark() {
        let text = "a [[Link]] {#Mark} b";
        assert_eq!(insert_position(text, 0), 0);
        assert_eq!(insert_position(text, 2), 2);
        assert_eq!(insert_position(text, 5), 10);
        assert_eq!(insert_position(text, 10), 10);
        assert_eq!(insert_position(text, 13), 18);
        assert_eq!(insert_position(text, 20), 20);
        let text = "x\n## Oven {size 24}big{/size}";
        assert_eq!(insert_position(text, 1), 1);
        assert_eq!(insert_position(text, 2), 5, "after the ##, so it stays a heading");
        assert_eq!(insert_position(text, 12), 19);
        assert_eq!(insert_position(text, 25), 29);
    }
}
