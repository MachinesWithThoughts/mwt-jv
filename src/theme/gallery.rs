use super::{THEMES, Theme};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const GALLERY_URL: &str = "https://tinted-theming.github.io/tinted-gallery/";
const GALLERY_ASSET: &str = "https://tinted-theming.github.io/tinted-gallery/assets/gallery.js";
const MAX_DOWNLOAD: u64 = 8 * 1024 * 1024;
const MAX_SCHEME: u64 = 256 * 1024;
type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

pub struct Catalog {
    pub themes: Vec<Theme>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            themes: THEMES.to_vec(),
        }
    }
}

impl Catalog {
    pub fn find(&self, name: &str) -> Option<usize> {
        self.themes
            .iter()
            .position(|theme| theme.id.eq_ignore_ascii_case(name))
            .or_else(|| {
                self.themes
                    .iter()
                    .position(|theme| theme.name.eq_ignore_ascii_case(name))
            })
    }

    pub fn matching(&self, filter: &str) -> Vec<usize> {
        let filter = filter.to_lowercase();
        self.themes
            .iter()
            .enumerate()
            .filter_map(|(index, theme)| {
                (theme.id.contains(&filter) || theme.name.to_lowercase().contains(&filter))
                    .then_some(index)
            })
            .collect()
    }

    pub fn load(requested: Option<&str>) -> Result<Self> {
        Self::load_at(cache_path().as_deref(), requested, download)
    }

    fn load_at(
        cache: Option<&Path>,
        requested: Option<&str>,
        fetch: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let mut catalog = Self::default();
        if let Some(cache) = cache {
            let mut cached = BTreeMap::new();
            match fs::read_dir(cache) {
                Ok(entries) => {
                    for entry in entries {
                        let Ok(entry) = entry else { continue };
                        let path = entry.path();
                        if path.extension().is_none_or(|ext| ext != "json") {
                            continue;
                        }
                        let parsed = read_bounded_path(&path, MAX_SCHEME).and_then(|bytes| {
                            let value = serde_json::from_slice::<Value>(&bytes)?;
                            let theme = scheme_theme(&value)?;
                            if path.file_stem().and_then(|s| s.to_str()) != Some(theme.id.as_ref())
                            {
                                return Err(invalid("Cache filename and theme ID disagree").into());
                            }
                            Ok(theme)
                        });
                        let theme = match parsed {
                            Ok(theme) => theme,
                            Err(error) => {
                                if requested.is_some_and(|id| {
                                    super::find(id).is_none()
                                        && path.file_stem().and_then(|s| s.to_str()) == Some(id)
                                }) {
                                    return Err(invalid(format!(
                                        "Invalid cached theme {}: {error}. Remove this file and retry to download it again from {GALLERY_URL}",
                                        path.display(),
                                    )).into());
                                }
                                continue;
                            }
                        };
                        cached.insert(theme.id.to_string(), theme);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            for theme in cached.into_values() {
                if catalog.themes.iter().all(|entry| entry.id != theme.id) {
                    catalog.themes.push(theme);
                }
            }
        }
        let Some(requested) = requested else {
            return Ok(catalog);
        };
        if super::find(requested).is_some()
            || catalog.themes.iter().any(|theme| theme.id == requested)
        {
            return Ok(catalog);
        }
        if !valid_gallery_id(requested) {
            return Err(unknown_theme(requested).into());
        }
        let cache = cache.ok_or_else(|| {
            invalid("Cannot cache downloaded themes: set an absolute XDG_CACHE_HOME or HOME")
        })?;
        let bytes = fetch().map_err(|error| {
            invalid(format!(
                "Could not download theme '{requested}': {error}. Browse {GALLERY_URL}",
            ))
        })?;
        let value = select_scheme(&bytes, requested)?;
        let theme = scheme_theme(&value)
            .map_err(|error| invalid(format!("Invalid gallery theme '{requested}': {error}",)))?;
        let bytes = serde_json::to_vec(&value)?;
        if bytes.len() as u64 > MAX_SCHEME {
            return Err(invalid("Gallery theme exceeds the cache size limit").into());
        }
        fs::create_dir_all(cache)?;
        let mut temp = TempFile::new(cache)?;
        temp.file.write_all(&bytes)?;
        temp.file.sync_all()?;
        fs::rename(&temp.path, cache.join(format!("{requested}.json")))?;
        catalog.themes.push(theme);
        Ok(catalog)
    }
}

pub fn valid_gallery_id(id: &str) -> bool {
    if id.len() > 128 {
        return false;
    }
    let Some(slug) = ["base16-", "base24-", "tinted8-"]
        .into_iter()
        .find_map(|prefix| id.strip_prefix(prefix))
    else {
        return false;
    };
    !slug.is_empty()
        && slug
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && slug
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn cache_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|p| !p.is_empty())
                .map(|p| PathBuf::from(p).join(".cache"))
                .filter(|p| p.is_absolute())
        })
        .map(|p| p.join("mwt-jv/themes"))
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn unknown_theme(id: &str) -> io::Error {
    invalid(format!(
        "Unknown theme '{id}'. Use an exact gallery ID (for example base16-ocean) from {GALLERY_URL}"
    ))
}

fn select_scheme(bytes: &[u8], requested: &str) -> Result<Value> {
    if bytes.len() as u64 > MAX_DOWNLOAD {
        return Err(invalid("Gallery response exceeds the 8 MiB size limit").into());
    }
    let json = bytes.strip_prefix(b"const SCHEMES = ").ok_or_else(|| {
        invalid("Unrecognized gallery format: expected const SCHEMES = JSON array")
    })?;
    // Deserialize only the data declaration; never evaluate the gallery's JavaScript.
    let mut stream = serde_json::Deserializer::from_slice(json).into_iter::<Vec<Value>>();
    let schemes = stream
        .next()
        .ok_or_else(|| invalid("Missing gallery scheme array"))??;
    if !json[stream.byte_offset()..]
        .iter()
        .copied()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| b == b';')
    {
        return Err(invalid("Malformed gallery scheme declaration").into());
    }
    schemes
        .into_iter()
        .find(|v| v.get("id").and_then(Value::as_str) == Some(requested))
        .ok_or_else(|| unknown_theme(requested).into())
}

