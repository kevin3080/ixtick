//! The documents a command reads: Inline XBRL files named on the command line, read as
//! one document set in the order they are named, or the report of a report package,
//! together with where the taxonomy files they refer to come from.

use std::{
    io,
    path::{Path, PathBuf},
};

use ixtick_core::{
    DocumentSet, DocumentSource, Error, Limit, Limits, Reader, Report, ReportPackage, SourceError,
};
use url::Url;

use crate::{CliError, folder::Folder, lines::Documents, read};

/// The documents to read, and the source of the files beside them.
pub(crate) struct Input {
    /// The documents, in the order they are read.
    pub(crate) documents: Vec<InputDocument>,
    /// How messages name the input as a whole: the file name of its one document, the
    /// file names of several, or for a package the package's file name, followed by
    /// the path inside it when the report is one document.
    pub(crate) name: String,
    beside: Beside,
}

/// A document to read.
pub(crate) struct InputDocument {
    /// The bytes of the document.
    pub(crate) bytes: Vec<u8>,
    /// How messages name the document: its file name, or for a document of a package
    /// the package's file name followed by the path inside it.
    pub(crate) name: String,
    /// The URL of the document, which its relative references resolve against.
    pub(crate) url: String,
}

enum Beside {
    /// The folder of each document, once.
    Folders(Vec<Folder>),
    Package(Box<ReportPackage>),
}

/// Counts the documents read against the limits of a document set, so that no more
/// are read than the set may hold.
struct Budget {
    limits: Limits,
    documents: usize,
    bytes: usize,
}

impl Budget {
    fn new(count: usize) -> Result<Self, Error> {
        Self::with_limits(Limits::default(), count)
    }

    fn with_limits(limits: Limits, count: usize) -> Result<Self, Error> {
        limits.check(Limit::SetDocuments, count)?;
        Ok(Self {
            limits,
            documents: count,
            bytes: 0,
        })
    }

    fn spend(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.bytes = self.bytes.saturating_add(bytes.len());
        // A single document is read as before, held only to its own limit.
        if self.documents > 1 {
            self.limits.check(Limit::DocumentSetBytes, self.bytes)?;
        }
        Ok(())
    }
}

impl Input {
    /// Opens `files`: one report package, when the only file has the extension of
    /// Report Package 1.0, otherwise Inline XBRL documents read as one document set
    /// in the order given.
    pub(crate) fn open(files: &[PathBuf]) -> Result<Self, CliError> {
        let limits = Limits::default();
        if let [file] = files
            && is_package(file)
        {
            let path = file
                .canonicalize()
                .map_err(|source| read_error(file, source))?;
            let bytes = crate::read_archive(&path, &limits)?;
            return Self::from_package(&path, &file_name(file), bytes);
        }
        if let Some(package) = files.iter().find(|file| is_package(file)) {
            return Err(CliError::Unsupported(format!(
                "{} is a report package, which must be the only file named",
                package.display()
            )));
        }
        let mut budget = Budget::new(files.len())?;
        let mut documents = Vec::new();
        let mut folders: Vec<Folder> = Vec::new();
        for file in files {
            let (folder, url) = Folder::of(file, limits.max_document_bytes)
                .map_err(|source| read_error(file, source))?;
            // The document may be a pipe the user chose, but it is read with a bound.
            let bytes = read::at_most(file, limits.max_document_bytes)
                .map_err(|source| read_error(file, source))?;
            budget.spend(&bytes)?;
            if !folders.iter().any(|known| known.root() == folder.root()) {
                folders.push(folder);
            }
            documents.push(InputDocument {
                bytes,
                name: file_name(file),
                url,
            });
        }
        let name = documents
            .iter()
            .map(|document| document.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        Ok(Self {
            documents,
            name,
            beside: Beside::Folders(folders),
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
        let urls = report.inline_documents().map_err(package_error)?;
        let mut budget = Budget::new(urls.len()).map_err(package_error)?;
        let mut documents = Vec::new();
        for url in urls {
            let bytes = package
                .document(url)
                .map_err(|error| CliError::Read {
                    path: url.clone(),
                    source: io::Error::other(error.to_string()),
                })?
                .unwrap_or_default();
            budget.spend(&bytes).map_err(package_error)?;
            let inside = url
                .strip_prefix(package_url.as_str())
                .unwrap_or(url.as_str());
            documents.push(InputDocument {
                bytes,
                name: format!("{file_name}{inside}"),
                url: url.clone(),
            });
        }
        let name = match documents.as_slice() {
            [document] => document.name.clone(),
            _ => file_name.to_owned(),
        };
        Ok(Self {
            documents,
            name,
            beside: Beside::Package(Box::new(package)),
        })
    }

    /// Reads the report of the documents: a single one as an Inline XBRL document,
    /// several as a document set.
    pub(crate) fn read(&self, reader: &Reader) -> Result<Report, Error> {
        match self.documents.as_slice() {
            [document] => reader.read(&document.bytes),
            documents => {
                let set = documents.iter().fold(DocumentSet::new(), |set, document| {
                    set.with_document(document.url.as_str(), &document.bytes)
                });
                reader.read_document_set(&set)
            }
        }
    }

    /// The URL relative references of the report resolve against: that of its first
    /// document. The schema references of a document set are already absolute.
    pub(crate) fn url(&self) -> &str {
        self.documents
            .first()
            .map_or("", |document| document.url.as_str())
    }

    /// The documents, as output places facts and findings in them.
    pub(crate) fn sources(&self) -> Documents<'_> {
        Documents::new(
            self.documents
                .iter()
                .map(|document| document.bytes.as_slice())
                .collect(),
            self.documents
                .iter()
                .map(|document| document.name.as_str())
                .collect(),
        )
    }
}

impl DocumentSource for Input {
    fn document(&self, url: &str) -> Result<Option<Vec<u8>>, SourceError> {
        match &self.beside {
            // The first folder that holds the URL supplies it; the others are not asked.
            Beside::Folders(folders) => folders
                .iter()
                .find_map(|folder| folder.document(url).transpose())
                .transpose(),
            Beside::Package(package) => package.document(url),
        }
    }
}

fn read_error(file: &Path, source: io::Error) -> CliError {
    CliError::Read {
        path: file.display().to_string(),
        source,
    }
}

fn file_name(file: &Path) -> String {
    file.file_name().map_or_else(
        || file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Whether `file` has the extension of a report package.
fn is_package(file: &Path) -> bool {
    file.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension, "xbri" | "xbr" | "zip" | "ZIP"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

    use super::*;

    #[test]
    fn the_documents_read_are_held_to_the_limits_of_a_set() {
        let limits = Limits::default()
            .with_max_set_documents(3)
            .with_max_document_set_bytes(10);
        assert!(matches!(
            Budget::with_limits(limits, 4).err(),
            Some(Error::LimitExceeded {
                limit: Limit::SetDocuments,
                ..
            })
        ));
        let mut budget = Budget::with_limits(limits, 3).unwrap();
        budget.spend(b"12345").unwrap();
        budget.spend(b"12345").unwrap();
        assert!(matches!(
            budget.spend(b"1").err(),
            Some(Error::LimitExceeded {
                limit: Limit::DocumentSetBytes,
                ..
            })
        ));
        // One document is held only to its own limit, as before document sets.
        let mut single = Budget::with_limits(limits, 1).unwrap();
        assert!(single.spend(&[0; 64]).is_ok());
    }
}
