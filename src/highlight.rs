use crate::theme::Theme;
use ratatui::text::{Line, Span};

/// Tokenize serialized JSON, respecting escaped quotes and Unicode boundaries.
pub fn json(text: &str, theme: Theme) -> Line<'static> {
    let mut spans = Vec::new();
    let mut tokens = text.char_indices().peekable();
    while let Some((start, ch)) = tokens.next() {
        let mut end = start + ch.len_utf8();
        let color = if ch == '"' {
            let mut escaped = false;
            for (pos, c) in tokens.by_ref() {
                end = pos + c.len_utf8();
                if c == '"' && !escaped {
                    break;
                }
                escaped = c == '\\' && !escaped;
            }
            if text[end..].trim_start().starts_with(':') {
                theme.key
            } else {
                theme.string
            }
        } else if ch.is_ascii_digit() || ch == '-' {
            while let Some(&(pos, c)) = tokens.peek() {
                if !(c.is_ascii_digit() || ".eE+-".contains(c)) {
                    break;
                }
                tokens.next();
                end = pos + c.len_utf8();
            }
            theme.number
        } else if ch.is_ascii_alphabetic() {
            while let Some(&(pos, c)) = tokens.peek() {
                if !c.is_ascii_alphabetic() {
                    break;
                }
                tokens.next();
                end = pos + c.len_utf8();
            }
            if &text[start..end] == "null" {
                theme.muted
            } else {
                theme.boolean
            }
        } else {
            theme.text
        };
        spans.push(Span::styled(text[start..end].to_string(), color));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_quotes_and_unicode_are_preserved() {
        let input = r#"{"雪": "a\"b\\", "n": -1.2e+3, "v": null}"#;
        let theme = crate::theme::THEMES[0];
        let line = json(input, theme);
        assert_eq!(line.to_string(), input);
        assert_eq!(line.spans[1].style.fg, Some(theme.key));
        assert!(
            line.spans
                .iter()
                .any(|s| s.style.fg == Some(theme.number) && s.content == "-1.2e+3")
        );
    }
}
