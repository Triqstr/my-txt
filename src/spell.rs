//! Spell checking with the same Hunspell dictionaries LibreOffice and Firefox use
//! (Debian packages such as hunspell-en-us put them in /usr/share/hunspell).
//!
//! Words you add with "Add to dictionary" are kept in a plain text file,
//! one word per line: `~/.config/my-txt/words.txt`.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Folders searched for dictionaries, in order.
pub const DICT_DIRS: &[&str] = &["/usr/share/hunspell", "/usr/share/myspell/dicts", "/usr/share/myspell"];

/// Most suggestions shown for one word.
pub const MAX_SUGGESTIONS: usize = 8;

/// A word found in a text. Positions count characters, not bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Splits text into words to check.
///
/// A word is letters, with ' or ’ allowed between letters ("don't").
/// Words with digits or underscores (like "abc123"), web addresses, and
/// anything inside a [[link]], a {#bookmark} or a {size 24} are skipped.
pub fn words(text: &str) -> Vec<Word> {
    let chars: Vec<char> = text.chars().collect();
    let links = crate::storage::find_links(text).into_iter().map(|l| (l.start, l.end));
    let marks = crate::bookmarks::find(text).into_iter().map(|b| (b.start, b.end));
    let sizes = crate::format::find_sizes(text).into_iter().flat_map(|s| [(s.start, s.text), (s.text_end, s.end)]);
    let skip: Vec<(usize, usize)> = links.chain(marks).chain(sizes).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_word_char(chars[i]) {
            i += 1;
            continue;
        }
        // Take the whole run of non-space, non-punctuation characters first,
        // so "abc123" and "http://x" can be recognised and skipped.
        let start = i;
        while i < chars.len() && (is_word_char(chars[i]) || is_apostrophe(chars[i])) {
            i += 1;
        }
        let mut end = i;
        while end > start && is_apostrophe(chars[end - 1]) {
            end -= 1; // trailing ' is a quote mark, not part of the word
        }
        let token: String = chars[start..end].iter().collect();
        let in_link = skip.iter().any(|&(a, b)| start >= a && start < b);
        let in_address = i < chars.len() && (chars[i] == ':' || chars[i] == '@' || chars[i] == '.')
            && chars.get(i + 1).is_some_and(|c| c.is_alphanumeric() || *c == '/');
        // Right after / @ : (part of an address), or after a dot (a file type like ".txt").
        let after_address = start > 0
            && (chars[start - 1] == '.'
                || (matches!(chars[start - 1], '/' | '@' | ':') && start > 1 && !chars[start - 2].is_whitespace()));
        // Words in capitals, such as TXT or NASA, are usually abbreviations.
        let all_caps = token.chars().filter(|c| c.is_alphabetic()).count() >= 2
            && token.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
        let plain_word = token.chars().all(|c| c.is_alphabetic() || is_apostrophe(c))
            && token.chars().any(char::is_alphabetic);
        if plain_word && !in_link && !in_address && !after_address && !all_caps {
            out.push(Word { start, end, text: token });
        }
    }
    out
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '’'
}

/// Language codes of the dictionaries installed, such as ["de_DE", "en_US"].
pub fn available_languages() -> Vec<String> {
    available_in(DICT_DIRS.iter().map(Path::new))
}

fn available_in<'a>(dirs: impl Iterator<Item = &'a Path>) -> Vec<String> {
    let mut langs = BTreeSet::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("dic") && p.with_extension("aff").is_file() {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    // Skip extra files such as "hyph_en_US".
                    if !stem.starts_with("hyph") && !stem.starts_with("th_") {
                        langs.insert(stem.to_string());
                    }
                }
            }
        }
    }
    langs.into_iter().collect()
}

/// The language to use: the one chosen in Settings if installed, else the
/// computer's language (from $LANG, such as "en_US.UTF-8"), else English, else the first one.
pub fn pick_language(chosen: &str, available: &[String], lang_env: Option<&str>) -> Option<String> {
    let has = |l: &str| available.iter().find(|a| a.eq_ignore_ascii_case(l)).cloned();
    if !chosen.is_empty() {
        if let Some(l) = has(chosen) {
            return Some(l);
        }
    }
    if let Some(env) = lang_env {
        let code = env.split(['.', '@']).next().unwrap_or("");
        if let Some(l) = has(code) {
            return Some(l);
        }
        // "en_GB" not installed but "en_US" is: use another English.
        let base = code.split('_').next().unwrap_or("");
        if !base.is_empty() {
            if let Some(l) = available.iter().find(|a| a.split('_').next() == Some(base)) {
                return Some(l.clone());
            }
        }
    }
    has("en_US").or_else(|| available.first().cloned())
}

