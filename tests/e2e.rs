use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        loop {
            let root = std::env::temp_dir().join(format!(
                "mwt-jv-e2e-{}-{}",
                std::process::id(),
                NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => {
                    for directory in ["home", "cache", "config", "empty-bin"] {
                        fs::create_dir(root.join(directory)).unwrap();
                    }
                    return Self { root };
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("Cannot create test sandbox: {error}"),
            }
        }
    }

    fn run(&self, args: &[&str], input: Option<&str>) -> Output {
        // Child-only environment changes keep parallel tests isolated. No curl
        // or inherited proxy/configuration settings can reach the network.
        let mut child = Command::new(env!("CARGO_BIN_EXE_mwt-jv"))
            .args(args)
            .current_dir(&self.root)
            .env_clear()
            .env("HOME", self.root.join("home"))
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_CACHE_HOME", self.root.join("cache"))
            .env("PATH", self.root.join("empty-bin"))
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(input) = input {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
        }
        child.wait_with_output().unwrap()
    }

    fn default_config(&self) -> PathBuf {
        self.root.join("home/.config/mwt-jv/configuration.json")
    }

    fn cache_theme(&self, slug: &str) -> PathBuf {
        let directory = self.root.join("cache/mwt-jv/themes");
        fs::create_dir_all(&directory).unwrap();
        let palette: serde_json::Map<String, Value> = (0..16)
            .map(|index| {
                let hex = match index {
                    0 => "#031a16",
                    2 => "#184e45",
                    _ => "#eeeeee",
                };
                (format!("base{index:02X}"), json!({"hex_str": hex}))
            })
            .collect();
        let path = directory.join(format!("base16-{slug}.json"));
        fs::write(
            &path,
            serde_json::to_vec(&json!({
                "id": format!("base16-{slug}"),
                "name": "Offline E2E Theme",
                "author": "MWT JSON Viewer test fixture",
                "system": "base16",
                "variant": "dark",
                "slug": slug,
                "palette": palette
            }))
            .unwrap(),
        )
        .unwrap();
        path
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn succeeded(output: &Output) -> &str {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    std::str::from_utf8(&output.stdout).unwrap()
}

fn failed<'a>(output: &'a Output, message: &str) -> &'a str {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = std::str::from_utf8(&output.stderr).unwrap();
    assert!(error.starts_with("mwt-jv: "), "{error}");
    assert!(error.contains(message), "{error}");
    error
}

#[test]
fn help_and_version_work_without_loading_or_changing_configuration() {
    let sandbox = Sandbox::new();
    let config = sandbox.default_config();
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, "not valid JSON").unwrap();
    for flag in ["--help", "-h"] {
        let output = sandbox.run(&[flag], None);
        let help = succeeded(&output);
        assert!(help.starts_with(&format!(
            "mwt-jv {} - interactive JSON terminal viewer",
            env!("CARGO_PKG_VERSION")
        )));
        assert!(help.contains("USAGE"));
        assert!(help.contains("https://github.com/MachinesWithThoughts/mwt-jv/issues"));
        let theme_option = help.split_once("--theme NAME").unwrap().1;
        let theme_option = theme_option.split_once("--list-themes").unwrap().0;
        assert!(theme_option.contains("https://tinted-theming.github.io/tinted-gallery/"));
        assert!(!help.contains('\u{1b}'));
    }
    for flag in ["--version", "-V"] {
        let output = sandbox.run(&[flag], None);
        let version = succeeded(&output);
        assert!(version.starts_with(&format!("mwt-jv {}", env!("CARGO_PKG_VERSION"))));
        assert!(version.contains("built "));
        assert!(version.contains("UTC"));
    }
    assert_eq!(fs::read_to_string(config).unwrap(), "not valid JSON");
}

#[test]
fn invalid_arguments_fail_on_stderr_before_configuration_is_created() {
    let sandbox = Sandbox::new();
    for (args, message) in [
        (vec!["--not-an-option"], "Unknown option"),
        (vec!["--theme"], "--theme requires a theme name"),
        (vec!["--theme", "mwt"], "Unknown theme"),
        (vec!["--config"], "--config requires a path"),
        (vec!["first.json", "second.json"], "Expected one input file"),
        (vec!["--theme", "base16-../../escape"], "Unknown theme"),
    ] {
        failed(&sandbox.run(&args, None), message);
    }
    assert!(!sandbox.default_config().exists());
}

#[test]
fn initialization_creates_nested_configuration_and_preserves_user_edits() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["--config", "nested/settings.json", "--init-config"], None);
    assert!(succeeded(&output).contains("nested/settings.json"));
    let config = sandbox.root.join("nested/settings.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    value["theme"] = json!("nord");
    value["key_mappings"]["viewer"]["move_down"] = json!(["x"]);
    let edited = serde_json::to_vec_pretty(&value).unwrap();
    fs::write(&config, &edited).unwrap();
    succeeded(&sandbox.run(&["--config", "nested/settings.json", "--init-config"], None));
    assert_eq!(fs::read(&config).unwrap(), edited);
    assert!(!sandbox.default_config().exists());
    fs::write(&config, "{broken").unwrap();
    failed(
        &sandbox.run(&["--config", "nested/settings.json", "--init-config"], None),
        "nested/settings.json",
    );
    assert_eq!(fs::read(config).unwrap(), b"{broken");
}

