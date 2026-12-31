//! The help text (HELP.md, built into the program) and the donate link.
//!
//! HELP.md uses a tiny part of Markdown: `# Title`, `## Heading`, `- bullet`,
//! and plain lines. The Help window shows it with those lines styled.
//! Every feature should be described in HELP.md; the tests below fail when a
//! keyboard shortcut or a Settings choice is missing from it.

/// The help text, as written in HELP.md at the top of the project.
pub const HELP_TEXT: &str = include_str!("../HELP.md");

/// Where the Donate button goes.
pub const DONATE_URL: &str = "https://ko-fi.com/futureflow";

/// One line of the help text, with its Markdown marker taken off.
#[derive(Debug, Clone, PartialEq)]
pub enum Line<'a> {
    Title(&'a str),
    Heading(&'a str),
    Bullet(&'a str),
    Text(&'a str),
    Blank,
}

/// Splits help text into styled lines.
pub fn parse(text: &str) -> Vec<Line<'_>> {
    text.lines()
        .map(|l| {
            let t = l.trim_end();
            if let Some(rest) = t.strip_prefix("## ") {
                Line::Heading(rest.trim())
            } else if let Some(rest) = t.strip_prefix("# ") {
                Line::Title(rest.trim())
            } else if let Some(rest) = t.strip_prefix("- ") {
                Line::Bullet(rest.trim())
            } else if t.trim().is_empty() {
                Line::Blank
            } else {
                Line::Text(t)
            }
        })
        .collect()
}

/// Turns a GTK shortcut such as `<Control>comma` into the way the help writes it (`Ctrl+,`).
/// Used by the tests, which check HELP.md against the shortcuts in gui.rs.
#[cfg_attr(not(test), allow(dead_code))]
pub fn accel_label(accel: &str) -> String {
    let mut out = String::new();
    let mut rest = accel;
    while let Some(after) = rest.strip_prefix('<') {
        let Some(end) = after.find('>') else { break };
        out.push_str(match &after[..end] {
            "Control" | "Primary" => "Ctrl+",
            "Alt" => "Alt+",
            "Shift" => "Shift+",
            other => other,
        });
        rest = &after[end + 1..];
    }
    let key = match rest {
        "comma" => ",".to_string(),
        "plus" => "Plus".to_string(),
        "minus" => "Minus".to_string(),
        "greater" => ">".to_string(),
        "less" => "<".to_string(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_string(),
    };
    out.push_str(&key);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's code, read at build time so the tests can see its shortcuts and settings.
    #[cfg(feature = "gui")]
    const GUI_SOURCE: &str = include_str!("gui.rs");

    /// The first shortcut of every `add_action("name", &["<Control>s", ...], ...)` in gui.rs.
    #[cfg(feature = "gui")]
    fn shortcuts_in_gui() -> Vec<String> {
        let mut found = Vec::new();
        for line in GUI_SOURCE.lines() {
            let Some(pos) = line.find("add_action(\"") else { continue };
            let Some(list) = line[pos..].find("&[\"") else { continue };
            let after = &line[pos + list + 3..];
            if let Some(end) = after.find('"') {
                found.push(accel_label(&after[..end]));
            }
        }
        found
    }

    /// Every `label("...")` placed in the Settings window.
    #[cfg(feature = "gui")]
    fn settings_labels_in_gui() -> Vec<String> {
        let mut found = Vec::new();
        for line in GUI_SOURCE.lines() {
            let Some(pos) = line.find("grid.attach(&label(\"") else { continue };
            let after = &line[pos + 20..];
            if let Some(end) = after.find('"') {
                found.push(after[..end].to_string());
            }
        }
        found
    }

    #[test]
    #[cfg(feature = "gui")]
    fn help_lists_every_keyboard_shortcut() {
        let keys = shortcuts_in_gui();
        assert!(keys.len() >= 10, "found only {keys:?}");
        for key in &keys {
            assert!(HELP_TEXT.contains(key.as_str()), "HELP.md does not mention the shortcut {key}");
        }
    }

    #[test]
    #[cfg(feature = "gui")]
    fn help_describes_every_setting() {
        let labels = settings_labels_in_gui();
        assert!(labels.len() >= 8, "found only {labels:?}");
        for label in &labels {
            assert!(HELP_TEXT.contains(label.as_str()), "HELP.md does not describe the setting \"{label}\"");
        }
    }

    #[test]
    fn help_mentions_the_main_features() {
        for words in [
            "[[Page name]]", "sub-page", "Back", "save", "Search", "Rename page", "Delete page",
            ".trash", "Empty trash", "Spell check", "Add to dictionary", "Dark mode", "Check for updates",
            "Get test versions", "full screen", "maximized", "Donate", DONATE_URL,
            "Open file", "Open With", "Ctrl+double-click", "Alt+double-click", "left margin", "right margin", "hide its sub-pages", "Links always work", "Tabs", "Ctrl+W",
            "Title", "Small heading", "Normal text", "{size 24}", "Normal size", "Other size", "Bigger", "Smaller", "Marks in the text", "Show or hide marks",
            "Place a bookmark here", "Link to a bookmark", "{#Name}", "[[#Name]]",
            "Import files", "Import .txt files", "Top of the list", "Google Docs", ".docx", "Headings become titles", "Import copies .txt files and Word documents", "Copy highlighted text",
            "another program", "Keep my text", "Use the other text", "Not now", "Latin-1",
            "Automatic backups", "Back up now", "MyTXT-backups", "Extra copy", "Choose folder", "Restore", "Open folder", "Stop extra copies", "Keep the newest", "One a month for",
            "Find and replace", "Replace with", "Replace all", "Match case", "Whole words", "Shift+Enter",
            "Phone sync", "Connect to my computer", "New code", "Sync now", "ufw allow 27815", "Phone can't connect?",
        ] {
            assert!(HELP_TEXT.contains(words), "HELP.md does not mention {words}");
        }
    }

    #[test]
    fn accel_labels_read_like_the_help() {
        assert_eq!(accel_label("<Control>s"), "Ctrl+S");
        assert_eq!(accel_label("<Control>comma"), "Ctrl+,");
        assert_eq!(accel_label("<Control>plus"), "Ctrl+Plus");
        assert_eq!(accel_label("<Alt>Left"), "Alt+Left");
        assert_eq!(accel_label("<Control>greater"), "Ctrl+>");
        assert_eq!(accel_label("F11"), "F11");
        assert_eq!(accel_label("F1"), "F1");
    }

    #[test]
    fn parse_styles_titles_headings_and_bullets() {
        let lines = parse("# Ward's TXT Help\n\n## Pages\n- New page\nPlain line\n  indented line");
        assert_eq!(
            lines,
            vec![
                Line::Title("Ward's TXT Help"),
                Line::Blank,
                Line::Heading("Pages"),
                Line::Bullet("New page"),
                Line::Text("Plain line"),
                Line::Text("  indented line"),
            ]
        );
    }

    #[test]
    fn help_starts_with_its_title() {
        assert_eq!(parse(HELP_TEXT).first(), Some(&Line::Title("Ward's TXT Help")));
    }
}
