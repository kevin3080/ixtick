//! Taxonomy packages: ZIP archives holding the documents of a taxonomy, with a
//! catalog that maps the URLs a filing refers to onto files inside the archive
//! (Taxonomy Packages 1.0).

use std::{
    collections::HashMap,
    io::{Cursor, Read},
    sync::Arc,
};

use quick_xml::events::Event;
use zip::ZipArchive;

use super::{DocumentSource, SourceError};
use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
    xml::{
        XmlReader,
        names::{self, catalog, tp},
    },
};

pub(super) const METADATA: &str = "META-INF/taxonomyPackage.xml";
const CATALOG: &str = "META-INF/catalog.xml";

/// A taxonomy package, read from the bytes of its ZIP archive. It supplies the
/// documents its catalog maps a URL to, and only those; each one is decompressed
/// when the loader asks for it.
///
/// Besides the packages of the specification, it reads archives without metadata
/// whose folders mirror the URLs of their documents, such as the yearly archive of
/// the SEC taxonomies: `2025/xbrl.sec.gov/dei/2025/dei-2025.xsd` is the document at
/// `https://xbrl.sec.gov/dei/2025/dei-2025.xsd`, and at its `http:` URL.
///
/// ```
/// use ixtick_core::dts::{DocumentSource, Layout, TaxonomyPackage};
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
/// let archive = zip(&[("2025/xbrl.sec.gov/dei/2025/dei-2025.xsd", "<schema/>")]);
/// let package = TaxonomyPackage::read(archive)?;
/// assert_eq!(package.layout(), Layout::Mirror);
/// let url = "https://xbrl.sec.gov/dei/2025/dei-2025.xsd";
/// assert_eq!(package.document(url).unwrap().as_deref(), Some(&b"<schema/>"[..]));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct TaxonomyPackage {
    archive: ZipArchive<Cursor<Arc<[u8]>>>,
    limits: Limits,
    layout: Layout,
    metadata: Metadata,
    rewrites: Rewrites,
}

/// URL prefixes and the folder of the archive each maps to.
#[derive(Debug, Clone, Default)]
struct Rewrites {
    folders: HashMap<String, String>,
    /// The distinct lengths of the prefixes, longest first: a lookup tries only
    /// these, so its cost does not grow with the number of rewrites.
    lengths: Vec<usize>,
}

impl Rewrites {
    fn new(folders: HashMap<String, String>) -> Self {
        let mut lengths: Vec<usize> = folders.keys().map(String::len).collect();
        lengths.sort_unstable_by(|a, b| b.cmp(a));
        lengths.dedup();
        Self { folders, lengths }
    }

    /// The longest prefix of `url` that is rewritten, and its folder.
    fn longest_prefix<'u>(&self, url: &'u str) -> Option<(&'u str, &str)> {
        self.lengths.iter().find_map(|length| {
            let prefix = url.get(..*length)?;
            let folder = self.folders.get(prefix)?;
            Some((prefix, folder.as_str()))
        })
    }
}

/// How a [`TaxonomyPackage`] maps URLs onto its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Layout {
    /// A package of the specification: its catalog maps URLs.
    Standard,
    /// An archive without metadata whose folders are the hosts and paths of URLs.
    Mirror,
}

/// What a package says about itself in `META-INF/taxonomyPackage.xml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Metadata {
    /// The URI that identifies the package.
    pub identifier: String,
    /// The name of the package, in the first language it gives.
    pub name: String,
    /// The version of the package.
    pub version: Option<String>,
    /// The entry points: the sets of documents a taxonomy can be loaded from.
    pub entry_points: Vec<EntryPoint>,
}

/// An entry point of a taxonomy package.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct EntryPoint {
    /// Its name, in the first language it gives.
    pub name: Option<String>,
    /// The URLs of its documents.
    pub documents: Vec<String>,
}

impl TaxonomyPackage {
    /// Reads a package with the default [`Limits`].
    ///
    /// # Errors
    ///
    /// See [`TaxonomyPackage::read_with_limits`].
    pub fn read(archive: Vec<u8>) -> Result<Self> {
        Self::read_with_limits(archive, Limits::default())
    }

