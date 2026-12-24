//! The types the bindings share across threads are `Send + Sync`: a desktop app
//! validates on a worker thread, and Python may release the GIL while a report is
//! read. A field that is not, such as an `Rc` or a `RefCell`, fails this file at
//! compile time, before any test runs.

use ixtick_core::{
    DocumentSet, Error, Fact, FactFilter, Finding, Limits, Profile, Reader, Report, ReportPackage,
    Taxonomy, TaxonomyPackage, Validator,
};

const fn assert_send_sync<T: Send + Sync>() {}

const _: () = {
    assert_send_sync::<Report>();
    assert_send_sync::<Taxonomy>();
    assert_send_sync::<Validator>();
    assert_send_sync::<Profile>();
    assert_send_sync::<Limits>();
    assert_send_sync::<Error>();
    assert_send_sync::<Finding>();
    assert_send_sync::<Fact>();
    assert_send_sync::<ReportPackage>();
    assert_send_sync::<TaxonomyPackage>();
    assert_send_sync::<FactFilter>();
    assert_send_sync::<DocumentSet<'static>>();
    assert_send_sync::<Reader>();
};
