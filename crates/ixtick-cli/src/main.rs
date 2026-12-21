//! Command-line interface for ixtick.

mod filter;
mod folder;
mod labels;
mod lines;
mod output;
mod table;
mod validate;

use std::{
    fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, Subcommand, ValueEnum};

use filter::FilterArgs;
use ixtick_core::{
    CalculationMode, Report, Taxonomy, Validator, inline::Reader, query::QueryError,
};
use labels::LabelArgs;
use output::{Extraction, OutputError};
use validate::Validation;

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
        /// Read the facts of this target document (`target` attribute) instead of the
        /// default one.
        #[arg(long, value_name = "NAME")]
        target: Option<String>,
        #[command(flatten)]
        filter: FilterArgs,
        #[command(flatten)]
        labels: LabelArgs,
    },
    /// Check an Inline XBRL document against the rules of the specification, with
    /// the taxonomy files of its folder. Exits with status 1 when it breaks any.
    Validate {
        /// The Inline XBRL document, such as a 10-K `.htm` file.
        file: PathBuf,
        /// Output format.
        #[arg(long, value_enum, default_value_t = ValidateFormat::Text)]
        format: ValidateFormat,
        /// Check this target document (`target` attribute) instead of the default one.
        #[arg(long, value_name = "NAME")]
        target: Option<String>,
        /// How calculations are checked.
        #[arg(long, value_enum, default_value_t = Calc::C11)]
        calc: Calc,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Calc {
    /// Calculation 1.1, round to nearest, for the arcs of XBRL 2.1 and Calculation 1.1.
    C11,
    /// XBRL 2.1, for its own arcs only.
    Xbrl21,
}

impl From<Calc> for CalculationMode {
    fn from(calc: Calc) -> Self {
        match calc {
            Calc::C11 => Self::Calc11,
            Calc::Xbrl21 => Self::Xbrl21,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ValidateFormat {
    /// One line per finding, with its line and column, then a summary.
    Text,
    /// One JSON document with the findings.
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// One JSON document with the facts, namespaces and warnings.
    Json,
    /// One fact per line; warnings go to standard error.
    Ndjson,
    /// A table for reading at a terminal; long text is shortened and warnings go to
    /// standard error.
    Table,
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("cannot read {path}: {source}")]
    Read { path: String, source: io::Error },
    #[error("{0}")]
    Document(#[from] ixtick_core::Error),
    #[error("{0}")]
    Output(#[from] OutputError),
    #[error("{0}")]
    Query(#[from] QueryError),
    #[error("cannot write output: {0}")]
    Write(#[from] io::Error),
}

impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> Self {
        Self::Write(error.into())
    }
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Extract {
            file,
            format,
            pretty,
            target,
            filter,
            labels,
        } => extract(&reader(target), &file, format, pretty, &filter, &labels).map(|()| true),
        Command::Validate {
            file,
            format,
            target,
            calc,
        } => {
            let validator = Validator::new().with_calculations(calc.into());
            validate(&reader(target), validator, &file, format)
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(CliError::Write(error)) if error.kind() == io::ErrorKind::BrokenPipe => {
            ExitCode::SUCCESS
        }
        Err(error @ CliError::Query(_)) => {
            eprintln!("error: {error}");
            // Same status as clap's usage errors: the options, not the document, are wrong.
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn reader(target: Option<String>) -> Reader {
    let reader = Reader::new(ixtick_core::transforms());
    match target {
        Some(target) => reader.with_target(target),
        None => reader,
    }
}

fn read_file(file: &Path) -> Result<Vec<u8>, CliError> {
    fs::read(file).map_err(|source| CliError::Read {
        path: file.display().to_string(),
        source,
    })
}

fn file_name(file: &Path) -> String {
    file.file_name().map_or_else(
        || file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Prints the findings of a document and tells whether it is valid.
fn validate(
    reader: &Reader,
    validator: Validator,
    file: &Path,
    format: ValidateFormat,
) -> Result<bool, CliError> {
    let input = read_file(file)?;
    let report = reader.read(&input)?;
    let taxonomy = taxonomy(file, &report)?;
    let checks = validator.validate(&report, &taxonomy);
    let validation = Validation::new(&report, &checks, &taxonomy, &input);
    let mut out = BufWriter::new(io::stdout().lock());
    match format {
        ValidateFormat::Text => validation.write_text(&mut out, &file_name(file))?,
        ValidateFormat::Json => {
            serde_json::to_writer(&mut out, &validation)?;
            out.write_all(b"\n")?;
        }
    }
    out.flush()?;
    Ok(validation.valid)
}

/// The taxonomy of `report`, from the files in the folder of `file`.
fn taxonomy(file: &Path, report: &Report) -> Result<Taxonomy, CliError> {
    let (folder, url) = folder::Folder::of(file).map_err(|source| CliError::Read {
        path: file.display().to_string(),
        source,
    })?;
    Ok(ixtick_core::load_taxonomy(report, &url, &folder)?)
}

fn extract(
    reader: &Reader,
    file: &Path,
    format: Format,
    pretty: bool,
    filter: &FilterArgs,
    label_args: &LabelArgs,
) -> Result<(), CliError> {
    let input = read_file(file)?;
    let report = reader.read(&input)?;
    let name = file_name(file);
    let filter = filter.to_filter(&report)?;
    let taxonomy = if label_args.wanted() {
        taxonomy(file, &report)?
    } else {
        Taxonomy::default()
    };
    let labels = label_args.wanted().then(|| label_args.of(&taxonomy));
    let document = Extraction::new(
        &report,
        filter.select(&report),
        &input,
        name,
        labels.as_ref(),
    )?;
    let mut out = BufWriter::new(io::stdout().lock());
    match format {
        Format::Json if pretty => serde_json::to_writer_pretty(&mut out, &document)?,
        Format::Json => serde_json::to_writer(&mut out, &document)?,
        Format::Ndjson => {
            for fact in &document.facts {
                serde_json::to_writer(&mut out, fact)?;
                out.write_all(b"\n")?;
            }
            warn(&document);
        }
        Format::Table => {
            table::write_table(&mut out, &document.facts, terminal_width())?;
            warn(&document);
        }
    }
    if format == Format::Json {
        out.write_all(b"\n")?;
    }
    out.flush()?;
    Ok(())
}

fn warn(document: &Extraction<'_>) {
    for warning in &document.warnings {
        eprintln!("warning: {}", warning.message);
    }
}

/// The width of the terminal standard output writes to, if it writes to one.
fn terminal_width() -> Option<usize> {
    terminal_size::terminal_size().map(|(terminal_size::Width(width), _)| usize::from(width))
}
