//! The document a command reads: an Inline XBRL file, or the report of a report
//! package, together with where the taxonomy files it refers to come from.

use std::{io, path::Path};

use ixtick_core::{
    Error, Limits, ReportPackage,
    dts::{DocumentSource, SourceError},
};
use url::Url;

use crate::{CliError, folder::Folder, read};

/// A document to read, and the source of the files beside it.
pub(crate) struct Input {
    /// The bytes of the document.
    pub(crate) bytes: Vec<u8>,
    /// How messages name the document: its file name, or for a report in a package
    /// the package's file name followed by the path inside it.
    pub(crate) name: String,
    /// The URL of the document, which its relative references resolve against.
    pub(crate) url: String,
    beside: Beside,
}

enum Beside {
    Folder(Folder),
    Package(Box<ReportPackage>),
}

impl Input {
    /// Opens `file`: a report package when its extension is one of Report Package
    /// 1.0, otherwise an Inline XBRL document.
    pub(crate) fn open(file: &Path) -> Result<Self, CliError> {
        let read_error = |source: io::Error| CliError::Read {
            path: file.display().to_string(),
            source,
        };
        let file_name = file.file_name().map_or_else(
            || file.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let limits = Limits::default();
        if is_package(file) {
            let path = file.canonicalize().map_err(read_error)?;
            let bytes = crate::read_archive(&path, &limits)?;
            return Self::from_package(&path, &file_name, bytes);
        }
        let (folder, url) = Folder::of(file, limits.max_document_bytes).map_err(read_error)?;
        Ok(Self {
            // The document may be a pipe the user chose, but it is read with a bound.
            bytes: read::at_most(file, limits.max_document_bytes).map_err(read_error)?,
            name: file_name,
            url,
            beside: Beside::Folder(folder),
        })
    }

    fn from_package(path: &Path, file_name: &str, archive: Vec<u8>) -> Result<Self, CliError> {
        let package_error = |source: Error| CliError::Package {
            path: path.display().to_string(),
            source: Box::new(source),
        };
        // A canonical path is absolute, so it always has a file URL.
        let package_url = Url::from_file_path(path).map_or_else(|()| String::new(), Into::into);
        let package = ReportPackage::read(&package_url, archive).map_err(package_error)?;
        let [report] = package.reports() else {
            return Err(CliError::Unsupported(format!(
                "{file_name} holds {} reports, and ixtick reads packages of one report yet",
                package.reports().len()
            )));
        };
        let url = match report.inline_documents().map_err(package_error)? {
            [document] => document.clone(),
            documents => {
                return Err(CliError::Unsupported(format!(
                    "the report of {file_name} is a document set of {} documents, which \
                     ixtick does not read yet",
                    documents.len()
                )));
            }
        };
        let bytes = package
            .document(&url)
            .map_err(|error| CliError::Read {
                path: url.clone(),
                source: io::Error::other(error.to_string()),
            })?
            .unwrap_or_default();
        let inside = url
            .strip_prefix(package_url.as_str())
            .unwrap_or(url.as_str());
        Ok(Self {
            bytes,
            name: format!("{file_name}{inside}"),
            url,
            beside: Beside::Package(Box::new(package)),
        })
    }
}

impl DocumentSource for Input {
    fn document(&self, url: &str) -> Result<Option<Vec<u8>>, SourceError> {
        match &self.beside {
            Beside::Folder(folder) => folder.document(url),
            Beside::Package(package) => package.document(url),
        }
    }
}

/// Whether `file` has the extension of a report package.
fn is_package(file: &Path) -> bool {
    file.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension, "xbri" | "xbr" | "zip" | "ZIP"))
}
