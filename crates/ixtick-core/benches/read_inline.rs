//! Measures how long `ixtick-core` takes to read each 10-K in the local EDGAR fixtures,
//! without writing any output. Fixtures are never committed; see `fixtures/README.md`
//! to download them. Filings that are missing or cannot be read are skipped.
//!
//! `IXTICK_BENCH_FIXTURES` names another folder with the same layout, such as the wider
//! sample `scripts/benchmark.py` measures.

use std::{
    env, fs,
    hint::black_box,
    path::{Path, PathBuf},
    time::Duration,
};

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use ixtick_core::Profile;
use serde_json::Value;

struct Filing {
    ticker: String,
    document: PathBuf,
}

fn edgar_fixtures() -> PathBuf {
    env::var_os("IXTICK_BENCH_FIXTURES").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/edgar"),
        PathBuf::from,
    )
}

fn filings() -> Vec<Filing> {
    let root = edgar_fixtures();
    let Ok(manifest) = fs::read(root.join("manifest.json")) else {
        eprintln!(
            "no EDGAR fixtures in {}; nothing to measure",
            root.display()
        );
        return Vec::new();
    };
    let Ok(Value::Array(entries)) = serde_json::from_slice(&manifest) else {
        eprintln!(
            "{} is not a list of filings",
            root.join("manifest.json").display()
        );
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let field = |name: &str| entry.get(name).and_then(Value::as_str);
            Some(Filing {
                ticker: field("ticker")?.to_owned(),
                document: root
                    .join(field("directory")?)
                    .join(field("primary_document")?),
            })
        })
        .collect()
}

fn read_inline(criterion: &mut Criterion) {
    let Ok(profile) = Profile::named("sec") else {
        eprintln!("skipping: this build does not include the sec regulator");
        return;
    };
    let reader = profile.reader();
    let mut group = criterion.benchmark_group("read_inline");
    // Each read of the largest filing takes a fraction of a second; the default of 100
    // samples would make one run last minutes without improving the estimate.
    group.sample_size(20);
    group.measurement_time(Duration::from_secs(10));
    for filing in filings() {
        let Ok(input) = fs::read(&filing.document) else {
            eprintln!(
                "skipping {}: cannot read {}",
                filing.ticker,
                filing.document.display()
            );
            continue;
        };
        if let Err(error) = reader.read(&input) {
            eprintln!("skipping {}: {error}", filing.ticker);
            continue;
        }
        group.throughput(Throughput::Bytes(input.len() as u64));
        group.bench_function(&filing.ticker, |bencher| {
            bencher.iter(|| reader.read(black_box(&input)));
        });
    }
    group.finish();
}

criterion_group!(benches, read_inline);
criterion_main!(benches);
