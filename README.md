# MWT JSON Viewer

Machines With Thoughts JSON Viewer (`mwt-jv`) is a Rust terminal JSON viewer built with [Ratatui](https://ratatui.rs/) and Crossterm. Browse highlighted JSON, fold nested containers, or inspect any node as a table.

The top-right corner shows the version, build timestamp in UTC, and relative build age (for example, `v0.1.1 · built 2026-12-22 17:49:49 UTC (5m ago)`). The age updates while the app is idle. Narrow terminals show a compact version and age. `--version` also prints build information. The timestamp is embedded at build time; unchanged builds retain their timestamp. Reproducible builds can set `SOURCE_DATE_EPOCH` to Unix seconds.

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

The installer works from any directory, builds for the current machine, and prints a PATH hint if needed. It replaces an existing installed executable after a successful build and initializes the configuration when missing.

## Run

Requires Rust 1.88 or newer and a Unicode terminal with 256-color support.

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

Build a standalone executable:

```sh
cargo build --release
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

Press **T** (Shift+t) or **F2** in either view to open the theme picker. Type to filter, use **↑/↓** to preview live, and press **Enter** to apply and save. **Esc** cancels the preview and restores the previous theme. The document selection, folds, and table mode remain intact.

```sh
./run.sh --list-themes
./run.sh --theme catppuccin-mocha path/to/file.json
mwt-jv --theme nord path/to/file.json
```

The picker saves your choice in `~/.config/mwt-jv/configuration.json`. A command-line theme overrides the saved choice for that launch. If saving fails, the active theme still works and the status bar reports the error.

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

These are widely used palettes rather than a measured popularity ranking. All UI and JSON syntax colors use fixed xterm-256 indexes (16–255), with contrast adjustments for normal and selected rows. The 30 presets are adapted from [Gogh](https://github.com/Gogh-Co/Gogh); see [palette attribution](themes/NOTICE.md).

## Configuration

The application and installer create **`~/.config/mwt-jv/configuration.json`** when missing. It contains `theme`, `key_mappings`, `mouse_mappings`, and `mouse` settings, with `schema_version: 1`. The complete default file is [configuration.example.json](configuration.example.json).

```sh
mwt-jv --init-config
mwt-jv --config ./configuration.json path/to/file.json
```

Bindings are grouped by context: **global**, **viewer** (tree and table), **tree**, **table**, **theme_picker**, and **help**. Global keys take priority, then the current context, then viewer keys. A binding list replaces that action's defaults; `[]` disables it. Omitted actions and settings inherit defaults. Changes take effect at the next launch. The footer and help show configured keys.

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

Key names include single characters (case-sensitive), `Space`, `Enter`, `Esc`, arrows, `Home`, `End`, `PageUp`, `PageDown`, `Backspace`, `Delete`, `Insert`, `Tab`, and `F1`–`F24`. Prefix keys with `Ctrl+`, `Alt+`, `Shift+`, or `Super+`; `T` and `Shift+t` are equivalent. In the picker, `filter_text: ["<text>"]` handles printable input after exact bindings. In help, `close_help: ["<any>"]` closes on any otherwise unbound key. Both can be disabled with `[]`.

Mouse gestures are `LeftClick`, `LeftDoubleClick`, `LeftClickTriangle`, their `Right`/`Middle` equivalents, and `ScrollUp`/`ScrollDown`/`ScrollLeft`/`ScrollRight`. Modifier prefixes work for mouse gestures too. Triangle-specific bindings take priority over ordinary clicks. A triangle double-click toggles once. Mouse mappings in each view can select rows, move selection, and perform the available actions listed in the example file. Optional `inspect_row` in table mode, `confirm` in the picker, and `close_help` in help start unbound.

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
| PageUp / PageDown or b / f | Move one page |
| Home / End or g / G | Select first / last row |
| e / c | Expand / collapse all in tree mode |
| Esc | Return to tree and reset horizontal scroll |
| ? / F1 | Open help; any key closes it |
| Ctrl+Q / q / Ctrl+C | Quit |

Mouse support requires a terminal that forwards mouse events. On Unix, piped-input navigation uses the controlling terminal through Crossterm; an interactive terminal is still required.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests cover stable numbering and JSON Pointer escaping, table conversion, nested JSON preservation, Unicode highlighting, keyboard navigation, single- and double-click behavior, theme preview and persistence, palette contrast, and rendering at narrow terminal sizes. The document is parsed in memory using `serde_json` with insertion-order preservation and arbitrary-precision numbers. The UI restores the terminal on normal exit, errors, and Rust panics.