    /// Reads a package from the bytes of its ZIP archive. Each document it supplies
    /// later is bound by [`Limits::max_document_bytes`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidPackage`] when the archive is not a ZIP archive, has
    /// more than one top-level folder, or has invalid metadata or catalog, and
    /// [`Error::LimitExceeded`] when it has too many entries or its metadata is too
    /// large.
    pub fn read_with_limits(archive: Vec<u8>, limits: Limits) -> Result<Self> {
        let archive = ZipArchive::new(Cursor::new(Arc::<[u8]>::from(archive)))
            .map_err(|error| invalid("tpe:invalidArchiveFormat", error.to_string()))?;
        limits.check(Limit::PackageEntries, archive.len())?;
        check_entries_apart(&archive)
            .map_err(|error| invalid("tpe:invalidArchiveFormat", error))?;
        let names = archive
            .file_names()
            .map(|name| name.map(std::borrow::Cow::into_owned))
            .collect::<std::result::Result<Vec<String>, _>>()
            .map_err(|error| invalid("tpe:invalidArchiveFormat", error.to_string()))?;
        let top = top_folder(&names)?;
        let metadata = format!("{top}/{METADATA}");
        if archive.index_for_name(&metadata).is_some() {
            return Self::standard(archive, &top, limits);
        }
        if names
            .iter()
            .any(|name| name.starts_with(&format!("{top}/META-INF/")))
        {
            return Err(invalid(
                "tpe:metadataFileNotFound",
                format!("it has no {metadata}"),
            ));
        }
        let rewrites = Rewrites::new(mirror(&names, &top)?);
        Ok(Self {
            archive,
            limits,
            layout: Layout::Mirror,
            metadata: Metadata::default(),
            rewrites,
        })
    }

    /// The package whose metadata is in `top/META-INF` of `archive`, which has been
    /// checked against the limits already.
    pub(super) fn standard(
        archive: ZipArchive<Cursor<Arc<[u8]>>>,
        top: &str,
        limits: Limits,
    ) -> Result<Self> {
        let mut package = Self {
            archive,
            limits,
            layout: Layout::Standard,
            metadata: Metadata::default(),
            rewrites: Rewrites::default(),
        };
        package.metadata = read_metadata(&package.file(&format!("{top}/{METADATA}"))?, limits)?;
        let catalog = format!("{top}/{CATALOG}");
        if package.archive.index_for_name(&catalog).is_some() {
            package.rewrites = Rewrites::new(read_catalog(&package.file(&catalog)?, top, limits)?);
        }
        Ok(package)
    }

    /// How the package maps URLs onto its files.
    #[must_use]
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// What the package says about itself; empty for a [`Layout::Mirror`] archive.
    #[must_use]
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// The decompressed bytes of the entry `name`.
    fn file(&self, name: &str) -> Result<Vec<u8>> {
        entry(&self.archive, name, self.limits)
            .map_err(|error| error.with_code("tpe:invalidArchiveFormat"))
    }

    /// The entry a URL maps to, by the longest prefix that matches it.
    fn entry_of(&self, url: &str) -> Option<String> {
        let (prefix, folder) = self.rewrites.longest_prefix(url)?;
        let rest = url.get(prefix.len()..)?;
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        Some(format!("{folder}{}", percent_decode(rest)?))
    }
}

impl DocumentSource for TaxonomyPackage {
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
        let Some(entry) = self.entry_of(url) else {
            return Ok(None);
        };
        if self.archive.index_for_name(&entry).is_none() {
            return Ok(None);
        }
        self.file(&entry)
            .map(Some)
            .map_err(|error| SourceError::new(error.to_string()))
    }
}

/// Why an entry of an archive could not be read.
pub(super) enum EntryError {
    /// The archive is broken.
    Archive(String),
    /// The entry is larger than the limits allow.
    Limit(Error),
}

impl EntryError {
    pub(super) fn with_code(self, code: &'static str) -> Error {
        match self {
            Self::Archive(message) => invalid(code, message),
            Self::Limit(error) => error,
        }
    }
}