#[test]
fn file_and_stdin_errors_report_the_source_and_missing_files_are_not_created() {
    let sandbox = Sandbox::new();
    fs::write(sandbox.root.join("broken.json"), "{broken").unwrap();
    failed(
        &sandbox.run(&["broken.json"], None),
        "Invalid JSON in broken.json",
    );
    failed(
        &sandbox.run(&["missing.json"], None),
        "Cannot read missing.json",
    );
    assert!(!sandbox.root.join("missing.json").exists());
    for args in [vec![], vec!["-"]] {
        failed(
            &sandbox.run(&args, Some("{broken")),
            "Invalid JSON in stdin",
        );
    }
}

#[test]
fn valid_file_dash_prefixed_file_and_stdin_require_an_interactive_stdout() {
    let sandbox = Sandbox::new();
    for filename in ["data.json", "--data.json"] {
        fs::write(sandbox.root.join(filename), r#"{"value":42}"#).unwrap();
    }
    for (args, input) in [
        (vec!["data.json"], None),
        (vec!["--", "--data.json"], None),
        (vec![], Some("[1,2,3]")),
        (vec!["-"], Some("[1,2,3]")),
    ] {
        failed(
            &sandbox.run(&args, input),
            "Interactive viewer requires a terminal on stdout",
        );
    }
}

#[test]
fn ndjson_file_and_stdin_are_loaded_before_terminal_check() {
    let sandbox = Sandbox::new();
    fs::write(
        sandbox.root.join("events.ndjson"),
        "{\"id\":1}\n\n{\"id\":2}\n",
    )
    .unwrap();
    for (args, input) in [
        (vec!["events.ndjson"], None),
        (vec!["-"], Some("{\"id\":1}\n{\"id\":2}\n")),
    ] {
        failed(
            &sandbox.run(&args, input),
            "Interactive viewer requires a terminal on stdout",
        );
    }
    fs::write(sandbox.root.join("broken.ndjson"), "{\"id\":1}\n{broken\n").unwrap();
    failed(
        &sandbox.run(&["broken.ndjson"], None),
        "Invalid JSON in broken.ndjson at line 2",
    );
}

#[test]
fn cached_gallery_selection_and_listing_work_without_curl_and_preserve_preferences() {
    let sandbox = Sandbox::new();
    let cache = sandbox.cache_theme("e2e-offline");
    let original_cache = fs::read(&cache).unwrap();
    succeeded(&sandbox.run(&["--init-config"], None));
    let config = sandbox.default_config();
    let mut preference: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    preference["theme"] = json!("base16-e2e-offline");
    let original_config = serde_json::to_vec(&preference).unwrap();
    fs::write(&config, &original_config).unwrap();
    for args in [
        vec!["--list-themes"],
        vec!["--theme", "base16-e2e-offline", "--list-themes"],
    ] {
        let output = sandbox.run(&args, None);
        let entries: Vec<_> = succeeded(&output)
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        assert_eq!(
            entries
                .iter()
                .filter(|id| **id == "base16-e2e-offline")
                .count(),
            1
        );
        assert!(entries.contains(&"nord"));
    }
    failed(
        &sandbox.run(&["-"], Some("{}")),
        "Interactive viewer requires a terminal on stdout",
    );
    failed(
        &sandbox.run(&["--theme", "nord", "-"], Some("{}")),
        "Interactive viewer requires a terminal on stdout",
    );
    assert_eq!(fs::read(config).unwrap(), original_config);
    assert_eq!(fs::read(cache).unwrap(), original_cache);
}

#[test]
fn uncached_gallery_requests_fail_without_curl_and_leave_no_cache_entry() {
    let sandbox = Sandbox::new();
    failed(
        &sandbox.run(&["--theme", "base16-e2e-missing", "--list-themes"], None),
        "Could not run curl",
    );
    assert!(
        !sandbox
            .root
            .join("cache/mwt-jv/themes/base16-e2e-missing.json")
            .exists()
    );
    assert!(!sandbox.default_config().exists());
    let output = sandbox.run(&["--list-themes"], None);
    assert!(
        !succeeded(&output)
            .lines()
            .any(|line| line.split_whitespace().next() == Some("mwt"))
    );
}

#[test]
fn corrupt_requested_cache_fails_with_repair_guidance_without_overwriting_it() {
    let sandbox = Sandbox::new();
    let cache = sandbox.cache_theme("e2e-corrupt");
    fs::write(&cache, "{broken").unwrap();
    let output = sandbox.run(&["--theme", "base16-e2e-corrupt", "--list-themes"], None);
    let error = failed(&output, "Invalid cached theme");
    assert!(error.contains(cache.to_str().unwrap()));
    assert!(error.contains("Remove this file"));
    assert!(!error.contains("Could not run curl"));
    let output = sandbox.run(&["--list-themes"], None);
    assert!(!succeeded(&output).contains("base16-e2e-corrupt"));
    assert_eq!(fs::read(cache).unwrap(), b"{broken");
}

#[test]
fn default_configuration_migrates_legacy_theme_without_rewriting_legacy_file() {
    let sandbox = Sandbox::new();
    let legacy = sandbox.root.join("config/mwt-jv/theme");
    fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    fs::write(&legacy, "nord\n").unwrap();
    succeeded(&sandbox.run(&["--init-config"], None));
    let config: Value =
        serde_json::from_slice(&fs::read(sandbox.default_config()).unwrap()).unwrap();
    assert_eq!(config["theme"], "nord");
    assert_eq!(fs::read(legacy).unwrap(), b"nord\n");
}
