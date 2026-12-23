//! Reads files with a bound on their size, so that a huge file, or one that never
//! ends, is never read whole into memory.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

use ixtick_core::{Error, Limit};

/// Reads `path` up to one byte more than `max`, so that the size limit of what reads
/// the bytes rejects a larger file without it being read whole.
pub(crate) fn at_most(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    take(File::open(path)?, max)
}

/// Reads `path` as [`at_most`] does, but only when it is a regular file, before and
/// after opening it: no pipe, device or folder, which could block or never end.
pub(crate) fn regular_at_most(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let not_regular = || io::Error::other(format!("{} is not a regular file", path.display()));
    if !fs::metadata(path)?.is_file() {
        return Err(not_regular());
    }
    let file = File::open(path)?;
    // The file may have been replaced since the first check.
    if !file.metadata()?.is_file() {
        return Err(not_regular());
    }
    take(file, max)
}

/// Reads an archive named on the command line, rejecting one larger than `max`
/// before reading it, and a stream that turns out larger while reading.
pub(crate) fn archive(path: &Path, max: usize) -> Result<Vec<u8>, ArchiveError> {
    let too_large = |actual: u64| {
        ArchiveError::Limit(Error::LimitExceeded {
            limit: Limit::TaxonomyBytes,
            actual: usize::try_from(actual).unwrap_or(usize::MAX),
            max,
        })
    };
    let size = fs::metadata(path).map_err(ArchiveError::Io)?.len();
    if usize::try_from(size).map_or(true, |size| size > max) {
        return Err(too_large(size));
    }
    let bytes = at_most(path, max).map_err(ArchiveError::Io)?;
    if bytes.len() > max {
        return Err(too_large(u64::try_from(bytes.len()).unwrap_or(u64::MAX)));
    }
    Ok(bytes)
}

/// Why an archive named on the command line was not read.
#[derive(Debug)]
pub(crate) enum ArchiveError {
    Io(io::Error),
    Limit(Error),
}

fn take(file: File, max: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let bound = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    file.take(bound).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

    use super::*;

    #[test]
    fn reads_stop_one_byte_past_the_limit() {
        let base = std::env::temp_dir().join(format!("ixtick-read-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let file = base.join("f");
        fs::write(&file, "0123456789").unwrap();
        assert_eq!(at_most(&file, 4).unwrap(), b"01234");
        assert_eq!(regular_at_most(&file, 20).unwrap(), b"0123456789");
        assert!(regular_at_most(&base, 20).is_err());
        assert!(matches!(archive(&file, 4), Err(ArchiveError::Limit(_))));
        assert_eq!(archive(&file, 10).unwrap(), b"0123456789");
        fs::remove_dir_all(base).unwrap();
    }
}
