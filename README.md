# opinionated-rust-formatter

`orustfmt` formats Rust in the terminal and VS Code. It runs `rustfmt`, applies
syntax-aware layout rules and checks that the result parses.

[Install the VS Code extension][marketplace] · [Install the CLI](#cli-installation) · [Configure a project](#project-settings) · [All rules](#formatting)

[marketplace]: https://marketplace.visualstudio.com/items?itemName=misabjj.opinionated-rust-formatter

## What the formatter handles

| Rust code | Default formatting |
| --- | --- |
| Long lines | Wraps calls, macro arguments and expressions where possible at 80 columns. |
| Indentation | Uses four spaces by default. Choose two or four in the project settings. |
| Comparisons | Spaces `==`, `!=`, `<`, `<=`, `>` and `>=` in Rust expressions, including macro arguments and field values. |
| Conditions | Aligns multiline logical operators and separates control flow from nearby statements. |
| Method chains | Splits longer chains before each dot and aligns `.await`. |
| Structs | Expands literals, aligns values and keeps one space before field types. |
| Macros | Formats nested JSON, record fields and match expressions. |
| Bindings | Separates multiline bindings, reassignments and `let ... else` blocks. |

## VS Code

Install [Opinionated Rust Formatter][marketplace] and run `rustup component add rustfmt`.
Open a Rust file in a trusted workspace. Select **Format Document With…** →
**Configure Default Formatter…** → **Opinionated Rust Formatter**.

The extension bundles the CLI. Run **Opinionated Rust Formatter: Initialize Configuration**
to create `orustfmt.json`. See [format on save](vscode/README.md) or download a
[platform-specific VSIX](https://github.com/misabjj/opinionated-rust-formatter/releases/latest).

## CLI installation

Upgrading from 0.1.47 or earlier? Replace `orfmt` with `orustfmt` in scripts and rename each `orfmt.json` to `orustfmt.json` to keep your settings. Only the new names work.

With Rust 2024 support and Cargo installed, run

```sh
rustup component add rustfmt
cargo install --locked --git https://github.com/misabjj/opinionated-rust-formatter.git
orustfmt --version
```

For a local checkout, run `cargo install --path . --locked`.
Add the installation directory to your PATH if needed. With rustup, Cargo
normally installs commands into `~/.cargo/bin`.

## Usage

```sh
orustfmt init                 # Create orustfmt.json without overwriting one
orustfmt src/main.rs          # Preview a file
orustfmt --check .            # List files that would change
orustfmt -w src tests         # Write changes in place
orustfmt < src/main.rs        # Format stdin
orustfmt --stdin-filepath src/main.rs < src/main.rs
```

With `--check`, exit code 0 means no changes, 1 means differences, and 2
means an error. Directory scans process up to four files concurrently and
print results in traversal order. Each changed file is replaced atomically.
A failure can leave earlier files in a directory already formatted.

## Project settings

Run `orustfmt init` in your project root, then edit `orustfmt.json`.

```json
{
  "maxWidth": 80,
  "indentSize": 4,
  "ignore": ["/database/migrations/", "generated/", "*.generated.rs"]
}
```

The starter file has an empty ignore list. Set `indentSize` to 2 or 4.
`maxWidth` defaults to 80 columns. After rustfmt, orustfmt wraps long calls,
macro arguments and binary expressions using the configured indentation.
The target width is a soft limit. Long strings, identifiers and comments may
exceed it. Nested configurations inherit width and indentation and add their
own gitignore-style patterns. The search stops at the repository root.
Directory walks also respect Git ignore files and skip hidden paths, target,
vendor, node_modules and symlinks.

## Formatting

- Expand nonempty functions and methods and separate adjacent declarations.
- Separate groups of local `use` declarations from surrounding statements
  with a blank line. Keep leading comments with the imports.
- Preserve multiline grouped imports and separate them from neighboring
  imports with a blank line, including inside functions and inline modules.
- Use one space before field types in all struct declarations. Separate local
  structs from surrounding statements with a blank line on each side.
  Keep attributes attached to the struct.
- Expand multiline struct patterns and patterns with three or more entries.
  Keep renamed fields and `..` intact, then separate the binding from the next statement.
- Expand struct literals and align nearby fields using rustfmt.
- When an array contains a multiline element, put each element on its own
  indented line and align the closing bracket with the opening line.
- Use one space on each side of `=` in `let` bindings, preserving line breaks
  and comments around the initializer.
- Leave a blank line after a multiline `let` binding and on both sides of a
  multiline reassignment. Count line breaks added during formatting, including
  those inside macros and nested calls. Keep short bindings together.
- Expand nonempty `json!` objects with quoted keys, one field per line.
  Put each object in a JSON array on its own indented block.
  Split method chains in JSON fields when a closure builds a nested `json!`
  object or array of objects.
  Put the macro on its own line when it is the only call argument.
- Expand awaited `create!(Model { ... , .. })` bindings. Put `..` on its own
  line and keep `}).await?;` together.
- Separate `let ... else` from surrounding statements with a blank line.
  Keep leading comments with the binding. Align the closing brace with the
  line containing `else` and indent the body one level deeper.
- In brace-delimited macros with named fields, put one space after `:` and
  around `=>`. Expand nested `json!` objects and keep shorthand entries.
  Put a multiline record macro on its own line when it is the only argument.
- Put spaces around top-level `=>` arrows in `invalid!` calls.
- Put one space before the opening brace in macro calls like `db::values! { ... }`.
- Put one space after inline argument commas in functions, methods and
  macro invocations, including nested calls.
- Separate function calls that take closures even when followed by `.await` or `?`.
- Leave a blank line after a standalone multiline function or method call,
  including calls whose arguments expand during formatting.
- Leave a blank line before a standalone method call that takes a multiline
  closure. Keep consecutive short calls together.
- Leave a blank line after `.await?;` and before standalone `.await?;` calls.
  Keep short consecutive `let` bindings together when the last one awaits a result.
  Keep a space between closure parameters and the opening brace.
- Place required blank lines before leading `//` comments so they stay
  with the statement they describe.
- Space the `=` in `if let` and `while let` conditions. Put the opening brace
  on its own line aligned with `if` when the condition spans multiple lines.
- Align line-leading `&&` and `||` in multiline `if` and `while` conditions,
  including inside parentheses. Indent chained methods one level further.
- Expand compact `if`, `else` and `match` bodies. Apply the same `match`
  rules inside macro arguments. Space binary operators, match arrows and
  pattern alternatives, including those in `matches!`.
- Leave a blank line before a block’s final expression without a semicolon
  when another statement precedes it.
- For multiline match guards with a block, keep `if` beside the pattern
  when it fits. Put `=> {` on a new line aligned with the pattern.
- Separate control flow, `return`, `continue` and match arms with blank lines.
  Keep `else` attached and remove extra blank lines at block edges.
- When a long or multiline tuple is the only argument, keep the opening
  and closing parentheses paired, put one element per line and add a final
  comma inside the tuple. Keep short calls in the tuple inline when they fit.
- Remove blank lines between call arguments when no comment intervenes.
- Respect `#[rustfmt::skip]` in both spacing and line wrapping, including
  on macro statements, functions and methods in traits and impls.
- Split chains with at least three method calls before each method dot.
  In struct literal fields, split chains of two or more methods, including
  struct literals passed to macros such as `create!`.
  Also split two-method chains when either argument list spans multiple lines or
  when the right-hand side of a `let` binding or reassignment ends in `?`.
  Leave a blank line after the expanded assignment. Count only method calls
  in the chain, so `response.json().ok()?` splits and `Url::parse(input).ok()?`
  stays compact. Calls in arguments are counted independently.
  When a method starts on a new line, put its `.await` or `.await?` on
  the next line at the same indentation. Keep short calls like
  `cache.get(key).await?` together.
  When a multiline method chain is the only argument to a function or
  method, indent it one level inside the parentheses, without a trailing comma.
  Leave a blank line before a standalone chain of two or more methods
  when a method starts on a new line.

```rust
fn claim() {
    let ticket = Ticket {
        raffle_id: 1,
        number:    2,
    };

    let result = reserve(ticket);

    if result.is_err() {
        return;
    }

    client
        .tickets()
        .refresh()
        .send();
}
```

The formatter expects complete Rust files. It reads the edition from Cargo
metadata in the project directories and defaults to 2024. The installed
rustfmt and local rustfmt.toml influence baseline formatting. Macros,
strings and comments use rustfmt's handling. The spacing pass adjusts whitespace inside supported
`create!` bindings and `invalid!` calls without changing their tokens. It checks syntax, not type correctness.
Running `cargo fmt` after `orustfmt` can undo these style choices.

## Development

The layout pass visits nested expressions before deciding how much space
to leave between statements. Keep statement spacing in
[`statements.rs`](src/layout/statements.rs) and chain rules in
[`chains.rs`](src/layout/chains.rs). The layout and width passes share
[`arguments.rs`](src/layout/arguments.rs) for function and method calls and
[`skip.rs`](src/layout/skip.rs) for skipped nodes.

```sh
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo run --locked -- --check .
cd vscode
npm ci --ignore-scripts
npm test
npm run package -- --target darwin-arm64
```

Use the VS Code target matching the machine running the build.

## License

[MIT](LICENSE)
