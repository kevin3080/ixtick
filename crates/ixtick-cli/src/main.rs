//! Command-line interface for ixtick.

mod lines;
mod output;

use std::{
    fs,
    io::{self, BufWriter, Write},
    path::PathBuf,
    process::ExitCode,
};

use clap::{Parser, Subcommand, ValueEnum};

use output::{Extraction, OutputError};

/// Exact, validated XBRL extraction.
#[derive(Debug, Parser)]
#[command(name = "ixtick", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Extract every fact of an Inline XBRL document.
    Extract {
        /// The Inline XBRL document, such as a 10-K `.htm` file.
        file: PathBuf,
        /// Output format.
        #[arg(long, value_enum, default_value_t = Format::Json)]
        format: Format,
        /// Indent the JSON output.
        #[arg(long)]
        pretty: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// One JSON document with the facts, namespaces and warnings.
    Json,
    /// One fact per line; warnings go to standard error.
    Ndjson,
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("cannot read {path}: {source}")]
    Read { path: String, source: io::Error },
    #[error("{0}")]
    Document(#[from] ixtick_core::Error),
    #[error("{0}")]
    Output(#[from] OutputError),
    #[error("cannot write output: {0}")]
    Write(#[from] io::Error),
}

impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> Self {
        Self::Write(error.into())
    }
}

fn main() -> ExitCode {
    let Command::Extract {
        file,
        format,
        pretty,
    } = Cli::parse().command;
    match extract(&file, format, pretty) {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Write(error)) if error.kind() == io::ErrorKind::BrokenPipe => {
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn extract(file: &PathBuf, format: Format, pretty: bool) -> Result<(), CliError> {
    let input = fs::read(file).map_err(|source| CliError::Read {
        path: file.display().to_string(),
        source,
    })?;
    let report = ixtick_core::read_inline(&input)?;
    let name = file.file_name().map_or_else(
        || file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let document = Extraction::new(&report, &input, name)?;
    let mut out = BufWriter::new(io::stdout().lock());
    match format {
        Format::Json if pretty => serde_json::to_writer_pretty(&mut out, &document)?,
        Format::Json => serde_json::to_writer(&mut out, &document)?,
        Format::Ndjson => {
            for fact in &document.facts {
                serde_json::to_writer(&mut out, fact)?;
                out.write_all(b"\n")?;
            }
            for warning in &document.warnings {
                eprintln!("warning: {}", warning.message);
            }
        }
    }
    if format == Format::Json {
        out.write_all(b"\n")?;
    }
    out.flush()?;
    Ok(())
}
