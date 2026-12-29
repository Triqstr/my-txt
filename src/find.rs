//! Find and replace in the open page.
//!
//! Words are looked for the way you see them: marks that are out of sight (see format.rs)
//! are skipped, so `Oven times` is also found when only one of the words has its own size.
//! Replacing never changes a mark or the name inside a link, because that would break
//! the title, bookmark or link it belongs to.
//!
//! Positions count characters, not bytes.

use crate::format;
use crate::storage::find_links;

/// The choices beside the Find box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Upper and lower case have to be the same.
    pub match_case: bool,
    /// Not inside a longer word: `cake` doesn't find `cakes`.
    pub whole_words: bool,
}

/// A place where the words are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The parts of the text it is made of: more than one if there is a hidden mark in the middle.
    pub pieces: Vec<(usize, usize)>,
    /// True if it is (partly) a mark or the name in a link, so it can't be replaced.
    pub fixed: bool,
}

impl Match {
    pub fn start(&self) -> usize {
        self.pieces[0].0
    }

    pub fn end(&self) -> usize {
        self.pieces[self.pieces.len() - 1].1
    }
}

/// What may not be changed by replacing, in order: all marks, and the names in links.
/// (The words of `[[#Name|words]]` may be changed.)
fn fixed_parts(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let names = find_links(text).into_iter().filter(|l| !has_own_words(&chars, l.words)).map(|l| l.words);
    let mut out = format::marks(text);
    out.extend(names);
    out.sort_unstable();
    out
}

/// True for the words of `[[#Name|words]]`.
fn has_own_words(chars: &[char], words: (usize, usize)) -> bool {
    words.0 > 0 && chars.get(words.0 - 1) == Some(&'|')
}

