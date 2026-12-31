# Changelog

## 0.1.51

Space all six comparison operators in Rust expressions across macros.

## 0.1.50

Separate adjacent type definitions, implementations and functions with a blank
line. Space binary operators in JSON object values.

## 0.1.49

Added a red variant of the Opinionated Go Formatter icon to the VS Code extension.

## 0.1.48

The CLI is now `orustfmt`. Rename `orfmt.json` to `orustfmt.json` and update scripts. The old command and configuration filename are no longer supported.

## 0.1.47

First public release of the Rust CLI and VS Code extension.

- Format Rust with rustfmt and syntax-aware rules for chains, control flow, structs and macros.
- Create project settings with `orfmt init` or the VS Code command.
- Set line width, indentation and ignore patterns in `orfmt.json`.
- Check formatting without writing files using `orfmt --check .`.
