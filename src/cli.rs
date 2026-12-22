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
    pub theme: Option<usize>,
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
                        options.theme =
                            Some(theme::find(name).ok_or_else(|| {
                                format!("Unknown theme '{name}'; use --list-themes")
                            })?);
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
        assert_eq!(options.theme, theme::find("nord"));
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
    fn rejects_demo_unknown_themes_and_missing_values() {
        for args in [
            &["--demo"][..],
            &["--theme"],
            &["--theme", "missing"],
            &["a.json", "b.json"],
        ] {
            assert!(parse(args).is_err());
        }
    }
}
