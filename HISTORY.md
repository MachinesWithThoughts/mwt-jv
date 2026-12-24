# Release History

## v0.1.8 - 2026-12-24

- Add the GitHub issues link to the built-in help screen.
- Rework table documentation and document NDJSON with progressive nested-table expansion.

## v0.1.7 - 2026-12-24

- Show the application version in `--help` output.

## v0.1.6 - 2026-12-24

- Add `examples/events.ndjson`, a complete line-delimited fixture with evolving fields, nested data, arrays, and a blank line.
- Add `examples/caddy-access.log`, a 100-record sanitized Caddy access-log fixture with nested request, header, TLS, and response-header data.
- Add progressive `t` expansion for embedded JSON: each press expands all object and array fields one level, and `Esc` returns one expansion level at a time.
- Add automatic NDJSON input detection: non-empty lines become a root array after regular JSON parsing fails; blank lines and a leading UTF-8 BOM are accepted, with physical line errors.
- Explain top-level missing/additional fields, nested shape and key-order mismatches, null handling, and mixed-type table fallbacks in the README, with a complete `examples/mismatched-fields.json` walkthrough.

## v0.1.3

- Remove the original MWT palette from the bundled themes and command-line selections. Dracula is now the default among the 30 bundled presets.
- Rework the README around viewer features, with screenshots of the normal tree view in dark and light themes.
- Separate opening JSON with a theme from downloading a gallery palette without an input document. Clarify that command-line themes do not change the saved preference.
- Point the package's repository link at the public GitHub source.
- Document source installation through the public `MachinesWithThoughts/mwt-jv-tap` Homebrew tap; no private checkout is needed.

Upgrade note: an existing configuration that selects the removed `mwt` theme must select a remaining palette, such as `dracula` or `nord`, in `configuration.json`. Other customized bindings can remain unchanged.

## v0.1.2 - 2026-12-22

- Add Base16, Base24, and Tinted8 gallery downloads with offline caching and exact RGB backgrounds.
- Add Ctrl+F / Ctrl+B paging and < / > first/last-row navigation.
- Reorganize command-line and in-app help, including highlighted shortcuts, wrapping, and scrolling.
- Improve wide-table scrolling, Unicode grouped headers, and long-value rendering.
- Preserve unrelated `jv` commands during installation and configuration symlinks when saving themes.
- Expand the sample document and executable-level test coverage.

## v0.1.1 - 2026-12-22

- Publish the initial public source distribution of the Rust terminal JSON viewer.
- Provide a syntax-highlighted, foldable tree with stable line numbers, nesting depths, and JSON Pointers.
- Support table views for objects, arrays, and scalar values, including grouped headers and horizontal scrolling.
- Include keyboard and mouse navigation, a live theme picker, configurable bindings, local-file and standard-input loading, and source installation scripts.
