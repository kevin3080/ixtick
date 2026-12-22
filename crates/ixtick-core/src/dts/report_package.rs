//! Report packages: ZIP archives holding XBRL reports together with the taxonomy
//! files they need (Report Package 1.0, REC 2023-09-22 with errata 2025-03-11).

use std::{
    collections::{BTreeMap, HashSet},
    io::Cursor,
    sync::Arc,
};

use url::Url;
use zip::ZipArchive;

use super::{
    DocumentSource, SourceError,
    json::{self, Value},
    package::{self, TaxonomyPackage},
};
use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
};

const REPORT_PACKAGE_JSON: &str = "META-INF/reportPackage.json";
const INLINE_TYPE: &str = "https://xbrl.org/report-package/2023/xbri";
const NON_INLINE_TYPE: &str = "https://xbrl.org/report-package/2023/xbr";
const UNCONSTRAINED_TYPE: &str = "https://xbrl.org/report-package/2023";
/// The deepest nesting of `reportPackage.json`, which needs three levels. The JSON
/// reader recurses once per level, so a bound far below [`Limits::max_depth`] keeps
/// the stack it needs small on the threads of any runtime that hosts the library.
const MAX_JSON_DEPTH: usize = 32;

/// A report package, read from the bytes of its ZIP archive and the URL it was read
/// from. Its documents have URLs below that URL, such as
/// `file:///filings/acme.xbri/acme/reports/acme.xhtml`, and it supplies them, and
/// the documents its taxonomy package maps, as a [`DocumentSource`]; a URL below its
/// own that names no file of it is an error, since no other source can supply it.
///
/// ```
/// use ixtick_core::dts::{ReportFormat, ReportPackage, ReportPackageKind};
///
/// # fn zip(files: &[(&str, &str)]) -> Vec<u8> {
/// #     use std::io::Write;
/// #     let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
/// #     for (name, content) in files {
/// #         writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
/// #         writer.write_all(content.as_bytes()).unwrap();
/// #     }
/// #     writer.finish().unwrap().into_inner()
/// # }
/// let archive = zip(&[
///     ("acme/META-INF/reportPackage.json",
///      r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}}"#),
///     ("acme/reports/acme.xhtml", "<html/>"),
/// ]);
/// let package = ReportPackage::read("file:///filings/acme.xbri", archive)?;
/// assert_eq!(package.kind(), ReportPackageKind::Inline);
/// let report = &package.reports()[0];
/// assert_eq!(report.format, ReportFormat::Inline);
/// assert_eq!(report.documents, ["file:///filings/acme.xbri/acme/reports/acme.xhtml"]);
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct ReportPackage {
    archive: ZipArchive<Cursor<Arc<[u8]>>>,
    limits: Limits,
    /// The URL of the package, with a trailing slash: the base of its entries.
    base: Url,
    kind: ReportPackageKind,
    reports: Vec<PackagedReport>,
    taxonomy: Option<TaxonomyPackage>,
}

/// The kind of a report package, which its `reportPackage.json` and its extension
/// give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReportPackageKind {
    /// `.xbri`: one Inline XBRL report.
    Inline,
    /// `.xbr`: one XBRL 2.1 or JSON-rooted report.
    NonInline,
    /// `.zip`: any number of reports of any format.
    Unconstrained,
}

/// A report of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PackagedReport {
    /// The format of the report.
    pub format: ReportFormat,
    /// The URLs of its documents, in file name order. An Inline XBRL report may be a
    /// document set of several.
    pub documents: Vec<String>,
}

/// The format of a [`PackagedReport`], from the extension of its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReportFormat {
    /// Inline XBRL: `.xhtml`, `.html` or `.htm` files.
    Inline,
    /// An XBRL 2.1 instance: a `.xbrl` file.
    Xbrl,
    /// A JSON-rooted report, such as xBRL-JSON: a `.json` file.
    Json,
}

