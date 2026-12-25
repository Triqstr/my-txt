//! Rules for "Copy highlighted text automatically": which keys highlight text,
//! and what is worth copying. The window part (gui.rs) asks these questions;
//! they are kept here so they can be tested without a window.

/// True when this key press highlights text: Shift with a key that moves the
/// cursor, or Ctrl+A / Ctrl+/ (select everything).
/// `key` is GTK's name for the key, such as "Left" or "KP_Home".
pub fn key_highlights(key: &str, ctrl: bool, shift: bool) -> bool {
    let moves_cursor = matches!(
        key.strip_prefix("KP_").unwrap_or(key),
        "Left" | "Right" | "Up" | "Down" | "Home" | "End" | "Page_Up" | "Page_Down"
    );
    (shift && moves_cursor) || (ctrl && matches!(key, "a" | "A" | "slash"))
}

/// Blank text (only spaces and empty lines) is not copied: highlighting it is
/// usually a slip, and it would replace something useful on the clipboard.
pub fn worth_copying(text: &str) -> bool {
    !text.trim().is_empty()
}

/// The line shown at the bottom of the window after copying.
pub fn copied_message(text: &str) -> String {
    match text.chars().count() {
        1 => "Copied 1 character".to_string(),
        n => format!("Copied {n} characters"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_with_a_cursor_key_highlights() {
        for key in ["Left", "Right", "Up", "Down", "Home", "End", "Page_Up", "Page_Down", "KP_Left", "KP_End"] {
            assert!(key_highlights(key, false, true), "Shift+{key}");
            assert!(key_highlights(key, true, true), "Ctrl+Shift+{key}");
            assert!(!key_highlights(key, false, false), "{key} alone only moves the cursor");
        }
    }

    #[test]
    fn ctrl_a_highlights_but_typing_and_undo_do_not() {
        assert!(key_highlights("a", true, false));
        assert!(key_highlights("A", true, false), "with Caps Lock on");
        assert!(!key_highlights("a", false, false));
        assert!(!key_highlights("A", false, true), "typing a capital A");
        assert!(!key_highlights("z", true, false), "undo");
        assert!(!key_highlights("Z", true, true), "redo");
        assert!(!key_highlights("v", true, false), "paste");
    }

    #[test]
    fn blank_text_is_not_copied() {
        assert!(!worth_copying(""));
        assert!(!worth_copying("  \n\t\n"));
        assert!(worth_copying(" a "));
        assert!(worth_copying("é"));
    }

    #[test]
    fn the_message_counts_letters_not_bytes() {
        assert_eq!(copied_message("é"), "Copied 1 character");
        assert_eq!(copied_message("café\n"), "Copied 5 characters");
    }
}
