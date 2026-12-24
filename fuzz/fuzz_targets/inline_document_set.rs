//! Reads arbitrary bytes as an Inline XBRL document set: the documents are the parts
//! between record separators (U+001E), a character XML forbids, so no document needs
//! one. Each set is read for the default target document and for `t`.
#![no_main]

use ixtick_core::{DocumentSet, Reader};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let set = data
        .split(|byte| *byte == 0x1E)
        .enumerate()
        .fold(DocumentSet::new(), |set, (index, document)| {
            set.with_document(format!("file:///set/{index}.htm"), document)
        });
    let _ = Reader::default().read_document_set(&set);
    let _ = Reader::default().with_target("t").read_document_set(&set);
});
