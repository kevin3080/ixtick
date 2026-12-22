//! Applies every transformation of every profile to arbitrary text.
#![no_main]

use std::sync::LazyLock;

use ixtick_core::{Profile, transform::TransformRegistry};
use libfuzzer_sys::fuzz_target;

static REGISTRIES: LazyLock<Vec<TransformRegistry>> = LazyLock::new(|| {
    Profile::ids()
        .into_iter()
        .filter_map(|id| Profile::named(id).ok())
        .map(|profile| profile.transforms())
        .collect()
});

fuzz_target!(|input: &str| {
    for registry in REGISTRIES.iter() {
        for name in registry.names() {
            let _ = registry.apply(name, input);
        }
    }
});
