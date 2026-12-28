//! Titles and text sizes inside a page.
//!
//! Both are written in the text itself, so a page stays a plain .txt file:
//! a line that starts with `# ` is a title, `## ` a heading and `### ` a small heading,
//! and `{size 24}words{/size}` shows the words at 24 points.
//!
//! Positions count characters, not bytes.

use crate::bookmarks;
use crate::storage::find_links;

/// Sizes that can be asked for, in points.
pub const MIN_SIZE: u32 = 6;
pub const MAX_SIZE: u32 = 72;

/// The sizes "Bigger" and "Smaller" step through.
const STEPS: [u32; 18] = [6, 7, 8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 60, 72];

const CLOSE: &str = "{/size}";

/// A title or heading line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// Where the line starts.
    pub start: usize,
    /// Position of the first `#`.
    pub marker: usize,
    /// Position just after the `# `.
    pub text: usize,
    /// Where the line ends.
    pub end: usize,
    /// 1 for a title, 2 for a heading, 3 for a small heading.
    pub level: u8,
}

/// Words with their own size: `{size 24}` from `start` to `text`, the words, `{/size}` from `text_end` to `end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sized {
    pub start: usize,
    pub text: usize,
    pub text_end: usize,
    pub end: usize,
    pub size: u32,
}

/// A changed text, and what should be highlighted in it (or where the cursor goes, if both are the same).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

/// How much bigger than normal text a heading of this level is (0 is normal text).
pub fn heading_scale(level: u8) -> f64 {
    match level {
        1 => 1.8,
        2 => 1.45,
        3 => 1.2,
        _ => 1.0,
    }
}

/// Reads a size someone typed, such as `24` or `24 pt`.
pub fn parse_size(typed: &str) -> Option<u32> {
    let number = typed.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == '.').trim();
    number.parse().ok().filter(|n| (MIN_SIZE..=MAX_SIZE).contains(n))
}

fn starts_with(chars: &[char], at: usize, what: &str) -> bool {
    what.chars().enumerate().all(|(i, c)| chars.get(at + i) == Some(&c))
}

/// The size and length of a `{size 24}` at `at`.
fn opening(chars: &[char], at: usize) -> Option<(u32, usize)> {
    if !starts_with(chars, at, "{size ") {
        return None;
    }
    let digits: String = chars[at + 6..].iter().take(3).take_while(|c| c.is_ascii_digit()).collect();
    let end = at + 6 + digits.len();
    let size = digits.parse().ok().filter(|n| (MIN_SIZE..=MAX_SIZE).contains(n))?;
    (chars.get(end) == Some(&'}')).then_some((size, end + 1 - at))
}

