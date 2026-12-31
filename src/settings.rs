//! The user's choices: fonts, dark mode, full screen.
//!
//! Stored as a small text file, one `key = value` per line, in
//! `~/.config/my-txt/settings.conf`. When `MYTXT_DIR` is set (for testing),
//! the file is kept inside that folder instead, as `.settings.conf`,
//! so testing never touches your real settings.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Smallest and largest font size the zoom keys allow, in points.
pub const MIN_SIZE: f64 = 6.0;
pub const MAX_SIZE: f64 = 72.0;

/// The highest number that can be chosen for backups to keep.
pub const MAX_BACKUPS: u32 = 999;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Font for the text you type, as a font name such as "DejaVu Sans Mono 12".
    /// Empty means the system's normal font.
    pub editor_font: String,
    /// Font for menus, buttons and the page list. Empty means the system's normal font.
    pub interface_font: String,
    pub dark_mode: bool,
    /// Open the window maximized (filling the screen, with the title bar and panel still shown).
    pub start_maximized: bool,
    /// Open in full screen (no title bar or panel).
    pub start_fullscreen: bool,
    /// Also offer test versions (GitHub pre-releases) when checking for updates.
    pub test_updates: bool,
    /// Underline misspelled words.
    pub spell_check: bool,
    /// Dictionary language such as "en_US". Empty means the computer's language.
    pub spell_language: String,
    /// Copy text to the clipboard as soon as it is highlighted.
    pub copy_on_highlight: bool,
    /// Show the marks of titles, sizes and bookmarks, such as `# ` and `{size 24}`, in the text.
    pub show_marks: bool,
    /// Make a backup of the notes on every day they have changed.
    pub auto_backup: bool,
    /// A second folder that gets a copy of each backup, such as one on another drive.
    /// Empty means no second copies.
    pub backup_copy_folder: String,
    /// Delete backups that are more than the two numbers below allow.
    pub delete_old_backups: bool,
    /// How many of the newest backups to keep (at least 1).
    pub keep_newest_backups: u32,
    /// For how many months to keep one backup of each month as well.
    pub keep_monthly_backups: u32,
    /// Give the notes to the Ward's TXT app on your phone when it asks (see sync.rs).
    pub phone_sync: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            editor_font: String::new(),
            interface_font: String::new(),
            dark_mode: false,
            start_maximized: false,
            start_fullscreen: false,
            test_updates: false,
            spell_check: true,
            spell_language: String::new(),
            copy_on_highlight: false,
            show_marks: false,
            auto_backup: true,
            backup_copy_folder: String::new(),
            delete_old_backups: true,
            keep_newest_backups: 14,
            keep_monthly_backups: 12,
            phone_sync: false,
        }
    }
}

/// Where the settings file lives.
pub fn config_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("MYTXT_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join(".settings.conf");
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
            home.join(".config")
        });
    config.join("my-txt").join("settings.conf")
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

