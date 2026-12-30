# Opinionated Rust Formatter

Format Rust files using the bundled orfmt CLI and your installed rustfmt.
Install rustfmt with `rustup component add rustfmt` and open a trusted
workspace. Select **Format Document With… → Opinionated Rust Formatter**.

For formatting on save, add this to your workspace settings.

```json
{
  "[rust]": {
    "editor.defaultFormatter": "misabjj.opinionated-rust-formatter",
    "editor.formatOnSave": true
  }
}
```

Run **Opinionated Rust Formatter: Initialize Configuration** to create
`orfmt.json`. Set `maxWidth` (default 80), `indentSize` (2 or 4), and
`ignore` (gitignore-style patterns). Save the configuration to apply it on
your next format. Ignored documents receive no edits.