/// The decompressed bytes of the entry `name` of `archive`, bound by
/// [`Limits::max_document_bytes`].
pub(super) fn entry(
    archive: &ZipArchive<Cursor<Arc<[u8]>>>,
    name: &str,
    limits: Limits,
) -> std::result::Result<Vec<u8>, EntryError> {
    let error = |error: String| EntryError::Archive(format!("{name}: {error}"));
    let mut archive = archive.clone();
    let file = archive
        .by_name(name)
        .map_err(|failure| error(failure.to_string()))?;
    let max = limits.max(Limit::DocumentBytes);
    let declared = usize::try_from(file.size()).unwrap_or(usize::MAX);
    limits
        .check(Limit::DocumentBytes, declared)
        .map_err(EntryError::Limit)?;
    let mut bytes = Vec::new();
    // The declared size can lie: reading one byte past the limit tells.
    let bound = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    file.take(bound)
        .read_to_end(&mut bytes)
        .map_err(|failure| error(failure.to_string()))?;
    limits
        .check(Limit::DocumentBytes, bytes.len())
        .map_err(EntryError::Limit)?;
    Ok(bytes)
}

/// Checks that no two entries of `archive` share bytes. The ZIP format allows several
/// central directory records to point at one compressed stream, which would then be
/// decompressed once for each name; the check reads only the local headers.
pub(super) fn check_entries_apart(
    archive: &ZipArchive<Cursor<Arc<[u8]>>>,
) -> std::result::Result<(), String> {
    let mut archive = archive.clone();
    let mut spans = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let file = archive
            .by_index_raw(index)
            .map_err(|error| error.to_string())?;
        let name = String::from_utf8_lossy(file.name_raw()).into_owned();
        // by_index_raw has read the local header, which gives where the data starts.
        let end = file
            .data_start()
            .and_then(|start| start.checked_add(file.compressed_size()))
            .ok_or_else(|| format!("{name}: its data ends beyond the archive"))?;
        spans.push((file.header_start(), end, name));
    }
    spans.sort_unstable();
    for pair in spans.windows(2) {
        if let [(_, end, first), (start, _, second)] = pair
            && start < end
        {
            return Err(format!("{first} and {second} overlap in the archive"));
        }
    }
    Ok(())
}

/// The single folder every entry is in.
fn top_folder(names: &[String]) -> Result<String> {
    let mut top: Option<&str> = None;
    for name in names {
        let (folder, _) = name.split_once('/').unwrap_or(("", name));
        match top {
            None => top = Some(folder),
            Some(top) if top == folder => {}
            Some(_) => {
                return Err(invalid(
                    "tpe:invalidDirectoryStructure",
                    "its entries are not all in one top-level folder".to_owned(),
                ));
            }
        }
    }
    top.filter(|top| !top.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            invalid(
                "tpe:invalidDirectoryStructure",
                "it has no top-level folder".to_owned(),
            )
        })
}

/// The rewrites of an archive whose folders below `top` are host names.
fn mirror(names: &[String], top: &str) -> Result<HashMap<String, String>> {
    let mut hosts: Vec<&str> = names
        .iter()
        .filter_map(|name| name.strip_prefix(top)?.strip_prefix('/')?.split_once('/'))
        .map(|(host, _)| host)
        .collect();
    hosts.sort_unstable();
    hosts.dedup();
    if hosts.is_empty() || !hosts.iter().all(|host| is_host(host)) {
        return Err(invalid(
            "tpe:metadataDirectoryNotFound",
            format!("it has no {top}/META-INF folder, and its folders are not host names"),
        ));
    }
    Ok(hosts
        .iter()
        .flat_map(|host| {
            ["https", "http"]
                .map(|scheme| (format!("{scheme}://{host}/"), format!("{top}/{host}/")))
        })
        .collect())
}

fn invalid(code: &'static str, message: String) -> Error {
    Error::InvalidPackage { code, message }
}

fn is_host(name: &str) -> bool {
    name.contains('.')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
}