/// Every `{size N}…{/size}` in a text. The words may run over several lines.
/// A `{size N}` that is never closed, or one inside a link, is ordinary text.
pub fn find_sizes(text: &str) -> Vec<Sized> {
    if !text.contains("{size ") {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let links = find_links(text);
    let mut out = Vec::new();
    let mut open: Option<(usize, usize, u32)> = None;
    let mut link = 0;
    let mut i = 0;
    while i < chars.len() {
        while links.get(link).is_some_and(|l| l.end <= i) {
            link += 1;
        }
        if let Some(l) = links.get(link).filter(|l| l.start <= i) {
            i = l.end;
        } else if chars[i] != '{' {
            i += 1;
        } else if let Some((size, len)) = opening(&chars, i) {
            open = Some((i, i + len, size));
            i += len;
        } else if starts_with(&chars, i, CLOSE) {
            let end = i + CLOSE.len();
            if let Some((start, words, size)) = open.take() {
                out.push(Sized { start, text: words, text_end: i, end, size });
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Every title and heading line in a text.
pub fn find_headings(text: &str) -> Vec<Heading> {
    headings_after(text, &find_sizes(text))
}

/// The headings, when the sizes are already known: a size marker in front of the `#` doesn't count.
pub fn headings_after(text: &str, sizes: &[Sized]) -> Vec<Heading> {
    let mut markers = sizes.iter().flat_map(|s| [(s.start, s.text), (s.text_end, s.end)]).peekable();
    let mut out = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        let end = start + chars.len();
        let mut marker = start;
        while let Some(&(a, b)) = markers.peek() {
            if a > marker {
                break;
            }
            marker = marker.max(b);
            markers.next();
        }
        if marker <= end {
            let rest = &chars[marker - start..];
            let level = rest.iter().take_while(|&&c| c == '#').count();
            let spaces = rest[level..].iter().take_while(|&&c| c == ' ').count();
            if (1..=3).contains(&level) && spaces > 0 {
                out.push(Heading { start, marker, text: marker + level + spaces, end, level: level as u8 });
            }
        }
        start = end + 1;
    }
    out
}

/// A text without its `{size N}` and `{/size}` markers, for searching.
pub fn without_size_markers(text: &str) -> String {
    if !text.contains("{size ") {
        return text.to_string();
    }
    Styled::read(text).chars.into_iter().collect()
}

/// A line without the `#` that makes it a heading, for showing in a list.
pub fn without_heading_marker(line: &str) -> &str {
    let rest = line.trim_start_matches('#');
    if (1..=3).contains(&(line.len() - rest.len())) && rest.starts_with(' ') { rest.trim_start() } else { line }
}

/// A text with its size markers taken out, and the size of each character beside it.
struct Styled {
    chars: Vec<char>,
    sizes: Vec<Option<u32>>,
}

impl Styled {
    fn read(text: &str) -> Styled {
        let chars: Vec<char> = text.chars().collect();
        let mut out = Styled { chars: Vec::with_capacity(chars.len()), sizes: Vec::with_capacity(chars.len()) };
        let mut at = 0;
        for s in find_sizes(text) {
            out.push(&chars[at..s.start], None);
            out.push(&chars[s.text..s.text_end], Some(s.size));
            at = s.end;
        }
        out.push(&chars[at..], None);
        out
    }

    fn push(&mut self, chars: &[char], size: Option<u32>) {
        self.chars.extend_from_slice(chars);
        self.sizes.resize(self.chars.len(), size);
    }

    fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Writes the text with its markers. `start` and `end` are positions in `chars`,
    /// and come back as the matching positions in the new text.
    fn write(mut self, start: usize, end: usize) -> Edited {
        let n = self.chars.len();
        // A `#` only counts at the very start of its line, so no marker may come before it.
        for h in find_headings(&self.text()) {
            self.sizes[h.start.saturating_sub(1)..h.text].fill(None);
        }
        // Keep the markers on the lines of the words they are for.
        for i in 0..n {
            if self.chars[i] == '\n' && (i == 0 || self.sizes[i - 1] != self.sizes[i]) {
                self.sizes[i] = None;
            }
        }
        for i in (0..n).rev() {
            if self.chars[i] == '\n' && (i + 1 == n || self.sizes[i + 1] != self.sizes[i]) {
                self.sizes[i] = None;
            }
        }
        let mut out: Vec<char> = Vec::with_capacity(n + 32);
        let (mut new_start, mut new_end) = (0, 0);
        let mut size = None;
        let mut skip_to = 0;
        for i in 0..=n {
            if i == end {
                new_end = out.len();
            }
            let next = self.sizes.get(i).copied().flatten();
            if next != size {
                if size.is_some() {
                    out.extend(CLOSE.chars());
                }
                if let Some(s) = next {
                    out.extend(format!("{{size {s}}}").chars());
                }
                size = next;
            }
            if i == start {
                new_start = out.len();
            }
            // Half a pair of markers, left over from editing by hand, would end or restart
            // the size in the wrong place, so it isn't kept inside sized words.
            if let (Some(_), true) = (size, i >= skip_to) {
                let len = opening(&self.chars, i)
                    .map_or(if starts_with(&self.chars, i, CLOSE) { CLOSE.len() } else { 0 }, |(_, len)| len);
                if self.sizes[i..i + len].iter().all(|s| *s == size) {
                    skip_to = i + len;
                }
            }
            if let (Some(&c), true) = (self.chars.get(i), i >= skip_to) {
                out.push(c);
            }
        }
        Edited { text: out.into_iter().collect(), start: new_start, end: new_end.max(new_start) }
    }
}

/// Where a position ends up once the size markers are taken out.
fn position_in_styled(sizes: &[Sized], pos: usize) -> usize {
    let hidden: usize = sizes
        .iter()
        .flat_map(|s| [(s.start, s.text), (s.text_end, s.end)])
        .map(|(a, b)| pos.min(b).saturating_sub(a))
        .sum();
    pos - hidden
}

/// Changes the size of the highlighted text from `start` to `end`.
/// `new_size` gets each character's size (`None`: normal) and its heading level.
/// Links and bookmarks are never cut in two.
fn resize(text: &str, start: usize, end: usize, new_size: impl Fn(Option<u32>, u8) -> Option<u32>) -> Edited {
    let sizes = find_sizes(text);
    let mut styled = Styled::read(text);
    let (mut a, mut b) = (position_in_styled(&sizes, start), position_in_styled(&sizes, end));
    let plain = styled.text();
    let links = find_links(&plain).into_iter().map(|l| (l.start, l.end));
    let marks = bookmarks::find(&plain).into_iter().map(|m| (m.start, m.end));
    for (from, to) in links.chain(marks) {
        if a < to && b > from {
            (a, b) = (a.min(from), b.max(to));
        }
    }
    let mut levels = vec![0; styled.chars.len()];
    for h in find_headings(&plain) {
        levels[h.start..h.end].fill(h.level);
    }
    for (size, level) in styled.sizes[a..b].iter_mut().zip(&levels[a..b]) {
        *size = new_size(*size, *level);
    }
    styled.write(a, b)
}

/// The word around `pos`, if `pos` is between two of its letters.
fn word_around(chars: &[char], pos: usize) -> Option<(usize, usize)> {
    let is_word = |c: &char| c.is_alphanumeric();
    if pos == 0 || !chars.get(pos - 1).is_some_and(is_word) || !chars.get(pos).is_some_and(is_word) {
        return None;
    }
    let start = pos - chars[..pos].iter().rev().take_while(|c| is_word(c)).count();
    let end = pos + chars[pos..].iter().take_while(|c| is_word(c)).count();
    Some((start, end))
}

/// Gives the highlighted text the size `size` (`None`: the normal size). With nothing
/// highlighted, it is for the word the cursor is in, or else for what is typed next.
pub fn set_size(text: &str, start: usize, end: usize, size: Option<u32>) -> Edited {
    change_size(text, start, end, |_, _| size)
}

/// Makes the highlighted text one step bigger or smaller. `normal` is the size of normal text.
/// With nothing highlighted, it works like `set_size`.
pub fn step_size(text: &str, start: usize, end: usize, bigger: bool, normal: f64) -> Edited {
    change_size(text, start, end, |size, level| {
        let own = (normal * heading_scale(level)).round() as u32;
        let now = size.unwrap_or(own);
        let next = if bigger {
            STEPS.iter().find(|&&s| s > now).copied().unwrap_or(MAX_SIZE)
        } else {
            STEPS.iter().rev().find(|&&s| s < now).copied().unwrap_or(MIN_SIZE)
        };
        (next != own).then_some(next)
    })
}

fn change_size(text: &str, start: usize, end: usize, new_size: impl Fn(Option<u32>, u8) -> Option<u32>) -> Edited {
    if start < end {
        return resize(text, start, end, new_size);
    }
    let sizes = find_sizes(text);
    let chars: Vec<char> = text.chars().collect();
    let pos = bookmarks::insert_position(text, start.min(chars.len()));
    if let Some((a, b)) = word_around(&chars, pos) {
        let done = resize(text, a, b, new_size);
        let cursor = done.start + (pos - a);
        return Edited { start: cursor, end: cursor, ..done };
    }
    // For what is typed next: put the cursor between new markers, or for the
    // normal size between the words before and after it.
    let level = find_headings(text).iter().find(|h| h.start <= pos && pos <= h.end).map_or(0, |h| h.level);
    let around = sizes.iter().find(|s| s.text <= pos && pos <= s.text_end);
    let now = around.map(|s| s.size);
    let wanted = new_size(now, level);
    if wanted == now {
        return Edited { text: text.to_string(), start: pos, end: pos };
    }
    let string = |from: usize, to: usize| chars[from..to].iter().collect::<String>();
    let (from, to) = around.map_or((pos, pos), |s| (s.start, s.end));
    let mut new = string(0, from);
    let piece = |new: &mut String, words: String| {
        if let (Some(size), false) = (now, words.is_empty()) {
            new.push_str(&format!("{{size {size}}}{words}{CLOSE}"));
        }
    };
    if let Some(s) = around {
        piece(&mut new, string(s.text, pos));
    }
    if let Some(size) = wanted {
        new.push_str(&format!("{{size {size}}}"));
    }
    let cursor = new.chars().count();
    if wanted.is_some() {
        new.push_str(CLOSE);
    }
    if let Some(s) = around {
        piece(&mut new, string(pos, s.text_end));
    }
    new.push_str(&string(to, chars.len()));
    Edited { text: new, start: cursor, end: cursor }
}

/// Makes the lines from `start` to `end` a title (1), heading (2), small heading (3) or
/// normal text (0). Sizes set by hand on those lines are taken off, so the line looks as chosen.
pub fn set_heading(text: &str, start: usize, end: usize, level: u8) -> Edited {
    let sizes = find_sizes(text);
    let old = Styled::read(text);
    let (a, b) = (position_in_styled(&sizes, start), position_in_styled(&sizes, end));
    let headings = find_headings(&old.text());
    // Highlighting whole lines leaves the end at the start of the next line, which isn't meant.
    let last = if b > a && old.chars[b - 1] == '\n' { b - 1 } else { b };
    let several = old.chars[a..last].contains(&'\n');

    let mut new = Styled { chars: Vec::new(), sizes: Vec::new() };
    let (mut new_a, mut new_b) = (0, 0);
    let mut at = 0;
    loop {
        let line_end = old.chars[at..].iter().position(|&c| c == '\n').map_or(old.chars.len(), |p| at + p);
        let chosen = at <= last && line_end >= a;
        let mut words = at;
        if chosen {
            words = headings.iter().find(|h| h.start == at).map_or(at, |h| h.text);
            let blank = old.chars[words..line_end].iter().all(|c| c.is_whitespace());
            if level > 0 && !(blank && several) {
                let marker: Vec<char> = "#".repeat(level.into()).chars().chain([' ']).collect();
                new.push(&marker, None);
            }
        }
        let shifted = new.chars.len();
        for (old_pos, new_pos) in [(a, &mut new_a), (b, &mut new_b)] {
            if (at..=line_end).contains(&old_pos) {
                *new_pos = shifted + old_pos.saturating_sub(words);
            }
        }
        for i in words..line_end {
            new.push(&old.chars[i..i + 1], if chosen { None } else { old.sizes[i] });
        }
        if line_end == old.chars.len() {
            break;
        }
        new.push(&['\n'], old.sizes[line_end]);
        at = line_end + 1;
    }
    new.write(new_a, new_b)
}

/// The marks that are left out of sight, in order: the `# ` of titles, `{size 24}`, `{/size}`
/// `{#bookmarks}`, and what is around the words of a link. The `#` of a title without words
/// yet is not one of them.
pub fn marks(text: &str) -> Vec<(usize, usize)> {
    let sizes = find_sizes(text);
    let mut out: Vec<(usize, usize)> = sizes.iter().flat_map(|s| [(s.start, s.text), (s.text_end, s.end)]).collect();
    out.extend(bookmarks::find(text).into_iter().map(|b| (b.start, b.end)));
    out.extend(find_links(text).into_iter().flat_map(|l| [(l.start, l.words.0), (l.words.1, l.end)]));
    out.sort_unstable();
    let titles: Vec<(usize, usize)> = headings_after(text, &sizes)
        .into_iter()
        .filter(|h| past_marks(&out, h.text) < h.end)
        .map(|h| (h.marker, h.text))
        .collect();
    out.extend(titles);
    out.sort_unstable();
    out
}

/// `pos`, or the end of the marks that start right there or that it is inside.
fn past_marks(marks: &[(usize, usize)], mut pos: usize) -> usize {
    let first = marks.partition_point(|&(_, end)| end <= pos);
    for &(start, end) in &marks[first..] {
        if start > pos {
            break;
        }
        pos = end;
    }
    pos
}

/// `pos`, or the start of the marks that end right there or that it is inside.
fn before_marks(marks: &[(usize, usize)], mut pos: usize) -> usize {
    let last = marks.partition_point(|&(start, _)| start < pos);
    for &(start, end) in marks[..last].iter().rev() {
        if end < pos {
            break;
        }
        pos = start;
    }
    pos
}

/// True if there is nothing but marks from `start` to `end`.
pub fn only_marks(text: &str, start: usize, end: usize) -> bool {
    past_marks(&marks(text), start) >= end
}

fn line_start(chars: &[char], pos: usize) -> usize {
    chars[..pos].iter().rposition(|&c| c == '\n').map_or(0, |p| p + 1)
}

/// Where typed text goes when the cursor is at `pos` and marks are out of sight: never
/// inside a mark or before the `#` of a title. Enter in front of the first word of a line
/// goes in front of the line's marks, so they stay with the words.
pub fn typing_position(text: &str, pos: usize, typed: &str) -> usize {
    let marks = marks(text);
    if typed == "\n" {
        let chars: Vec<char> = text.chars().collect();
        let start = line_start(&chars, pos.min(chars.len()));
        if before_marks(&marks, pos) <= start {
            return start;
        }
    }
    let pos = marks.iter().find(|&&(start, end)| start < pos && pos < end).map_or(pos, |&(_, end)| end);
    // Beside a link, not in it: that could make it a link to something else.
    let pos = find_links(text).iter().fold(pos, |pos, l| {
        if pos == l.words.0 { l.start } else if pos == l.words.1 { l.end } else { pos }
    });
    find_headings(text).iter().find(|h| h.start <= pos && pos < h.text).map_or(pos, |h| h.text)
}

/// What to delete, and what to put in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deletion {
    pub start: usize,
    pub end: usize,
    pub put_back: String,
}

/// What deleting from `start` to `end` should do when marks are out of sight, with the
/// cursor at `cursor`. `None`: nothing at all.
///
/// Backspace and Delete step over a mark to the letter behind it, and Backspace at the
/// start of a title makes it normal text. Deleting words never leaves half a pair of
/// size marks behind, or a `#` in the middle of a line.
pub fn deletion(text: &str, start: usize, end: usize, cursor: usize) -> Option<Deletion> {
    let chars: Vec<char> = text.chars().collect();
    let marks = marks(text);
    let sizes = find_sizes(text);
    let headings = headings_after(text, &sizes);
    let (mut a, mut b) = (start, end);

    if past_marks(&marks, a) >= b {
        // A key press that landed on a mark.
        if cursor >= b {
            let behind = before_marks(&marks, b);
            if let Some(h) = headings.iter().find(|h| h.marker >= behind && h.marker < b) {
                return Some(Deletion { start: h.marker, end: h.text, put_back: String::new() });
            }
            (a, b) = (behind.checked_sub(1)?, behind);
        } else {
            a = past_marks(&marks, a);
            b = a + 1;
            if b > chars.len() {
                return None;
            }
        }
    } else if !chars[a..b].contains(&'\n') {
        // Words within a line: the marks around them stay.
        a = past_marks(&marks, a);
        b = before_marks(&marks, b);
    } else {
        for &(from, to) in &marks {
            if from < a && a < to {
                a = from;
            }
            if from < b && b < to {
                b = to;
            }
        }
        // From the first word of a line on: the line's own marks go too.
        let line = line_start(&chars, a);
        if before_marks(&marks, a) <= line {
            a = line;
        }
    }
    if chars[a..b].contains(&'\n') {
        let line = line_start(&chars, b);
        if a == line_start(&chars, a) {
            // Whole lines: the next line keeps its marks.
            if before_marks(&marks, b) <= line {
                b = line;
            }
        } else if let Some(h) = headings.iter().find(|h| h.start <= b && b < h.text) {
            b = h.text; // the title is joined to the line before it
        }
    }
    // A link without words is no link: its marks go too.
    let links = find_links(text);
    for l in &links {
        if a <= l.words.0 && l.words.1 <= b {
            (a, b) = (a.min(l.start), b.max(l.end));
        }
    }
    let mut left = Vec::new();
    let pairs = sizes.iter().map(|s| [(s.start, s.text), (s.text_end, s.end)]);
    for [open, close] in pairs.chain(links.iter().map(|l| [(l.start, l.words.0), (l.words.1, l.end)])) {
        let opening = a <= open.0 && open.1 <= b;
        let closing = a <= close.0 && close.1 <= b;
        if opening != closing {
            left.push(if opening { open } else { close });
        }
    }
    left.sort_unstable();
    let put_back = left.into_iter().flat_map(|(from, to)| &chars[from..to]).collect();
    Some(Deletion { start: a, end: b, put_back })
}

/// The heading level of the line at `pos` (0: normal text).
#[cfg(test)]
fn level_at(text: &str, pos: usize) -> u8 {
    find_headings(text).iter().find(|h| h.start <= pos && pos <= h.end).map_or(0, |h| h.level)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs an edit on a text where `|` marks both ends of the highlight (or the cursor),
    /// and gives the result written the same way.
    fn run(marked: &str, edit: impl Fn(&str, usize, usize) -> Edited) -> String {
        let parts: Vec<&str> = marked.split('|').collect();
        let start = parts[0].chars().count();
        let end = if parts.len() == 3 { start + parts[1].chars().count() } else { start };
        let done = edit(&parts.concat(), start, end);
        let mut out: Vec<char> = done.text.chars().collect();
        if done.end > done.start {
            out.insert(done.end, '|');
        }
        out.insert(done.start, '|');
        out.into_iter().collect()
    }
    fn size(marked: &str, size: u32) -> String {
        run(marked, |t, a, b| set_size(t, a, b, Some(size)))
    }
    fn normal(marked: &str) -> String {
        run(marked, |t, a, b| set_size(t, a, b, None))
    }
    fn heading(marked: &str, level: u8) -> String {
        run(marked, |t, a, b| set_heading(t, a, b, level))
    }

    #[test]
    fn headings_are_lines_that_start_with_one_to_three_hashes_and_a_space() {
        let found = find_headings("# Café\ntext\n## Oven times\n### x");
        let short: Vec<_> = found.iter().map(|h| (h.start, h.text, h.end, h.level)).collect();
        assert_eq!(short, [(0, 2, 6, 1), (12, 15, 25, 2), (26, 30, 31, 3)]);
        for no in ["#tag", "C# notes", " # indented", "#### four", "#", "", "{#Bookmark} x"] {
            assert!(find_headings(no).is_empty(), "{no:?} is not a heading");
        }
        assert_eq!(find_headings("# ").len(), 1, "a title that is still empty");
    }

    #[test]
    fn sizes_are_found_with_character_positions() {
        let found = find_sizes("Café {size 24}big{/size} end");
        assert_eq!(found, [Sized { start: 5, text: 14, text_end: 17, end: 24, size: 24 }]);
        assert_eq!(find_sizes("{size 8}two\nlines{/size}{size 72}x{/size}").len(), 2);
    }

    #[test]
    fn text_that_only_looks_like_a_size_is_ignored() {
        for no in ["{size 24}never closed", "{size 5}a{/size}", "{size 73}a{/size}", "{size}a{/size}",
                   "{size 2x}a{/size}", "{size 1000}a{/size}", "a{/size}", "[[{size 24}a]] b{/size}", "{size "] {
            assert!(find_sizes(no).is_empty(), "{no:?} has no size");
        }
        let found = find_sizes("{size 24}open {size 30}b{/size}{/size}");
        assert_eq!(found.iter().map(|s| s.size).collect::<Vec<_>>(), [30]);
    }

    #[test]
    fn highlighted_words_get_a_size_and_stay_highlighted() {
        assert_eq!(size("some |big| words", 24), "some {size 24}|big|{/size} words");
        assert_eq!(size("some {size 24}|big|{/size} words", 36), "some {size 36}|big|{/size} words");
        assert_eq!(size("some |{size 24}big{/size}| words", 36), "some {size 36}|big|{/size} words");
        assert_eq!(size("{size 24}one |two| three{/size}", 12),
                   "{size 24}one {/size}{size 12}|two|{/size}{size 24} three{/size}");
        assert_eq!(size("|é [[Li|nk]] x", 20), "{size 20}|é [[Link]]|{/size} x");
    }

    #[test]
    fn normal_size_takes_the_markers_away() {
        assert_eq!(normal("some {size 24}|big|{/size} words"), "some |big| words");
        assert_eq!(normal("{size 24}one |two|{/size}"), "{size 24}one {/size}|two|");
        assert_eq!(normal("|nothing| here"), "|nothing| here");
    }

    #[test]
    fn several_lines_can_be_sized_together_without_breaking_a_heading() {
        assert_eq!(size("|a\nb\n|c", 20), "{size 20}|a\nb{/size}\n|c");
        assert_eq!(size("|a\n# T\nb|", 20), "{size 20}|a{/size}\n# {size 20}T\nb|{/size}");
        let done = size("|# T|", 20);
        assert_eq!(find_headings(&done.replace('|', "")).len(), 1);
    }

    #[test]
    fn with_nothing_highlighted_the_word_or_the_next_typing_gets_the_size() {
        assert_eq!(size("some wo|rds here", 24), "some {size 24}wo|rds{/size} here");
        assert_eq!(size("end |", 24), "end {size 24}|{/size}");
        assert_eq!(size("{size 24}|{/size}", 30), "{size 30}|{/size}");
        assert_eq!(size("{size 24}big|{/size}", 30), "{size 24}big{/size}{size 30}|{/size}");
        assert_eq!(normal("{size 24}big|{/size} x"), "{size 24}big{/size}| x");
        assert_eq!(normal("{size 24}a |- b{/size}"), "{size 24}a {/size}|{size 24}- b{/size}");
        assert_eq!(normal("{size 24}|{/size}"), "|");
        assert_eq!(size("|# Title", 24), "# {size 24}|{/size}Title");
    }

    #[test]
    fn bigger_and_smaller_step_from_the_size_each_part_has() {
        let bigger = |t: &str| run(t, |t, a, b| step_size(t, a, b, true, 12.0));
        let smaller = |t: &str| run(t, |t, a, b| step_size(t, a, b, false, 12.0));
        assert_eq!(bigger("|a|"), "{size 14}|a|{/size}");
        assert_eq!(smaller("{size 14}|a|{/size}"), "|a|", "back at normal, the markers go");
        assert_eq!(bigger("|a{size 24}b{/size}|"), "{size 14}|a{/size}{size 28}b|{/size}");
        assert_eq!(bigger("# |T|"), "# {size 24}|T|{/size}", "a title starts at 22");
        assert_eq!(bigger("{size 72}|a|{/size}"), "{size 72}|a|{/size}");
        assert_eq!(smaller("{size 6}|a|{/size}"), "{size 6}|a|{/size}");
    }

    #[test]
    fn a_line_becomes_a_title_and_normal_again() {
        assert_eq!(heading("My ti|tle\ntext", 1), "# My ti|tle\ntext");
        assert_eq!(heading("# My ti|tle", 2), "## My ti|tle");
        assert_eq!(heading("### My ti|tle", 0), "My ti|tle");
        assert_eq!(heading("|# My title", 0), "|My title");
        assert_eq!(heading("text\n|", 1), "text\n# |");
        assert_eq!(heading("{#Oven}Ov|en", 2), "## {#Oven}Ov|en");
    }

    #[test]
    fn highlighted_lines_become_headings_together_and_blank_ones_stay_blank() {
        assert_eq!(heading("|one\n\ntwo\n|three", 2), "## |one\n\n## two\n|three");
        assert_eq!(heading("|## one\n# two|", 0), "|one\ntwo|");
    }

    #[test]
    fn a_line_made_a_title_loses_its_own_sizes_but_other_lines_keep_theirs() {
        assert_eq!(heading("{size 10}Ti|tle\nmore{/size}", 1), "# Ti|tle\n{size 10}more{/size}");
    }

    #[test]
    fn a_title_inside_sized_text_is_still_a_title() {
        assert_eq!(level_at("{size 20}# T{/size}", 12), 1);
        assert_eq!(level_at("a{size 20}b\n{/size}## T", 19), 2);
        assert_eq!(heading("{size 20}# |T{/size}", 1), "# |T");
    }

    #[test]
    fn typed_sizes_are_read() {
        assert_eq!(parse_size(" 24 "), Some(24));
        assert_eq!(parse_size("24 pt"), Some(24));
        for bad in ["", "5", "73", "big", "-8", "12.5"] {
            assert_eq!(parse_size(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn words_are_shown_without_markers_in_lists() {
        assert_eq!(without_size_markers("a {size 24}big{/size} one"), "a big one");
        assert_eq!(without_heading_marker("## Oven"), "Oven");
        assert_eq!(without_heading_marker("#### x"), "#### x");
        assert_eq!(without_heading_marker("#tag"), "#tag");
    }

    #[test]
    fn half_a_pair_of_markers_does_not_stop_a_size_from_working() {
        assert_eq!(size("|a {size 8}b {/size}c {size 9}d|", 24), "{size 24}|a b c d|{/size}");
        assert_eq!(size("{size 8}|b|", 24), "{size 8}{size 24}|b|{/size}");
    }

    #[test]
    fn marks_are_the_hashes_the_sizes_and_the_bookmarks() {
        assert_eq!(marks("# {#Top}Cake {size 24}x{/size}"), [(0, 2), (2, 8), (13, 22), (23, 30)]);
        assert_eq!(marks("# "), [], "a title without words shows its #");
        assert_eq!(marks("# {#Top}"), [(2, 8)]);
        assert_eq!(marks("#tag {size 24}"), []);
        assert_eq!(marks("[[#Top]] [[#Top|Up]] [[Page]]"), [(0, 3), (6, 8), (9, 16), (18, 20), (21, 23), (27, 29)]);
    }

    /// Types `typed` where `|` is, with the marks out of sight.
    fn type_at(marked: &str, typed: &str) -> String {
        let pos = marked.split('|').next().unwrap().chars().count();
        let mut chars: Vec<char> = marked.replace('|', "").chars().collect();
        let at = typing_position(&chars.iter().collect::<String>(), pos, typed);
        chars.splice(at..at, typed.chars());
        chars.into_iter().collect()
    }

    #[test]
    fn typing_never_breaks_a_mark() {
        assert_eq!(type_at("|# Title", "x"), "# xTitle");
        assert_eq!(type_at("#| Title", "x"), "# xTitle");
        assert_eq!(type_at("a {si|ze 24}b{/size}", "x"), "a {size 24}xb{/size}");
        assert_eq!(type_at("a|b", "x"), "axb");
        for before in ["|# {#Top}Title", "# |{#Top}Title", "# {#Top}|Title"] {
            assert_eq!(type_at(before, "\n"), "\n# {#Top}Title", "{before}: Enter puts an empty line above");
        }
        assert_eq!(type_at("# Ti|tle", "\n"), "# Ti\ntle");
    }

    #[test]
    fn typing_beside_a_link_does_not_change_it() {
        let link = "[[#Cake]]";
        let typed = |pos: usize| typing_position(&format!("a {link} b"), pos, "x");
        assert_eq!([typed(2), typed(5), typed(6), typed(9), typed(11)], [2, 2, 6, 11, 11]);
    }

    #[test]
    fn deleting_beside_and_in_a_link_keeps_it_a_link() {
        let gone = |a: usize, b: usize, cursor: usize| {
            let mut chars: Vec<char> = "a [[#Cake|Pie]] b".chars().collect();
            if let Some(d) = deletion(&chars.iter().collect::<String>(), a, b, cursor) {
                chars.splice(d.start..d.end, d.put_back.chars());
            }
            chars.into_iter().collect::<String>()
        };
        assert_eq!(gone(14, 15, 15), "a [[#Cake|Pi]] b", "Backspace behind the link");
        assert_eq!(gone(2, 3, 2), "a [[#Cake|ie]] b", "Delete in front of it");
        assert_eq!(gone(10, 13, 13), "a  b", "all its words");
        assert_eq!(gone(12, 17, 12), "a [[#Cake|Pi]]", "from inside the link on");
        assert_eq!(gone(0, 11, 0), "[[#Cake|ie]] b", "up to inside the link");
    }

    /// Deletes between two `|`, or with one `|` presses Backspace (`back`) or Delete there.
    fn delete(marked: &str, back: bool) -> String {
        let parts: Vec<&str> = marked.split('|').collect();
        let text = parts.concat();
        let at = parts[0].chars().count();
        let (a, b, cursor) = match parts.get(2) {
            Some(_) => (at, at + parts[1].chars().count(), at),
            None if back => (at - 1, at, at),
            None => (at, at + 1, at),
        };
        let mut chars: Vec<char> = text.chars().collect();
        if let Some(d) = deletion(&text, a, b, cursor) {
            chars.splice(d.start..d.end, d.put_back.chars());
        }
        chars.into_iter().collect()
    }

    #[test]
    fn backspace_and_delete_step_over_marks() {
        assert_eq!(delete("a {size 24}b{/size}|", true), "a {size 24}{/size}");
        assert_eq!(delete("a {size 24}|b{/size}", true), "a{size 24}b{/size}");
        assert_eq!(delete("a| {size 24}b{/size}", false), "a{size 24}b{/size}");
        assert_eq!(delete("a |{size 24}b{/size}", false), "a {size 24}{/size}");
        assert_eq!(delete("x {#Top}|y", true), "x{#Top}y");
        assert_eq!(delete("{#Top}|y", true), "{#Top}y", "nothing in front of it");
        assert_eq!(delete("y|{#Top}", false), "y{#Top}", "nothing behind it");
        assert_eq!(delete("|# Title", false), "# itle");
        assert_eq!(delete("ab|c", true), "ac");
    }

    #[test]
    fn backspace_at_the_start_of_a_title_makes_it_normal_text() {
        assert_eq!(delete("a\n## |Title", true), "a\nTitle");
        assert_eq!(delete("a\n# {#Top}|Title", true), "a\n{#Top}Title");
    }

    #[test]
    fn joining_and_removing_lines_treats_titles_right() {
        assert_eq!(delete("a\n|# Title", true), "aTitle");
        assert_eq!(delete("a|\n# {#Top}Title", false), "a{#Top}Title");
        assert_eq!(delete("a\n\n|# Title", true), "a\n# Title", "an empty line above goes, the title stays");
        assert_eq!(delete("# {#Top}|Title\n|# Next", false), "# Next");
        assert_eq!(delete("|a\n# |Next", false), "# Next");
        assert_eq!(delete("a|b\n# T|itle", false), "aitle");
    }

    #[test]
    fn replacing_the_words_of_a_title_keeps_the_title_and_its_bookmark() {
        assert_eq!(delete("|# {#Top}Title|", false), "# {#Top}");
        assert_eq!(delete("a |{size 24}big{/size}| b", false), "a {size 24}{/size} b");
    }

    #[test]
    fn deleting_part_of_sized_words_keeps_the_pair_of_marks() {
        assert_eq!(delete("a| b {size 24}c|d{/size}", false), "a{size 24}d{/size}");
        assert_eq!(delete("{size 24}a|b{/size} c| d", false), "{size 24}a{/size} d");
        assert_eq!(delete("{size 24}a|b{/size} {size 30}c|d{/size}", false), "{size 24}a{/size}{size 30}d{/size}");
        assert_eq!(delete("a| {size 24}b{/size} |c", false), "ac");
    }

    /// Whatever is deleted in some awkward texts, no words outside it are lost and no mark comes into sight.
    #[test]
    fn deleting_never_brings_marks_into_sight() {
        let seen = |text: &str| -> String {
            let marks = marks(text);
            text.chars().enumerate().filter(|(i, _)| !marks.iter().any(|&(a, b)| a <= *i && *i < b)).map(|(_, c)| c).collect()
        };
        for text in ["ab {size 20}c\nd{/size}\n# {#M}ef {size 9}g{/size}\n\n## h", "# a\n{#x}{#y}b\n{size 8}# c{/size}\nd",
                     "a [[#Bc|de]]\n# [[Fg]] {size 9}h[[#i]]{/size}{#M}j"] {
            let n = text.chars().count();
            for a in 0..n {
                for b in a + 1..=n {
                    for cursor in [a, b] {
                        let Some(d) = deletion(text, a, b, cursor) else { continue };
                        let mut chars: Vec<char> = text.chars().collect();
                        chars.splice(d.start..d.end, d.put_back.chars());
                        let new: String = chars.into_iter().collect();
                        let left = seen(&new);
                        assert!(!left.contains(['{', '}', '[', ']']), "{text:?} {a}..{b} -> {new:?}");
                        // A # may only be left as the start of a title that has no words now.
                        assert!(left.lines().all(|l| !l.contains('#') || l.trim_matches(['#', ' ']).is_empty()), "{text:?} {a}..{b} -> {new:?}");
                    }
                }
            }
        }
    }

    /// Tries every highlight in some awkward texts: only markers may change, never the words.
    #[test]
    fn no_edit_ever_loses_or_changes_words() {
        let texts = [
            "a {size 20}b\n# T {/size}x\n\n## [[L k]] {#M}y",
            "\n\n{size 9}\n{/size}{size 9}é{/size}\n",
            "{size 24}never closed\n### h{/size} {size 8} [[a{size 9}b{/size}",
            "# \n{size 30}{/size}\n#",
            "",
        ];
        let words = |t: &str| -> String {
            let plain = without_size_markers(t);
            plain.split('\n').map(without_heading_marker).collect::<Vec<_>>().join("\n").replace([' ', '#'], "")
                // Half a pair of markers isn't words.
                .replace("{/size}", "").replace("{size24}", "").replace("{size8}", "").replace("{size9}", "")
        };
        for text in texts {
            let n = text.chars().count();
            for a in 0..=n {
                for b in a..=n {
                    let edits = [
                        set_size(text, a, b, Some(24)),
                        set_size(text, a, b, None),
                        step_size(text, a, b, true, 11.0),
                        set_heading(text, a, b, 1),
                        set_heading(text, a, b, 0),
                    ];
                    for e in edits {
                        assert_eq!(words(&e.text), words(text), "{text:?} {a}..{b} -> {:?}", e.text);
                        assert!(e.start <= e.end && e.end <= e.text.chars().count(), "{text:?} {a}..{b}");
                    }
                }
            }
        }
    }
}