/// Reads a dictionary file, which may be in UTF-8 or an older 8-bit encoding.
fn read_dict_file(path: &Path, latin1: bool) -> io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(if latin1 {
        bytes.iter().map(|&b| b as char).collect()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn find_files(lang: &str) -> Option<(PathBuf, PathBuf)> {
    DICT_DIRS.iter().map(Path::new).find_map(|dir| {
        let aff = dir.join(format!("{lang}.aff"));
        let dic = dir.join(format!("{lang}.dic"));
        (aff.is_file() && dic.is_file()).then_some((aff, dic))
    })
}

/// A loaded dictionary plus your own added words.
pub struct Speller {
    pub language: String,
    dict: spellbook::Dictionary,
    personal_path: PathBuf,
}

impl Speller {
    /// Loads the dictionary for `language` and your own word list. Takes a moment,
    /// so do it off the main thread.
    pub fn load(language: &str, personal_path: &Path) -> Result<Speller, String> {
        let (aff_path, dic_path) =
            find_files(language).ok_or_else(|| format!("No {language} dictionary is installed"))?;
        Self::load_files(language, &aff_path, &dic_path, personal_path)
    }

    pub fn load_files(language: &str, aff_path: &Path, dic_path: &Path, personal_path: &Path) -> Result<Speller, String> {
        let raw = fs::read(aff_path).map_err(|e| e.to_string())?;
        let head = String::from_utf8_lossy(&raw[..raw.len().min(4000)]).to_ascii_uppercase();
        let latin1 = head.lines().any(|l| l.trim().starts_with("SET ISO8859") || l.trim().starts_with("SET ISO-8859"));
        let aff = read_dict_file(aff_path, latin1).map_err(|e| e.to_string())?;
        let dic = read_dict_file(dic_path, latin1).map_err(|e| e.to_string())?;
        let dict = spellbook::Dictionary::new(&aff, &dic)
            .map_err(|e| format!("The {language} dictionary could not be read: {e}"))?;
        let mut sp = Speller { language: language.to_string(), dict, personal_path: personal_path.to_path_buf() };
        if let Ok(text) = fs::read_to_string(personal_path) {
            for w in text.lines().map(str::trim).filter(|w| !w.is_empty()) {
                let _ = sp.dict.add(w);
            }
        }
        Ok(sp)
    }

    /// True if the word is spelled right (or is in your own list).
    pub fn check(&self, word: &str) -> bool {
        // Typographic apostrophes: check "don’t" as "don't".
        let w = word.replace('’', "'");
        self.dict.check(&w) || (w != word && self.dict.check(word))
    }

    /// Spelling suggestions, best first.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.dict.suggest(&word.replace('’', "'"), &mut out);
        out.truncate(MAX_SUGGESTIONS);
        out
    }

    /// Adds a word to your own list (saved straight away).
    pub fn add(&mut self, word: &str) -> io::Result<()> {
        let word = word.trim();
        if word.is_empty() || word.contains(char::is_whitespace) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Only single words can be added"));
        }
        self.dict.add(word).map_err(|e| io::Error::other(e.to_string()))?;
        let mut list: BTreeSet<String> = fs::read_to_string(&self.personal_path)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        list.insert(word.to_string());
        if let Some(dir) = self.personal_path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut text: String = list.into_iter().collect::<Vec<_>>().join("\n");
        text.push('\n');
        fs::write(&self.personal_path, text)
    }

    /// The misspelled words in a text.
    pub fn misspelled(&self, text: &str) -> Vec<Word> {
        words(text).into_iter().filter(|w| !self.check(&w.text)).collect()
    }
}

