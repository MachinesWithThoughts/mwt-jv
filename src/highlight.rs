use crate::theme::Theme;
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// A display-cell viewport that retains token styles and only owns visible text.
/// Partial wide graphemes become spaces rather than shifting adjacent columns.
pub struct Viewport {
    skip: usize,
    remaining: usize,
    spans: Vec<Span<'static>>,
}

impl Viewport {
    pub fn new(offset: usize, width: u16) -> Self {
        Self {
            skip: offset,
            remaining: usize::from(width),
            spans: Vec::new(),
        }
    }

    pub fn text(&mut self, text: &str, style: impl Into<Style>) {
        if self.remaining == 0 {
            return;
        }
        let style = style.into();
        let mut start = None;
        let mut end = 0;
        let mut trailing = 0;
        for (index, grapheme) in text.grapheme_indices(true) {
            let width = grapheme.width();
            if width == 0 {
                continue;
            }
            if self.skip >= width {
                self.skip -= width;
                continue;
            }
            if self.skip > 0 {
                let visible = (width - self.skip).min(self.remaining);
                self.skip = 0;
                self.fill(' ', visible, style);
                if self.remaining == 0 {
                    break;
                }
                continue;
            }
            if width > self.remaining {
                trailing = self.remaining;
                self.remaining = 0;
                break;
            }
            start.get_or_insert(index);
            end = index + grapheme.len();
            self.remaining -= width;
            if self.remaining == 0 {
                break;
            }
        }
        if let Some(start) = start {
            self.spans
                .push(Span::styled(text[start..end].to_owned(), style));
        }
        if trailing > 0 {
            self.spans.push(Span::styled(" ".repeat(trailing), style));
        }
    }

    /// Append a run of a one-cell glyph without materializing offscreen cells.
    pub fn fill(&mut self, glyph: char, count: usize, style: impl Into<Style>) {
        let skipped = self.skip.min(count);
        self.skip -= skipped;
        let visible = (count - skipped).min(self.remaining);
        if visible > 0 {
            self.spans
                .push(Span::styled(glyph.to_string().repeat(visible), style));
            self.remaining -= visible;
        }
    }

    fn skip_field(&mut self, width: usize) -> bool {
        if self.remaining == 0 {
            return true;
        }
        if self.skip >= width {
            self.skip -= width;
            return true;
        }
        false
    }

    pub fn field(&mut self, text: &str, width: usize, style: impl Into<Style>) {
        if self.skip_field(width) {
            return;
        }
        let style = style.into();
        self.text(text, style);
        if self.remaining > 0 {
            self.fill(' ', width.saturating_sub(text.width()), style);
        }
    }

    pub fn json_field(&mut self, text: &str, width: usize, theme: &Theme) {
        if self.skip_field(width) {
            return;
        }
        self.json(text, theme);
        if self.remaining > 0 {
            self.fill(' ', width.saturating_sub(text.width()), theme.muted);
        }
    }

    pub fn json(&mut self, text: &str, theme: &Theme) {
        if self.remaining == 0 {
            return;
        }
        let mut cells = 0usize;
        let limit = self.skip.saturating_add(self.remaining);
        let mut end = 0;
        for (index, grapheme) in text.grapheme_indices(true) {
            end = index + grapheme.len();
            cells = cells.saturating_add(grapheme.width());
            if cells >= limit {
                break;
            }
        }
        tokens(&text[..end], theme, |text, color| self.text(text, color));
    }

    pub fn finish(self) -> Line<'static> {
        Line::from(self.spans)
    }
}

/// Tokenize serialized JSON, respecting escaped quotes and Unicode boundaries.
#[cfg(test)]
pub fn json(text: &str, theme: &Theme) -> Line<'static> {
    let mut spans = Vec::new();
    tokens(text, theme, |text, color| {
        spans.push(Span::styled(text.to_owned(), color));
    });
    Line::from(spans)
}

