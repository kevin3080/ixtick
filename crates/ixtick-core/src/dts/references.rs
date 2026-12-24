//! The documents a schema or a linkbase refers to.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use url::Url;

use crate::{
    error::Result,
    limits::{Limit, Limits},
};

/// The documents a document refers to, each once, in the order it first refers to them.
#[derive(Debug, Default)]
pub(super) struct References {
    documents: Vec<Url>,
    known: HashSet<Arc<str>>,
    /// The absolute URL of each document part of an `href` resolved so far: the
    /// locators of a linkbase point to a few documents thousands of times.
    resolved: HashMap<String, Arc<str>>,
    /// The bytes the URLs add to the references they come from: a short relative one
    /// repeats the whole URL of the document it is in.
    multiplied: usize,
}

impl References {
    /// The absolute URL of the document part of an `href` resolved against `base`, or
    /// `None` when it is not valid.
    pub(super) fn refer(
        &mut self,
        base: &Url,
        document: &str,
        limits: &Limits,
    ) -> Result<Option<Arc<str>>> {
        if let Some(resolved) = self.resolved.get(document) {
            return Ok(Some(Arc::clone(resolved)));
        }
        let Some(url) = document_url(base, document) else {
            return Ok(None);
        };
        // Each URL is held as text and, parsed, in the queue of documents to read.
        let added = url.as_str().len().saturating_sub(document.len());
        let added = added.saturating_mul(2);
        self.multiplied = self.multiplied.saturating_add(added);
        limits.check(Limit::MultipliedBytes, self.multiplied)?;
        let shared = if let Some(known) = self.known.get(url.as_str()) {
            Arc::clone(known)
        } else {
            let shared: Arc<str> = url.as_str().into();
            self.known.insert(Arc::clone(&shared));
            self.documents.push(url);
            limits.check(Limit::TaxonomyDocuments, self.documents.len())?;
            shared
        };
        self.resolved
            .insert(document.to_owned(), Arc::clone(&shared));
        Ok(Some(shared))
    }

    pub(super) fn multiplied(&self) -> usize {
        self.multiplied
    }

    pub(super) fn into_documents(self) -> Vec<Url> {
        self.documents
    }
}

/// The document part and the fragment of an `href`.
pub(super) fn split(href: &str) -> (&str, &str) {
    let href = href.trim();
    href.split_once('#').unwrap_or((href, ""))
}

/// The absolute URL of a document part of an `href`, resolved against `base`. The
/// query is dropped too: the folders and packages that supply documents ignore it,
/// so URLs that differ only in their query name one document, read once.
pub(super) fn document_url(base: &Url, document: &str) -> Option<Url> {
    let mut url = base.join(document).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    const BASE: &str = "https://example.com/t/ex.xsd";

    fn refer(
        references: &mut References,
        document: &str,
        limits: &Limits,
    ) -> Result<Option<Arc<str>>> {
        references.refer(&Url::parse(BASE).unwrap(), document, limits)
    }

    #[test]
    fn spellings_of_one_document_share_its_url() {
        let mut references = References::default();
        let limits = Limits::default();
        let mut resolve = |document| refer(&mut references, document, &limits).unwrap();
        let first = resolve("a.xsd").unwrap();
        for spelling in [
            "a.xsd",
            "./a.xsd",
            "a.xsd?query",
            "https://example.com/t/a.xsd",
        ] {
            assert!(
                Arc::ptr_eq(&first, &resolve(spelling).unwrap()),
                "{spelling}"
            );
        }
        assert_eq!(resolve("http://["), None);
        assert_eq!(&*resolve("").unwrap(), BASE);
        let documents = references.into_documents();
        let documents: Vec<&str> = documents.iter().map(Url::as_str).collect();
        assert_eq!(documents, ["https://example.com/t/a.xsd", BASE]);
    }

    #[test]
    fn references_stay_within_the_limits() {
        let mut references = References::default();
        let one = Limits::default().with_max_taxonomy_documents(1);
        assert!(refer(&mut references, "a.xsd", &one).is_ok());
        assert!(refer(&mut references, "a.xsd", &one).is_ok());
        assert!(matches!(
            refer(&mut references, "b.xsd", &one),
            Err(Error::LimitExceeded {
                limit: Limit::TaxonomyDocuments,
                ..
            })
        ));
        let added = 2 * "https://example.com/t/".len();
        for (max, fits) in [(added, true), (added - 1, false)] {
            let limits = Limits::default().with_max_multiplied_bytes(max);
            let result = refer(&mut References::default(), "a.xsd", &limits);
            assert_eq!(result.is_ok(), fits, "{max}");
        }
    }
}
