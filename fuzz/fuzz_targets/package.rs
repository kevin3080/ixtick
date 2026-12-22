//! Reads arbitrary bytes as a taxonomy package, then loads a taxonomy from it: from
//! its entry points, or from `https://example.com/t.xsd` for an archive that mirrors
//! URLs.
#![no_main]

use ixtick_core::{
    Limits,
    dts::{TaxonomyLoader, TaxonomyPackage},
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let limits = Limits {
        max_document_bytes: 1 << 20,
        max_package_entries: 256,
        ..Limits::default()
    };
    let Ok(package) = TaxonomyPackage::read_with_limits(input.to_vec(), limits) else {
        return;
    };
    let mut documents: Vec<String> = package
        .metadata()
        .entry_points
        .iter()
        .flat_map(|entry_point| entry_point.documents.iter().cloned())
        .collect();
    documents.push("https://example.com/t.xsd".to_owned());
    let _ = TaxonomyLoader::new(&package)
        .with_limits(limits)
        .load(&documents, "https://example.com/r.htm");
});
