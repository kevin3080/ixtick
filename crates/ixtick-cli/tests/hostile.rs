//! Runs `ixtick` on the attacks of the hostile corpus (`fuzz/hostile/`) that only the
//! CLI can meet: its output formats and the files of a filing's folder. Each run has a
//! time limit.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly on purpose"
)]

use std::{
    fs,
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

/// Runs `command`, killing it and failing when it runs longer than [`LIMIT`].
fn run(mut command: Command) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > LIMIT {
            child.kill().unwrap();
            panic!("{command:?} took longer than {LIMIT:?}");
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

/// Runs `ixtick` with `args` within [`LIMIT`].
fn ixtick(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ixtick"));
    command.args(args);
    run(command)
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
fn table_output_shows_no_bidi_or_invisible_characters() {
    let path = corpus("output/bidi-and-invisible.htm");
    let output = ixtick(&["extract", path.to_str().unwrap(), "--format", "table"]);
    let table = stdout(&output);
    let hidden = |character: &char| {
        matches!(
            character,
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
        )
    };
    let found: Vec<char> = table.chars().filter(hidden).collect();
    assert!(found.is_empty(), "{found:?}");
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

/// Runs `ixtick` with `args` under a 2 GB address space limit, so that an attack that
/// exhausts memory fails alone instead of taking the machine down.
#[cfg(unix)]
fn contained(args: &[&str]) -> Output {
    let mut shell = vec![
        "-c",
        r#"ulimit -v 2000000; exec "$0" "$@""#,
        env!("CARGO_BIN_EXE_ixtick"),
    ];
    shell.extend_from_slice(args);
    let mut command = Command::new("sh");
    command.args(&shell);
    run(command)
}

#[cfg(unix)]
#[test]
fn deep_entry_names_of_a_report_package_do_not_exhaust_memory() {
    use std::io::Write as _;

    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, content: &[u8]| {
        writer.start_file(name, options).unwrap();
        writer.write_all(content).unwrap();
    };
    add(
        "acme/META-INF/reportPackage.json",
        br#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}}"#,
    );
    add(
        "acme/reports/acme.xhtml",
        &fs::read(corpus("output/line-breaks.htm")).unwrap(),
    );
    for index in 0..4 {
        add(&format!("acme/d{index}/{}x", "a/".repeat(32_000)), b"");
    }
    let archive = writer.finish().unwrap().into_inner();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile-deep-names.xbri");
    fs::write(&path, archive).unwrap();
    let output = contained(&["extract", path.to_str().unwrap()]);
    assert!(
        output.status.code().is_some(),
        "killed by a signal: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
#[test]
fn a_fifo_in_the_folder_does_not_block_validation() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile-fifo");
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    let report = folder.join("r.htm");
    fs::copy(corpus("semantic/undeclared-concepts/r.htm"), &report).unwrap();
    let fifo = folder.join("ex.xsd");
    let made = Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(made.success());
    let output = ixtick(&["validate", report.to_str().unwrap(), "--format", "json"]);
    assert!(output.status.code().is_some());
    let findings = stdout(&output);
    assert!(findings.contains("not a regular file"), "{findings}");
}

/// A folder holding `r.htm` from the corpus, with a sparse `ex.xsd` of `size` bytes.
#[cfg(unix)]
fn sparse_schema(name: &str, size: u64) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    let report = folder.join("r.htm");
    fs::copy(corpus("semantic/undeclared-concepts/r.htm"), &report).unwrap();
    fs::File::create(folder.join("ex.xsd"))
        .unwrap()
        .set_len(size)
        .unwrap();
    report
}

#[cfg(unix)]
#[test]
fn a_file_larger_than_the_limit_is_not_read_whole() {
    let report = sparse_schema("hostile-sparse", 4 << 30);
    let output = contained(&["validate", report.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("document size limit exceeded"), "{error}");
}

#[cfg(unix)]
#[test]
fn an_archive_larger_than_the_limit_is_not_read() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile-sparse-archive");
    fs::create_dir_all(&folder).unwrap();
    let package = folder.join("large.xbri");
    fs::File::create(&package)
        .unwrap()
        .set_len(3 << 30)
        .unwrap();
    let report = corpus("semantic/undeclared-concepts/r.htm");
    for args in [
        vec!["validate", package.to_str().unwrap()],
        vec![
            "validate",
            report.to_str().unwrap(),
            "--taxonomy-package",
            package.to_str().unwrap(),
        ],
    ] {
        let output = contained(&args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains("taxonomy size limit exceeded"),
            "{args:?}: {error}"
        );
    }
}

/// Whether `character` could move the cursor, reorder a line or print as nothing.
fn unsafe_on_a_terminal(character: char) -> bool {
    (character.is_control() && character != '\n')
        || matches!(
            character,
            '\u{00AD}'
                | '\u{115F}'..='\u{1160}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{E0000}'..='\u{E007F}'
        )
}

#[test]
fn validation_text_prints_no_terminal_controls() {
    use std::io::Write as _;

    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile-validation-text");
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    fs::copy(
        corpus("semantic/undeclared-concepts/ex.xsd"),
        folder.join("ex.xsd"),
    )
    .unwrap();
    let report = fs::read_to_string(corpus("semantic/undeclared-concepts/r.htm")).unwrap();
    let mut inputs = Vec::new();
    for (name, concept) in [
        ("escape.htm", "ex:Undeclared\u{1b}[2K\u{202E}"),
        ("format.htm", "ex:Undeclared\u{202E}\u{E0041}\u{200B}"),
    ] {
        let path = folder.join(name);
        fs::write(&path, report.replace("ex:Undeclared", concept)).unwrap();
        inputs.push(path);
    }
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file(
            "acme/META-INF/reportPackage.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    writer
        .write_all(br#"{"documentInfo": {"documentType": "x\u001b[2K\u202e"}}"#)
        .unwrap();
    let package = folder.join("acme.xbri");
    fs::write(&package, writer.finish().unwrap().into_inner()).unwrap();
    inputs.push(package);
    let mut runs: Vec<Vec<PathBuf>> = inputs.into_iter().map(|input| vec![input]).collect();
    // A document set names the document of each finding, taken from its file name.
    let head = report.split_once("<body>").unwrap().0;
    let set = folder.join("set\u{1b}[2K\u{202E}");
    fs::create_dir_all(&set).unwrap();
    fs::copy(folder.join("ex.xsd"), set.join("ex.xsd")).unwrap();
    let first = set.join("1\u{1b}]0;title\u{7}.htm");
    let second = set.join("2\u{202E}\u{200B}.htm");
    fs::write(&first, format!("{head}<body></body></html>")).unwrap();
    fs::write(&second, &report).unwrap();
    runs.push(vec![first, second]);
    for run in runs {
        let mut args = vec!["validate"];
        args.extend(run.iter().map(|path| path.to_str().unwrap()));
        let input = run.last().unwrap();
        let output = ixtick(&args);
        let text = format!(
            "{}{}",
            stdout(&output),
            String::from_utf8_lossy(&output.stderr)
        );
        let found: Vec<char> = text.chars().filter(|c| unsafe_on_a_terminal(*c)).collect();
        assert!(
            found.is_empty(),
            "{}: {found:?} in {text:?}",
            input.display()
        );
    }
}

#[cfg(unix)]
#[test]
fn a_utf_16_document_too_large_once_decoded_stops_at_the_limit() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile-utf-16");
    fs::create_dir_all(&folder).unwrap();
    let document = folder.join("wide.htm");
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend("<html><!--".encode_utf16().flat_map(u16::to_le_bytes));
    let wide = 0x8868_u16.to_le_bytes().repeat(45 << 20);
    bytes.extend_from_slice(&wide);
    bytes.extend("--></html>".encode_utf16().flat_map(u16::to_le_bytes));
    assert!(bytes.len() < 128 << 20);
    fs::write(&document, bytes).unwrap();
    for command in ["extract", "validate"] {
        let output = contained(&[command, document.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains("document size limit exceeded"),
            "{command}: {error}"
        );
    }
    fs::remove_file(document).unwrap();
}

#[cfg(unix)]
#[test]
fn too_many_documents_are_refused_before_any_is_read() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile-many-documents");
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    // Reading the FIFO would block until the time limit.
    let fifo = folder.join("part.htm");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let fifo = fifo.to_str().unwrap();
    let mut args = vec!["extract"];
    args.extend(std::iter::repeat_n(fifo, 257));
    let output = ixtick(&args);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("documents in the document set limit exceeded"),
        "{error}"
    );
}
