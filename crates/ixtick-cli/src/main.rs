//! Command-line interface for ixtick.

mod filter;
mod folder;
mod input;
mod labels;
mod lines;
mod output;
mod read;
mod table;
mod terminal;
mod validate;

use std::{
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, Subcommand, ValueEnum, builder::PossibleValuesParser};

use filter::FilterArgs;
use input::Input;
use ixtick_core::{
    CalculationMode, DocumentSource, Error, Limits, Profile, QueryError, Reader, Report, Taxonomy,
    TaxonomyLoader, TaxonomyPackage, TransformError, Validator,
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
        /// The Inline XBRL document, such as a 10-K `.htm` file; several, read in
        /// the order given as one document set, for a report spread over them; or a
        /// report package (`.xbri`, `.xbr` or `.zip`) holding one report.
        #[arg(value_name = "FILE", required = true)]
        files: Vec<PathBuf>,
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
        /// The regulator whose extensions, such as its transformations, the document is
        /// read with; `none` reads it as generic XBRL.
        #[arg(long, value_name = "ID", default_value = Profile::GENERIC, value_parser = regulators())]
        regulator: String,
        #[command(flatten)]
        filter: FilterArgs,
        #[command(flatten)]
        labels: LabelArgs,
        /// A taxonomy package (ZIP) to take labels from as well, such as the US GAAP
        /// one. Repeat it for several.
        #[arg(long = "taxonomy-package", value_name = "FILE", requires = "labels")]
        packages: Vec<PathBuf>,
    },
    /// Check an Inline XBRL document against the rules of the specification, with
    /// the taxonomy files of its folder. Exits with status 1 when it breaks any.
    Validate {
        /// The Inline XBRL document, such as a 10-K `.htm` file; several, read in
        /// the order given as one document set, for a report spread over them; or a
        /// report package (`.xbri`, `.xbr` or `.zip`) holding one report.
        #[arg(value_name = "FILE", required = true)]
        files: Vec<PathBuf>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = ValidateFormat::Text)]
        format: ValidateFormat,
        /// Check this target document (`target` attribute) instead of the default one.
        #[arg(long, value_name = "NAME")]
        target: Option<String>,
        /// The regulator whose extensions, such as its transformations, the document is
        /// read with; `none` reads it as generic XBRL.
        #[arg(long, value_name = "ID", default_value = Profile::GENERIC, value_parser = regulators())]
        regulator: String,
        /// How calculations are checked.
        #[arg(long, value_enum, default_value_t = Calc::C11)]
        calc: Calc,
        /// A taxonomy package (ZIP) with documents the filing refers to, such as the
        /// US GAAP one. Repeat it for several; the folder of the document, or the
        /// report package holding it, goes first. With packages, every document of
        /// the taxonomy must be found and every concept declared; without them,
        /// facts of schemas not supplied are left unchecked, with a warning.
        #[arg(long = "taxonomy-package", value_name = "FILE")]
        packages: Vec<PathBuf>,
    },
}

/// The profiles this build offers, for `--regulator`.
fn regulators() -> PossibleValuesParser {
    PossibleValuesParser::new(Profile::ids())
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
    #[error("{0}")]
    Regulator(#[from] ixtick_core::UnknownRegulator),
    #[error("{path}: {source}")]
    Package {
        path: String,
        source: Box<ixtick_core::Error>,
    },
    #[error("{0}")]
    Unsupported(String),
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
            files,
            format,
            pretty,
            target,
            regulator,
            filter,
            labels,
            packages,
        } => {
            let options = ExtractOptions {
                format,
                pretty,
                filter: &filter,
                labels: &labels,
                packages: &packages,
            };
            reader(&regulator, target)
                .and_then(|reader| extract(&reader, &files, &options).map(|()| true))
        }
        Command::Validate {
            files,
            format,
            target,
            regulator,
            calc,
            packages,
        } => {
            let validator = Validator::new().with_calculations(calc.into());
            reader(&regulator, target)
                .and_then(|reader| validate(&reader, validator, &files, &packages, format))
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(CliError::Write(error)) if error.kind() == io::ErrorKind::BrokenPipe => {
            ExitCode::SUCCESS
        }
        Err(error @ (CliError::Query(_) | CliError::Regulator(_))) => {
            eprintln!("error: {}", terminal::clean(&error.to_string()));
            // Same status as clap's usage errors: the options, not the document, are wrong.
            ExitCode::from(2)
        }
        Err(error) => {
            match regulator_to_choose(&error) {
                Some(regulator) => eprintln!(
                    "error: {}; pass --regulator {regulator}",
                    terminal::clean(&error.to_string())
                ),
                None => eprintln!("error: {}", terminal::clean(&error.to_string())),
            }
            ExitCode::FAILURE
        }
    }
}

