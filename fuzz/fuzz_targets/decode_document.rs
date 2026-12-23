//! Decodes arbitrary bytes as the text of an XML document: whatever is decoded from
//! UTF-16 must be valid UTF-8.
#![no_main]

use std::borrow::Cow;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(Cow::Owned(text)) = ixtick_core::decode_document(data) {
        assert!(String::from_utf8(text).is_ok());
    }
});
