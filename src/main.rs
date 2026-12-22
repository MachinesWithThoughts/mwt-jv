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

const HELP: &str = "mwt-jv — interactive JSON terminal viewer

Usage: mwt-jv [--theme NAME] <file.json>
       mwt-jv -                 Read JSON from stdin
       cat file.json | mwt-jv
       mwt-jv --list-themes      List bundled themes

Options: --theme NAME · --list-themes · --config PATH · --init-config · --help · --version
Default keys: ↑↓ / j k navigate · Space fold · double-click fold · 0–9 depth · t table · T themes
      Esc back · ? help · Ctrl+Q quit
Line numbers refer to pretty-printed JSON. Nesting starts at depth 0.";

struct Input {
    doc: Document,
    source: String,
    theme_index: usize,
    configuration: config::Configuration,
    config_path: std::path::PathBuf,
}

fn load() -> Result<Option<Input>, Box<dyn Error>> {
    let options = cli::Options::parse(std::env::args_os().skip(1))?;
    match options.action {
        cli::Action::Help => {
            println!("{HELP}");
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
            for theme in theme::THEMES {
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
        println!("{HELP}");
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
    let value =
        serde_json::from_str(&text).map_err(|e| format!("Invalid JSON in {source}: {e}"))?;
    Ok(Some(Input {
        doc: Document::new(value),
        source,
        theme_index: options.theme.unwrap_or_else(|| configuration.theme_index()),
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
            if let Err(error) = config::save_theme(&config_path, index) {
                app.notice = Some(format!("Theme applied; could not save: {error}"));
            } else {
                app.configuration.theme = theme::THEMES[index].id.into();
                app.notice = Some(format!("Theme saved: {}", theme::THEMES[index].name));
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