fn reader(regulator: &str, target: Option<String>) -> Result<Reader, CliError> {
    let reader = Profile::named(regulator)?.reader();
    Ok(match target {
        Some(target) => reader.with_target(target),
        None => reader,
    })
}

/// The regulator a document needs, when it fails for using a transformation of a
/// regulator the build includes but the options did not choose.
fn regulator_to_choose(error: &CliError) -> Option<&str> {
    match error {
        CliError::Document(error) => match error.root() {
            Error::Transform {
                source: TransformError::NotChosen { regulator, .. },
                ..
            } => Some(regulator),
            _ => None,
        },
        _ => None,
    }
}

/// Reads an archive named on the command line, a report or taxonomy package, which
/// may not be larger than [`Limits::max_taxonomy_bytes`].
fn read_archive(file: &Path, limits: &Limits) -> Result<Vec<u8>, CliError> {
    read::archive(file, limits.max_taxonomy_bytes).map_err(|error| match error {
        read::ArchiveError::Io(source) => CliError::Read {
            path: file.display().to_string(),
            source,
        },
        read::ArchiveError::Limit(source) => CliError::Package {
            path: file.display().to_string(),
            source: Box::new(source),
        },
    })
}

/// Prints the findings of a document and tells whether it is valid.
fn validate(
    reader: &Reader,
    validator: Validator,
    files: &[PathBuf],
    packages: &[PathBuf],
    format: ValidateFormat,
) -> Result<bool, CliError> {
    let input = Input::open(files)?;
    let report = input.read(reader)?;
    let taxonomy = taxonomy(&input, packages, &report)?;
    let checks = validator.validate(&report, &taxonomy)?;
    let validation = Validation::new(&report, &checks, &taxonomy, &input.sources());
    let mut out = BufWriter::new(io::stdout().lock());
    match format {
        ValidateFormat::Text => validation.write_text(&mut out, &input.name)?,
        ValidateFormat::Json => {
            serde_json::to_writer(&mut out, &validation)?;
            out.write_all(b"\n")?;
        }
    }
    out.flush()?;
    Ok(validation.valid)
}

/// The taxonomy of `report`, from the files beside `input` and then from `packages`.
fn taxonomy(input: &Input, packages: &[PathBuf], report: &Report) -> Result<Taxonomy, CliError> {
    let packages = packages
        .iter()
        .map(|path| {
            let bytes = read_archive(path, &Limits::default())?;
            TaxonomyPackage::read(bytes).map_err(|source| CliError::Package {
                path: path.display().to_string(),
                source: Box::new(source),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut sources: Vec<&dyn DocumentSource> = vec![input];
    sources.extend(
        packages
            .iter()
            .map(|package| package as &dyn DocumentSource),
    );
    let loader = TaxonomyLoader::new(sources.as_slice());
    // Packages mean the user supplies the taxonomy, so it must be whole.
    let loader = if packages.is_empty() {
        loader
    } else {
        loader.complete()
    };
    Ok(loader.load(&report.schema_refs, input.url())?)
}

/// How `extract` writes the facts it selects.
struct ExtractOptions<'a> {
    format: Format,
    pretty: bool,
    filter: &'a FilterArgs,
    labels: &'a LabelArgs,
    packages: &'a [PathBuf],
}

fn extract(
    reader: &Reader,
    files: &[PathBuf],
    options: &ExtractOptions<'_>,
) -> Result<(), CliError> {
    let ExtractOptions {
        format,
        pretty,
        filter,
        labels: label_args,
        packages,
    } = *options;
    let input = Input::open(files)?;
    let report = input.read(reader)?;
    let filter = filter.to_filter(&report)?;
    let taxonomy = if label_args.wanted() {
        taxonomy(&input, packages, &report)?
    } else {
        Taxonomy::default()
    };
    let labels = label_args.wanted().then(|| label_args.of(&taxonomy));
    let document = Extraction::new(
        &report,
        filter.select(&report),
        &input.sources(),
        input.name.clone(),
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
        eprintln!("warning: {}", terminal::clean(&warning.message));
    }
}

/// The width of the terminal standard output writes to, if it writes to one.
fn terminal_width() -> Option<usize> {
    terminal_size::terminal_size().map(|(terminal_size::Width(width), _)| usize::from(width))
}
