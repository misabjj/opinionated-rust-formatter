mod config;
mod layout;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use ignore::WalkBuilder;

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

#[derive(Parser)]
#[command(
    name = "orustfmt",
    version,
    about = "Format Rust files or stdin. Run orustfmt init to create orustfmt.json."
)]
struct Arguments {
    #[arg(
        short = 'w',
        long,
        conflicts_with = "check",
        help = "Replace changed files atomically"
    )]
    write: bool,
    #[arg(long, help = "List changed paths and exit 1 if formatting differs")]
    check: bool,
    #[arg(
        long,
        conflicts_with = "paths",
        help = "Use a path for stdin configuration and ignores"
    )]
    stdin_filepath: Option<PathBuf>,
    #[arg(value_name = "FILE_OR_DIRECTORY")]
    paths: Vec<PathBuf>,
}

fn main() -> ExitCode {
    match run(Arguments::parse()) {
        Ok(changed) => ExitCode::from(u8::from(changed)),

        Err(error) => {
            eprintln!("orustfmt: {error:#}");

            ExitCode::from(2)
        }
    }
}

fn run(arguments: Arguments) -> Result<bool> {
    if arguments
        .paths
        .first()
        .is_some_and(|path| path == Path::new("init"))
    {
        ensure!(
            arguments.paths.len() == 1 && !arguments.write && !arguments.check,
            "usage: orustfmt init"
        );

        fs::File::create_new(config::CONFIG)
            .context("cannot create orustfmt.json")?
            .write_all(config::starter()?.as_bytes())?;

        println!("Created orustfmt.json");

        return Ok(false);
    }

    if arguments.paths.is_empty() {
        ensure!(
            !arguments.write && !arguments.check,
            "--write and --check require a path"
        );
        let path = std::path::absolute(
            arguments
                .stdin_filepath
                .unwrap_or_else(|| PathBuf::from("stdin.rs")),
        )?;

        let source = io::read_to_string(io::stdin())?;

        let output = match config::resolve(&path)? {
            Some(options) => format_source(&source, &path, &options)?,

            None => source,
        };

        io::stdout().write_all(output.as_bytes())?;

        return Ok(false);
    }

    let mut changed = false;
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);

    let mut pending = Vec::with_capacity(workers);

    for root in &arguments.paths {
        ensure!(
            !root.is_symlink()
                && (root.is_dir()
                    || root.extension().is_some_and(|ext| ext == "rs")),
            "expected a Rust file or directory: {}",
            root.display()
        );

        let walker = WalkBuilder::new(root)
            .require_git(false)
            .sort_by_file_path(Path::cmp)
            .filter_entry(|entry| {
                entry.depth() == 0
                    || !matches!(
                        entry.file_name().to_str(),
                        Some("target" | "node_modules" | "vendor")
                    )
            })
            .build();

        for entry in walker {
            let entry = entry?;
            let path = entry.path();

            if !entry.file_type().is_some_and(|kind| kind.is_file())
                || !path.extension().is_some_and(|ext| ext == "rs")
            {
                continue;
            }

            pending.push(entry.into_path());

            if pending.len() == workers {
                changed |= process_batch(&pending, &arguments)?;
                pending.clear();
            }
        }

        changed |= process_batch(&pending, &arguments)?;
        pending.clear();
    }

    Ok(changed)
}

fn prepare(path: &Path) -> Result<Option<(String, String)>> {
    let absolute = path.canonicalize()?;

    let Some(options) = config::resolve(&absolute)? else {
        return Ok(None);
    };

    let source = fs::read_to_string(path)?;
    let output = format_source(&source, &absolute, &options)?;

    Ok(Some((source, output)))
}

// Run rustfmt concurrently, then emit or replace files in traversal order.
fn process_batch(paths: &[PathBuf], arguments: &Arguments) -> Result<bool> {
    let mut changed = false;

    std::thread::scope(|scope| {
        let tasks: Vec<_> = paths
            .iter()
            .map(|path| scope.spawn(move || prepare(path)))
            .collect();

        for (path, task) in paths.iter().zip(tasks) {
            let result = task
                .join()
                .map_err(|_| anyhow::anyhow!("formatter worker failed"))?
                .with_context(|| path.display().to_string())?;

            let Some((source, output)) = result else {
                continue;
            };

            if !arguments.write && !arguments.check {
                io::stdout().write_all(output.as_bytes())?;
            } else if source != output {
                if arguments.check {
                    println!("{}", path.display());
                    changed = true;
                } else {
                    replace(path, &source, &output)?;
                }
            }
        }

        Ok(changed)
    })
}

fn replace(path: &Path, source: &str, output: &str) -> Result<()> {
    let directory = path
        .parent()
        .context("missing parent directory")?;

    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    temp.write_all(output.as_bytes())?;

    temp.as_file()
        .set_permissions(fs::metadata(path)?.permissions())?;

    ensure!(
        !path.is_symlink() && fs::read_to_string(path)? == source,
        "file changed: {}",
        path.display()
    );
    temp.persist(path)?;

    Ok(())
}

fn format_source(
    source: &str,
    path: &Path,
    options: &config::Options,
) -> Result<String> {
    let (mut output, needs_reformat) = format_pass(source, path, options)?;

    // Shorter lines can let rustfmt finish a previously skipped block.
    if layout::wrap(&mut output, options.width, options.indent)?
        || needs_reformat
    {
        (output, _) = format_pass(&output, path, options)?;
        layout::wrap(&mut output, options.width, options.indent)?;
    }

    if source.contains("\r\n") {
        return Ok(output.replace("\r\n", "\n").replace('\n', "\r\n"));
    }

    Ok(output)
}

fn format_pass(
    source: &str,
    path: &Path,
    options: &config::Options,
) -> Result<(String, bool)> {
    let settings = format!(
        "max_width={},tab_spaces={},hard_tabs=false,struct_lit_width=0,struct_field_align_threshold=40",
        options.width, options.indent
    );

    let mut formatter = Command::new("rustfmt")
        .current_dir(
            path
                .ancestors()
                .find(|ancestor| ancestor.is_dir())
                .context("no project directory")?
        )
        .args([
            "--edition",
            &options.edition,
            "--emit",
            "stdout",
            "--config",
            &settings,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(
            "rustfmt is required. Install it with rustup component add rustfmt",
        )?;

    let written = formatter.stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes());

    let result = formatter.wait_with_output()?;
    ensure!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr).trim()
    );
    written?;
    let formatted = String::from_utf8(result.stdout)?;

    layout::format_layout(source, &formatted, options.indent, options.width)
}
