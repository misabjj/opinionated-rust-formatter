use anyhow::{Context, Result, ensure};
use ignore::gitignore::GitignoreBuilder;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

pub const CONFIG: &str = "orustfmt.json";
pub const DEFAULT_WIDTH: usize = 80;
const DEFAULT_INDENT: usize = 4;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    max_width: Option<usize>,
    indent_size: Option<usize>,
    ignore: Option<Vec<String>>,
}

pub fn starter() -> Result<String> {
    let settings = Settings {
        max_width:   Some(DEFAULT_WIDTH),
        indent_size: Some(DEFAULT_INDENT),
        ignore:      Some(Vec::new()),
    };

    Ok(serde_json::to_string_pretty(&settings)? + "\n")
}

#[derive(Debug)]
pub struct Options {
    pub width: usize,
    pub indent: usize,
    pub edition: String,
}

pub fn resolve(path: &Path) -> Result<Option<Options>> {
    let directory = path
        .parent()
        .context("missing parent directory")?;

    let mut ancestors = Vec::new();

    for ancestor in directory.ancestors() {
        ancestors.push(ancestor);

        if ancestor.join(".git").exists() {
            break;
        }
    }

    let mut options = Options {
        width:   DEFAULT_WIDTH,
        indent:  DEFAULT_INDENT,
        edition: "2024".into(),
    };

    for ancestor in ancestors.into_iter().rev() {
        let config = ancestor.join(CONFIG);

        if config.try_exists()? {
            let settings: Settings =
                serde_json::from_slice(&fs::read(&config)?)
                    .with_context(|| config.display().to_string())?;

            if let Some(width) = settings.max_width {
                ensure!(
                    (1..=10000).contains(&width),
                    "{}: maxWidth must be 1..10000",
                    config.display()
                );
                options.width = width;
            }

            if let Some(indent) = settings.indent_size {
                ensure!(
                    matches!(indent, 2 | 4),
                    "{}: indentSize must be 2 or 4",
                    config.display()
                );
                options.indent = indent;
            }

            if let Some(patterns) = settings.ignore {
                let mut builder = GitignoreBuilder::new(ancestor);

                for pattern in patterns {
                    ensure!(!pattern.trim().is_empty(), "empty ignore pattern");
                    builder.add_line(Some(config.clone()), &pattern)?;
                }

                if builder
                    .build()?
                    .matched_path_or_any_parents(path, false)
                    .is_ignore()
                {
                    return Ok(None);
                }
            }
        }

        let manifest = ancestor.join("Cargo.toml");

        if manifest.try_exists()? {
            let cargo: toml::Table =
                toml::from_str(&fs::read_to_string(&manifest)?)
                    .with_context(|| manifest.display().to_string())?;

            let workspace = cargo
                .get("workspace")
                .and_then(|value| value.get("package"));

            if let Some(edition) = cargo
                .get("package")
                .or(workspace)
                .and_then(|package| package.get("edition"))
                .and_then(toml::Value::as_str)
            {
                options.edition = edition.to_owned();
            }
        }
    }

    Ok(Some(options))
}