fn tokens(text: &str, theme: &Theme, mut emit: impl FnMut(&str, ratatui::style::Color)) {
    let mut tokens = text.char_indices().peekable();
    let mut containers = Vec::new();
    let mut key = false;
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
            if key { theme.key } else { theme.string }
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
            if ch == 'n' {
                theme.muted
            } else {
                theme.boolean
            }
        } else {
            // Structural state identifies keys even when clipping ends inside
            // the quoted token, before its closing quote or colon.
            match ch {
                '{' => {
                    containers.push(true);
                    key = true;
                }
                '[' => {
                    containers.push(false);
                    key = false;
                }
                '}' | ']' => {
                    containers.pop();
                    key = false;
                }
                ':' => key = false,
                ',' => key = containers.last() == Some(&true),
                _ => {}
            }
            theme.text
        };
        emit(&text[start..end], color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_inside_strings_retains_syntax_colors_and_graphemes() {
        let theme = &crate::theme::THEMES[0];
        let mut viewport = Viewport::new(3, 8);
        viewport.json(r#""ab雪é\"tail""#, theme);
        let line = viewport.finish();
        assert_eq!(line.to_string(), "雪é\\\"tai");
        assert!(
            line.spans
                .iter()
                .all(|span| span.style.fg == Some(theme.string))
        );

        let mut viewport = Viewport::new(4, 4);
        viewport.json(r#""ab雪éz""#, theme);
        let line = viewport.finish();
        assert_eq!(line.to_string(), " éz\"");
        assert_eq!(line.width(), 4);

        let mut viewport = Viewport::new(0, 2);
        viewport.text("a雪", theme.text);
        assert_eq!(viewport.finish().to_string(), "a ");
    }

    #[test]
    fn clipped_keys_and_literals_keep_their_token_colors() {
        let theme = &crate::theme::THEMES[0];
        for (text, offset, width, expected, color) in [
            (r#"{"long_key":null}"#, 3, 3, "ong", theme.key),
            (r#"{"long_key":null}"#, 12, 2, "nu", theme.muted),
            ("null", 1, 2, "ul", theme.muted),
            ("true", 1, 2, "ru", theme.boolean),
        ] {
            let mut viewport = Viewport::new(offset, width);
            viewport.json(text, theme);
            let line = viewport.finish();
            assert_eq!(line.to_string(), expected);
            assert!(line.spans.iter().all(|span| span.style.fg == Some(color)));
        }
    }

    #[test]
    fn enormous_fields_only_materialize_visible_padding_and_dividers() {
        let theme = &crate::theme::THEMES[0];
        let huge = usize::MAX / 2;
        let mut viewport = Viewport::new(huge - 2, 10);
        viewport.json_field("1", huge, theme);
        viewport.text(" │ ", theme.muted);
        viewport.json_field("true", 5, theme);
        let line = viewport.finish();
        assert_eq!(line.to_string(), "   │ true ");
        assert!(
            line.spans
                .iter()
                .map(|span| span.content.len())
                .sum::<usize>()
                <= 12
        );

        let mut viewport = Viewport::new(huge - 2, 6);
        viewport.fill('─', huge, theme.muted);
        viewport.text("─┼─", theme.muted);
        viewport.fill('─', huge, theme.muted);
        assert_eq!(viewport.finish().to_string(), "───┼──");
    }

    #[test]
    fn clipped_triangle_retains_text_presentation_and_fixed_cell_positions() {
        let theme = &crate::theme::THEMES[0];
        for marker in ["▶\u{fe0e}  ", "▼\u{fe0e}  "] {
            let mut viewport = Viewport::new(0, 4);
            viewport.text(marker, theme.accent);
            viewport.text("{", theme.text);
            assert_eq!(viewport.finish().to_string(), format!("{marker}{{"));
            let mut viewport = Viewport::new(1, 3);
            viewport.text(marker, theme.accent);
            viewport.text("{", theme.text);
            assert_eq!(viewport.finish().to_string(), "  {");
        }
    }

    #[test]
    fn escaped_quotes_and_unicode_are_preserved() {
        let input = r#"{"雪": "a\"b\\", "n": -1.2e+3, "v": null}"#;
        let theme = &crate::theme::THEMES[0];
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