/// Decodes the `%XX` escapes of a URL path, as archive entries are named without
/// them.
pub(super) fn percent_decode(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let hex = tail.get(..2)?;
            let value = std::str::from_utf8(hex).ok()?;
            bytes.push(u8::from_str_radix(value, 16).ok()?);
            rest = tail.get(2..)?;
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

fn metadata_error(message: impl Into<String>) -> Error {
    invalid("tpe:invalidMetaDataFile", message.into())
}

fn read_metadata(bytes: &[u8], limits: Limits) -> Result<Metadata> {
    let mut reader =
        XmlReader::new(bytes, limits).map_err(|error| metadata_error(error.to_string()))?;
    let parsed = read_package(&mut reader).map_err(|error| match error {
        Error::LimitExceeded { .. } | Error::InvalidPackage { .. } => error,
        error => metadata_error(error.to_string()),
    })?;
    if parsed.identifier.is_empty() {
        return Err(metadata_error("it has no tp:identifier"));
    }
    if parsed.name.is_empty() {
        return Err(metadata_error("it has no tp:name"));
    }
    Ok(parsed)
}

fn read_package(reader: &mut XmlReader<'_>) -> Result<Metadata> {
    loop {
        match reader.next()? {
            Event::Start(start) => {
                if reader.element::<tp::Element>(&start) != Some(tp::Element::TaxonomyPackage) {
                    return Err(metadata_error("its root is not tp:taxonomyPackage"));
                }
                break;
            }
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
    let mut metadata = Metadata::default();
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child) => match reader.element::<tp::Element>(&child) {
                Some(tp::Element::Identifier) => metadata.identifier = text(reader)?,
                Some(tp::Element::Name) if metadata.name.is_empty() => {
                    metadata.name = text(reader)?;
                }
                Some(tp::Element::Version) => metadata.version = Some(text(reader)?),
                Some(tp::Element::EntryPoints) => {
                    metadata.entry_points = read_entry_points(reader)?;
                }
                _ => reader.skip()?,
            },
            Event::End(_) if reader.depth() < depth => return Ok(metadata),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

fn text(reader: &mut XmlReader<'_>) -> Result<String> {
    Ok(reader.read_text()?.trim().to_owned())
}

fn read_entry_points(reader: &mut XmlReader<'_>) -> Result<Vec<EntryPoint>> {
    let mut entry_points = Vec::new();
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child) => {
                if reader.element::<tp::Element>(&child) == Some(tp::Element::EntryPoint) {
                    entry_points.push(read_entry_point(reader)?);
                } else {
                    reader.skip()?;
                }
            }
            Event::End(_) if reader.depth() < depth => return Ok(entry_points),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

fn read_entry_point(reader: &mut XmlReader<'_>) -> Result<EntryPoint> {
    let mut entry_point = EntryPoint::default();
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child) => match reader.element::<tp::Element>(&child) {
                Some(tp::Element::Name) if entry_point.name.is_none() => {
                    entry_point.name = Some(text(reader)?);
                }
                Some(tp::Element::EntryPointDocument) => {
                    let href =
                        reader.required_attribute(&child, "tp:entryPointDocument", names::HREF)?;
                    entry_point.documents.push(href.trim().to_owned());
                    reader.skip()?;
                }
                _ => reader.skip()?,
            },
            Event::End(_) if reader.depth() < depth => return Ok(entry_point),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

fn catalog_error(message: impl Into<String>) -> Error {
    invalid("tpe:invalidCatalogFile", message.into())
}

/// The rewrites of `META-INF/catalog.xml`, with each prefix resolved against the
/// folder of the catalog inside `top`.
fn read_catalog(bytes: &[u8], top: &str, limits: Limits) -> Result<HashMap<String, String>> {
    let mut reader =
        XmlReader::new(bytes, limits).map_err(|error| catalog_error(error.to_string()))?;
    let rewrites = read_rewrites(&mut reader).map_err(|error| match error {
        Error::LimitExceeded { .. } | Error::InvalidPackage { .. } => error,
        error => catalog_error(error.to_string()),
    })?;
    let mut resolved = HashMap::with_capacity(rewrites.len());
    for (start, prefix) in rewrites {
        if resolved.contains_key(&start) {
            return Err(invalid(
                "tpe:multipleRewriteURIsForStartString",
                format!("`{start}` is rewritten more than once"),
            ));
        }
        let folder = resolve(&format!("{top}/META-INF/"), &prefix)
            .filter(|folder| folder.starts_with(&format!("{top}/")))
            .ok_or_else(|| catalog_error(format!("`{prefix}` leads out of the package")))?;
        resolved.insert(start, folder);
    }
    Ok(resolved)
}

fn read_rewrites(reader: &mut XmlReader<'_>) -> Result<Vec<(String, String)>> {
    let mut rewrites = Vec::new();
    loop {
        match reader.next()? {
            Event::Start(start) => {
                let element = reader.element::<catalog::Element>(&start);
                let start_string = match element {
                    Some(catalog::Element::RewriteUri) => names::URI_START_STRING,
                    Some(catalog::Element::RewriteSystem) => names::SYSTEM_ID_START_STRING,
                    Some(catalog::Element::Catalog) => continue,
                    _ if reader.depth() == 1 => {
                        return Err(catalog_error("its root is not a catalog"));
                    }
                    _ => {
                        reader.skip()?;
                        continue;
                    }
                };
                let from = reader.required_attribute(&start, "rewrite", start_string)?;
                let to = reader.required_attribute(&start, "rewrite", names::REWRITE_PREFIX)?;
                rewrites.push((from.trim().to_owned(), to.trim().to_owned()));
                reader.skip()?;
            }
            Event::Eof => return Ok(rewrites),
            _ => {}
        }
    }
}

/// `relative` resolved against the folder `base`, both inside the archive; `None`
/// when it is absolute or climbs above the root.
fn resolve(base: &str, relative: &str) -> Option<String> {
    if relative.contains(':') || relative.starts_with('/') {
        return None;
    }
    let mut segments: Vec<&str> = base
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    for segment in relative.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            segment => segments.push(segment),
        }
    }
    Some(format!("{}/", segments.join("/")))
}

/// Patches the tests of packages apply to archives to make them hostile.
#[cfg(test)]
pub(super) mod surgery {
    const END_OF_DIRECTORY: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];

    fn u16_at(bytes: &[u8], at: usize) -> usize {
        let field = bytes.get(at..at + 2).unwrap();
        usize::from(u16::from_le_bytes(field.try_into().unwrap()))
    }

    fn u32_at(bytes: &[u8], at: usize) -> usize {
        let field = bytes.get(at..at + 4).unwrap();
        usize::try_from(u32::from_le_bytes(field.try_into().unwrap())).unwrap()
    }

    fn put_u32(bytes: &mut [u8], at: usize, value: usize) {
        let value = u32::try_from(value).unwrap().to_le_bytes();
        bytes.get_mut(at..at + 4).unwrap().copy_from_slice(&value);
    }

    /// The offset of the end of central directory record, of the central directory
    /// and the offsets of its records with their names.
    fn directory(archive: &[u8]) -> (usize, Vec<(usize, String)>) {
        let end = archive
            .windows(4)
            .rposition(|window| window == END_OF_DIRECTORY)
            .unwrap();
        let mut at = u32_at(archive, end + 16);
        let mut records = Vec::new();
        for _ in 0..u16_at(archive, end + 10) {
            let name_length = u16_at(archive, at + 28);
            let name = archive.get(at + 46..at + 46 + name_length).unwrap();
            records.push((at, String::from_utf8(name.to_vec()).unwrap()));
            at += 46 + name_length + u16_at(archive, at + 30) + u16_at(archive, at + 32);
        }
        (end, records)
    }

    fn record_of(archive: &[u8], name: &str) -> usize {
        let (_, records) = directory(archive);
        records
            .into_iter()
            .find_map(|(at, record)| (record == name).then_some(at))
            .unwrap()
    }

    /// `archive` with its central directory naming the data of `shared` again under
    /// each of `aliases`, which have the length of `shared`'s name: entries that
    /// overlap.
    pub(in crate::dts) fn overlapping(archive: &[u8], shared: &str, aliases: &[&str]) -> Vec<u8> {
        let (end, _) = directory(archive);
        let at = record_of(archive, shared);
        let length = 46 + shared.len() + u16_at(archive, at + 30) + u16_at(archive, at + 32);
        let record = archive.get(at..at + length).unwrap();
        let directory_end = u32_at(archive, end + 16) + u32_at(archive, end + 12);
        let mut patched = archive.get(..directory_end).unwrap().to_vec();
        for alias in aliases {
            assert_eq!(alias.len(), shared.len());
            let mut copy = record.to_vec();
            copy.get_mut(46..46 + alias.len())
                .unwrap()
                .copy_from_slice(alias.as_bytes());
            patched.extend(copy);
        }
        let mut tail = archive.get(end..).unwrap().to_vec();
        let count = u16::try_from(u16_at(archive, end + 10) + aliases.len())
            .unwrap()
            .to_le_bytes();
        tail.get_mut(8..10).unwrap().copy_from_slice(&count);
        tail.get_mut(10..12).unwrap().copy_from_slice(&count);
        put_u32(
            &mut tail,
            12,
            u32_at(archive, end + 12) + aliases.len() * length,
        );
        patched.extend(tail);
        patched
    }

    /// `archive` with the compressed size of entry `name` declared as `size` in its
    /// local header and its central directory record, as a lying writer would.
    pub(in crate::dts) fn declared_compressed_size(
        archive: &[u8],
        name: &str,
        size: usize,
    ) -> Vec<u8> {
        let mut patched = archive.to_vec();
        let at = record_of(archive, name);
        put_u32(&mut patched, at + 20, size);
        put_u32(&mut patched, u32_at(archive, at + 42) + 18, size);
        patched
    }

    /// The compressed size the central directory declares for entry `name`.
    pub(in crate::dts) fn compressed_size(archive: &[u8], name: &str) -> usize {
        u32_at(archive, record_of(archive, name) + 20)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(content.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    const METADATA_XML: &str = r#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package" xml:lang="en">
      <tp:identifier>http://example.com/taxonomy</tp:identifier>
      <tp:name>Example</tp:name><tp:name xml:lang="es">Ejemplo</tp:name>
      <tp:version>2025</tp:version>
      <tp:entryPoints><tp:entryPoint><tp:name>All</tp:name>
        <tp:entryPointDocument href="https://example.com/t/2025/all.xsd"/>
      </tp:entryPoint></tp:entryPoints>
    </tp:taxonomyPackage>"#;

    fn catalog_xml(rewrites: &str) -> String {
        format!(
            r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">{rewrites}</catalog>"#
        )
    }

    fn code(result: Result<TaxonomyPackage>) -> Option<&'static str> {
        match result.err()? {
            Error::InvalidPackage { code, .. } => Some(code),
            _ => None,
        }
    }

    #[test]
    fn the_catalog_maps_urls_onto_files() {
        let catalog = catalog_xml(
            r#"<rewriteURI uriStartString="https://example.com/t/2025/" rewritePrefix="../t/"/>
               <rewriteSystem systemIdStartString="https://example.com/t/2025/elts/" rewritePrefix="../elts/"/>"#,
        );
        let package = TaxonomyPackage::read(archive(&[
            ("p/META-INF/taxonomyPackage.xml", METADATA_XML),
            ("p/META-INF/catalog.xml", &catalog),
            ("p/t/all.xsd", "all"),
            ("p/t/a b.xsd", "spaced"),
            ("p/elts/e.xsd", "element"),
        ]))
        .unwrap();
        assert_eq!(package.layout(), Layout::Standard);
        let metadata = package.metadata();
        assert_eq!(metadata.identifier, "http://example.com/taxonomy");
        assert_eq!(metadata.name, "Example");
        assert_eq!(metadata.version.as_deref(), Some("2025"));
        assert_eq!(
            metadata.entry_points,
            [EntryPoint {
                name: Some("All".to_owned()),
                documents: vec!["https://example.com/t/2025/all.xsd".to_owned()],
            }]
        );
        let document = |url: &str| {
            package
                .document(url)
                .unwrap()
                .map(|bytes| String::from_utf8(bytes).unwrap())
        };
        assert_eq!(
            document("https://example.com/t/2025/all.xsd").as_deref(),
            Some("all")
        );
        assert_eq!(
            document("https://example.com/t/2025/a%20b.xsd").as_deref(),
            Some("spaced")
        );
        assert_eq!(
            document("https://example.com/t/2025/elts/e.xsd").as_deref(),
            Some("element")
        );
        assert_eq!(document("https://example.com/t/2025/none.xsd"), None);
        assert_eq!(document("http://example.com/t/2025/all.xsd"), None);
        assert_eq!(document("https://example.com/t/2025/%zz"), None);
    }

    #[test]
    fn a_package_without_a_catalog_supplies_nothing() {
        let package =
            TaxonomyPackage::read(archive(&[("p/META-INF/taxonomyPackage.xml", METADATA_XML)]))
                .unwrap();
        assert_eq!(
            package
                .document("https://example.com/t/2025/all.xsd")
                .unwrap(),
            None
        );
    }

    #[test]
    fn mirror_archives_map_hosts_over_both_schemes() {
        let package = TaxonomyPackage::read(archive(&[
            ("2025/xbrl.sec.gov/dei/2025/dei-2025.xsd", "dei"),
            ("2025/xbrl.sec.gov/", ""),
        ]))
        .unwrap();
        assert_eq!(package.layout(), Layout::Mirror);
        assert_eq!(package.metadata(), &Metadata::default());
        for scheme in ["https", "http"] {
            let url = format!("{scheme}://xbrl.sec.gov/dei/2025/dei-2025.xsd");
            assert_eq!(package.document(&url).unwrap(), Some(b"dei".to_vec()));
        }
        assert_eq!(
            package
                .document("https://example.com/dei-2025.xsd")
                .unwrap(),
            None
        );
    }

    #[test]
    fn broken_packages_are_rejected_with_the_codes_of_the_specification() {
        assert_eq!(
            code(TaxonomyPackage::read(b"not a zip".to_vec())),
            Some("tpe:invalidArchiveFormat")
        );
        assert_eq!(
            code(TaxonomyPackage::read(archive(&[
                ("a/x.xsd", ""),
                ("b/y.xsd", "")
            ]))),
            Some("tpe:invalidDirectoryStructure")
        );
        assert_eq!(
            code(TaxonomyPackage::read(archive(&[("x.xsd", "")]))),
            Some("tpe:invalidDirectoryStructure")
        );
        assert_eq!(
            code(TaxonomyPackage::read(archive(&[("p/files/x.xsd", "")]))),
            Some("tpe:metadataDirectoryNotFound")
        );
        assert_eq!(
            code(TaxonomyPackage::read(archive(&[(
                "p/META-INF/catalog.xml",
                ""
            )]))),
            Some("tpe:metadataFileNotFound")
        );
        let package = |metadata: &str, catalog: &str| {
            TaxonomyPackage::read(archive(&[
                ("p/META-INF/taxonomyPackage.xml", metadata),
                ("p/META-INF/catalog.xml", catalog),
            ]))
        };
        let catalog = catalog_xml("");
        assert_eq!(
            code(package("<other/>", &catalog)),
            Some("tpe:invalidMetaDataFile")
        );
        assert_eq!(
            code(package("<tp:taxonomyPackage", &catalog)),
            Some("tpe:invalidMetaDataFile")
        );
        let unnamed = r#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package"><tp:identifier>i</tp:identifier></tp:taxonomyPackage>"#;
        assert_eq!(
            code(package(unnamed, &catalog)),
            Some("tpe:invalidMetaDataFile")
        );
        let anonymous = r#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package"><tp:name>n</tp:name></tp:taxonomyPackage>"#;
        assert_eq!(
            code(package(anonymous, &catalog)),
            Some("tpe:invalidMetaDataFile")
        );
        assert_eq!(
            code(package(METADATA_XML, "<other/>")),
            Some("tpe:invalidCatalogFile")
        );
        let outside =
            catalog_xml(r#"<rewriteURI uriStartString="https://e/" rewritePrefix="../../"/>"#);
        assert_eq!(
            code(package(METADATA_XML, &outside)),
            Some("tpe:invalidCatalogFile")
        );
        let absolute = catalog_xml(
            r#"<rewriteURI uriStartString="https://e/" rewritePrefix="file:///etc/"/>"#,
        );
        assert_eq!(
            code(package(METADATA_XML, &absolute)),
            Some("tpe:invalidCatalogFile")
        );
        let twice = catalog_xml(
            r#"<rewriteURI uriStartString="https://e/" rewritePrefix="../a/"/><rewriteURI uriStartString="https://e/" rewritePrefix="../b/"/>"#,
        );
        assert_eq!(
            code(package(METADATA_XML, &twice)),
            Some("tpe:multipleRewriteURIsForStartString")
        );
    }

    #[test]
    fn a_folder_and_packages_supply_one_taxonomy() {
        let filing = std::collections::HashMap::from([(
            "file:///f/ex.xsd".to_owned(),
            br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:ex">
              <xs:import namespace="urn:std" schemaLocation="https://std.example.com/2025/std.xsd"/>
            </xs:schema>"#
                .to_vec(),
        )]);
        let package = TaxonomyPackage::read(archive(&[(
            "2025/std.example.com/2025/std.xsd",
            r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:std">
              <xs:element name="B" id="std_B"/></xs:schema>"#,
        )]))
        .unwrap();
        let sources: [&dyn DocumentSource; 2] = [&filing, &package];
        let taxonomy = crate::dts::TaxonomyLoader::new(&sources)
            .load(&["ex.xsd".to_owned()], "file:///f/r.htm")
            .unwrap();
        assert_eq!(
            taxonomy.documents,
            ["file:///f/ex.xsd", "https://std.example.com/2025/std.xsd"]
        );
        assert!(
            taxonomy
                .concept(&crate::QName::new("urn:std", "B"))
                .is_some()
        );
    }

    #[test]
    fn limits_bound_entries_and_documents() {
        let limits = Limits {
            max_package_entries: 1,
            ..Limits::default()
        };
        let two = archive(&[("p/x.example.com/a", ""), ("p/x.example.com/b", "")]);
        assert!(matches!(
            TaxonomyPackage::read_with_limits(two, limits),
            Err(Error::LimitExceeded {
                limit: Limit::PackageEntries,
                ..
            })
        ));
        let limits = Limits {
            max_document_bytes: 4,
            ..Limits::default()
        };
        let package =
            TaxonomyPackage::read_with_limits(archive(&[("p/x.example.com/big", "12345")]), limits)
                .unwrap();
        let error = package.document("https://x.example.com/big").unwrap_err();
        assert!(error.to_string().contains("document size"), "{error}");
    }

    #[test]
    fn overlapping_entries_are_rejected_before_any_is_decompressed() {
        let files = [
            ("t/META-INF/taxonomyPackage.xml", METADATA_XML),
            ("t/a.xsd", "<schema/>"),
        ];
        let bytes = surgery::overlapping(&archive(&files), "t/a.xsd", &["t/b.xsd"]);
        assert_eq!(
            code(TaxonomyPackage::read(bytes)),
            Some("tpe:invalidArchiveFormat")
        );
    }

    #[test]
    fn data_past_a_declared_compressed_size_is_never_read() {
        let content = "<schema>".repeat(1024) + "</schema>";
        let files = [
            ("t/META-INF/taxonomyPackage.xml", METADATA_XML),
            (
                "t/META-INF/catalog.xml",
                &catalog_xml(
                    r#"<rewriteURI uriStartString="http://example.com/" rewritePrefix="../e/"/>"#,
                ),
            ),
            ("t/e/a.xsd", &content),
            ("t/e/b.xsd", "<schema/>"),
        ];
        let plain = archive(&files);
        let half = surgery::compressed_size(&plain, "t/e/a.xsd") / 2;
        let package =
            TaxonomyPackage::read(surgery::declared_compressed_size(&plain, "t/e/a.xsd", half))
                .unwrap();
        assert!(package.document("http://example.com/a.xsd").is_err());
        assert_eq!(
            package
                .document("http://example.com/b.xsd")
                .unwrap()
                .as_deref(),
            Some(&b"<schema/>"[..])
        );
    }

    #[test]
    fn the_longest_rewritten_prefix_wins() {
        let rewrites = Rewrites::new(HashMap::from([
            ("http://a.com/".to_owned(), "t/a/".to_owned()),
            ("http://a.com/x/".to_owned(), "t/x/".to_owned()),
            ("http://a.com/x/é".to_owned(), "t/e/".to_owned()),
        ]));
        assert_eq!(
            rewrites.longest_prefix("http://a.com/x/b.xsd"),
            Some(("http://a.com/x/", "t/x/"))
        );
        assert_eq!(
            rewrites.longest_prefix("http://a.com/b.xsd"),
            Some(("http://a.com/", "t/a/"))
        );
        // A prefix length can fall inside a character of another URL.
        assert_eq!(
            rewrites.longest_prefix("http://a.com/x/ü"),
            Some(("http://a.com/x/", "t/x/"))
        );
        assert_eq!(rewrites.longest_prefix("http://b.com/b.xsd"), None);
    }
}