impl Settings {
    /// Reads settings from text. Unknown keys and broken lines are skipped.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "editor_font" => s.editor_font = value.to_string(),
                "interface_font" => s.interface_font = value.to_string(),
                "dark_mode" => s.dark_mode = parse_bool(value).unwrap_or(s.dark_mode),
                "start_maximized" => s.start_maximized = parse_bool(value).unwrap_or(s.start_maximized),
                "start_fullscreen" => s.start_fullscreen = parse_bool(value).unwrap_or(s.start_fullscreen),
                "test_updates" => s.test_updates = parse_bool(value).unwrap_or(s.test_updates),
                "spell_check" => s.spell_check = parse_bool(value).unwrap_or(s.spell_check),
                "spell_language" => s.spell_language = value.to_string(),
                "copy_on_highlight" => s.copy_on_highlight = parse_bool(value).unwrap_or(s.copy_on_highlight),
                "show_marks" => s.show_marks = parse_bool(value).unwrap_or(s.show_marks),
                "auto_backup" => s.auto_backup = parse_bool(value).unwrap_or(s.auto_backup),
                "backup_copy_folder" => s.backup_copy_folder = value.to_string(),
                "phone_sync" => s.phone_sync = parse_bool(value).unwrap_or(s.phone_sync),
                "delete_old_backups" => s.delete_old_backups = parse_bool(value).unwrap_or(s.delete_old_backups),
                // A number that can't be read keeps the usual one, so a slip never deletes backups.
                "keep_newest_backups" => {
                    s.keep_newest_backups = value.parse().map_or(s.keep_newest_backups, |n: u32| n.clamp(1, MAX_BACKUPS))
                }
                "keep_monthly_backups" => {
                    s.keep_monthly_backups = value.parse().map_or(s.keep_monthly_backups, |n: u32| n.min(MAX_BACKUPS))
                }
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        format!(
            "# Ward's TXT settings\n\
             editor_font = {}\n\
             interface_font = {}\n\
             dark_mode = {}\n\
             start_maximized = {}\n\
             start_fullscreen = {}\n\
             test_updates = {}\n\
             spell_check = {}\n\
             spell_language = {}\n\
             copy_on_highlight = {}\n\
             show_marks = {}\n\
             auto_backup = {}\n\
             backup_copy_folder = {}\n\
             delete_old_backups = {}\n\
             keep_newest_backups = {}\n\
             keep_monthly_backups = {}\n\
             phone_sync = {}\n",
            one_line(&self.editor_font),
            one_line(&self.interface_font),
            self.dark_mode,
            self.start_maximized,
            self.start_fullscreen,
            self.test_updates,
            self.spell_check,
            one_line(&self.spell_language),
            self.copy_on_highlight,
            self.show_marks,
            self.auto_backup,
            one_line(&self.backup_copy_folder),
            self.delete_old_backups,
            self.keep_newest_backups,
            self.keep_monthly_backups,
            self.phone_sync
        )
    }

    /// Loads the settings file. A missing or unreadable file gives the defaults.
    pub fn load(path: &Path) -> Settings {
        fs::read_to_string(path).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    /// Saves the settings file, creating its folder if needed.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("conf.tmp");
        fs::write(&tmp, self.to_text())?;
        fs::rename(&tmp, path)
    }
}

fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ").trim().to_string()
}

/// A font split into the parts CSS needs.
#[derive(Debug, Clone, PartialEq)]
pub struct FontParts {
    pub family: String,
    /// Size in points; `None` keeps the normal size.
    pub size_pt: Option<f64>,
    /// 100 (thin) to 900 (black); 400 is normal, 700 bold.
    pub weight: i32,
    pub italic: bool,
}

/// CSS that sets a font on everything `selector` matches.
pub fn font_css(selector: &str, font: &FontParts) -> String {
    let family = font.family.replace('\\', "\\\\").replace('"', "\\\"");
    let mut css = format!("{selector} {{ font-family: \"{family}\";");
    if let Some(size) = font.size_pt {
        css.push_str(&format!(" font-size: {size}pt;"));
    }
    css.push_str(&format!(" font-weight: {};", font.weight));
    css.push_str(if font.italic { " font-style: italic;" } else { " font-style: normal;" });
    css.push_str(" }\n");
    css
}

