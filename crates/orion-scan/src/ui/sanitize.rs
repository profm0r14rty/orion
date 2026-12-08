//! Visible rendering of untrusted text.
//!
//! File paths, matched snippets, repository names and URLs come from the code
//! being scanned and are therefore attacker-controlled. They can contain ANSI
//! escapes, terminal control characters, bidi overrides and zero-width
//! characters. [`safe_display`] replaces every one of those with a printable
//! escape so the text can be written to a terminal without changing what the
//! terminal does.
//!
//! Ordinary text is returned unchanged. Newlines become the two characters
//! `\n` so multi-line values cannot forge extra report rows, and
//! [`safe_display_truncated`] cuts to a display width with an ellipsis without
//! ever splitting a UTF-8 character.

use unicode_width::UnicodeWidthChar;

/// Render untrusted text with every dangerous character visible.
///
/// * C0 controls become caret notation (`ESC` → `^[`, `BEL` → `^G`).
/// * `DEL` becomes `^?`; C1 controls become `\xNN`.
/// * Bidi controls and zero-width characters become `\u{...}`.
/// * A line feed becomes the two characters `\n`.
///
/// The result contains no character for which [`char::is_control`] is true and
/// no bidi or zero-width character, while ordinary text passes through
/// unchanged.
#[must_use]
pub fn safe_display(text: &str) -> String {
    let mut visible = String::with_capacity(text.len());
    push_visible(text, &mut visible);
    visible
}

/// Like [`safe_display`], but cut to `max_width` display columns.
///
/// When truncation happens the result ends in `…` and its display width is at
/// most `max_width`, including the ellipsis. A width of zero yields an empty
/// string. The cut is made between characters, never inside a UTF-8 sequence.
#[must_use]
pub fn safe_display_truncated(text: &str, max_width: usize) -> String {
    let visible = safe_display(text);
    truncate(&visible, max_width)
}

/// Push the printable rendering of `text` onto `out`.
fn push_visible(text: &str, out: &mut String) {
    for character in text.chars() {
        match character {
            '\n' => out.push_str("\\n"),
            '\u{00}'..='\u{1F}' => push_caret(character, out),
            '\u{7F}' => out.push_str("^?"),
            '\u{80}'..='\u{9F}' => out.push_str(&format!("\\x{:02x}", u32::from(character))),
            '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}' => out.push_str(&format!("\\u{{{:04x}}}", u32::from(character))),
            other => out.push(other),
        }
    }
}

/// Render one C0 control in caret notation (`^@` through `^_`).
fn push_caret(character: char, out: &mut String) {
    let code = u32::from(character);
    let letter = char::from_u32(code + 0x40).unwrap_or('?');
    out.push('^');
    out.push(letter);
}

/// Trim `text` to `max_width` display columns, adding `…` when cut.
fn truncate(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }

    // Reserve one column for the ellipsis.
    let budget = max_width - 1;
    let mut truncated = String::with_capacity(max_width);
    let mut used = 0;
    for character in text.chars() {
        let width = character.width().unwrap_or(0);
        if used + width > budget {
            break;
        }
        truncated.push(character);
        used += width;
    }
    truncated.push('…');
    truncated
}

/// Display width of `text` in terminal columns.
fn display_width(text: &str) -> usize {
    text.chars()
        .map(|character| character.width().unwrap_or(0))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::{safe_display, safe_display_truncated};
    use proptest::prelude::*;
    use unicode_width::UnicodeWidthStr;

    /// The code points that must never survive sanitisation.
    fn is_hidden(character: char) -> bool {
        matches!(
            character,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
    }

    #[test]
    fn ordinary_text_is_unchanged() {
        assert_eq!(safe_display("plain ASCII"), "plain ASCII");
        assert_eq!(safe_display("héllo → wörld"), "héllo → wörld");
        assert_eq!(safe_display("[bold red]x[/]"), "[bold red]x[/]");
    }

    #[test]
    fn escape_becomes_visible() {
        assert_eq!(safe_display("\u{1b}[31mred"), "^[[31mred");
        assert_eq!(safe_display("\u{07}"), "^G");
        assert_eq!(safe_display("\r"), "^M");
        assert_eq!(safe_display("\t"), "^I");
        assert_eq!(safe_display("\u{7f}"), "^?");
        assert_eq!(safe_display("\u{9b}"), "\\x9b");
    }

    #[test]
    fn newline_becomes_two_printable_characters() {
        assert_eq!(safe_display("a\nb"), "a\\nb");
    }

    #[test]
    fn bidi_and_zero_width_are_visible() {
        assert_eq!(safe_display("\u{202E}"), "\\u{202e}");
        assert_eq!(safe_display("\u{2066}"), "\\u{2066}");
        assert_eq!(safe_display("\u{200B}"), "\\u{200b}");
        assert_eq!(safe_display("\u{FEFF}"), "\\u{feff}");
    }

    #[test]
    fn truncation_adds_an_ellipsis_within_the_width() {
        assert_eq!(safe_display_truncated("abcdef", 4), "abc…");
        assert_eq!(safe_display_truncated("abc", 4), "abc");
        assert_eq!(safe_display_truncated("abcdef", 1), "…");
        assert_eq!(safe_display_truncated("abcdef", 0), "");
    }

    #[test]
    fn truncation_never_splits_a_multibyte_character() {
        let text = "日本語のファイル名";
        let cut = safe_display_truncated(text, 5);
        assert!(cut.ends_with('…'));
        assert!(cut.width() <= 5);
        assert!(cut.chars().all(|character| !character.is_control()));
    }

    #[test]
    fn truncation_measures_the_escaped_form() {
        // The ESC becomes two printable characters, so the cut is made after
        // the visible escape rather than inside it.
        let cut = safe_display_truncated("\u{1b}[31m", 4);
        assert_eq!(cut, "^[[…");
    }

    /// Arbitrary text, including control, bidi and zero-width characters.
    fn arbitrary_text() -> impl Strategy<Value = String> {
        prop::collection::vec(any::<char>(), 0..64)
            .prop_map(|characters| characters.into_iter().collect())
    }

    proptest! {
        #[test]
        fn output_never_escapes_the_terminal(input in arbitrary_text()) {
            let output = safe_display(&input);
            for character in output.chars() {
                prop_assert!(!character.is_control());
                prop_assert!(!is_hidden(character));
            }
        }

        #[test]
        fn truncation_respects_the_requested_width(input in arbitrary_text(), max_width in 0usize..200) {
            let output = safe_display_truncated(&input, max_width);
            for character in output.chars() {
                prop_assert!(!character.is_control());
                prop_assert!(!is_hidden(character));
            }
            prop_assert!(output.width() <= max_width);
        }
    }
}
