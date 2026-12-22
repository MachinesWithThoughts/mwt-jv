mod presets;
pub use presets::THEMES;

use ratatui::style::Color;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub bg: Color,
    pub text: Color,
    pub selected: Color,
    pub muted: Color,
    pub accent: Color,
    pub key: Color,
    pub string: Color,
    pub number: Color,
    pub boolean: Color,
}

impl Theme {
    const fn indexed(id: &'static str, name: &'static str, colors: [u8; 9]) -> Self {
        Self {
            id,
            name,
            bg: Color::Indexed(colors[0]),
            text: Color::Indexed(colors[1]),
            selected: Color::Indexed(colors[2]),
            muted: Color::Indexed(colors[3]),
            accent: Color::Indexed(colors[4]),
            key: Color::Indexed(colors[5]),
            string: Color::Indexed(colors[6]),
            number: Color::Indexed(colors[7]),
            boolean: Color::Indexed(colors[8]),
        }
    }
}

pub fn find(name: &str) -> Option<usize> {
    THEMES.iter().position(|theme| {
        theme.id.eq_ignore_ascii_case(name) || theme.name.eq_ignore_ascii_case(name)
    })
}

pub fn matching(filter: &str) -> Vec<usize> {
    let filter = filter.to_lowercase();
    THEMES
        .iter()
        .enumerate()
        .filter(|(_, theme)| {
            theme.id.contains(&filter) || theme.name.to_lowercase().contains(&filter)
        })
        .map(|(index, _)| index)
        .collect()
}

pub fn config_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|p| !p.is_empty())
                .map(|p| PathBuf::from(p).join(".config"))
        })
        .map(|p| p.join("mwt-jv/theme"))
}

pub fn legacy_preference() -> Option<usize> {
    config_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|name| find(name.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn rgb(color: Color) -> [f64; 3] {
        let Color::Indexed(index) = color else {
            panic!("Theme must only use 256-color indexes")
        };
        assert!(index >= 16, "avoid user-customizable ANSI colors");
        if index >= 232 {
            return [f64::from(8 + (index - 232) * 10); 3];
        }
        let n = index - 16;
        let levels = [0., 95., 135., 175., 215., 255.];
        [
            levels[(n / 36) as usize],
            levels[(n / 6 % 6) as usize],
            levels[(n % 6) as usize],
        ]
    }
    fn luminance(color: Color) -> f64 {
        let c = rgb(color).map(|x| {
            let x = x / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
    }
    fn contrast(a: Color, b: Color) -> f64 {
        let a = luminance(a);
        let b = luminance(b);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn all_presets_use_readable_256_color_palettes() {
        assert_eq!(THEMES.len(), 31);
        assert_eq!(
            THEMES.iter().map(|t| t.id).collect::<HashSet<_>>().len(),
            THEMES.len()
        );
        for theme in THEMES {
            assert_ne!(
                theme.bg, theme.selected,
                "{} selection must be visible",
                theme.id
            );
            for bg in [theme.bg, theme.selected] {
                assert!(
                    contrast(theme.text, bg) >= 4.5,
                    "{} foreground contrast",
                    theme.id
                );
                for fg in [
                    theme.muted,
                    theme.accent,
                    theme.key,
                    theme.string,
                    theme.number,
                    theme.boolean,
                ] {
                    assert!(contrast(fg, bg) >= 3.0, "{} syntax contrast", theme.id);
                }
            }
        }
    }

    #[test]
    fn theme_lookup_and_filter() {
        assert_eq!(find("DRACULA"), find("Dracula"));
        assert_eq!(matching("catppuccin").len(), 4);
        assert!(matching("does-not-exist").is_empty());
    }
}
