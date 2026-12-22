//! Reads arbitrary bytes as a report package of each kind, then reads every document
//! of its reports and loads a taxonomy from the first.
#![no_main]

use ixtick_core::{DocumentSource, Limits, ReportPackage, dts::TaxonomyLoader};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let limits = Limits {
        max_document_bytes: 1 << 20,
        max_package_entries: 256,
        ..Limits::default()
    };
    for url in ["file:///p.xbri", "file:///p.xbr", "file:///p.zip"] {
        let Ok(package) = ReportPackage::read_with_limits(url, input.to_vec(), limits) else {
            continue;
        };
        let documents: Vec<&String> = package
            .reports()
            .iter()
            .flat_map(|report| &report.documents)
            .collect();
        for document in &documents {
            let _ = package.document(document);
        }
        if let Some(first) = documents.first() {
            let _ = TaxonomyLoader::new(&package)
                .with_limits(limits)
                .load(&[format!("{first}/../t.xsd")], first);
        }
    }
});
