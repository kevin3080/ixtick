//! Finds the line and column of every offset of arbitrary bytes, and one past them:
//! both start at one, and they never go back as the offset grows.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let offsets: Vec<u64> = (0..=data.len()).rev().map(|offset| offset as u64).collect();
    let places = ixtick_core::line_columns(data, &offsets);
    assert_eq!(places.len(), offsets.len());
    let mut previous = (1, 1);
    for place in places.iter().rev() {
        assert!(place.line >= 1 && place.column >= 1);
        let current = (place.line, place.column);
        assert!(current >= previous, "{previous:?} then {current:?}");
        previous = current;
    }
});