fn read_bounded_path(path: &Path, limit: u64) -> Result<Vec<u8>> {
    read_bounded(File::open(path)?, limit)
}

fn read_bounded(file: File, limit: u64) -> Result<Vec<u8>> {
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(invalid("Theme data exceeds the size limit or is not a regular file").into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("Theme data exceeds the size limit").into());
    }
    Ok(bytes)
}

fn download() -> Result<Vec<u8>> {
    let temp = TempFile::new(&std::env::temp_dir())?;
    let status = Command::new("curl")
        .args([
            "--disable",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "3",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--max-filesize",
            "8388608",
            "--output",
        ])
        .arg(&temp.path)
        .arg(GALLERY_ASSET)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| invalid(format!("Could not run curl: {error}")))?;
    if !status.success() {
        return Err(invalid(format!(
            "curl failed ({status}); check network/proxy settings and the 8 MiB download limit"
        ))
        .into());
    }
    read_bounded(temp.file.try_clone()?, MAX_DOWNLOAD)
}

struct TempFile {
    path: PathBuf,
    file: File,
}

impl TempFile {
    fn new(directory: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for _ in 0..16 {
            let path = directory.join(format!(
                ".mwt-jv-theme-{}-{timestamp}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => return Ok(Self { path, file }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Cannot allocate temporary theme file",
        ))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn scheme_theme(value: &Value) -> Result<Theme> {
    validate_metadata(value, 0)?;
    let object = value
        .as_object()
        .ok_or_else(|| invalid("Scheme must be an object"))?;
    let text = |key| {
        object
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(format!("Missing scheme {key}")))
    };
    let id = text("id")?;
    if !valid_gallery_id(id) {
        return Err(invalid("Invalid gallery ID").into());
    }
    let name = text("name")?;
    if name.trim().is_empty() || name.len() > 200 {
        return Err(invalid("Invalid theme name").into());
    }
    if text("author")?.trim().is_empty() {
        return Err(invalid("Missing theme attribution").into());
    }
    let system = text("system")?;
    if !["base16", "base24", "tinted8"].contains(&system) || !id.starts_with(&format!("{system}-"))
    {
        return Err(invalid("Gallery ID and color system disagree").into());
    }
    if !["light", "dark"].contains(&text("variant")?) {
        return Err(invalid("Invalid theme variant").into());
    }
    if let Some(slug) = object.get("slug")
        && slug.as_str() != id.strip_prefix(&format!("{system}-"))
    {
        return Err(invalid("Gallery ID and slug disagree").into());
    }
    let palette = color_map(object.get("palette"))?;
    let colors;
    if system == "tinted8" {
        for name in [
            "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "orange",
            "gray", "brown",
        ] {
            for tone in ["normal", "bright", "dim"] {
                required(&palette, &format!("{name}-{tone}"))?;
            }
        }
        let ui = color_map(object.get("ui"))?;
        let syntax = color_map(object.get("syntax"))?;
        colors = [
            required(&ui, "global.background.normal")?,
            required(&ui, "global.foreground.normal")?,
            required(&ui, "selection.background")?,
            required(&syntax, "comment")?,
            required(&ui, "accent.normal")?,
            required(&syntax, "variable.other.property")?,
            required(&syntax, "string.quoted.double")?,
            required(&syntax, "constant.numeric")?,
            required(&syntax, "constant.language")?,
        ];
    } else {
        for index in 0..if system == "base24" { 24 } else { 16 } {
            required(&palette, &format!("base{index:02X}"))?;
        }
        colors = [
            "base00", "base05", "base02", "base04", "base0D", "base0D", "base0B", "base09",
            "base0E",
        ]
        .map(|key| palette[key]);
        // Validate optional resolved maps too, rather than caching malformed colors.
        for key in ["ui", "syntax"] {
            if let Some(map) = object.get(key) {
                color_map(Some(map))?;
            }
        }
    }
    let mut colors = colors;
    let bg = colors[0];
    let selected = colors[2];
    // Keep the gallery background exact, even when the source palette needs repair.
    if !(0..=255).any(|channel| {
        let foreground = [channel; 3];
        contrast(foreground, bg) >= 4.5 && contrast(foreground, selected) >= 4.5
    }) {
        let foreground = if luminance(bg) < 0.179 {
            [255; 3]
        } else {
            [0; 3]
        };
        colors[2] = readable(selected, |candidate| contrast(candidate, foreground) >= 4.5);
    }
    for index in [1, 3, 4, 5, 6, 7, 8] {
        let minimum = if index == 1 { 4.5 } else { 3.0 };
        colors[index] = readable(colors[index], |candidate| {
            contrast(candidate, bg) >= minimum && contrast(candidate, colors[2]) >= minimum
        });
    }
    let [
        bg,
        text,
        selected,
        muted,
        accent,
        key,
        string,
        number,
        boolean,
    ] = colors.map(|[r, g, b]| ratatui::style::Color::Rgb(r, g, b));
    Ok(Theme {
        id: Cow::Owned(id.to_owned()),
        name: Cow::Owned(name.to_owned()),
        bg,
        text,
        selected,
        muted,
        accent,
        key,
        string,
        number,
        boolean,
    })
}

fn validate_metadata(value: &Value, depth: usize) -> Result<()> {
    if depth > 16 {
        return Err(invalid("Scheme metadata is nested too deeply").into());
    }
    match value {
        Value::String(text) if text.len() > 4096 || text.chars().any(char::is_control) => {
            return Err(
                invalid("Scheme metadata contains oversized text or control characters").into(),
            );
        }
        Value::Array(values) => {
            for value in values {
                validate_metadata(value, depth + 1)?;
            }
        }
        Value::Object(values) => {
            for (key, value) in values {
                if key.len() > 128 || key.chars().any(char::is_control) {
                    return Err(invalid("Invalid scheme metadata key").into());
                }
                validate_metadata(value, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn color_map(value: Option<&Value>) -> Result<BTreeMap<String, [u8; 3]>> {
    let object: &Map<String, Value> = value
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("Missing or invalid color map"))?;
    object
        .iter()
        .map(|(key, value)| Ok((key.clone(), parse_color(value)?)))
        .collect()
}

fn parse_color(value: &Value) -> Result<[u8; 3]> {
    let hex = value
        .get("hex_str")
        .and_then(Value::as_str)
        .and_then(|s| s.strip_prefix('#'))
        .filter(|s| s.len() == 6 && s.is_ascii())
        .ok_or_else(|| invalid("Color must contain a #RRGGBB hex_str"))?;
    let mut color = [0; 3];
    for (index, channel) in color.iter_mut().enumerate() {
        *channel = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16)?;
    }
    if let Some(rgb) = value.get("rgb") {
        let rgb = rgb
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or_else(|| invalid("Invalid RGB color"))?;
        if !rgb
            .iter()
            .zip(color)
            .all(|(a, b)| a.as_u64() == Some(u64::from(b)))
        {
            return Err(invalid("RGB and hex color disagree").into());
        }
    }
    Ok(color)
}

fn required(palette: &BTreeMap<String, [u8; 3]>, key: &str) -> Result<[u8; 3]> {
    palette
        .get(key)
        .copied()
        .ok_or_else(|| invalid(format!("Missing color {key}")).into())
}

fn readable(rgb: [u8; 3], usable: impl Fn([u8; 3]) -> bool) -> [u8; 3] {
    if usable(rgb) {
        return rgb;
    }
    // Search shade/tint ramps to retain hue, with grays covering shared contrast
    // intervals between a very dark and a very light row background.
    (0..=255u16)
        .flat_map(|amount| {
            let blend = |target: u16| {
                rgb.map(|channel| {
                    ((u16::from(channel) * (255 - amount) + target * amount) / 255) as u8
                })
            };
            [blend(0), blend(255), [amount as u8; 3]]
        })
        .filter(|candidate| usable(*candidate))
        .min_by_key(|candidate| {
            candidate
                .iter()
                .zip(rgb)
                .map(|(a, b)| {
                    let delta = i32::from(*a) - i32::from(b);
                    delta * delta
                })
                .sum::<i32>()
        })
        .expect("at least one readable RGB color")
}

fn luminance(rgb: [u8; 3]) -> f64 {
    let channels = rgb.map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;
    use serde_json::json;

    struct Cache(PathBuf);
    impl Cache {
        fn new() -> Self {
            let temp = TempFile::new(&std::env::temp_dir()).unwrap();
            let path = temp.path.with_extension("cache");
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Cache {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn color(rgb: [u8; 3]) -> Value {
        json!({"hex_str": format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]), "rgb": rgb})
    }

    fn fixture(system: &str, slug: &str) -> Value {
        let mut palette = Map::new();
        if system == "tinted8" {
            for name in [
                "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "orange",
                "gray", "brown",
            ] {
                for tone in ["normal", "bright", "dim"] {
                    palette.insert(format!("{name}-{tone}"), color([95, 95, 95]));
                }
            }
        } else {
            for index in 0..if system == "base24" { 24 } else { 16 } {
                palette.insert(format!("base{index:02X}"), color([255, 255, 255]));
            }
            for (key, rgb) in [
                ("base00", [0, 0, 0]),
                ("base02", [0, 0, 95]),
                ("base04", [175, 175, 175]),
                ("base0D", [95, 215, 255]),
                ("base0B", [95, 255, 95]),
                ("base09", [255, 215, 95]),
                ("base0E", [255, 135, 255]),
            ] {
                palette.insert(key.to_string(), color(rgb));
            }
        }
        let mut value = json!({"id": format!("{system}-{slug}"), "name": "Fixture",
            "author": "Fixture Author", "system": system, "variant": "dark", "slug": slug,
            "palette": palette, "license": {"name": "MIT", "url": "https://example.com/license"}});
        if system == "tinted8" {
            value["ui"] = json!({"global.background.normal": color([0, 0, 0]),
                "global.foreground.normal": color([255, 255, 255]),
                "selection.background": color([0, 0, 95]), "accent.normal": color([95, 215, 255])});
            value["syntax"] = json!({"comment": color([175, 175, 175]),
                "variable.other.property": color([255, 255, 0]), "string.quoted.double": color([95, 255, 95]),
                "constant.numeric": color([255, 215, 95]), "constant.language": color([255, 135, 255])});
        }
        value
    }

    fn gallery(values: Vec<Value>) -> Vec<u8> {
        format!(
            "const SCHEMES = {};\nthrow new Error('must not execute');",
            serde_json::to_string(&values).unwrap()
        )
        .into_bytes()
    }

    fn offline() -> Result<Vec<u8>> {
        panic!("cached/list requests must not fetch")
    }
    fn rgb(color: Color) -> [u8; 3] {
        let Color::Rgb(r, g, b) = color else {
            panic!("expected RGB color")
        };
        [r, g, b]
    }

    #[test]
    fn maps_all_color_systems_and_resolved_tinted8_roles() {
        for system in ["base16", "base24", "tinted8"] {
            let theme = scheme_theme(&fixture(system, "fixture")).unwrap();
            assert_eq!(theme.bg, Color::Rgb(0, 0, 0));
            assert_eq!(theme.text, Color::Rgb(255, 255, 255));
            assert_eq!(theme.selected, Color::Rgb(0, 0, 95));
            assert_eq!(theme.muted, Color::Rgb(175, 175, 175));
            assert_eq!(theme.accent, Color::Rgb(95, 215, 255));
            assert_eq!(
                theme.key,
                if system == "tinted8" {
                    Color::Rgb(255, 255, 0)
                } else {
                    Color::Rgb(95, 215, 255)
                }
            );
            assert_eq!(theme.string, Color::Rgb(95, 255, 95));
            assert_eq!(theme.number, Color::Rgb(255, 215, 95));
            assert_eq!(theme.boolean, Color::Rgb(255, 135, 255));
        }
    }

    #[test]
    fn adjusts_unreadable_colors_for_both_row_backgrounds() {
        let mut value = fixture("base16", "contrast");
        value["palette"]["base02"] = color([255, 255, 255]);
        value["palette"]["base05"] = color([0, 0, 0]);
        value["palette"]["base0D"] = color([0, 0, 0]);
        let theme = scheme_theme(&value).unwrap();
        assert_ne!(theme.bg, theme.selected);
        for bg in [theme.bg, theme.selected] {
            assert!(contrast(rgb(theme.text), rgb(bg)) >= 4.5);
            for fg in [
                theme.muted,
                theme.accent,
                theme.key,
                theme.string,
                theme.number,
                theme.boolean,
            ] {
                assert!(contrast(rgb(fg), rgb(bg)) >= 3.0);
            }
        }
    }

    #[test]
    fn preserves_off_grid_backgrounds_while_repairing_unreadable_palettes() {
        for system in ["base16", "base24", "tinted8"] {
            for background in [[3, 26, 22], [249, 243, 227]] {
                let mut value = fixture(system, "exact-background");
                let opposite = if background[0] < 128 {
                    [255; 3]
                } else {
                    [0; 3]
                };
                if system == "tinted8" {
                    for color_value in value["ui"].as_object_mut().unwrap().values_mut() {
                        *color_value = color(background);
                    }
                    for color_value in value["syntax"].as_object_mut().unwrap().values_mut() {
                        *color_value = color(background);
                    }
                    value["ui"]["selection.background"] = color(opposite);
                } else {
                    for color_value in value["palette"].as_object_mut().unwrap().values_mut() {
                        *color_value = color(background);
                    }
                    value["palette"]["base02"] = color(opposite);
                }
                let theme = scheme_theme(&value).unwrap();
                assert_eq!(rgb(theme.bg), background, "{system}");
                assert_ne!(rgb(theme.selected), opposite);
                assert_ne!(rgb(theme.text), background);
                for row_background in [theme.bg, theme.selected] {
                    assert!(contrast(rgb(theme.text), rgb(row_background)) >= 4.5);
                    for foreground in [
                        theme.muted,
                        theme.accent,
                        theme.key,
                        theme.string,
                        theme.number,
                        theme.boolean,
                    ] {
                        assert!(contrast(rgb(foreground), rgb(row_background)) >= 3.0);
                    }
                }
            }
        }
    }

    #[test]
    fn validates_ids_metadata_and_complete_palettes() {
        for id in ["base16-ocean", "base24-dracula", "tinted8-catppuccin-latte"] {
            assert!(valid_gallery_id(id));
        }
        for id in [
            "base16-",
            "base16-../evil",
            "base16-/evil",
            "base16-Upper",
            "base16-x\n",
            "base16--x",
            "base16-x-",
            "other-ocean",
        ] {
            assert!(!valid_gallery_id(id), "{id:?}");
        }
        assert!(!valid_gallery_id(&format!("base16-{}", "a".repeat(128))));
        for system in ["base16", "base24", "tinted8"] {
            let mut value = fixture(system, "bad");
            let missing = if system == "tinted8" {
                "brown-dim"
            } else {
                "base0F"
            };
            value["palette"].as_object_mut().unwrap().remove(missing);
            assert!(scheme_theme(&value).is_err());
        }
        for (key, bad) in [
            ("name", json!("bad\u{1b}[31m")),
            ("name", json!("x".repeat(201))),
            ("author", json!("")),
            ("system", json!("other")),
        ] {
            let mut value = fixture("base16", "bad");
            value[key] = bad;
            assert!(scheme_theme(&value).is_err());
        }
        for bad in [
            json!({"hex_str":"#gg0000"}),
            json!({"hex_str":"#123"}),
            json!({"hex_str":"#ffffff", "rgb":[0,0,0]}),
        ] {
            let mut value = fixture("base16", "bad");
            value["palette"]["base00"] = bad;
            assert!(scheme_theme(&value).is_err());
        }
    }

    #[test]
    fn validates_download_format_size_and_exact_id() {
        let value = fixture("base16", "fixture");
        assert_eq!(
            select_scheme(&gallery(vec![value.clone()]), "base16-fixture").unwrap(),
            value
        );
        for bytes in [
            b"[]".as_slice(),
            b"const SCHEMES = {};",
            b"const SCHEMES = [",
            b"const SCHEMES = [] garbage;",
        ] {
            assert!(select_scheme(bytes, "base16-fixture").is_err());
        }
        assert!(select_scheme(&vec![b' '; MAX_DOWNLOAD as usize + 1], "base16-fixture").is_err());
        let error = select_scheme(&gallery(vec![value]), "base16-missing")
            .unwrap_err()
            .to_string();
        assert!(error.contains("base16-missing") && error.contains(GALLERY_URL));
    }

    #[test]
    fn caches_original_attribution_and_loads_offline_in_id_order() {
        let cache = Cache::new();
        let mut value = fixture("base16", "zulu");
        value["name"] = json!("Dracula");
        let catalog = Catalog::load_at(Some(&cache.0), Some("base16-zulu"), || {
            Ok(gallery(vec![value.clone()]))
        })
        .unwrap();
        assert_eq!(
            catalog.themes[catalog.find("base16-zulu").unwrap()].id,
            "base16-zulu"
        );
        assert_eq!(
            catalog.themes[catalog.find("dracula").unwrap()].id,
            "dracula"
        );
        let saved: Value =
            serde_json::from_slice(&fs::read(cache.0.join("base16-zulu.json")).unwrap()).unwrap();
        assert_eq!(saved, value);
        let alpha = fixture("base24", "alpha");
        fs::write(
            cache.0.join("base24-alpha.json"),
            serde_json::to_vec(&alpha).unwrap(),
        )
        .unwrap();
        let catalog = Catalog::load_at(Some(&cache.0), Some("base16-zulu"), offline).unwrap();
        assert_eq!(catalog.themes.len(), THEMES.len() + 2);
        assert_eq!(catalog.themes[THEMES.len()].id, "base16-zulu");
        assert_eq!(catalog.themes[THEMES.len() + 1].id, "base24-alpha");
        assert_eq!(
            Catalog::load_at(Some(&cache.0), None, offline)
                .unwrap()
                .matching("fixture")
                .len(),
            1
        );
        Catalog::load_at(None, Some("dracula"), offline).unwrap();
    }

    #[test]
    fn corrupt_cache_is_skipped_but_requested_corruption_is_actionable() {
        let cache = Cache::new();
        let path = cache.0.join("base16-corrupt.json");
        fs::write(&path, b"{broken").unwrap();
        assert_eq!(
            Catalog::load_at(Some(&cache.0), None, offline)
                .unwrap()
                .themes
                .len(),
            THEMES.len()
        );
        let error = Catalog::load_at(Some(&cache.0), Some("base16-corrupt"), offline)
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(path.to_str().unwrap()) && error.contains("Remove"));
        let file = File::create(cache.0.join("base16-huge.json")).unwrap();
        file.set_len(MAX_SCHEME + 1).unwrap();
        assert!(read_bounded(file, MAX_SCHEME).is_err());
        assert!(Catalog::load_at(Some(&cache.0), Some("base16-huge"), offline).is_err());
    }

    #[test]
    fn unknown_and_malformed_downloads_are_not_cached() {
        for malformed in [false, true] {
            let cache = Cache::new();
            let mut value = fixture("base16", "fixture");
            if malformed {
                value["palette"]["base00"] = json!({});
            }
            let requested = if malformed {
                "base16-fixture"
            } else {
                "base16-missing"
            };
            assert!(
                Catalog::load_at(Some(&cache.0), Some(requested), || Ok(gallery(vec![value])))
                    .is_err()
            );
            assert_eq!(fs::read_dir(&cache.0).unwrap().count(), 0);
        }
        let cache = Cache::new();
        assert!(Catalog::load_at(Some(&cache.0), Some("../../escape"), offline).is_err());
        assert!(
            Catalog::load_at(Some(&cache.0), Some("base16-network"), || Err(invalid(
                "offline"
            )
            .into()))
            .is_err()
        );
        assert_eq!(fs::read_dir(&cache.0).unwrap().count(), 0);
    }
}
