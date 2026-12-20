//! Applies every registered transformation to arbitrary text.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &str| {
    let registry = ixtick_core::transforms();
    for name in registry.names() {
        let _ = registry.apply(name, input);
    }
});
