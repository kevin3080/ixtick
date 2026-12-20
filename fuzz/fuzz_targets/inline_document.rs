//! Reads arbitrary bytes as an Inline XBRL document.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = ixtick_core::read_inline(data);
});
