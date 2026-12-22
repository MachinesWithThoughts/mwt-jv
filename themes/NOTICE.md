# Theme palette attribution

The 30 named presets in `src/theme/presets.rs` adapt terminal palettes from
[Gogh](https://github.com/Gogh-Co/Gogh), revision
`2fbe9bbf3715173fc6f477d4992b66f11afca2b1`, `data/themes.json`.
Gogh's MIT license is reproduced in `LICENSE-Gogh-MIT`.
Theme names identify their respective upstream color schemes.

These are 30 familiar, widely used editor and terminal palettes, not a measured
ranking of the world's 30 most popular themes. The original MWT palette is also
included, making 31 choices.

Palette colors are mapped to the nearest fixed xterm-256 color (indexes 16–255).
The terminal's customizable first 16 colors are avoided. Foreground and syntax
colors are adjusted where needed to retain contrast on both normal and selected
rows; this is a 256-color adaptation rather than a truecolor reproduction.
