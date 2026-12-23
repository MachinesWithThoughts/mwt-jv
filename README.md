# MWT JSON Viewer

Machines With Thoughts JSON Viewer (`mwt-jv`) is a Rust terminal JSON viewer built with [Ratatui](https://ratatui.rs/) and Crossterm. Browse highlighted JSON, fold nested containers, or inspect any node as a table.

The top-right corner shows the version, build timestamp in UTC, and relative build age (for example, `v0.1.2 · built 2026-12-22 17:49:49 UTC (5m ago)`). The age updates while the app is idle. Narrow terminals show a compact version and age. `--version` also prints build information. The timestamp is embedded at build time; unchanged builds retain their timestamp. Reproducible builds can set `SOURCE_DATE_EPOCH` to Unix seconds.

## v0.1.2

- Download Base16, Base24, and Tinted8 themes from the Tinted Themes Gallery, cache them for offline use, and preserve their exact RGB backgrounds.
- Use Ctrl+F / Ctrl+B to page down / up and < / > to select the first / last row.
- Read reorganized command-line help and grouped built-in help with highlighted keys, wrapping, and scrolling.
- Inspect wider tables with aligned grouped headers and scrolling beyond 65,535 columns; table layout is cached and padding is viewport-bounded.
- Preserve unrelated `jv` commands during installation and configuration symlinks when saving themes.
- Explore expanded sample tables and executable-level end-to-end test coverage.

## Install

### Cargo (macOS and Linux)

From a source checkout, install with Cargo and the checked-in dependency lockfile:

```sh
cargo install --path . --locked
mwt-jv path/to/file.json
```

The crate has not been published to crates.io. Install from a source checkout until registry distribution is available.

### Standalone installation

Build and install the native release executable to `~/.local/bin/mwt-jv`:

```sh
./install.sh
mwt-jv path/to/file.json
```

The installer works from any directory, builds for the current machine, and prints a PATH hint if needed. It replaces an existing installed `mwt-jv` executable after a successful build and initializes the configuration when missing. It creates a `jv` alias only when that path is unused; existing files, directories, and unrelated symlinks are preserved.

## Run

Requires Rust 1.88 or newer and a Unicode terminal with 256-color support for bundled palettes. Use a true-color terminal for accurate downloaded gallery colors. Gallery downloads require `curl`; cached themes work offline.

Use the launcher to build and run the release version:

```sh
./run.sh examples/demo.json
./run.sh --help
```

The script works from any directory, forwards all arguments, and resolves input paths relative to your current directory. Cargo rebuilds when needed.

Or run Cargo directly:

```sh
cargo run --release -- examples/demo.json
```

Build a standalone executable (`build.sh` also accepts Cargo options such as `--offline`):

```sh
./build.sh
./target/release/mwt-jv examples/demo.json
cat examples/demo.json | ./target/release/mwt-jv
./target/release/mwt-jv --help
```

The viewer reads a file, `-`, or piped standard input. Standard output must be a terminal. Input is read locally and never modified. Invalid input produces an error with its source line and column before entering the terminal UI.

## Tree mode

Strings, object keys, numbers, booleans, and null have distinct colors. Each row shows a **line number** and **nesting depth** in the left gutter. Line numbers refer to JSON formatted with two-space indentation, rather than the original file layout; they stay fixed when branches collapse. Root depth is zero. The status bar shows the selected node's line and depth, and the header shows its JSON Pointer.

Containers use **▶** when collapsed and **▼** when expanded. Left-click a row to highlight it. Shift+left-click a row to toggle table mode. Double-click a row or single-click its triangle to expand or collapse it. You can also use the keyboard. The triangles use text presentation and a fixed-width slot so highlighting a row does not shift its text. Empty objects and arrays render inline. The first two levels start expanded; deeper containers start collapsed.

Press **0–9** to expand the whole hierarchy through that nesting depth: **0** collapses the root, **1** reveals its children, **2** reveals grandchildren, and so on. Containers at the chosen depth remain collapsed. Selection stays on the current node if visible, or moves to its nearest visible ancestor. A number key in table mode returns to the hierarchy at that depth.

## Table mode

Select a node and press **t**. Press **t** again, **Esc**, or Shift+left-click to return to the same tree selection.

- Arrays of objects use the union of their keys as columns, preserving encounter order. A missing key appears as `—`; JSON null appears as `null`.
- Objects use **Key / Value** columns.
- Other arrays use **Index / Value** columns, including mixed arrays and arrays of empty objects.
- Scalars use a single **Value** cell. Empty containers show an empty-state message.

When every value in a column is a flat object (or null) with the same keys, the column breaks out into its own sub-columns: the object's keys become a second header row beneath the column name, and missing or null values render as `—` across those sub-columns. The demo's `users` table does this for `contact`. Deeper objects and non-empty arrays stay as compact raw JSON in a single cell, with syntax highlighting. Values are not truncated: scroll horizontally to see wide cells and additional columns. Each table row retains its source line number and depth. **Enter** opens the selected row's node in the tree.

### Wider demo tables

The bundled [demo JSON](examples/demo.json) also includes `wide_services` (12 records with many columns), `long_jobs` (64 pageable records), `grouped_headers` (long ASCII and Unicode headers, nulls, and missing values), and `long_values` (long descriptions and escaped text). Press **1**, select a node, and press **t**. Use **Left / Right** to scroll, **PageUp / PageDown** or **Ctrl+B / Ctrl+F** to page, and **Enter** to inspect a row.

### Table view screenshots

Captured from the running **v0.1.1** application in a 128-column terminal using the **Nord** theme and the bundled [demo JSON](examples/demo.json). Try the same data locally:

```sh
./run.sh --theme nord examples/demo.json
```

Select `users` in the tree and press **t**. Each object becomes a row, with `contact.email` and `contact.city` grouped beneath the `contact` header. The third user's null contact appears as `—` in both sub-columns; line numbers and nesting depths remain visible beside every row.

![Users array in table mode, with id, name, role, active, and grouped contact email and city columns; null contact values appear as dashes.](docs/screenshots/table-users.png)

Press **Esc**, select `mixed`, and press **t** to see the **Index / Value** layout. Numbers, strings, null, and nested JSON retain their syntax colors; the nested object stays intact in one cell. Press **Enter** on a row to inspect its node in the tree, or use **Left / Right** to scroll wider tables.

![Mixed array in table mode, showing Index and Value columns containing 42, hello, null, and a nested object with an array.](docs/screenshots/table-mixed.png)

## Themes

Press **T** (Shift+t) or **F2** in either view to open the theme picker, including bundled and previously downloaded themes. Type to filter, use **↑/↓** to preview live, and press **Enter** to apply and save. **Esc** cancels the preview and restores the previous theme. The document selection, folds, and table mode remain intact.

```sh
./run.sh --list-themes
./run.sh --theme catppuccin-mocha path/to/file.json
mwt-jv --theme nord path/to/file.json
```

The picker saves your choice in `~/.config/mwt-jv/configuration.json`. A command-line theme overrides the saved choice for that launch. If saving fails, the active theme still works and the status bar reports the error.

### Download gallery themes

Browse the [Tinted Themes Gallery](https://tinted-theming.github.io/tinted-gallery/) and pass the scheme's exact ID to `--theme`. Base16, Base24, and Tinted8 schemes are supported. Existing bundled names such as `nord` still select the bundled palette; use a prefixed ID for a gallery variant.

```sh
./run.sh --theme base16-ocean examples/demo.json
./run.sh --theme base24-dracula examples/demo.json
./run.sh --theme tinted8-catppuccin-latte examples/demo.json
# Download without opening the viewer, then list locally available themes:
./run.sh --theme base16-ocean --list-themes
./run.sh --list-themes
```

The first use of an uncached gallery ID downloads palette data over HTTPS using `curl`. The gallery script is read as data, never executed, and no JSON document contents are sent. Unknown IDs, failed downloads, and invalid palettes produce an error before entering the TUI rather than silently substituting another theme.

Downloaded themes are cached under `$XDG_CACHE_HOME/mwt-jv/themes`, or `~/.cache/mwt-jv/themes` when XDG_CACHE_HOME is unset or not absolute. Cached launches and `--list-themes` work offline. Delete a theme's cache file to download it again on its next use. Source metadata and palette attribution are retained with the cached scheme.

The picker can preview and save downloaded themes like bundled themes. A command-line selection overrides the saved preference only for that launch. If a saved gallery theme is no longer cached, the next launch downloads it again.

Gallery palettes use RGB colors to preserve authored backgrounds, including subtle dark tints. Foreground and selection colors are repaired only when needed for readable contrast; the background remains unchanged. Bundled palettes retain their xterm-256 colors.

### Bundled presets

The original **MWT** theme is included alongside these **30 popular presets**:

| | | |
| --- | --- | --- |
| Dracula | Nord | Gruvbox Dark |
| Gruvbox Light | Solarized Dark | Solarized Light |
| Catppuccin Mocha | Catppuccin Macchiato | Catppuccin Frappe |
| Catppuccin Latte | Tokyo Night | Tokyo Night Storm |
| Tokyo Night Day | Rose Pine | Rose Pine Moon |
| Rose Pine Dawn | One Dark | One Light |
| Monokai | Monokai Pro | Ayu Dark |
| Ayu Mirage | Ayu Light | Everforest Dark |
| Everforest Light | Kanagawa | Material Palenight |
| Night Owl | Cobalt2 | Synthwave 84 |

These are widely used palettes rather than a measured popularity ranking. Bundled UI and JSON syntax colors use fixed xterm-256 indexes (16–255), with contrast adjustments for normal and selected rows. Downloaded gallery palettes use RGB colors. The 30 presets are adapted from [Gogh](https://github.com/Gogh-Co/Gogh); see [palette attribution](themes/NOTICE.md).

## Configuration

The application and installer create **`~/.config/mwt-jv/configuration.json`** when missing. It contains `theme`, `key_mappings`, `mouse_mappings`, and `mouse` settings, with `schema_version: 1`. The complete default file is [configuration.example.json](configuration.example.json).

```sh
mwt-jv --init-config
mwt-jv --config ./configuration.json path/to/file.json
```

Bindings are grouped by context: **global**, **viewer** (tree and table), **tree**, **table**, **theme_picker**, and **help**. Global keys take priority, then the current context, then viewer keys. A binding list replaces that action's defaults; `[]` disables it. Omitted actions and settings inherit defaults. Changes take effect at the next launch. The footer and help show configured keys. Unchanged navigation lists from older generated configurations inherit Ctrl+B / Ctrl+F and < / > aliases at load time; customized lists and disabled bindings remain unchanged.

For example, this partial configuration changes movement and double-click folding:

```json
{
  "theme": "nord",
  "key_mappings": {
    "viewer": {
      "move_up": ["w"],
      "move_down": ["s"]
    }
  },
  "mouse_mappings": {
    "tree": {
      "toggle_node": ["RightDoubleClick"]
    }
  },
  "mouse": {
    "double_click_ms": 600,
    "scroll_rows": 3
  }
}
```

Key names include single characters (case-sensitive), `Space`, `Enter`, `Esc`, arrows, `Home`, `End`, `PageUp`, `PageDown`, `Backspace`, `Delete`, `Insert`, `Tab`, and `F1`–`F24`. Prefix keys with `Ctrl+`, `Alt+`, `Shift+`, or `Super+`; `T` and `Shift+t` are equivalent. Bind shifted punctuation by its resulting character, such as `!`, rather than `Shift+1`. In the picker, `filter_text: ["<text>"]` handles printable input after exact bindings. In help, `close_help: ["<any>"]` closes on any otherwise unbound key. Both can be disabled with `[]`.

Mouse gestures are `LeftClick`, `LeftDoubleClick`, `LeftClickTriangle`, their `Right`/`Middle` equivalents, and `ScrollUp`/`ScrollDown`/`ScrollLeft`/`ScrollRight`. Modifier prefixes work for mouse gestures too. Triangle-specific bindings take priority over ordinary clicks. A triangle double-click toggles once. Mouse mappings in each view can select rows, move selection, and perform the available actions listed in the example file. Optional `inspect_row` in table mode and `confirm` in the picker start unbound for mouse input. The help context binds the mouse wheel to scrolling by default; mouse `close_help` starts unbound.

Double-click timing accepts 1–2000 milliseconds; wheel movement accepts 1–1000 rows per event. Unknown actions, invalid gestures, duplicate keys within a context, and invalid settings report a configuration error before the TUI opens. Existing files are preserved. Saving a theme updates only the theme choice while preserving customized mappings. On first creation, the previous `~/.config/mwt-jv/theme` preference (or its XDG location) is imported when valid and left intact.

## Controls (defaults)

| Key / mouse | Action |
| --- | --- |
| ↑ / ↓ or j / k | Move selection |
| → or l | Expand a container, then enter its first child |
| ← or h | Collapse a container, then move to its parent |
| Space / Enter | Toggle selected container in tree mode |
| Left-click row | Highlight row |
| Double-click row | Toggle fold |
| Shift+left-click row | Toggle table |
| Click triangle | Toggle container |
| Mouse wheel | Move selection |
| t | Toggle table for selected node |
| T / F2 | Open theme picker |
| Enter in table | Inspect selected row in tree |
| ← / → or h / l in table | Scroll horizontally |
| Shift+← / Shift+→ | Scroll horizontally in either mode |
| 0–9 | Expand hierarchy through nesting depth |
| r | Reset horizontal scroll |
| PageUp / PageDown, Ctrl+B / Ctrl+F, or b / f | Move one page up / down |
| Home / End, < / >, or g / G | Select first / last row |
| e / c | Expand / collapse all in tree mode |
| Esc | Return to tree and reset horizontal scroll |
| ? / F1 | Open grouped help; Esc / ? / F1 or other non-navigation keys close it |
| Ctrl+Q / q / Ctrl+C | Quit |

### Help screens

`mwt-jv --help` groups usage, input, options, themes, examples, and shortcuts; the `--theme` option links directly to the gallery.

In the viewer, **?** or **F1** opens four help sections with highlighted configured keys: Navigation, Tree, Table & themes, and Mouse & app. Use **Tab / Right** and **Shift+Tab / Left** to switch sections. **Up / Down**, **j / k**, or the mouse wheel scroll within a section. Page keys or **Ctrl+B / Ctrl+F** scroll by a page; **Home / End** or **< / >** jump to the first / last help row. Text wraps on narrow terminals. **Esc**, **?**, or **F1** closes help without moving the document selection. Help bindings are configurable in the `help` context.

Mouse support requires a terminal that forwards mouse events. On Unix, piped-input navigation uses the controlling terminal through Crossterm; an interactive terminal is still required.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
# Only executable-level end-to-end tests:
cargo test --test e2e
bash tests/install.sh
```

Executable-level tests in `tests/e2e.rs` launch the compiled binary and check help/version output, exit codes and stderr, file/stdin handling, configuration creation and preservation, legacy preferences, and offline gallery caching and failures. Each test uses an isolated temporary home/cache and child-only environment without `curl`; tests do not access the network or modify your settings. Interactive UI behavior is covered separately by Ratatui simulated-terminal tests in `src/app.rs`. Installer tests use isolated temporary directories and stub build tools, not your real installation.

The tests cover stable numbering and JSON Pointer escaping, table conversion, nested JSON preservation, Unicode highlighting, keyboard navigation, single- and double-click behavior, theme preview and persistence, palette contrast, and rendering at narrow terminal sizes. The document is parsed in memory using `serde_json` with insertion-order preservation and arbitrary-precision numbers. The UI restores the terminal on normal exit, errors, and Rust panics.
