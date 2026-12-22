//! Runs `ixtick` on the attacks of the hostile corpus (`fuzz/hostile/`) that only the
//! CLI can meet: its output formats and the files of a filing's folder. Each run has a
//! time limit.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly on purpose"
)]

use std::{
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(10);

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fuzz/hostile")
        .join(name)
}

/// Runs `ixtick` with `args`, killing it and failing when it runs longer than
/// [`LIMIT`].
fn ixtick(args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ixtick"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > LIMIT {
            child.kill().unwrap();
            panic!("ixtick {args:?} took longer than {LIMIT:?}");
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

const OUTPUT_ATTACKS: [&str; 2] = ["output/ansi-escapes.htm", "output/line-breaks.htm"];

#[test]
fn table_output_has_no_control_characters() {
    for name in OUTPUT_ATTACKS {
        let path = corpus(name);
        let output = ixtick(&["extract", path.to_str().unwrap(), "--format", "table"]);
        assert!(output.status.success(), "{name}");
        let table = stdout(&output);
        let control = table
            .chars()
            .find(|character| character.is_control() && *character != '\n');
        assert_eq!(control, None, "{name}");
        assert!(!table.contains(['\u{2028}', '\u{2029}']), "{name}");
    }
}

#[test]
fn json_output_stays_valid() {
    for name in OUTPUT_ATTACKS {
        let path = corpus(name);
        let json = ixtick(&["extract", path.to_str().unwrap()]);
        assert!(
            serde_json::from_slice::<serde_json::Value>(&json.stdout).is_ok(),
            "{name}"
        );
        let ndjson = ixtick(&["extract", path.to_str().unwrap(), "--format", "ndjson"]);
        let text = stdout(&ndjson);
        for line in text.lines() {
            let fact: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(fact.is_object(), "{name}: {line}");
        }
    }
}

#[test]
fn references_out_of_the_folder_are_not_read() {
    for name in [
        "paths/schema-ref-local-file.htm",
        "paths/schema-ref-outside-folder.htm",
        "paths/schema-ref-metadata-service.htm",
        "paths/schema-ref-jar.htm",
        "paths/schema-ref-data.htm",
    ] {
        let path = corpus(name);
        let output = ixtick(&["validate", path.to_str().unwrap(), "--format", "json"]);
        let findings = stdout(&output);
        assert!(
            !findings.contains("TaxonomyDocumentUnreadable"),
            "{name}: {findings}"
        );
        assert!(!findings.contains("root:"), "{name}: {findings}");
    }
}