/// The form in which two letters are compared.
fn folded(c: char, match_case: bool) -> char {
    if c != '\t' && c != '\n' && c.is_whitespace() {
        return ' '; // imported documents often have special spaces that look like normal ones
    }
    if match_case {
        return c;
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// Every place where `query` is, from top to bottom. `marks_hidden`: the marks are out of sight.
/// `formatted`: false for files where marks don't mean anything, such as scripts.
pub fn find(text: &str, query: &str, options: Options, marks_hidden: bool, formatted: bool) -> Vec<Match> {
    let wanted: Vec<char> = query.chars().map(|c| folded(c, options.match_case)).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let fixed = if formatted { fixed_parts(text) } else { Vec::new() };
    let hidden = if formatted && marks_hidden { format::marks(text) } else { Vec::new() };

    // The letters that can be seen, and where they are in the text.
    let mut seen: Vec<char> = Vec::new();
    let mut places: Vec<usize> = Vec::new();
    let mut mark = 0;
    for (i, c) in text.chars().enumerate() {
        while hidden.get(mark).is_some_and(|m| m.1 <= i) {
            mark += 1;
        }
        if hidden.get(mark).is_none_or(|m| i < m.0) {
            seen.push(folded(c, options.match_case));
            places.push(i);
        }
    }

    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let whole = |a: usize, b: usize| {
        let inside_before = is_word(seen[a]) && a > 0 && is_word(seen[a - 1]);
        let inside_after = is_word(seen[b - 1]) && seen.get(b).is_some_and(|&c| is_word(c));
        !inside_before && !inside_after
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i + wanted.len() <= seen.len() {
        let end = i + wanted.len();
        if seen[i..end] != wanted[..] || (options.whole_words && !whole(i, end)) {
            i += 1;
            continue;
        }
        let mut pieces: Vec<(usize, usize)> = Vec::new();
        for &p in &places[i..end] {
            match pieces.last_mut() {
                Some(last) if last.1 == p => last.1 += 1,
                _ => pieces.push((p, p + 1)),
            }
        }
        let is_fixed = pieces.iter().any(|&(a, b)| {
            let first = fixed.partition_point(|&(_, to)| to <= a);
            fixed[first..].iter().take_while(|f| f.0 < b).any(|f| f.1 > a)
        });
        out.push(Match { pieces, fixed: is_fixed });
        i = end;
    }
    out
}

/// A part of the text (from, to) and what comes in its place.
type Edit = (usize, usize, String);

/// The text after replacing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replaced {
    pub text: String,
    /// How many places were replaced.
    pub count: usize,
    /// How many were left alone, because they are marks or names in links.
    pub left: usize,
    edits: Vec<Edit>,
}

impl Replaced {
    /// Where a position in the old text is now. The end of a replaced part becomes
    /// the end of the new words.
    pub fn position(&self, pos: usize) -> usize {
        let mut now = pos;
        for (from, to, new) in &self.edits {
            if *to <= pos {
                now = now + new.chars().count() - (to - from);
            } else if *from < pos {
                now -= pos - from;
            }
        }
        now
    }
}

/// Puts `with` in the place of these matches. Marks stay as they are, unless all the
/// words they are for are gone.
pub fn replace(text: &str, matches: &[Match], with: &str, formatted: bool) -> Replaced {
    let chars: Vec<char> = text.chars().collect();
    let links = if formatted { find_links(text) } else { Vec::new() };
    let mut edits: Vec<Edit> = Vec::new();
    let (mut count, mut left) = (0, 0);
    for m in matches {
        // [ ] and | would end the words of a link too early.
        let breaks_link = with.contains(['[', ']', '|'])
            && links.iter().any(|l| l.words.0 <= m.start() && m.start() < l.words.1);
        if m.fixed || breaks_link {
            left += 1;
            continue;
        }
        count += 1;
        for (i, &(from, to)) in m.pieces.iter().enumerate() {
            edits.push((from, to, if i == 0 { with.to_string() } else { String::new() }));
        }
    }

    // A link without words is no link, and size marks around nothing are of no use.
    let link_parts = links.iter().map(|l| (l.start, l.words.0, l.words.1, l.end));
    let sizes = if formatted { format::find_sizes(text) } else { Vec::new() };
    let size_parts = sizes.iter().map(|s| (s.start, s.text, s.text_end, s.end));
    for (start, words, words_end, end) in link_parts.chain(size_parts) {
        let first = edits.partition_point(|e| e.1 <= words);
        let inside = edits[first..].iter().take_while(|e| e.1 <= words_end && e.0 >= words && e.2.is_empty()).count();
        let gone: usize = edits[first..first + inside].iter().map(|e| e.1 - e.0).sum();
        // Spaces that are left over don't count as words for a link.
        let kept_blank = || {
            let mut at = words;
            let mut blank = true;
            for e in &edits[first..first + inside] {
                blank &= chars[at..e.0].iter().all(|c| *c == ' ');
                at = e.1;
            }
            blank && chars[at..words_end].iter().all(|c| *c == ' ')
        };
        if inside > 0 && (gone == words_end - words || (chars[start] == '[' && kept_blank())) {
            edits.splice(first..first + inside, [(start, end, String::new())]);
        }
    }

    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (from, to, new) in &edits {
        out.extend(&chars[at..*from]);
        out.push_str(new);
        at = *to;
    }
    out.extend(&chars[at..]);
    Replaced { text: out, count, left, edits }
}

/// What the message line says after Replace all.
pub fn replaced_message(count: usize, left: usize) -> String {
    let mut msg = match count {
        0 => "Nothing replaced.".to_string(),
        1 => "Replaced 1 place. Ctrl+Z takes it back.".to_string(),
        n => format!("Replaced {n} places. Ctrl+Z takes it back."),
    };
    match left {
        0 => {}
        1 => msg.push_str(" 1 was left alone: it is part of a link's name or a mark."),
        n => msg.push_str(&format!(" {n} were left alone: they are part of a link's name or a mark.")),
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: Options = Options { match_case: false, whole_words: false };
    const CASE: Options = Options { match_case: true, whole_words: false };
    const WHOLE: Options = Options { match_case: false, whole_words: true };

    /// The words found, as they are in the text (with what is hidden in the middle).
    fn found(text: &str, query: &str, options: Options) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        find(text, query, options, true, true).iter().map(|m| chars[m.start()..m.end()].iter().collect()).collect()
    }

    fn all(text: &str, query: &str, with: &str) -> Replaced {
        replace(text, &find(text, query, ANY, true, true), with, true)
    }

    #[test]
    fn finds_every_place_ignoring_case() {
        assert_eq!(found("Soup, soup and SOUP", "soup", ANY), ["Soup", "soup", "SOUP"]);
        assert!(found("Soup", "stew", ANY).is_empty());
        assert!(found("Soup", "", ANY).is_empty());
        assert!(found("", "soup", ANY).is_empty());
    }

    #[test]
    fn match_case_finds_only_the_same_letters() {
        assert_eq!(found("Soup, soup and SOUP", "soup", CASE), ["soup"]);
    }

    #[test]
    fn whole_words_skips_longer_words() {
        assert_eq!(found("cake cakes pancake cake.", "cake", WHOLE).len(), 2);
        assert_eq!(found("crème crèmes", "crème", WHOLE).len(), 1);
        // A sign at the edge of what you look for is not part of a word.
        assert_eq!(found("cost: 5$ each", "5$", WHOLE).len(), 1);
    }

    #[test]
    fn places_do_not_overlap() {
        assert_eq!(found("aaaa", "aa", ANY).len(), 2);
        assert_eq!(all("aaa", "a", "aa").text, "aaaaaa");
    }

    #[test]
    fn accents_and_emoji_keep_positions_right() {
        let r = all("é🍰 Soup, 🍰 soup", "soup", "stéw");
        assert_eq!(r.text, "é🍰 stéw, 🍰 stéw");
        assert_eq!(found("İstanbul ÉCLAIR", "éclair", ANY), ["ÉCLAIR"]);
    }

    #[test]
    fn special_spaces_count_as_spaces() {
        assert_eq!(all("Chocolate\u{a0}Cake", "chocolate cake", "Pie").text, "Pie");
        // But the end of a line does not.
        assert!(found("Chocolate\nCake", "chocolate cake", ANY).is_empty());
    }

    #[test]
    fn titles_sizes_and_bookmarks_stay() {
        assert_eq!(all("# Soup\ntext", "soup", "Stew").text, "# Stew\ntext");
        assert_eq!(all("a {size 24}big soup{/size}", "soup", "stew").text, "a {size 24}big stew{/size}");
        assert_eq!(all("{#Soup}Soup", "soup", "Stew").text, "{#Soup}Stew");
    }

    #[test]
    fn finds_words_with_a_hidden_mark_between_them() {
        let text = "{size 24}Oven{/size} times";
        assert_eq!(found(text, "oven times", ANY).len(), 1);
        assert_eq!(all(text, "oven times", "Hours").text, "{size 24}Hours{/size}");
        assert_eq!(all("Choc{#x}olate", "chocolate", "Cocoa").text, "Cocoa{#x}");
    }

    #[test]
    fn hidden_marks_are_not_found_and_shown_ones_are_never_changed() {
        assert!(found("{size 24}big{/size}", "size", ANY).is_empty());
        let text = "{size 24}size{/size} # {#size}";
        let shown = find(text, "size", ANY, false, true);
        assert_eq!(shown.len(), 4);
        let r = replace(text, &shown, "X", true);
        assert_eq!((r.text.as_str(), r.count, r.left), ("{size 24}X{/size} # {#size}", 1, 3));
    }

    #[test]
    fn names_in_links_are_left_alone() {
        let r = all("Soup: [[Soup]] and [[#Soup]]", "soup", "Stew");
        assert_eq!((r.text.as_str(), r.count, r.left), ("Stew: [[Soup]] and [[#Soup]]", 1, 2));
        // Also when only a part of the found words is in the link.
        let r = all("my [[Soup]]", "my soup", "x");
        assert_eq!((r.count, r.left), (0, 1));
    }

    #[test]
    fn the_words_a_link_shows_can_be_replaced() {
        assert_eq!(all("[[#Soup|My soup]]", "soup", "stew").text, "[[#Soup|My stew]]");
        // Signs that would break the link are not put in it.
        let r = all("soup [[#Soup|My soup]]", "soup", "a]]b");
        assert_eq!((r.text.as_str(), r.left), ("a]]b [[#Soup|My soup]]", 1));
    }

    #[test]
    fn replacing_with_nothing_leaves_no_empty_marks() {
        assert_eq!(all("a {size 24}soup{/size} b", " soup", "").text, "a b");
        assert_eq!(all("a {size 24}soupsoup{/size} b", "soup", "").text, "a  b");
        assert_eq!(all("a [[#Soup|soup]] b", "soup", "").text, "a  b");
        assert_eq!(all("a [[#Soup|soup ]] b", "soup", "").text, "a  b");
        assert_eq!(all("{size 24}[[#Soup|soup]]{/size}", "soup", "").text, "");
        assert_eq!(all("a {size 24}soup x{/size}", "soup", "").text, "a {size 24} x{/size}");
    }

    #[test]
    fn scripts_are_plain_text() {
        let text = "if [[ soup ]]; then # soup";
        let r = replace(text, &find(text, "soup", ANY, false, false), "stew", false);
        assert_eq!((r.text.as_str(), r.left), ("if [[ stew ]]; then # stew", 0));
    }

    #[test]
    fn replacing_one_place_leaves_the_others() {
        let text = "soup soup soup";
        let m = find(text, "soup", ANY, true, true);
        assert_eq!(replace(text, &m[1..2], "stew", true).text, "soup stew soup");
    }

    #[test]
    fn positions_move_along() {
        let r = all("soup and soup.", "soup", "stews");
        assert_eq!(r.position(0), 0);
        assert_eq!(r.position(4), 5); // the end of the first one
        assert_eq!(r.position(2), 0); // inside it
        assert_eq!(r.position(14), 16); // the end of the text
        let r = all("ab {size 24}soup{/size}", "soup", "");
        assert_eq!((r.text.as_str(), r.position(16)), ("ab ", 3));
    }

    #[test]
    fn messages_say_what_happened() {
        assert_eq!(replaced_message(1, 0), "Replaced 1 place. Ctrl+Z takes it back.");
        assert_eq!(replaced_message(0, 0), "Nothing replaced.");
        assert!(replaced_message(3, 2).starts_with("Replaced 3 places. Ctrl+Z takes it back. 2 were left alone"));
    }

    #[test]
    fn a_long_page_is_quick() {
        let text = "Some soup with {size 24}big{/size} words and a [[Link]].\n".repeat(5000);
        let start = std::time::Instant::now();
        let r = all(&text, "soup", "stew");
        assert_eq!(r.count, 5000);
        assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
    }
}
