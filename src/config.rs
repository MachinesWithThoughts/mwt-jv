use crate::theme;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub type Mappings = BTreeMap<String, Vec<String>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub schema_version: u32,
    pub theme: String,
    pub key_mappings: KeyMappings,
    pub mouse_mappings: MouseMappings,
    pub mouse: MouseSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyMappings {
    pub global: Mappings,
    pub viewer: Mappings,
    pub tree: Mappings,
    pub table: Mappings,
    pub theme_picker: Mappings,
    pub help: Mappings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MouseMappings {
    pub tree: Mappings,
    pub table: Mappings,
    pub theme_picker: Mappings,
    pub help: Mappings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MouseSettings {
    pub double_click_ms: u64,
    pub scroll_rows: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Quit,
    ShowHelp,
    ChooseTheme,
    Up,
    Down,
    PageUp,
    PageDown,
    First,
    Last,
    ToggleTable,
    Back,
    ScrollLeft,
    ScrollRight,
    ResetScroll,
    Collapse,
    Expand,
    ToggleNode,
    ExpandAll,
    CollapseAll,
    Depth(u8),
    InspectRow,
    Cancel,
    Confirm,
    FilterBackspace,
    FilterText,
    CloseHelp,
    SelectRow,
    ToggleTriangle,
}

impl Action {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "quit" => Self::Quit,
            "show_help" => Self::ShowHelp,
            "choose_theme" => Self::ChooseTheme,
            "move_up" => Self::Up,
            "move_down" => Self::Down,
            "page_up" => Self::PageUp,
            "page_down" => Self::PageDown,
            "first_row" => Self::First,
            "last_row" => Self::Last,
            "toggle_table" => Self::ToggleTable,
            "back" => Self::Back,
            "scroll_left" => Self::ScrollLeft,
            "scroll_right" => Self::ScrollRight,
            "reset_scroll" => Self::ResetScroll,
            "collapse" => Self::Collapse,
            "expand" => Self::Expand,
            "toggle_node" => Self::ToggleNode,
            "expand_all" => Self::ExpandAll,
            "collapse_all" => Self::CollapseAll,
            "inspect_row" => Self::InspectRow,
            "cancel" => Self::Cancel,
            "confirm" => Self::Confirm,
            "filter_backspace" => Self::FilterBackspace,
            "filter_text" => Self::FilterText,
            "close_help" => Self::CloseHelp,
            "select_row" => Self::SelectRow,
            "toggle_triangle" => Self::ToggleTriangle,
            _ => {
                let depth = name.strip_prefix("expand_depth_")?.parse::<u8>().ok()?;
                if depth > 9 {
                    return None;
                }
                Self::Depth(depth)
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gesture {
    Click(MouseButton),
    DoubleClick(MouseButton),
    Triangle(MouseButton),
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct KeyBinding {
    code: KeyCode,
    modifiers: KeyModifiers,
}

fn modifiers(name: &str) -> (KeyModifiers, &str) {
    let mut rest = name;
    let mut mods = KeyModifiers::NONE;
    while let Some((prefix, tail)) = rest.split_once('+') {
        let modifier = match prefix.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => KeyModifiers::CONTROL,
            "alt" => KeyModifiers::ALT,
            "shift" => KeyModifiers::SHIFT,
            "super" => KeyModifiers::SUPER,
            _ => break,
        };
        mods |= modifier;
        rest = tail;
    }
    (mods, rest)
}

impl KeyBinding {
    fn normalize(mut code: KeyCode, mut modifiers: KeyModifiers) -> Self {
        if code == KeyCode::BackTab {
            code = KeyCode::Tab;
            modifiers |= KeyModifiers::SHIFT;
        }
        if let KeyCode::Char(mut c) = code {
            if modifiers.contains(KeyModifiers::SHIFT) && c != ' ' {
                if c.is_ascii_alphabetic() {
                    c = c.to_ascii_uppercase();
                }
                modifiers.remove(KeyModifiers::SHIFT);
            }
            if modifiers.contains(KeyModifiers::CONTROL) {
                c = c.to_ascii_lowercase();
            }
            code = KeyCode::Char(c);
        }
        Self { code, modifiers }
    }

    fn parse(name: &str) -> Result<Self> {
        let (modifiers, key) = modifiers(name);
        let code = match key.to_ascii_lowercase().as_str() {
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "pageup" => KeyCode::PageUp,
            "pagedown" => KeyCode::PageDown,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "enter" | "return" => KeyCode::Enter,
            "space" => KeyCode::Char(' '),
            "esc" | "escape" => KeyCode::Esc,
            "backspace" => KeyCode::Backspace,
            "delete" => KeyCode::Delete,
            "insert" => KeyCode::Insert,
            "tab" => KeyCode::Tab,
            "backtab" => KeyCode::BackTab,
            _ if key.chars().count() == 1 => KeyCode::Char(key.chars().next().unwrap()),
            _ if key.starts_with(['F', 'f']) => {
                let number = key[1..]
                    .parse::<u8>()
                    .ok()
                    .filter(|n| (1..=24).contains(n))
                    .ok_or_else(|| format!("Invalid key '{name}'"))?;
                KeyCode::F(number)
            }
            _ => return Err(format!("Invalid key '{name}'").into()),
        };
        Ok(Self::normalize(code, modifiers))
    }
}

fn mouse_binding(name: &str) -> Result<(Gesture, KeyModifiers)> {
    let (modifiers, gesture) = modifiers(name);
    let lower = gesture.to_ascii_lowercase();
    let gesture = match lower.as_str() {
        "scrollup" => Gesture::ScrollUp,
        "scrolldown" => Gesture::ScrollDown,
        "scrollleft" => Gesture::ScrollLeft,
        "scrollright" => Gesture::ScrollRight,
        _ => {
            let (button, suffix) = if let Some(s) = lower.strip_prefix("left") {
                (MouseButton::Left, s)
            } else if let Some(s) = lower.strip_prefix("right") {
                (MouseButton::Right, s)
            } else if let Some(s) = lower.strip_prefix("middle") {
                (MouseButton::Middle, s)
            } else {
                return Err(format!("Invalid mouse gesture '{name}'").into());
            };
            match suffix {
                "click" => Gesture::Click(button),
                "doubleclick" => Gesture::DoubleClick(button),
                "clicktriangle" => Gesture::Triangle(button),
                _ => return Err(format!("Invalid mouse gesture '{name}'").into()),
            }
        }
    };
    Ok((gesture, modifiers))
}

impl Default for Configuration {
    fn default() -> Self {
        serde_json::from_str(include_str!("../configuration.example.json"))
            .expect("valid built-in configuration")
    }
}

impl Configuration {
    pub fn theme_index(&self) -> usize {
        theme::find(&self.theme).expect("validated theme")
    }

    fn keys(&self, context: &str) -> &Mappings {
        match context {
            "global" => &self.key_mappings.global,
            "viewer" => &self.key_mappings.viewer,
            "tree" => &self.key_mappings.tree,
            "table" => &self.key_mappings.table,
            "theme_picker" => &self.key_mappings.theme_picker,
            "help" => &self.key_mappings.help,
            _ => unreachable!("known input context"),
        }
    }

    fn mouse_map(&self, context: &str) -> &Mappings {
        match context {
            "tree" => &self.mouse_mappings.tree,
            "table" => &self.mouse_mappings.table,
            "theme_picker" => &self.mouse_mappings.theme_picker,
            "help" => &self.mouse_mappings.help,
            _ => unreachable!("known mouse context"),
        }
    }

    pub fn key_action(&self, context: &str, event: KeyEvent) -> Option<Action> {
        let key = KeyBinding::normalize(event.code, event.modifiers);
        let lookup = |context: &str| {
            let bindings = self.keys(context);
            // Exact bindings take priority over printable-text / any-key fallbacks.
            for (name, keys) in bindings {
                if keys
                    .iter()
                    .filter(|key| !key.starts_with('<'))
                    .any(|s| KeyBinding::parse(s).ok() == Some(key))
                {
                    return Action::parse(name);
                }
            }
            if bindings
                .get("filter_text")
                .is_some_and(|v| v.iter().any(|s| s == "<text>"))
                && matches!(event.code, KeyCode::Char(_))
                && !event
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
            {
                return Some(Action::FilterText);
            }
            if bindings
                .get("close_help")
                .is_some_and(|v| v.iter().any(|s| s == "<any>"))
            {
                return Some(Action::CloseHelp);
            }
            None
        };
        lookup("global").or_else(|| lookup(context)).or_else(|| {
            if context == "tree" || context == "table" {
                lookup("viewer")
            } else {
                None
            }
        })
    }

    pub fn mouse_action(
        &self,
        context: &str,
        gesture: Gesture,
        modifiers: KeyModifiers,
    ) -> Option<Action> {
        self.mouse_map(context).iter().find_map(|(name, gestures)| {
            gestures
                .iter()
                .any(|s| mouse_binding(s).ok() == Some((gesture, modifiers)))
                .then(|| Action::parse(name))
                .flatten()
        })
    }

    pub fn key_hint(&self, context: &str, name: &str) -> String {
        let keys = self.keys(context).get(name).cloned().unwrap_or_default();
        if keys.is_empty() {
            "unbound".into()
        } else {
            keys.join("/")
        }
    }

    pub fn mouse_hint(&self, context: &str, name: &str) -> String {
        let gestures = self
            .mouse_map(context)
            .get(name)
            .cloned()
            .unwrap_or_default();
        if gestures.is_empty() {
            "unbound".into()
        } else {
            gestures.join("/")
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 {
            return Err("Unsupported configuration schema_version (expected 1)".into());
        }
        if theme::find(&self.theme).is_none() {
            return Err(format!("Unknown theme '{}' (use --list-themes)", self.theme).into());
        }
        if !(1..=2000).contains(&self.mouse.double_click_ms) {
            return Err("mouse.double_click_ms must be between 1 and 2000".into());
        }
        if !(1..=1000).contains(&self.mouse.scroll_rows) {
            return Err("mouse.scroll_rows must be between 1 and 1000".into());
        }
        let defaults = Self::default();
        for context in ["global", "viewer", "tree", "table", "theme_picker", "help"] {
            let mut seen = HashSet::new();
            for (name, keys) in self.keys(context) {
                if !defaults.keys(context).contains_key(name) {
                    return Err(format!("Unknown key action key_mappings.{context}.{name}").into());
                }
                for key in keys {
                    if key == "<text>" && context == "theme_picker" && name == "filter_text" {
                        continue;
                    }
                    if key == "<any>" && context == "help" && name == "close_help" {
                        continue;
                    }
                    let binding = KeyBinding::parse(key)
                        .map_err(|e| format!("key_mappings.{context}.{name}: {e}"))?;
                    if !seen.insert(binding) {
                        return Err(
                            format!("Duplicate key '{key}' in key_mappings.{context}").into()
                        );
                    }
                }
            }
        }
        for context in ["tree", "table", "theme_picker", "help"] {
            let mut seen = HashSet::new();
            for (name, gestures) in self.mouse_map(context) {
                let allowed = match context {
                    "tree" => matches!(
                        Action::parse(name),
                        Some(
                            Action::SelectRow
                                | Action::ToggleNode
                                | Action::ToggleTable
                                | Action::ToggleTriangle
                                | Action::Up
                                | Action::Down
                                | Action::ScrollLeft
                                | Action::ScrollRight
                        )
                    ),
                    "table" => matches!(
                        Action::parse(name),
                        Some(
                            Action::SelectRow
                                | Action::InspectRow
                                | Action::ToggleTable
                                | Action::Up
                                | Action::Down
                                | Action::ScrollLeft
                                | Action::ScrollRight
                        )
                    ),
                    "theme_picker" => matches!(
                        Action::parse(name),
                        Some(Action::SelectRow | Action::Confirm | Action::Up | Action::Down)
                    ),
                    "help" => name == "close_help",
                    _ => false,
                };
                if !allowed {
                    return Err(
                        format!("Unknown mouse action mouse_mappings.{context}.{name}").into(),
                    );
                }
                for gesture in gestures {
                    let binding = mouse_binding(gesture)
                        .map_err(|e| format!("mouse_mappings.{context}.{name}: {e}"))?;
                    if !seen.insert(binding) {
                        return Err(format!(
                            "Duplicate mouse gesture '{gesture}' in mouse_mappings.{context}"
                        )
                        .into());
                    }
                }
            }
        }
        Ok(())
    }
}

pub fn default_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .filter(|s| !s.is_empty())
        .ok_or("HOME must be set to locate ~/.config/mwt-jv/configuration.json")?;
    Ok(PathBuf::from(home).join(".config/mwt-jv/configuration.json"))
}

fn merge(defaults: &mut serde_json::Value, overrides: serde_json::Value) {
    if let (Some(base), Some(custom)) = (defaults.as_object_mut(), overrides.as_object()) {
        for (name, value) in custom {
            if let Some(base) = base.get_mut(name) {
                merge(base, value.clone());
            } else {
                base.insert(name.clone(), value.clone());
            }
        }
    } else {
        *defaults = overrides;
    }
}

pub fn load(path: &Path) -> Result<Configuration> {
    let result = (|| -> Result<Configuration> {
        let text = fs::read_to_string(path)?;
        let overrides = serde_json::from_str(&text)?;
        let mut defaults = serde_json::to_value(Configuration::default())?;
        merge(&mut defaults, overrides);
        let config: Configuration = serde_json::from_value(defaults)?;
        config.validate()?;
        Ok(config)
    })();
    result.map_err(|e| format!("Configuration {}: {e}", path.display()).into())
}

pub fn load_or_create(path: &Path) -> Result<Configuration> {
    match fs::metadata(path) {
        Ok(_) => load(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut config = Configuration::default();
            // Migrate the previous single-theme preference, leaving it intact.
            if let Some(index) = theme::legacy_preference() {
                config.theme = theme::THEMES[index].id.into();
            }
            write_new(path, &config)?;
            load(path)
        }
        Err(error) => Err(format!("Configuration {}: {error}", path.display()).into()),
    }
}

fn contents(config: &Configuration) -> Result<String> {
    config.validate()?;
    Ok(serde_json::to_string_pretty(config)? + "\n")
}

fn write_new(path: &Path, config: &Configuration) -> Result<()> {
    use std::io::Write;
    fs::create_dir_all(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new(".")),
    )?;
    let text = contents(config)?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => file.write_all(text.as_bytes())?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub fn save_theme(path: &Path, index: usize) -> Result<()> {
    let mut config = load(path)?;
    config.theme = theme::THEMES
        .get(index)
        .ok_or("Unknown theme index")?
        .id
        .into();
    let text = contents(&config)?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, text)?;
    let result = fs::rename(&temporary, path);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temporary_path() -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!(
            "mwt-jv-config-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&folder).unwrap();
        folder.join("configuration.json")
    }
    fn clean(path: &Path) {
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn defaults_validate_and_resolve_shift_control_and_context_fallbacks() {
        let c = Configuration::default();
        c.validate().unwrap();
        assert_eq!(
            c.key_action(
                "tree",
                KeyEvent::new(KeyCode::Char('t'), KeyModifiers::SHIFT)
            ),
            Some(Action::ChooseTheme)
        );
        assert_eq!(
            c.key_action(
                "tree",
                KeyEvent::new(KeyCode::Char('T'), KeyModifiers::NONE)
            ),
            Some(Action::ChooseTheme)
        );
        assert_eq!(
            c.key_action("tree", KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
            Some(Action::ScrollRight)
        );
        assert_eq!(
            c.key_action("tree", KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            Some(Action::ToggleNode)
        );
        assert_eq!(
            c.key_action("table", KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            Some(Action::InspectRow)
        );
        assert_eq!(
            c.key_action(
                "theme_picker",
                KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)
            ),
            Some(Action::FilterText)
        );
        assert_eq!(
            c.key_action(
                "help",
                KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)
            ),
            Some(Action::CloseHelp)
        );
        for context in ["tree", "table", "theme_picker", "help"] {
            assert_eq!(
                c.key_action(
                    context,
                    KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::CONTROL)
                ),
                Some(Action::Quit)
            );
        }
        assert_eq!(
            KeyBinding::parse("Shift+Tab").unwrap(),
            KeyBinding::parse("BackTab").unwrap()
        );
        assert_eq!(
            KeyBinding::parse("Ctrl++").unwrap().code,
            KeyCode::Char('+')
        );
    }

    #[test]
    fn partial_config_overrides_defaults_and_empty_bindings_disable_actions() {
        let path = temporary_path();
        fs::write(&path, r#"{"theme":"nord","key_mappings":{"viewer":{"move_up":["w"],"move_down":[]}},"mouse_mappings":{"tree":{"toggle_node":["RightDoubleClick"]}}}"#).unwrap();
        let c = load(&path).unwrap();
        assert_eq!(c.theme_index(), theme::find("nord").unwrap());
        assert_eq!(
            c.key_action(
                "tree",
                KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE)
            ),
            Some(Action::Up)
        );
        assert_eq!(
            c.key_action(
                "tree",
                KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE)
            ),
            None
        );
        assert_eq!(
            c.key_action("tree", KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            c.mouse_action(
                "tree",
                Gesture::DoubleClick(MouseButton::Right),
                KeyModifiers::NONE
            ),
            Some(Action::ToggleNode)
        );
        assert_eq!(
            c.mouse_action(
                "tree",
                Gesture::Click(MouseButton::Left),
                KeyModifiers::SHIFT
            ),
            Some(Action::ToggleTable)
        );
        clean(&path);
    }

    #[test]
    fn malformed_or_unsupported_configuration_is_never_overwritten() {
        let path = temporary_path();
        for input in [
            "{broken",
            "null",
            r#"{"unknown":true}"#,
            r#"{"theme":"not-a-theme"}"#,
            r#"{"schema_version":2}"#,
            r#"{"key_mappings":{"viewer":{"unknown_action":["x"]}}}"#,
            r#"{"key_mappings":{"viewer":{"show_help":["NotAKey"]}}}"#,
            r#"{"key_mappings":{"viewer":{"back":["Esc","Escape"]}}}"#,
            r#"{"mouse_mappings":{"tree":{"select_row":["Banana"]}}}"#,
            r#"{"mouse":{"double_click_ms":0}}"#,
        ] {
            fs::write(&path, input).unwrap();
            let error = load_or_create(&path).unwrap_err().to_string();
            assert!(
                error.contains("configuration.json"),
                "include the failing path: {error}"
            );
            assert!(save_theme(&path, 0).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), input);
        }
        clean(&path);
    }

    #[test]
    fn create_and_theme_save_keep_custom_keyboard_and_mouse_mappings() {
        let path = temporary_path();
        load_or_create(&path).unwrap();
        let mut c = load(&path).unwrap();
        c.key_mappings
            .viewer
            .insert("move_down".into(), vec!["x".into()]);
        c.mouse_mappings
            .tree
            .insert("toggle_node".into(), vec!["RightDoubleClick".into()]);
        c.mouse.double_click_ms = 750;
        fs::write(&path, contents(&c).unwrap()).unwrap();
        // Saving reloads the file, so external mapping edits are retained.
        save_theme(&path, theme::find("dracula").unwrap()).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.theme, "dracula");
        assert_eq!(loaded.key_mappings.viewer["move_down"], ["x"]);
        assert_eq!(
            loaded.mouse_mappings.tree["toggle_node"],
            ["RightDoubleClick"]
        );
        assert_eq!(loaded.mouse.double_click_ms, 750);
        let original = fs::read_to_string(&path).unwrap();
        load_or_create(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        clean(&path);
    }
}
