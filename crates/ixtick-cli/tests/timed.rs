//! Attacks on the CLI large enough that a loaded machine, or a build with coverage, may
//! take long on them. Their time is asserted only with `IXTICK_ASSERT_TIME` set, as the
//! timed CI job does in a release build with nothing else running; elsewhere they still
//! run and check their results.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly on purpose"
)]

use std::{fs, path::Path};

#[allow(dead_code, reason = "each test binary uses part of the shared helpers")]
mod support;

use support::contained;

/// Whether time is asserted: only in the timed CI job, or when asked for locally.
fn asserts_time() -> bool {
    std::env::var_os("IXTICK_ASSERT_TIME").is_some()
}

#[test]
fn a_utf_16_document_too_large_once_decoded_stops_at_the_limit() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile-utf-16");
    fs::create_dir_all(&folder).unwrap();
    let document = folder.join("wide.htm");
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend("<html><!--".encode_utf16().flat_map(u16::to_le_bytes));
    let wide = 0x8868_u16.to_le_bytes().repeat(45 << 20);
    bytes.extend_from_slice(&wide);
    bytes.extend("--></html>".encode_utf16().flat_map(u16::to_le_bytes));
    assert!(bytes.len() < 128 << 20);
    fs::write(&document, bytes).unwrap();
    for command in ["extract", "validate"] {
        let output = contained(&[command, document.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains("document size limit exceeded"),
            "{command}: {error}"
        );
    }
    fs::remove_file(document).unwrap();
}
