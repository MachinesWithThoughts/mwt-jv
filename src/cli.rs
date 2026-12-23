use crate::theme;
use std::ffi::OsString;

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    View,
    Help,
    Version,
    ListThemes,
    InitConfig,
}

pub struct Options {
    pub input: Option<OsString>,
    pub theme: Option<String>,
    pub action: Action,
    pub config_path: Option<std::path::PathBuf>,
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut options = Self {
            input: None,
            theme: None,
            action: Action::View,
            config_path: None,
        };
        let mut args = args.into_iter();
        let mut positional = false;
        while let Some(arg) = args.next() {
            if !positional {
                match arg.to_str() {
                    Some("--") => {
                        positional = true;
                        continue;
                    }
                    Some("--help" | "-h") => {
                        options.action = Action::Help;
                        continue;
                    }
                    Some("--version" | "-V") => {
                        options.action = Action::Version;
                        continue;
                    }
                    Some("--list-themes") => {
                        options.action = Action::ListThemes;
                        continue;
                    }
                    Some("--init-config") => {
                        options.action = Action::InitConfig;
                        continue;
                    }
                    Some("--config") => {
                        options.config_path =
                            Some(args.next().ok_or("--config requires a path")?.into());
                        continue;
                    }
                    Some("--theme") => {
                        let name = args
                            .next()
                            .ok_or("--theme requires a theme name; use --list-themes")?;
                        let name = name.to_str().ok_or("Theme names must be valid UTF-8")?;
                        if theme::find(name).is_none() && !theme::valid_gallery_id(name) {
                            return Err(format!(
                                "Unknown theme '{name}'; use --list-themes or a gallery ID such as base16-ocean"
                            ));
                        }
                        options.theme = Some(name.into());
                        continue;
                    }
                    Some(option) if option.starts_with('-') && option != "-" => {
                        return Err(format!("Unknown option '{option}'; use --help"));
                    }
                    _ => {}
                }
            }
            if options.input.replace(arg).is_some() {
                return Err("Expected one input file".into());
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(OsString::from))
    }
    #[test]
    fn theme_flags_work_with_files_and_stdin() {
        let options = parse(&["data.json", "--theme", "nord"]).unwrap();
        assert_eq!(options.input, Some("data.json".into()));
        assert_eq!(options.theme.as_deref(), Some("nord"));
        assert_eq!(
            parse(&["--list-themes"]).unwrap().action,
            Action::ListThemes
        );
        assert_eq!(
            parse(&["--theme", "Dracula", "-"]).unwrap().input,
            Some("-".into())
        );
        assert_eq!(
            parse(&["--", "--filename.json"]).unwrap().input,
            Some("--filename.json".into())
        );
    }
    #[test]
    fn gallery_ids_work_with_files_stdin_and_theme_listing() {
        for id in ["base16-ocean", "base24-dracula", "tinted8-catppuccin-latte"] {
            for input in ["data.json", "-"] {
                let options = parse(&["--theme", id, input]).unwrap();
                assert_eq!(options.theme.as_deref(), Some(id));
                assert_eq!(options.input, Some(input.into()));
            }
        }
        let options = parse(&["--theme", "base16-ocean", "--list-themes"]).unwrap();
        assert_eq!(options.theme.as_deref(), Some("base16-ocean"));
        assert_eq!(options.action, Action::ListThemes);
        for name in [
            "../ocean",
            "base16-../../bad",
            "https://example.test/theme",
            "base16-",
        ] {
            assert!(parse(&["--theme", name]).is_err());
        }
    }

    #[test]
    fn rejects_demo_unknown_themes_and_missing_values() {
        for args in [
            &["--demo"][..],
            &["--theme"],
            &["--theme", "missing"],
            &["--theme", "mwt"],
            &["a.json", "b.json"],
        ] {
            assert!(parse(args).is_err());
        }
    }
}
