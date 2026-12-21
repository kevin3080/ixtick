//! Loads a taxonomy of two documents from arbitrary bytes: the schema the report
//! refers to, and after the first zero byte a linkbase the schema can refer to as
//! `ex_lab.xml`.
#![no_main]

use std::collections::HashMap;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let (schema, linkbase) = match input.iter().position(|&byte| byte == 0) {
        Some(split) => (&input[..split], &input[split + 1..]),
        None => (input, &[][..]),
    };
    let source = HashMap::from([
        ("file:///t/ex.xsd".to_owned(), schema.to_vec()),
        ("file:///t/ex_lab.xml".to_owned(), linkbase.to_vec()),
    ]);
    let _ = ixtick_core::dts::TaxonomyLoader::new(&source)
        .load(&["ex.xsd".to_owned()], "file:///t/r.htm");
});