impl ReportFormat {
    fn of(file_name: &str) -> Option<Self> {
        let (_, extension) = file_name.rsplit_once('.')?;
        match extension {
            "xhtml" | "html" | "htm" => Some(Self::Inline),
            "xbrl" => Some(Self::Xbrl),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

impl ReportPackage {
    /// Reads a package with the default [`Limits`].
    ///
    /// # Errors
    ///
    /// See [`ReportPackage::read_with_limits`].
    pub fn read(url: &str, archive: Vec<u8>) -> Result<Self> {
        Self::read_with_limits(url, archive, Limits::default())
    }

    /// Reads the package at `url`, whose extension gives its kind, from the bytes of
    /// its archive. Each document it supplies later is bound by
    /// [`Limits::max_document_bytes`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidUrl`] when `url` is not an absolute URL,
    /// [`Error::InvalidPackage`] with the `rpe:` code of the specification when the
    /// package breaks it, or a `tpe:` code when its taxonomy package metadata does,
    /// and [`Error::LimitExceeded`] when it has too many entries or its metadata is
    /// too large.
    pub fn read_with_limits(url: &str, archive: Vec<u8>, limits: Limits) -> Result<Self> {
        let base = base_of(url)?;
        let extension = Extension::of(&base)?;
        let archive = ZipArchive::new(Cursor::new(Arc::<[u8]>::from(archive)))
            .map_err(|error| invalid("rpe:invalidArchiveFormat", error.to_string()))?;
        limits.check(Limit::PackageEntries, archive.len())?;
        package::check_entries_apart(&archive)
            .map_err(|error| invalid("rpe:invalidArchiveFormat", error))?;
        let names = names(&archive)?;
        check_paths(&names)?;
        let top = top_folder(&names).ok_or_else(|| without_top_folder(&archive, &names, limits))?;
        let kind = kind(&archive, &top, extension, limits)?;
        let taxonomy = if archive
            .index_for_name(&format!("{top}/{}", package::METADATA))
            .is_some()
        {
            Some(TaxonomyPackage::standard(archive.clone(), &top, limits)?)
        } else {
            None
        };
        let reports = discover(&names, &top, &base)?;
        check_reports(kind, &reports)?;
        Ok(Self {
            archive,
            limits,
            base,
            kind,
            reports,
            taxonomy,
        })
    }

    /// The kind of the package.
    #[must_use]
    pub fn kind(&self) -> ReportPackageKind {
        self.kind
    }

    /// The reports of the package, in the order of the specification: by the name
    /// of their file, or of their folder in `reports`.
    #[must_use]
    pub fn reports(&self) -> &[PackagedReport] {
        &self.reports
    }

    /// The taxonomy package the report package is too, when it has
    /// `META-INF/taxonomyPackage.xml`.
    #[must_use]
    pub fn taxonomy_package(&self) -> Option<&TaxonomyPackage> {
        self.taxonomy.as_ref()
    }

    /// The entry of the archive a URL below the package's URL names.
    fn entry_of(&self, url: &str) -> Option<String> {
        let url = Url::parse(url).ok()?;
        let rest = url.as_str().strip_prefix(self.base.as_str())?;
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        package::percent_decode(rest)
    }
}

impl DocumentSource for ReportPackage {
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
        if let Some(entry) = self.entry_of(url) {
            // No other source holds the files below the package's URL.
            if self.archive.index_for_name(&entry).is_none() {
                return Err(SourceError::new(format!("the package has no {entry}")));
            }
            return package::entry(&self.archive, &entry, self.limits)
                .map(Some)
                .map_err(|error| {
                    SourceError::new(error.with_code("rpe:invalidArchiveFormat").to_string())
                });
        }
        match &self.taxonomy {
            Some(taxonomy) => taxonomy.document(url),
            None => Ok(None),
        }
    }
}

impl PackagedReport {
    /// The documents of the report, if it is in Inline XBRL.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidPackage`] with `rpe:unsupportedReportFormat` for a
    /// report in another format, which ixtick does not read yet.
    pub fn inline_documents(&self) -> Result<&[String]> {
        if self.format == ReportFormat::Inline {
            return Ok(&self.documents);
        }
        let first = self.documents.first().map_or("", String::as_str);
        Err(invalid(
            "rpe:unsupportedReportFormat",
            format!("{first} is not an Inline XBRL report, the only format ixtick reads"),
        ))
    }
}

fn invalid(code: &'static str, message: String) -> Error {
    Error::InvalidPackage { code, message }
}

/// The URL of the package with a trailing slash, so that entries resolve below it.
fn base_of(url: &str) -> Result<Url> {
    let invalid_url = || Error::InvalidUrl {
        url: url.to_owned(),
    };
    let mut base = Url::parse(url).map_err(|_invalid| invalid_url())?;
    if base.cannot_be_a_base() {
        return Err(invalid_url());
    }
    base.set_query(None);
    base.set_fragment(None);
    if !base.path().ends_with('/') {
        let path = format!("{}/", base.path());
        base.set_path(&path);
    }
    Ok(base)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extension {
    Xbri,
    Xbr,
    Zip,
}

impl Extension {
    fn of(base: &Url) -> Result<Self> {
        let path = base.path().trim_end_matches('/');
        match path.rsplit_once('.').map(|(_, extension)| extension) {
            Some("xbri") => Ok(Self::Xbri),
            Some("xbr") => Ok(Self::Xbr),
            Some("zip" | "ZIP") => Ok(Self::Zip),
            _ => Err(invalid(
                "rpe:unsupportedFileExtension",
                format!("{path} does not end in .xbri, .xbr or .zip"),
            )),
        }
    }

    fn of_kind(kind: ReportPackageKind) -> Self {
        match kind {
            ReportPackageKind::Inline => Self::Xbri,
            ReportPackageKind::NonInline => Self::Xbr,
            ReportPackageKind::Unconstrained => Self::Zip,
        }
    }
}

/// The names of the entries of `archive`, none of them encrypted.
fn names(archive: &ZipArchive<Cursor<Arc<[u8]>>>) -> Result<Vec<String>> {
    let mut archive = archive.clone();
    let mut names = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let broken =
            |error: zip::result::ZipError| invalid("rpe:invalidArchiveFormat", error.to_string());
        let file = archive.by_index_raw(index).map_err(broken)?;
        let name = file.name().map_err(broken)?.into_owned();
        if file.encrypted() {
            return Err(invalid(
                "rpe:invalidArchiveFormat",
                format!("{name} is encrypted"),
            ));
        }
        names.push(name);
    }
    Ok(names)
}

/// Checks the entry names: relative paths of `/`-separated, non-empty components
/// other than `.` and `..`, each named once, and no file named as a folder.
fn check_paths(names: &[String]) -> Result<()> {
    let broken = |message: String| invalid("rpe:invalidDirectoryStructure", message);
    for name in names {
        if name.starts_with('/') || name.contains('\\') {
            return Err(broken(format!(
                "{name} is not a relative path with / separators"
            )));
        }
        let path = name.strip_suffix('/').unwrap_or(name);
        if path
            .split('/')
            .any(|component| matches!(component, "" | "." | ".."))
        {
            return Err(broken(format!("{name} has an empty, . or .. component")));
        }
    }
    // Sorted names, rather than a set of every folder prefix, keep memory linear in
    // the names however deep they are.
    let mut sorted: Vec<&str> = names.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    if let Some(pair) = sorted.windows(2).find(|pair| pair.first() == pair.get(1)) {
        let name = pair.first().copied().unwrap_or_default();
        return Err(broken(format!("{name} is in the archive twice")));
    }
    for file in sorted.iter().filter(|name| !name.ends_with('/')) {
        if is_folder(&sorted, file) {
            return Err(broken(format!("{file} is both a file and a folder")));
        }
    }
    Ok(())
}

/// Whether some name of `sorted` is below `path`, which makes `path` a folder.
fn is_folder(sorted: &[&str], path: &str) -> bool {
    let below = format!("{path}/");
    let first = sorted.partition_point(|name| *name < below.as_str());
    sorted
        .get(first)
        .is_some_and(|name| name.starts_with(below.as_str()))
}

/// The single top-level folder every entry is in, which is not `META-INF`.
fn top_folder(names: &[String]) -> Option<String> {
    let tops: HashSet<&str> = names
        .iter()
        .map(|name| name.split_once('/').map_or(name.as_str(), |(top, _)| top))
        .collect();
    let at_root = names.iter().any(|name| !name.contains('/'));
    let single = tops.len() == 1 && !at_root;
    tops.into_iter()
        .next()
        .filter(|top| single && *top != "META-INF")
        .map(str::to_owned)
}

/// The error of a package whose entries are not in one top-level folder: a later
/// version of the specification, if it has `META-INF/reportPackage.json` at its root
/// (§8), or else a broken one.
fn without_top_folder(
    archive: &ZipArchive<Cursor<Arc<[u8]>>>,
    names: &[String],
    limits: Limits,
) -> Error {
    if !names.iter().any(|name| name == REPORT_PACKAGE_JSON) {
        return invalid(
            "rpe:invalidDirectoryStructure",
            "its entries are not all in one top-level folder other than META-INF".to_owned(),
        );
    }
    match document_type(archive, REPORT_PACKAGE_JSON, limits) {
        Ok(document_type) => invalid(
            "rpe:unsupportedReportPackageVersion",
            format!(
                "it has {REPORT_PACKAGE_JSON} at its root, as a later version would, with \
                 document type {document_type}"
            ),
        ),
        Err(error) => error,
    }
}

/// The `/documentInfo/documentType` of the `reportPackage.json` at `path`.
fn document_type(
    archive: &ZipArchive<Cursor<Arc<[u8]>>>,
    path: &str,
    limits: Limits,
) -> Result<String> {
    let bytes = package::entry(archive, path, limits)
        .map_err(|error| error.with_code("rpe:invalidArchiveFormat"))?;
    let depth = limits.max(Limit::Depth).min(MAX_JSON_DEPTH);
    let value = json::parse(&bytes, depth)
        .map_err(|error| invalid("rpe:invalidJSON", format!("{path}: {}", error.0)))?;
    match value.pointer(&["documentInfo", "documentType"]) {
        Some(Value::String(document_type)) => Ok(document_type.clone()),
        _ => Err(invalid(
            "rpe:invalidJSONStructure",
            format!("{path}: /documentInfo/documentType is not a string"),
        )),
    }
}

/// The kind of the package, from its `reportPackage.json`, which must agree with its
/// extension.
fn kind(
    archive: &ZipArchive<Cursor<Arc<[u8]>>>,
    top: &str,
    extension: Extension,
    limits: Limits,
) -> Result<ReportPackageKind> {
    let path = format!("{top}/{REPORT_PACKAGE_JSON}");
    if archive.index_for_name(&path).is_none() {
        if extension == Extension::Zip {
            return Ok(ReportPackageKind::Unconstrained);
        }
        return Err(invalid(
            "rpe:documentTypeFileExtensionMismatch",
            format!("a .xbri or .xbr package must have {REPORT_PACKAGE_JSON}"),
        ));
    }
    let document_type = document_type(archive, &path, limits)?;
    let kind = match document_type.as_str() {
        INLINE_TYPE => ReportPackageKind::Inline,
        NON_INLINE_TYPE => ReportPackageKind::NonInline,
        UNCONSTRAINED_TYPE => ReportPackageKind::Unconstrained,
        other => {
            return Err(invalid(
                "rpe:unsupportedReportPackageVersion",
                format!("{path}: document type {other} is not one of Report Package 1.0"),
            ));
        }
    };
    if Extension::of_kind(kind) != extension {
        return Err(invalid(
            "rpe:documentTypeFileExtensionMismatch",
            format!("document type {document_type} does not match the extension"),
        ));
    }
    Ok(kind)
}

/// The reports of the `reports` folder: its own report files, or else one report
/// for each of its subfolders that holds report files.
fn discover(names: &[String], top: &str, base: &Url) -> Result<Vec<PackagedReport>> {
    let reports_folder = format!("{top}/reports/");
    if !names.iter().any(|name| name.starts_with(&reports_folder)) {
        return Err(invalid(
            "rpe:missingReportsDirectory",
            format!("it has no {reports_folder} folder"),
        ));
    }
    // Sorted maps keep the order of the specification: by Unicode code point.
    let mut own = BTreeMap::new();
    let mut subfolders: BTreeMap<&str, BTreeMap<&str, ReportFormat>> = BTreeMap::new();
    for name in names {
        let Some(rest) = name.strip_prefix(&reports_folder) else {
            continue;
        };
        match rest.split('/').collect::<Vec<_>>().as_slice() {
            [file] => {
                if let Some(format) = ReportFormat::of(file) {
                    own.insert(*file, (format, name.as_str()));
                }
            }
            [folder, file] => {
                if let Some(format) = ReportFormat::of(file) {
                    subfolders.entry(folder).or_default().insert(name, format);
                }
            }
            _ => {}
        }
    }
    let url = |name: &str| entry_url(base, name);
    let reports: Vec<PackagedReport> = if own.is_empty() {
        subfolders
            .into_iter()
            .map(|(folder, files)| subfolder_report(folder, &files, url))
            .collect::<Result<_>>()?
    } else {
        own.into_values()
            .map(|(format, name)| PackagedReport {
                format,
                documents: vec![url(name)],
            })
            .collect()
    };
    if reports.is_empty() {
        return Err(invalid(
            "rpe:missingReport",
            format!("{reports_folder} holds no report"),
        ));
    }
    Ok(reports)
}

/// The report of a subfolder of `reports`: an Inline XBRL document set of all its
/// files, or its only file.
fn subfolder_report(
    folder: &str,
    files: &BTreeMap<&str, ReportFormat>,
    url: impl Fn(&str) -> String,
) -> Result<PackagedReport> {
    let documents = files.keys().map(|name| url(name)).collect();
    if files.values().all(|format| *format == ReportFormat::Inline) {
        return Ok(PackagedReport {
            format: ReportFormat::Inline,
            documents,
        });
    }
    match files.values().next() {
        Some(format) if files.len() == 1 => Ok(PackagedReport {
            format: *format,
            documents,
        }),
        _ => Err(invalid(
            "rpe:multipleReportsInSubdirectory",
            format!("reports/{folder} holds files of more than one report"),
        )),
    }
}

/// The URL of the entry `name` below the package's URL.
fn entry_url(base: &Url, name: &str) -> String {
    let mut url = base.clone();
    if let Ok(mut segments) = url.path_segments_mut() {
        segments.pop_if_empty().extend(name.split('/'));
    }
    url.into()
}

/// Checks the number and the format of the reports against the kind of package.
fn check_reports(kind: ReportPackageKind, reports: &[PackagedReport]) -> Result<()> {
    let allowed = match kind {
        ReportPackageKind::Unconstrained => return Ok(()),
        ReportPackageKind::Inline => [ReportFormat::Inline].as_slice(),
        ReportPackageKind::NonInline => [ReportFormat::Xbrl, ReportFormat::Json].as_slice(),
    };
    if reports.len() > 1 {
        return Err(invalid(
            "rpe:multipleReports",
            format!(
                "it holds {} reports, but its kind allows one",
                reports.len()
            ),
        ));
    }
    match reports.first() {
        Some(report) if !allowed.contains(&report.format) => Err(invalid(
            "rpe:incorrectReportType",
            format!(
                "its report is {:?}, which its kind does not allow",
                report.format
            ),
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// The name of a package, its files and the error code reading it gives.
    type Case<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str);

    const INLINE_JSON: &str =
        r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}}"#;

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            if let Some(folder) = name.strip_suffix('/') {
                writer
                    .add_directory(folder, zip::write::SimpleFileOptions::default())
                    .unwrap();
                continue;
            }
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(content.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn read(name: &str, files: &[(&str, &str)]) -> Result<ReportPackage> {
        ReportPackage::read(&format!("file:///p/{name}"), zip(files))
    }

    fn code<T>(result: Result<T>) -> Option<&'static str> {
        match result.err() {
            Some(Error::InvalidPackage { code, .. }) => Some(code),
            _ => None,
        }
    }

    fn documents(package: &ReportPackage) -> Vec<Vec<&str>> {
        package
            .reports()
            .iter()
            .map(|report| {
                report
                    .documents
                    .iter()
                    .map(|url| url.strip_prefix("file:///p/").unwrap())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn inline_packages_hold_one_report_that_may_be_a_document_set() {
        let package = read(
            "a.xbri",
            &[
                ("a/META-INF/reportPackage.json", INLINE_JSON),
                ("a/reports/set/b.xhtml", "<html/>"),
                ("a/reports/set/a.html", "<html/>"),
                ("a/reports/set/style.css", ""),
                ("a/reports/set/deeper/c.xhtml", "<html/>"),
            ],
        )
        .unwrap();
        assert_eq!(
            documents(&package),
            [[
                "a.xbri/a/reports/set/a.html",
                "a.xbri/a/reports/set/b.xhtml"
            ]]
        );
        assert!(package.taxonomy_package().is_none());
    }

    #[test]
    fn unconstrained_packages_may_hold_reports_of_any_format() {
        let package = read(
            "a.ZIP",
            &[
                ("a/reports/", ""),
                ("a/reports/b.json", "{}"),
                ("a/reports/a b.xbrl", "<xbrl/>"),
                ("a/reports/c.xhtml", "<html/>"),
                ("a/reports/sub/ignored.xhtml", "<html/>"),
            ],
        )
        .unwrap();
        assert_eq!(package.kind(), ReportPackageKind::Unconstrained);
        let formats: Vec<ReportFormat> = package.reports().iter().map(|r| r.format).collect();
        assert_eq!(
            formats,
            [ReportFormat::Xbrl, ReportFormat::Json, ReportFormat::Inline]
        );
        let first = package.reports().first().unwrap();
        assert_eq!(first.documents, ["file:///p/a.ZIP/a/reports/a%20b.xbrl"]);
        assert_eq!(
            package
                .document(first.documents.first().unwrap())
                .unwrap()
                .as_deref(),
            Some(&b"<xbrl/>"[..])
        );
        assert_eq!(
            code(first.inline_documents()),
            Some("rpe:unsupportedReportFormat")
        );
    }

    #[test]
    fn documents_resolve_inside_the_package_and_through_its_catalog() {
        let metadata = r#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package">
            <tp:identifier>urn:a</tp:identifier><tp:name>a</tp:name></tp:taxonomyPackage>"#;
        let catalog = r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
            <rewriteURI uriStartString="http://acme.com/" rewritePrefix="../acme.com/"/></catalog>"#;
        let package = read(
            "a.zip",
            &[
                ("a/META-INF/taxonomyPackage.xml", metadata),
                ("a/META-INF/catalog.xml", catalog),
                ("a/acme.com/acme.xsd", "<schema/>"),
                ("a/reports/acme.xhtml", "<html/>"),
            ],
        )
        .unwrap();
        assert!(package.taxonomy_package().is_some());
        let relative = Url::parse(
            package
                .reports()
                .first()
                .unwrap()
                .documents
                .first()
                .unwrap(),
        )
        .unwrap()
        .join("../acme.com/acme.xsd")
        .unwrap();
        for url in [relative.as_str(), "http://acme.com/acme.xsd"] {
            assert_eq!(
                package.document(url).unwrap().as_deref(),
                Some(&b"<schema/>"[..])
            );
        }
        assert!(package.document("file:///p/a.zip/a/none.xsd").is_err());
        assert_eq!(package.document("file:///elsewhere.xsd").unwrap(), None);
    }

    #[test]
    fn broken_packages_are_rejected_with_the_codes_of_the_specification() {
        let report = ("a/reports/r.xhtml", "<html/>");
        let json = |document_type: &str| {
            format!(r#"{{"documentInfo": {{"documentType": "{document_type}"}}}}"#)
        };
        let non_inline = json(NON_INLINE_TYPE);
        let future = json("https://xbrl.org/report-package/2030");
        let cases: [Case<'_>; 15] = [
            ("a.tar", vec![report], "rpe:unsupportedFileExtension"),
            (
                "a.xbri",
                vec![report],
                "rpe:documentTypeFileExtensionMismatch",
            ),
            (
                "a.xbr",
                vec![("a/META-INF/reportPackage.json", INLINE_JSON), report],
                "rpe:documentTypeFileExtensionMismatch",
            ),
            (
                "a.zip",
                vec![("a/META-INF/reportPackage.json", "{"), report],
                "rpe:invalidJSON",
            ),
            (
                "a.zip",
                vec![("a/META-INF/reportPackage.json", "{}"), report],
                "rpe:invalidJSONStructure",
            ),
            (
                "a.zip",
                vec![("a/META-INF/reportPackage.json", &future), report],
                "rpe:unsupportedReportPackageVersion",
            ),
            (
                "a.zip",
                vec![report, ("b/reports/r.xhtml", "")],
                "rpe:invalidDirectoryStructure",
            ),
            (
                "a.zip",
                vec![("META-INF/reportPackage.json", INLINE_JSON), report],
                "rpe:unsupportedReportPackageVersion",
            ),
            (
                "a.zip",
                vec![("META-INF/reportPackage.json", "{}"), report],
                "rpe:invalidJSONStructure",
            ),
            (
                "a.zip",
                vec![("a/./reports/r.xhtml", "")],
                "rpe:invalidDirectoryStructure",
            ),
            (
                "a.zip",
                vec![("a/reports", ""), report],
                "rpe:invalidDirectoryStructure",
            ),
            (
                "a.zip",
                vec![("a/other/r.xhtml", "")],
                "rpe:missingReportsDirectory",
            ),
            ("a.zip", vec![("a/reports/r.css", "")], "rpe:missingReport"),
            (
                "a.zip",
                vec![("a/reports/s/r.xbrl", ""), ("a/reports/s/r.json", "")],
                "rpe:multipleReportsInSubdirectory",
            ),
            (
                "a.xbr",
                vec![("a/META-INF/reportPackage.json", &non_inline), report],
                "rpe:incorrectReportType",
            ),
        ];
        for (name, files, expected) in cases {
            assert_eq!(code(read(name, &files)), Some(expected), "{name} {files:?}");
        }
        let two = [
            ("a/META-INF/reportPackage.json", INLINE_JSON),
            ("a/reports/r.xhtml", ""),
            ("a/reports/s.xhtml", ""),
        ];
        assert_eq!(code(read("a.xbri", &two)), Some("rpe:multipleReports"));
        assert_eq!(
            code(ReportPackage::read("file:///p/a.zip", b"PK".to_vec())),
            Some("rpe:invalidArchiveFormat")
        );
        assert!(matches!(
            ReportPackage::read("relative.zip", zip(&[report])),
            Err(Error::InvalidUrl { .. })
        ));
    }

    #[test]
    fn a_file_named_as_a_folder_is_found_past_names_sorted_between() {
        let files = [
            ("a/reports/r", ""),
            ("a/reports/r-b.xhtml", ""),
            ("a/reports/r/c.xhtml", ""),
        ];
        assert_eq!(
            code(read("a.zip", &files)),
            Some("rpe:invalidDirectoryStructure")
        );
    }

    #[test]
    fn overlapping_entries_are_rejected_before_any_is_decompressed() {
        let files = [
            ("a/META-INF/reportPackage.json", INLINE_JSON),
            ("a/reports/r.xhtml", "<html/>"),
        ];
        let bytes = package::surgery::overlapping(
            &zip(&files),
            "a/reports/r.xhtml",
            &["a/reports/s.xhtml"],
        );
        let result = ReportPackage::read("file:///p/a.xbri", bytes);
        assert!(
            matches!(&result, Err(Error::InvalidPackage { message, .. }) if message.contains("overlap")),
            "{result:?}"
        );
        assert_eq!(code(result), Some("rpe:invalidArchiveFormat"));
    }

    #[test]
    fn report_package_json_nests_at_most_its_own_depth() {
        let nested = |depth: usize| {
            let value = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
            format!(r#"{{"documentInfo": {{"documentType": "{INLINE_TYPE}"}}, "x": {value}}}"#)
        };
        let read_nested = |depth: usize| {
            let json = nested(depth);
            read(
                "a.xbri",
                &[
                    ("a/META-INF/reportPackage.json", &json),
                    ("a/reports/r.xhtml", "<html/>"),
                ],
            )
        };
        assert!(read_nested(MAX_JSON_DEPTH - 1).is_ok());
        assert_eq!(code(read_nested(MAX_JSON_DEPTH)), Some("rpe:invalidJSON"));
    }

    #[test]
    fn limits_bound_entries_and_documents() {
        let limits = Limits {
            max_package_entries: 1,
            ..Limits::default()
        };
        let files = [("a/reports/r.xhtml", ""), ("a/reports/s.xhtml", "")];
        let result = ReportPackage::read_with_limits("file:///p/a.zip", zip(&files), limits);
        assert!(matches!(result, Err(Error::LimitExceeded { .. })));
        let limits = Limits {
            max_document_bytes: 4,
            ..Limits::default()
        };
        let package = ReportPackage::read_with_limits(
            "file:///p/a.zip",
            zip(&[("a/reports/r.xhtml", "<html/>")]),
            limits,
        )
        .unwrap();
        assert!(
            package
                .document("file:///p/a.zip/a/reports/r.xhtml")
                .is_err()
        );
    }
}
