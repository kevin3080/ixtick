//! A taxonomy source that supplies the files of one folder, such as the folder
//! holding a filing with its extension schema and linkbases.

use std::{
    io,
    path::{Path, PathBuf},
};

use ixtick_core::{DocumentSource, SourceError};
use url::Url;

use crate::read;

/// Supplies the regular files inside a folder and nothing else: no other folder, no
/// link leading out of it, no pipe or device and no network URL, since the documents
/// of a filing are untrusted and may point anywhere. A file is read up to one byte
/// past `max_bytes`, so that the core rejects a larger one without it being read
/// whole.
pub(crate) struct Folder {
    root: PathBuf,
    max_bytes: usize,
}

impl Folder {
    /// The folder of `document`, and the `file:` URL of `document` in it.
    pub(crate) fn of(document: &Path, max_bytes: usize) -> io::Result<(Self, String)> {
        let document = document.canonicalize()?;
        let root = document
            .parent()
            .map_or_else(|| PathBuf::from("/"), Path::to_path_buf);
        // A canonical path is absolute, so it always has a file URL.
        let url = Url::from_file_path(&document).map_or_else(|()| String::new(), Into::into);
        Ok((Self { root, max_bytes }, url))
    }

    /// The folder whose files it supplies, canonical.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

impl DocumentSource for Folder {
    fn document(&self, url: &str) -> Result<Option<Vec<u8>>, SourceError> {
        let Some(path) = Url::parse(url)
            .ok()
            .filter(|url| url.scheme() == "file")
            .and_then(|url| url.to_file_path().ok())
        else {
            return Ok(None);
        };
        if !path.starts_with(&self.root) {
            return Ok(None);
        }
        let error = |error: io::Error| SourceError::new(error.to_string());
        let path = path.canonicalize().map_err(error)?;
        if !path.starts_with(&self.root) {
            return Ok(None);
        }
        read::regular_at_most(&path, self.max_bytes)
            .map(Some)
            .map_err(error)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

    use std::fs;

    use super::*;

    #[test]
    fn supplies_only_the_files_of_its_folder() {
        let base = std::env::temp_dir().join(format!("ixtick-folder-{}", std::process::id()));
        let inside = base.join("filing");
        fs::create_dir_all(&inside).unwrap();
        fs::write(inside.join("r.htm"), "r").unwrap();
        fs::write(inside.join("a.xsd"), "a").unwrap();
        fs::write(base.join("secret.xml"), "s").unwrap();
        fs::create_dir_all(inside.join("folder.xsd")).unwrap();
        fs::write(inside.join("large.xsd"), "0123456789").unwrap();
        let (folder, url) = Folder::of(&inside.join("r.htm"), 4).unwrap();
        let at = |href: &str| Url::parse(&url).unwrap().join(href).unwrap().to_string();
        assert_eq!(folder.document(&at("a.xsd")).unwrap(), Some(b"a".to_vec()));
        assert_eq!(folder.document(&at("../secret.xml")).unwrap(), None);
        assert_eq!(folder.document("https://example.com/a.xsd").unwrap(), None);
        assert!(folder.document(&at("missing.xml")).is_err());
        let error = folder.document(&at("folder.xsd")).unwrap_err();
        assert!(error.to_string().contains("not a regular file"), "{error}");
        assert_eq!(
            folder.document(&at("large.xsd")).unwrap(),
            Some(b"01234".to_vec())
        );
        #[cfg(unix)]
        {
            let link = inside.join("link.xml");
            std::os::unix::fs::symlink(base.join("secret.xml"), &link).unwrap();
            assert_eq!(folder.document(&at("link.xml")).unwrap(), None);
        }
        fs::remove_dir_all(base).unwrap();
    }
}
