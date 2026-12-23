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
        if modifiers.contains(KeyModifiers::SHIFT)
            && matches!(code, KeyCode::Char(c) if c != ' ' && !c.is_ascii_alphabetic())
        {
            return Err(format!(
                "Unsupported shifted character key '{name}': bind the resulting character directly (for example, '!' instead of 'Shift+1')"
            )
            .into());
        }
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
                    .filter(|key| key.as_str() != "<text>" && key.as_str() != "<any>")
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
        if theme::find(&self.theme).is_none() && !theme::valid_gallery_id(&self.theme) {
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
                    "help" => matches!(
                        Action::parse(name),
                        Some(Action::CloseHelp | Action::Up | Action::Down)
                    ),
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
                    if context != "tree" && matches!(binding.0, Gesture::Triangle(_)) {
                        return Err(format!(
                            "mouse_mappings.{context}.{name}: gesture '{gesture}' is only supported in the tree context"
                        )
                        .into());
                    }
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
        let mut overrides: serde_json::Value = serde_json::from_str(&text)?;
        let mut defaults = serde_json::to_value(Configuration::default())?;
        // Previously generated configs contain full default arrays. Inherit the
        // added aliases only for unchanged lists, never custom or disabled ones.
        if let Some(viewer) = overrides
            .pointer_mut("/key_mappings/viewer")
            .and_then(serde_json::Value::as_object_mut)
        {
            for (action, old_keys) in [
                ("page_up", ["PageUp", "b"]),
                ("page_down", ["PageDown", "f"]),
                ("first_row", ["Home", "g"]),
                ("last_row", ["End", "G"]),
            ] {
                if viewer.get(action) == Some(&serde_json::json!(old_keys)) {
                    viewer.remove(action);
                }
            }
        }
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
                config.theme = theme::THEMES[index].id.to_string();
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

pub fn save_theme(path: &Path, name: &str) -> Result<()> {
    // Resolve links before the atomic replacement so the link itself stays intact.
    let target = fs::canonicalize(path).map_err(|error| {
        format!(
            "Configuration {}: cannot resolve configuration target: {error}",
            path.display()
        )
    })?;
    let mut config = load(&target)?;
    config.theme = name.into();
    let text = contents(&config)?;
    let temporary = target.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, text)?;
    let result = fs::rename(&temporary, &target);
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
    fn navigation_aliases_upgrade_old_defaults_without_overriding_custom_bindings() {
        let path = temporary_path();
        fs::write(&path, r#"{"key_mappings":{"viewer":{"page_up":["PageUp","b"],"page_down":["PageDown","f"],"first_row":["Home","g"],"last_row":["End","G"]}}}"#).unwrap();
        let original = fs::read_to_string(&path).unwrap();
        let config = load(&path).unwrap();
        for context in ["tree", "table"] {
            for (event, action) in [
                (
                    KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL),
                    Action::PageUp,
                ),
                (
                    KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL),
                    Action::PageDown,
                ),
                (
                    KeyEvent::new(KeyCode::Char('<'), KeyModifiers::NONE),
                    Action::First,
                ),
                (
                    KeyEvent::new(KeyCode::Char('<'), KeyModifiers::SHIFT),
                    Action::First,
                ),
                (
                    KeyEvent::new(KeyCode::Char('>'), KeyModifiers::NONE),
                    Action::Last,
                ),
                (
                    KeyEvent::new(KeyCode::Char('>'), KeyModifiers::SHIFT),
                    Action::Last,
                ),
            ] {
                assert_eq!(config.key_action(context, event), Some(action));
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::write(&path, r#"{"key_mappings":{"viewer":{"page_up":[],"page_down":["x"],"first_row":[],"last_row":["z"]}}}"#).unwrap();
        let config = load(&path).unwrap();
        for context in ["tree", "table"] {
            for event in [
                KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL),
                KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL),
                KeyEvent::new(KeyCode::Char('<'), KeyModifiers::NONE),
                KeyEvent::new(KeyCode::Char('>'), KeyModifiers::NONE),
            ] {
                assert_eq!(config.key_action(context, event), None);
            }
            assert_eq!(
                config.key_action(
                    context,
                    KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)
                ),
                Some(Action::PageDown)
            );
            assert_eq!(
                config.key_action(
                    context,
                    KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)
                ),
                Some(Action::Last)
            );
        }
        clean(&path);
    }

    #[test]
    fn shifted_nonletter_notation_cannot_capture_plain_depth_keys() {
        let path = temporary_path();
        for binding in ["Shift+1", "Shift+!", "Shift+\u{e9}", "Ctrl+Shift+1"] {
            let mut c = Configuration::default();
            c.key_mappings
                .tree
                .insert("expand_all".into(), vec![binding.into()]);
            assert_eq!(
                c.key_action(
                    "tree",
                    KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE)
                ),
                Some(Action::Depth(1))
            );
            let input = serde_json::to_string(&c).unwrap();
            fs::write(&path, &input).unwrap();
            let error = load_or_create(&path).unwrap_err().to_string();
            assert!(error.contains("key_mappings.tree.expand_all"), "{error}");
            assert!(error.contains(binding), "{error}");
            assert!(error.contains("resulting character"), "{error}");
            assert!(save_theme(&path, "nord").is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), input);
        }
        clean(&path);
    }

    #[test]
    fn literal_punctuation_and_shifted_named_keys_remain_distinct() {
        let mut c = Configuration::default();
        c.key_mappings
            .viewer
            .insert("choose_theme".into(), vec!["Shift+t".into()]);
        c.key_mappings
            .global
            .insert("quit".into(), vec!["Ctrl+Shift+q".into()]);
        c.key_mappings
            .tree
            .insert("expand_all".into(), vec!["!".into(), "Shift+Space".into()]);
        c.key_mappings
            .tree
            .insert("collapse_all".into(), vec!["BackTab".into()]);
        c.validate().unwrap();
        for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
            assert_eq!(
                c.key_action("tree", KeyEvent::new(KeyCode::Char('!'), modifiers)),
                Some(Action::ExpandAll)
            );
            assert_eq!(
                c.key_action("tree", KeyEvent::new(KeyCode::Char('?'), modifiers)),
                Some(Action::ShowHelp)
            );
        }
        assert_eq!(
            c.key_action(
                "tree",
                KeyEvent::new(KeyCode::Char(' '), KeyModifiers::SHIFT)
            ),
            Some(Action::ExpandAll)
        );
        assert_eq!(
            c.key_action(
                "tree",
                KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE)
            ),
            Some(Action::ToggleNode)
        );
        for event in [
            KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT),
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
        ] {
            assert_eq!(c.key_action("tree", event), Some(Action::CollapseAll));
        }
        assert_eq!(
            c.key_action("tree", KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            None
        );
        for depth in 0..=9 {
            assert_eq!(
                c.key_action(
                    "tree",
                    KeyEvent::new(KeyCode::Char(char::from(b'0' + depth)), KeyModifiers::NONE)
                ),
                Some(Action::Depth(depth))
            );
        }
        assert_eq!(
            c.key_action(
                "tree",
                KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE)
            ),
            Some(Action::ToggleTable)
        );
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
        for event in [
            KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL),
            KeyEvent::new(
                KeyCode::Char('Q'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
        ] {
            assert_eq!(c.key_action("tree", event), Some(Action::Quit));
        }
    }

    #[test]
    fn triangle_gestures_are_rejected_in_contexts_without_tree_triangles() {
        let path = temporary_path();
        for (context, action, gesture) in [
            ("table", "inspect_row", "LeftClickTriangle"),
            ("theme_picker", "confirm", "Shift+RightClickTriangle"),
            ("help", "close_help", "MiddleClickTriangle"),
        ] {
            let input = serde_json::json!({
                "mouse_mappings": {
                    (context): { (action): [gesture] }
                }
            })
            .to_string();
            fs::write(&path, &input).unwrap();
            let error = load_or_create(&path).unwrap_err().to_string();
            assert!(
                error.contains(&format!("mouse_mappings.{context}.{action}")),
                "{error}"
            );
            assert!(error.contains(gesture), "{error}");
            assert!(
                error.contains("only supported in the tree context"),
                "{error}"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), input);
        }
        let mut c = Configuration::default();
        c.mouse_mappings.tree.insert(
            "toggle_node".into(),
            vec!["Shift+MiddleClickTriangle".into()],
        );
        c.validate().unwrap();
        assert_eq!(
            c.mouse_action(
                "tree",
                Gesture::Triangle(MouseButton::Middle),
                KeyModifiers::SHIFT
            ),
            Some(Action::ToggleNode)
        );
        clean(&path);
    }

    #[test]
    fn partial_config_overrides_defaults_and_empty_bindings_disable_actions() {
        let path = temporary_path();
        fs::write(&path, r#"{"theme":"nord","key_mappings":{"viewer":{"move_up":["w"],"move_down":[]}},"mouse_mappings":{"tree":{"toggle_node":["RightDoubleClick"]}}}"#).unwrap();
        let c = load(&path).unwrap();
        assert_eq!(c.theme, "nord");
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
            assert!(save_theme(&path, "nord").is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), input);
        }
        clean(&path);
    }

    #[cfg(unix)]
    #[test]
    fn theme_save_updates_symlink_targets_atomically_for_default_and_custom_paths() {
        use std::{io::Read, os::unix::fs::symlink};

        for (name, destination) in [
            (
                ".config/mwt-jv/configuration.json",
                "../../links/current.json",
            ),
            ("custom/settings.json", "../links/current.json"),
        ] {
            let path = temporary_path();
            let root = path.parent().unwrap();
            let link = root.join(name);
            let intermediate = root.join("links/current.json");
            let target = root.join("targets/settings.json");
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            fs::create_dir_all(intermediate.parent().unwrap()).unwrap();
            load_or_create(&target).unwrap();
            symlink("../targets/settings.json", &intermediate).unwrap();
            symlink(destination, &link).unwrap();
            let mut c = load_or_create(&link).unwrap();
            c.key_mappings
                .viewer
                .insert("move_down".into(), vec!["x".into()]);
            c.mouse_mappings
                .tree
                .insert("toggle_node".into(), vec!["RightDoubleClick".into()]);
            fs::write(&target, contents(&c).unwrap()).unwrap();
            let original = fs::read_to_string(&target).unwrap();
            let mut original_file = fs::File::open(&target).unwrap();

            save_theme(&link, "dracula").unwrap();

            assert_eq!(fs::read_link(&link).unwrap(), Path::new(destination));
            assert_eq!(
                fs::read_link(&intermediate).unwrap(),
                Path::new("../targets/settings.json")
            );
            let updated = load(&target).unwrap();
            assert_eq!(updated.theme, "dracula");
            assert_eq!(updated.key_mappings.viewer["move_down"], ["x"]);
            assert_eq!(
                updated.mouse_mappings.tree["toggle_node"],
                ["RightDoubleClick"]
            );
            assert_eq!(load(&link).unwrap().theme, "dracula");
            let mut original_contents = String::new();
            original_file
                .read_to_string(&mut original_contents)
                .unwrap();
            assert_eq!(
                original_contents, original,
                "replace the target, not its contents"
            );
            clean(&path);
        }
    }

    #[cfg(unix)]
    #[test]
    fn dangling_symlink_targets_report_errors_without_replacing_links() {
        use std::os::unix::fs::symlink;

        for chain in [false, true] {
            let path = temporary_path();
            let root = path.parent().unwrap();
            let intermediate = root.join("links/current.json");
            let missing = root.join("targets/missing.json");
            fs::create_dir_all(intermediate.parent().unwrap()).unwrap();
            fs::create_dir_all(missing.parent().unwrap()).unwrap();
            symlink("../targets/missing.json", &intermediate).unwrap();
            let destination = if chain {
                "links/current.json"
            } else {
                "targets/missing.json"
            };
            symlink(destination, &path).unwrap();

            let load_error = load_or_create(&path).unwrap_err().to_string();
            assert!(
                load_error.contains(&path.display().to_string()),
                "{load_error}"
            );
            let error = save_theme(&path, "nord").unwrap_err().to_string();
            assert!(error.contains(&path.display().to_string()), "{error}");
            assert!(
                error.contains("cannot resolve configuration target"),
                "{error}"
            );
            assert!(!missing.exists());
            assert_eq!(fs::read_link(&path).unwrap(), Path::new(destination));
            assert_eq!(
                fs::read_link(&intermediate).unwrap(),
                Path::new("../targets/missing.json")
            );
            assert_eq!(fs::read_dir(missing.parent().unwrap()).unwrap().count(), 0);
            clean(&path);
        }
    }

    #[test]
    fn gallery_preferences_round_trip_without_network_and_keep_bindings() {
        let path = temporary_path();
        fs::write(
            &path,
            r#"{"theme":"base16-ocean","key_mappings":{"viewer":{"move_down":["x"]}}}"#,
        )
        .unwrap();
        let config = load(&path).unwrap();
        assert_eq!(config.theme, "base16-ocean");
        save_theme(&path, "tinted8-catppuccin-latte").unwrap();
        let config = load(&path).unwrap();
        assert_eq!(config.theme, "tinted8-catppuccin-latte");
        assert_eq!(config.key_mappings.viewer["move_down"], ["x"]);
        let original = fs::read_to_string(&path).unwrap();
        assert!(save_theme(&path, "base16-../../bad").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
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
        save_theme(&path, "dracula").unwrap();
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