/// Where your own added words are kept (next to the settings file).
pub fn personal_path() -> PathBuf {
    crate::settings::config_path().with_file_name(
        if std::env::var_os("MYTXT_DIR").is_some_and(|d| !d.is_empty()) { ".words.txt" } else { "words.txt" },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // A tiny Hunspell dictionary, so the tests don't depend on what is installed.
    const AFF: &str = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwzESIANRTOLCDUGMPHBYFVKWZ'\n\
                       SFX S Y 1\nSFX S 0 s .\n";
    const DIC: &str = "7\nhello\nworld\ncat/S\ndog/S\ndon't\ncafé\nspell\n";

    fn speller(dir: &Path) -> Speller {
        let aff = dir.join("xx_XX.aff");
        let dic = dir.join("xx_XX.dic");
        fs::write(&aff, AFF).unwrap();
        fs::write(&dic, DIC).unwrap();
        Speller::load_files("xx_XX", &aff, &dic, &dir.join("words.txt")).unwrap()
    }

    fn texts(ws: &[Word]) -> Vec<&str> {
        ws.iter().map(|w| w.text.as_str()).collect()
    }

    #[test]
    fn bookmark_names_are_not_checked() {
        let found: Vec<String> = words("see {#Zzyzx recipie} here").into_iter().map(|w| w.text).collect();
        assert_eq!(found, ["see", "here"]);
    }

    #[test]
    fn words_are_found_with_character_positions() {
        let ws = words("Café, hello!");
        assert_eq!(ws[0], Word { start: 0, end: 4, text: "Café".into() });
        assert_eq!(ws[1], Word { start: 6, end: 11, text: "hello".into() });
    }

    #[test]
    fn apostrophes_inside_words_are_kept() {
        assert_eq!(texts(&words("don't stop 'quoted' John’s")), vec!["don't", "stop", "quoted", "John’s"]);
    }

    #[test]
    fn numbers_codes_links_and_addresses_are_skipped() {
        let ws = words("abc123 2026 snake_case [[Some Page]] see https://example.com and me@example.org ok");
        assert_eq!(texts(&ws), vec!["see", "and", "ok"]);
    }

    #[test]
    fn abbreviations_and_file_types_are_skipped() {
        assert_eq!(texts(&words("My TXT saves .txt files, NASA said. I am OK")), vec!["My", "saves", "files", "said", "I", "am"]);
    }

    #[test]
    fn misspelled_words_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let sp = speller(dir.path());
        let bad = sp.misspelled("hello wrold, cats and dogs! don't café");
        assert_eq!(texts(&bad), vec!["wrold", "and"]);
    }

    #[test]
    fn typographic_apostrophe_is_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let sp = speller(dir.path());
        assert!(sp.check("don’t"));
    }

    #[test]
    fn suggestions_are_offered() {
        let dir = tempfile::tempdir().unwrap();
        let sp = speller(dir.path());
        assert!(sp.suggest("wrold").contains(&"world".to_string()));
        assert!(sp.suggest("helo").contains(&"hello".to_string()));
    }

    #[test]
    fn added_words_are_remembered_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let mut sp = speller(dir.path());
        assert!(!sp.check("Sparky"));
        sp.add("Sparky").unwrap();
        sp.add("Triqstr").unwrap();
        assert!(sp.check("Sparky"));
        assert_eq!(fs::read_to_string(dir.path().join("words.txt")).unwrap(), "Sparky\nTriqstr\n");
        let again = speller(dir.path());
        assert!(again.check("Sparky") && again.check("Triqstr"));
        assert!(sp.add("two words").is_err());
    }

    #[test]
    fn latin1_dictionaries_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let aff = dir.path().join("ll.aff");
        let dic = dir.path().join("ll.dic");
        fs::write(&aff, b"SET ISO8859-1\n").unwrap();
        fs::write(&dic, b"1\ncaf\xe9\n").unwrap();
        let sp = Speller::load_files("ll", &aff, &dic, &dir.path().join("w.txt")).unwrap();
        assert!(sp.check("café"));
    }

    #[test]
    fn installed_dictionaries_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["en_US.aff", "en_US.dic", "de_DE.aff", "de_DE.dic", "hyph_en_US.dic", "fr_FR.dic"] {
            fs::write(dir.path().join(f), "").unwrap();
        }
        assert_eq!(available_in([dir.path()].into_iter()), vec!["de_DE", "en_US"]);
    }

    #[test]
    fn language_choice_falls_back_sensibly() {
        let avail = vec!["de_DE".to_string(), "en_US".to_string()];
        assert_eq!(pick_language("de_DE", &avail, Some("en_US.UTF-8")).as_deref(), Some("de_DE"));
        assert_eq!(pick_language("", &avail, Some("de_DE.UTF-8")).as_deref(), Some("de_DE"));
        assert_eq!(pick_language("", &avail, Some("en_GB.UTF-8")).as_deref(), Some("en_US"));
        assert_eq!(pick_language("fr_FR", &avail, Some("C")).as_deref(), Some("en_US"));
        assert_eq!(pick_language("", &[], Some("en_US.UTF-8")), None);
    }
}
