mod app;
mod build_info;
mod cli;
mod config;
mod document;
mod highlight;
mod theme;

use app::App;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind},
    execute,
};
use document::Document;
use std::{
    error::Error,
    io::{self, IsTerminal, Read},
    time::Duration,
};

const HELP: &str = "USAGE
  mwt-jv [OPTIONS] [FILE | -]

INPUT
  FILE                   Open a JSON file.
  -                      Read JSON or NDJSON from stdin (also used when input is piped).
  NDJSON files contain one JSON value per non-empty line and are shown as a root array.
  The interactive viewer requires stdout to be a terminal.

OPTIONS
      --theme NAME       Use a bundled theme or a gallery ID. Browse gallery:
                         https://tinted-theming.github.io/tinted-gallery/
      --list-themes      List bundled and downloaded themes.
      --config PATH      Use this configuration file instead of the default:
                         ~/.config/mwt-jv/configuration.json
      --init-config      Create the configuration if missing and print its path.
  -h, --help             Show this help.
  -V, --version          Show version and build information.
      --                 End options; treat the next argument as a filename.

THEMES
  Gallery IDs: base16-NAME, base24-NAME, tinted8-NAME (for example, base16-ocean).
  The first gallery download requires curl; cached themes work offline.
  The configuration stores the theme and customizable keyboard/mouse bindings.
  Missing configuration files are created automatically when opening JSON.

EXAMPLES
  mwt-jv data.json
  cat data.json | mwt-jv
  mwt-jv --theme base16-ocean data.json
  mwt-jv --list-themes
  mwt-jv --config ./configuration.json --init-config

SHORTCUTS
  Up/Down, k/j           Move through rows.
  PageUp/PageDown, b/f   Previous/next page (also Ctrl+B / Ctrl+F).
  Home/End, g/G, < / >   First/last row.
  Left/Right, h/l        Collapse/expand in tree; scroll horizontally in table.
  Space/Enter            Fold/unfold a tree node (also double-click).
  0-9                    Expand to a nesting depth; the root is depth 0.
  t                      Open selected JSON; repeat to expand all JSON fields one level.
  Esc                    Go back.
  T / F2                 Choose a theme.
  ? / F1                 Show all shortcuts.
  q / Ctrl+Q / Ctrl+C    Quit.

FEEDBACK
  Report bugs and request features:
  https://github.com/MachinesWithThoughts/mwt-jv/issues

  Shortcuts above are defaults. Line numbers refer to pretty-printed JSON.";

struct Input {
    doc: Document,
    source: String,
    theme_index: usize,
    catalog: theme::Catalog,
    configuration: config::Configuration,
    config_path: std::path::PathBuf,
}

fn parse_document(text: &str, source: &str) -> Result<serde_json::Value, String> {
    if let Ok(value) = serde_json::from_str(text) {
        return Ok(value);
    }

    let mut records = Vec::new();
    for (line_number, line) in text.lines().enumerate() {
        let mut line = line.trim();
        if line_number == 0 {
            line = line.strip_prefix('\u{feff}').unwrap_or(line).trim();
        }
        if line.is_empty() {
            continue;
        }
        let value = serde_json::from_str(line).map_err(|error| {
            format!(
                "Invalid JSON in {source} at line {}: {error}",
                line_number + 1
            )
        })?;
        records.push(value);
    }
    if records.is_empty() {
        return Err(format!("Invalid JSON in {source}: no JSON values found"));
    }
    Ok(serde_json::Value::Array(records))
}

fn print_help() {
    println!(
        "mwt-jv {} - interactive JSON terminal viewer\n\n{HELP}",
        build_info::VERSION
    );
}