/// A new font size after a zoom step, kept between MIN_SIZE and MAX_SIZE.
pub fn zoom(size_pt: f64, steps: i32) -> f64 {
    (size_pt + steps as f64).clamp(MIN_SIZE, MAX_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_system() {
        let s = Settings::default();
        assert_eq!(s.editor_font, "");
        assert_eq!(s.interface_font, "");
        assert!(!s.dark_mode);
        assert!(!s.start_maximized);
        assert!(!s.start_fullscreen);
        assert!(!s.test_updates);
        assert!(s.spell_check, "spell check is on unless turned off");
        assert_eq!(s.spell_language, "");
        assert!(!s.show_marks, "marks are out of sight unless asked for");
        assert!(!s.phone_sync, "nothing is shared on the network unless turned on");
        assert!(!s.copy_on_highlight, "automatic copying is off unless turned on");
    }

    #[test]
    fn an_older_settings_file_keeps_spell_check_on() {
        // Files written before spell check existed have no spell_check line.
        let s = Settings::parse("dark_mode = true\n");
        assert!(s.spell_check);
    }

    #[test]
    fn backups_are_on_unless_turned_off() {
        assert!(Settings::default().auto_backup);
        assert!(Settings::parse("dark_mode = true\n").auto_backup, "also with an older settings file");
        assert!(!Settings::parse("auto_backup = false\n").auto_backup);
        assert_eq!(Settings::default().backup_copy_folder, "");
    }

    #[test]
    fn a_slip_in_the_number_of_backups_never_deletes_them_all() {
        let numbers = |text: &str| {
            let s = Settings::parse(text);
            (s.keep_newest_backups, s.keep_monthly_backups)
        };
        assert_eq!(numbers(""), (14, 12), "also with an older settings file");
        assert_eq!(numbers("keep_newest_backups = 30\nkeep_monthly_backups = 0\n"), (30, 0));
        assert_eq!(numbers("keep_newest_backups = 0\n"), (1, 12));
        assert_eq!(numbers("keep_newest_backups = -5\nkeep_monthly_backups = lots\n"), (14, 12));
    }

    #[test]
    fn an_older_settings_file_leaves_automatic_copying_off() {
        assert!(!Settings::parse("dark_mode = true\n").copy_on_highlight);
        assert!(Settings::parse("copy_on_highlight = true\n").copy_on_highlight);
    }

    #[test]
    fn settings_survive_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/settings.conf");
        let s = Settings {
            editor_font: "DejaVu Sans Mono 14".into(),
            interface_font: "Noto Sans Bold 11".into(),
            dark_mode: true,
            start_maximized: true,
            start_fullscreen: true,
            test_updates: true,
            spell_check: false,
            spell_language: "de_DE".into(),
            copy_on_highlight: true,
            show_marks: true,
            auto_backup: false,
            backup_copy_folder: "/run/media/john/My drive/MyTXT-backups".into(),
            delete_old_backups: false,
            keep_newest_backups: 5,
            keep_monthly_backups: 0,
            phone_sync: true,
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        assert!(!dir.path().join("sub/settings.conf.tmp").exists());
    }

    #[test]
    fn missing_file_gives_defaults() {
        assert_eq!(Settings::load(Path::new("/nonexistent/my-txt/settings.conf")), Settings::default());
    }

    #[test]
    fn hand_edited_file_is_read_forgivingly() {
        let s = Settings::parse(
            "# comment\n\
             garbage line\n\
             unknown = 5\n\
             dark_mode = YES\n\
             start_fullscreen = maybe\n\
             editor_font =   Serif 20  \n",
        );
        assert!(s.dark_mode);
        assert!(!s.start_fullscreen); // "maybe" is not understood, so the default stays
        assert_eq!(s.editor_font, "Serif 20");
    }

    #[test]
    fn maximized_and_full_screen_are_separate_choices() {
        let s = Settings::parse("start_maximized = true\n");
        assert!(s.start_maximized);
        assert!(!s.start_fullscreen);
        let back = Settings::parse(&s.to_text());
        assert_eq!(back, s);
    }

    #[test]
    fn a_newline_in_a_font_name_cannot_break_the_file() {
        let s = Settings { editor_font: "Bad\nName 12".into(), ..Default::default() };
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.editor_font, "Bad Name 12");
    }

    #[test]
    fn font_css_has_family_size_weight_and_style() {
        let css = font_css(
            "textview.editor",
            &FontParts { family: "DejaVu Sans Mono".into(), size_pt: Some(14.0), weight: 700, italic: true },
        );
        assert_eq!(
            css,
            "textview.editor { font-family: \"DejaVu Sans Mono\"; font-size: 14pt; font-weight: 700; font-style: italic; }\n"
        );
    }

    #[test]
    fn font_css_escapes_quotes() {
        let css = font_css("window", &FontParts { family: "My \"Odd\" Font".into(), size_pt: None, weight: 400, italic: false });
        assert!(css.contains(r#"font-family: "My \"Odd\" Font";"#), "{css}");
        assert!(!css.contains("font-size"));
    }

    #[test]
    fn zoom_stays_in_range() {
        assert_eq!(zoom(12.0, 1), 13.0);
        assert_eq!(zoom(12.0, -1), 11.0);
        assert_eq!(zoom(6.0, -1), MIN_SIZE);
        assert_eq!(zoom(72.0, 3), MAX_SIZE);
    }
}
