# MWT JSON Viewer

Machines With Thoughts JSON Viewer (`mwt-jv`) is a Rust terminal JSON viewer built with [Ratatui](https://ratatui.rs/) and Crossterm. Browse highlighted JSON, fold nested containers, or inspect any node as a table.

Current version: **v0.1.8**. See the [release history](HISTORY.md) for changes and upgrade notes.

## Features

- **Explore JSON as a tree.** Fold branches, expand to a chosen nesting depth, and follow stable line numbers, depth markers, and JSON Pointers.
- **Switch any node to a table.** Browse arrays of objects with grouped column headers, inspect mixed arrays, and scroll wide values without truncation.
- **Navigate your way.** Use the mouse, arrow keys, Vim-style movement, page shortcuts, and configurable key and mouse bindings.
- **Make it readable.** Choose from 30 bundled themes, preview palettes live in the searchable picker, and save your preference.
- **Bring gallery colors offline.** Download Base16, Base24, and Tinted8 palettes from the Tinted Themes Gallery and reuse cached themes without a connection.
- **Keep your input untouched.** Open JSON or newline-delimited JSON (NDJSON) from a local file or standard input; the viewer never modifies the document.
- **Get help in context.** Open grouped, scrollable help with your configured shortcuts highlighted.

## Install

### Homebrew (macOS and Linux)

Install from the [public Machines With Thoughts tap](https://github.com/MachinesWithThoughts/homebrew-tap), without a source checkout or private repository:

```sh
brew tap MachinesWithThoughts/tap
brew install --build-from-source machineswiththoughts/tap/mwt-jv
```

This formula builds the public v0.1.8 source tag using Homebrew's Rust build dependency; no prebuilt bottles are provided. See the tap README for formula trust requirements, manual tests, and guidance for existing installations. The original `machineswiththoughts/mwt-jv-tap` remains supported; existing users do not need to switch. Publishing the formula does not imply platform testing has completed.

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

The viewer reads a JSON or NDJSON file, `-`, or piped standard input. Standard output must be a terminal. Input is read locally and never modified. A regular JSON document keeps its original shape; if whole-document parsing fails, the viewer treats each non-empty line as one JSON value and presents the records as a root array. Invalid JSON reports its source line before entering the terminal UI.

## Newline-delimited JSON (NDJSON)

NDJSON is detected automatically. A valid regular JSON document is opened unchanged. Otherwise, the viewer parses each non-empty line as one complete JSON value and presents those values as a root array. Blank lines are ignored, and a UTF-8 BOM on the first line is accepted.

```sh
./run.sh examples/events.ndjson
cat examples/events.ndjson | ./run.sh -
```

For example, this input:

```text
{"event":"start","ok":true}
{"event":"finish","ok":true}

{"event":"error","ok":false}
```

The complete [`examples/events.ndjson`](examples/events.ndjson) fixture contains start, progress, and finish records, evolving fields, a nested object, an array, and a blank line. It appears as an array with four rows. Each record must fit on one physical line; pretty-printed multi-line JSON remains supported as a regular JSON document when it is one complete document. If a non-empty line is invalid, the error includes the source and physical line number. Empty or whitespace-only input is rejected.

The [`examples/caddy-access.log`](examples/caddy-access.log) fixture contains 100 sanitized Caddy access records. It keeps realistic nested `request`, `headers`, `tls`, and `resp_headers` structures while replacing addresses, domains, timestamps, tracing values, and other identifying data with example values:

```sh
./run.sh examples/caddy-access.log
```

Select the root array, press **t**, and repeat **t** to expand all request and response fields one level at a time. Press **Esc** to back out one expansion level.

### Nested table expansion

Table mode handles nested objects and arrays progressively. Open an array with **t**, then press **t** again to expand every embedded object and array by one level. Column names show the path, such as `request.headers.Accept` or `request.headers.Accept[0]`. Fields present in some rows remain visible while missing values display as `—`; explicit `null` remains `null`. Press **Esc** to return one expansion level at a time. This works with regular JSON arrays and NDJSON input alike.

## Tree mode

Strings, object keys, numbers, booleans, and null have distinct colors. Each row shows a **line number** and **nesting depth** in the left gutter. Line numbers refer to JSON formatted with two-space indentation, rather than the original file layout; they stay fixed when branches collapse. Root depth is zero. The status bar shows the selected node's line and depth, and the header shows its JSON Pointer.

Containers use **▶** when collapsed and **▼** when expanded. Left-click a row to highlight it. Shift+left-click a row to open the selected JSON; repeat it in a table to expand all embedded JSON fields one level at a time. Double-click a row or single-click its triangle to expand or collapse it. You can also use the keyboard. The triangles use text presentation and a fixed-width slot so highlighting a row does not shift its text. Empty objects and arrays render inline. The first two levels start expanded; deeper containers start collapsed.

Press **0–9** to expand the whole hierarchy through that nesting depth: **0** collapses the root, **1** reveals its children, **2** reveals grandchildren, and so on. Containers at the chosen depth remain collapsed. Selection stays on the current node if visible, or moves to its nearest visible ancestor. A number key in table mode returns to the hierarchy at that depth.

### Tree view screenshots

Both screenshots show the normal tree view in **v0.1.3**, using the bundled [demo JSON](examples/demo.json), not a table or the theme picker.

Open the demo with Nord to see highlighted values, stable line numbers, depth markers, and folded nested containers:

```sh
./run.sh --theme nord examples/demo.json
```

![Normal JSON tree in Nord, showing syntax-highlighted values, line numbers, nesting depths, and expandable object and array branches.](docs/screenshots/tree-overview.png)

Press **3** to expand through nesting depth three. This light-theme example exposes the user records while keeping their deeper contact objects folded:

```sh
./run.sh --theme catppuccin-latte examples/demo.json
```

![Expanded JSON tree in Catppuccin Latte, showing user records and scalar values while deeper contact objects remain folded.](docs/screenshots/tree-expanded.png)

## Table mode

Select a node and press **t**. Press **t** again, **Esc**, or Shift+left-click to return to the same tree selection.

- Arrays of objects use the union of their keys as columns, preserving encounter order. A missing key appears as `—`; JSON null appears as `null`.
- Objects use **Key / Value** columns.
- Other arrays use **Index / Value** columns, including mixed arrays and arrays of empty objects.
- Scalars use a single **Value** cell. Empty containers show an empty-state message.

When every present, non-null value in a column is a non-empty flat object with the same keys in the same order, the column breaks out into grouped sub-columns. Missing or null parent values render as `—` across those sub-columns. The demo's `users` table does this for `contact`. Deeper objects and non-empty arrays stay as compact raw JSON in a single cell, with syntax highlighting. Values are not truncated: scroll horizontally to see wide cells and additional columns. Each table row retains its source line number and depth. **Enter** opens the selected row's node in the tree.

### Missing, additional, and mismatched fields

An array of objects does not need a uniform schema. The viewer scans **all rows** and creates the union of top-level keys in first-seen order, not just the keys in the first row. A later key adds a column; rows without that key display `—`. Fields are matched by name, not by their position within each object.

```json
[
  {"name": "Ada", "age": 36},
  {"name": "Ben", "city": "London"},
  {"name": "Cy", "age": null, "active": true}
]
```

This produces:

| name | age | city | active |
| --- | --- | --- | --- |
| `"Ada"` | `36` | — | — |
| `"Ben"` | — | `"London"` | — |
| `"Cy"` | `null` | — | `true` |

Missing and explicit null are distinct: **missing** is `—`, while **present null** is `null` in an ordinary cell. Values such as `0`, `false`, `""`, `[]`, and `{}` are real values, not missing data. A literal string containing a dash appears quoted, so it is distinguishable from a missing-cell marker. Fields may also have different types between rows; the viewer preserves their JSON representation rather than coercing them to a common type.

Nested objects follow a stricter rule than top-level columns:

- Grouped sub-columns require every present, non-null parent value to be a non-empty flat object with identical keys **and key order**. Flat leaves may be scalars, null, or empty containers; there must be at least one qualifying object.
- A missing or null parent is tolerated and displays `—` in every grouped sub-column. An explicit null *inside* a qualifying object remains `null` in that sub-cell.
- A missing or extra nested key, reordered nested keys, an empty parent object, a scalar, a non-empty array, or a deeper object prevents grouping for the **entire column**. It remains one column of compact JSON; nested keys are not unioned. In that ordinary column, a missing parent is `—` and a null parent is `null`.
- If even one array element is not an object, the whole array uses **Index / Value**, retaining each object as JSON rather than creating field columns. Arrays containing only empty objects also use Index / Value so every row remains inspectable.

Try the complete [mismatched-fields example](examples/mismatched-fields.json):

```sh
./run.sh examples/mismatched-fields.json
```

Press **1** to show the root children, select one of these arrays, and press **t**:

| Example array | What to inspect |
| --- | --- |
| `top_level_fields` | The four-column table above: later keys add columns; absent values differ from null. |
| `grouped_fields` | `contact.email` / `contact.city` group together; Ada's null city stays `null`, while Cy's null contact and Dee's missing contact fill both sub-columns with `—`. |
| `nested_mismatches` | Ben lacks `contact.city` and Cy adds `contact.phone`; all contacts stay in one JSON column. Dee has `null`; Eli has `—`. |
| `reordered_nested_fields` | Both contacts have the same keys in different orders, so they stay as JSON cells under the current grouping rule. |
| `empty_nested_objects` | An empty contact object prevents grouping for the whole column; it stays visible as `{}`. |
| `mixed_field_types` | One field preserves objects, strings, numbers, booleans, null, a missing value, arrays, empty containers, a deeper object, and a literal dash string without losing their types. |
| `mixed_array` | Objects alongside null, a string, and a number use Index / Value. |
| `empty_objects` | Empty objects remain separate inspectable rows. |

Use **Left / Right** to scroll wide JSON cells, **t** to open the selected JSON and repeatedly expand all embedded JSON fields by one level, **Enter** to inspect a row in the tree, and **Esc** to return one JSON level at a time. No input fields are discarded or rewritten.

### Wide and nested table examples

The bundled [demo JSON](examples/demo.json) includes `wide_services` with many columns, `long_jobs` with 64 pageable records, `grouped_headers` with long ASCII and Unicode names, and `long_values` with long descriptions and escaped text. Press **1**, select one of these arrays, and press **t**. Use **Left / Right** to move across columns, **PageUp / PageDown** or **Ctrl+B / Ctrl+F** to change pages, and **Enter** to inspect a row in the tree.

### Table layouts

The screenshots below show the two table layouts used by the demo data. Run:

```sh
./run.sh --theme nord examples/demo.json
```

Select `users` in the tree and press **t**. Objects become rows, and matching `contact` fields appear as grouped `contact.email` and `contact.city` columns. A null contact displays `—` in both grouped cells.

![Users array in table mode, with id, name, role, active, and grouped contact email and city columns; null contact values appear as dashes.](docs/screenshots/table-users.png)

Press **Esc**, select `mixed`, and press **t**. Mixed values use the **Index / Value** layout, preserving numbers, strings, null, and nested JSON in their original representations. Press **Enter** to inspect a row in the tree, or use **Left / Right** to scroll across the table.

![Mixed array in table mode, showing Index and Value columns containing 42, hello, null, and a nested object with an array.](docs/screenshots/table-mixed.png)

## Themes

Press **T** (Shift+t) or **F2** in either view to open the theme picker, including bundled and previously downloaded themes. Type to filter, use **↑/↓** to preview live, and press **Enter** to apply and save. **Esc** cancels the preview and restores the previous theme. The document selection, folds, and table mode remain intact.

### Choose a theme while viewing JSON

The final argument is the **JSON document to open**, not a theme file. `--theme` chooses how the document is displayed. Opening the viewer needs JSON from a file or standard input; downloading and caching a palette alone uses `--theme ID --list-themes` and needs neither. To choose and save a default while viewing JSON, use the picker.

```sh
# List bundled and cached themes; no JSON file is needed:
./run.sh --list-themes

# Open the bundled demo using a built-in theme:
./run.sh --theme catppuccin-mocha examples/demo.json

# With the installed command, open your own document using Nord:
mwt-jv --theme nord path/to/file.json

# Or pipe JSON instead of naming an input file:
cat examples/demo.json | mwt-jv --theme nord
```

Dracula is the default. The picker saves your choice in `~/.config/mwt-jv/configuration.json`. A command-line theme overrides the saved choice only for that launch; it does not change the saved default. If saving fails, the active theme still works and the status bar reports the error. Existing configuration files must name a theme from `--list-themes`.

### Download gallery themes

Browse the [Tinted Themes Gallery](https://tinted-theming.github.io/tinted-gallery/) and pass the scheme's exact ID to `--theme`. Base16, Base24, and Tinted8 schemes are supported. Existing bundled names such as `nord` still select the bundled palette; use a prefixed ID for a gallery variant.

Use `--theme ID --list-themes` to **download and cache a palette without opening a JSON document**:

```sh
./run.sh --theme base16-ocean --list-themes
./run.sh --theme base24-dracula --list-themes
./run.sh --theme tinted8-catppuccin-latte --list-themes
```

These commands do not need an input file and do not change your saved default. When you want to view a document, add its path:

```sh
./run.sh --theme base16-ocean examples/demo.json
```

The first use of an uncached gallery ID downloads palette data over HTTPS using `curl`. The gallery script is read as data, never executed, and no JSON document contents are sent. Unknown IDs, failed downloads, and invalid palettes produce an error before entering the TUI rather than silently substituting another theme.

Downloaded themes are cached under `$XDG_CACHE_HOME/mwt-jv/themes`, or `~/.cache/mwt-jv/themes` when XDG_CACHE_HOME is unset or not absolute. Cached launches and `--list-themes` work offline. Delete a theme's cache file to download it again on its next use. Source metadata and palette attribution are retained with the cached scheme.

The picker can preview and save downloaded themes like bundled themes. A command-line selection overrides the saved preference only for that launch. If a saved gallery theme is no longer cached, the next launch downloads it again.

Gallery palettes use RGB colors to preserve authored backgrounds, including subtle dark tints. Foreground and selection colors are repaired only when needed for readable contrast; the background remains unchanged. Bundled palettes retain their xterm-256 colors.

### Bundled presets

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
| Shift+left-click row | Open selected JSON; drill into embedded JSON in table mode |
| Click triangle | Toggle container |
| Mouse wheel | Move selection |
| t | Open selected JSON; repeat to expand all JSON fields one level |
| T / F2 | Open theme picker |
| Enter in table | Inspect selected row in tree |
| Esc in table | Return one JSON level |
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
