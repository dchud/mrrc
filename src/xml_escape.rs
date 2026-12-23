//! XML 1.0 output shared by the MARCXML, MODS, and Dublin Core writers:
//! escaping, and refusing characters XML 1.0 cannot hold.

use crate::error::{MarcError, Result};

/// Whether XML 1.0's `Char` production allows `c`: tab, newline, carriage
/// return, and every character from U+0020 except U+FFFE and U+FFFF.
#[must_use]
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}')
        || c >= '\u{10000}'
}

/// Check that every character of `text` is one XML 1.0 allows.
///
/// # Errors
///
/// Returns [`MarcError::WriterError`] (E404) naming the first character
/// XML 1.0 does not allow.
pub fn check_xml_chars(text: &str) -> Result<()> {
    match text.chars().find(|&c| !is_xml_char(c)) {
        Some(c) => Err(not_allowed(c)),
        None => Ok(()),
    }
}

fn not_allowed(c: char) -> MarcError {
    MarcError::WriterError {
        record_index: None,
        record_control_number: None,
        message: format!(
            "U+{:04X} is not a character XML 1.0 allows, so it cannot be written as XML",
            u32::from(c)
        ),
    }
}

/// Append `text` to `out` as element content: `&`, `<`, and `>` as entities,
/// and carriage return as `&#13;`, which a parser would otherwise read as a
/// newline.
///
/// # Errors
///
/// As [`check_xml_chars`]; `out` may then hold part of `text`.
pub fn escape_text(out: &mut String, text: &str) -> Result<()> {
    escape(out, text, false)
}

/// Append `value` to `out` as an attribute value in double quotes: as
/// [`escape_text`], and also `"` as an entity and tab and newline as
/// character references, which a parser would otherwise read as spaces.
///
/// # Errors
///
/// As [`check_xml_chars`]; `out` may then hold part of `value`.
pub fn escape_attribute(out: &mut String, value: &str) -> Result<()> {
    escape(out, value, true)
}

fn escape(out: &mut String, text: &str, attribute: bool) -> Result<()> {
    let mut start = 0;
    for (index, c) in text.char_indices() {
        let replacement = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '\r' => "&#13;",
            '"' if attribute => "&quot;",
            '\n' if attribute => "&#10;",
            '\t' if attribute => "&#9;",
            '\t' | '\n' | '"' => continue,
            c if c < ' ' || c == '\u{FFFE}' || c == '\u{FFFF}' => return Err(not_allowed(c)),
            _ => continue,
        };
        out.push_str(&text[start..index]);
        out.push_str(replacement);
        start = index + c.len_utf8();
    }
    out.push_str(&text[start..]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Result<String> {
        let mut out = String::new();
        escape_text(&mut out, s).map(|()| out)
    }

    fn attribute(s: &str) -> Result<String> {
        let mut out = String::new();
        escape_attribute(&mut out, s).map(|()| out)
    }

    #[test]
    fn escapes_markup_and_keeps_whitespace() {
        assert_eq!(
            text("a & <b> \"c\" 'd'\t\n\re").unwrap(),
            "a &amp; &lt;b&gt; \"c\" 'd'\t\n&#13;e"
        );
        assert_eq!(
            attribute("a & <b> \"c\" 'd'\t\n\re").unwrap(),
            "a &amp; &lt;b&gt; &quot;c&quot; 'd'&#9;&#10;&#13;e"
        );
        assert_eq!(text("café 中文 \u{1F600}").unwrap(), "café 中文 \u{1F600}");
    }

    #[test]
    fn refuses_characters_xml_does_not_allow() {
        for bad in [
            "\u{0}",
            "a\u{1}b",
            "\u{1b}",
            "\u{1f}",
            "\u{fffe}",
            "x\u{ffff}",
        ] {
            for result in [
                text(bad),
                attribute(bad),
                check_xml_chars(bad).map(|()| String::new()),
            ] {
                let err = result.expect_err(bad);
                assert_eq!(err.code(), "E404", "{bad:?}");
                assert!(err.to_string().contains("XML 1.0"), "{err}");
            }
        }
        assert!(check_xml_chars("\t\n\r ok \u{10000}").is_ok());
    }
}