fn load() -> Result<Option<Input>, Box<dyn Error>> {
    let options = cli::Options::parse(std::env::args_os().skip(1))?;
    match options.action {
        cli::Action::Help => {
            print_help();
            return Ok(None);
        }
        cli::Action::Version => {
            println!(
                "mwt-jv {} · built {} ({})",
                build_info::VERSION,
                build_info::TIMESTAMP,
                build_info::age()
            );
            return Ok(None);
        }
        cli::Action::ListThemes => {
            let catalog = theme::Catalog::load(options.theme.as_deref())?;
            for theme in &catalog.themes {
                println!("{:<24} {}", theme.id, theme.name);
            }
            return Ok(None);
        }
        cli::Action::InitConfig => {
            let path = options.config_path.map_or_else(config::default_path, Ok)?;
            config::load_or_create(&path)?;
            println!("Configuration: {}", path.display());
            return Ok(None);
        }
        cli::Action::View => {}
    }
    let config_path = options.config_path.map_or_else(config::default_path, Ok)?;
    let configuration = config::load_or_create(&config_path)?;
    if options.input.is_none() && io::stdin().is_terminal() {
        print_help();
        return Ok(None);
    }
    let (text, source) = match options.input {
        None => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text)?;
            (text, "stdin".into())
        }
        Some(path) if path == "-" => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text)?;
            (text, "stdin".into())
        }
        Some(path) => {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("Cannot read {}: {e}", path.to_string_lossy()))?;
            (text, path.to_string_lossy().into_owned())
        }
    };
    let value = parse_document(&text, &source)?;
    let requested = options.theme.as_deref().unwrap_or(&configuration.theme);
    let catalog = theme::Catalog::load(Some(requested))?;
    let theme_index = catalog
        .find(requested)
        .ok_or("Requested theme was not loaded")?;
    Ok(Some(Input {
        doc: Document::new(value),
        source,
        theme_index,
        catalog,
        configuration,
        config_path,
    }))
}

struct TerminalGuard;
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        ratatui::restore();
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let Some(input) = load()? else {
        return Ok(());
    };
    if !io::stdout().is_terminal() {
        return Err("Interactive viewer requires a terminal on stdout".into());
    }
    let mut app = App::new(input.doc, input.source);
    app.catalog = input.catalog;
    app.theme_index = input.theme_index;
    app.configuration = input.configuration;
    let config_path = input.config_path;
    let mut terminal = ratatui::try_init()?;
    let _guard = TerminalGuard;
    execute!(io::stdout(), EnableMouseCapture)?;
    loop {
        terminal.draw(|frame| app.draw(frame))?;
        // Refresh the relative build age even while no keys are pressed.
        if !event::poll(Duration::from_secs(1))? {
            continue;
        }
        let was_table = app.table.is_some();
        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if app.key(key) {
                    break;
                }
            }
            Event::Mouse(mouse) => app.mouse(mouse),
            _ => {}
        }
        if let Some(index) = app.theme_to_save.take() {
            let selected = &app.catalog.themes[index];
            if let Err(error) = config::save_theme(&config_path, &selected.id) {
                app.notice = Some(format!("Theme applied; could not save: {error}"));
            } else {
                app.configuration.theme = selected.id.to_string();
                app.notice = Some(format!("Theme saved: {}", selected.name));
            }
        }
        if was_table != app.table.is_some() {
            // Clear both the physical screen and Ratatui's diff buffers so the
            // next mode is painted completely, without remnants of the old view.
            terminal.clear()?;
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("mwt-jv: {error}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_regular_json_without_wrapping_it() {
        assert_eq!(
            parse_document(" {\"a\": 1}\n", "data.json").unwrap(),
            json!({"a": 1})
        );
    }

    #[test]
    fn parses_ndjson_into_a_root_array_and_skips_blank_lines() {
        assert_eq!(
            parse_document("\u{feff}{\"id\":1}\n\n {\"id\":2}\r\n", "events.ndjson").unwrap(),
            json!([{"id": 1}, {"id": 2}])
        );
    }

    #[test]
    fn reports_the_ndjson_source_line_for_invalid_records() {
        let error = parse_document("{\"id\":1}\n{broken\n", "events.ndjson").unwrap_err();
        assert!(error.starts_with("Invalid JSON in events.ndjson at line 2:"));
    }

    #[test]
    fn rejects_empty_input() {
        assert_eq!(
            parse_document("\n  \t\n", "empty.ndjson").unwrap_err(),
            "Invalid JSON in empty.ndjson: no JSON values found"
        );
    }
}
