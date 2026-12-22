//! Checks the source against the rules a compiler or Clippy cannot enforce alone: the
//! layer dependencies of ADR 0004 and the lints no code may allow (ADR 0005).
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly on purpose"
)]

use std::{
    fs,
    path::{Path, PathBuf},
};

/// Each top-level module of `ixtick-core`, with its layer and the layer's rank. A
/// module may use its own layer and layers of lower rank, never one of equal or
/// higher rank: `query` and `transform` are independent of each other.
const MODULES: [(&str, &str, u8); 12] = [
    ("error", "model", 1),
    ("limits", "model", 1),
    ("model", "model", 1),
    ("query", "query", 2),
    ("transform", "transform", 2),
    ("validate", "validate", 2),
    ("xml", "reader", 3),
    ("resources", "reader", 3),
    ("inline", "reader", 3),
    ("dts", "reader", 3),
    ("regulator", "regulator", 4),
    ("profile", "facade", 5),
];

/// Lints that guard memory safety, exact values or finished code, and the group that
/// holds them: an `#[allow]` or `#[expect]` naming one is a failure.
const NEVER_ALLOWED: [&str; 6] = [
    "unsafe_code",
    "clippy::float_arithmetic",
    "clippy::todo",
    "clippy::unimplemented",
    "clippy::dbg_macro",
    "clippy::restriction",
];

fn rust_files(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

/// The source without comments, so a rustdoc link is not taken for a dependency.
fn code(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The top-level modules a source names through `crate::`, including every name of
/// a grouped import such as `use crate::{error::Error, model::QName}`.
fn crate_modules(code: &str) -> Vec<String> {
    code.match_indices("crate::")
        .flat_map(|(index, path)| {
            let rest = code.get(index + path.len()..).unwrap_or_default();
            match rest.strip_prefix('{') {
                Some(group) => top_level_names(group),
                None => vec![leading_name(rest)],
            }
        })
        .filter(|name| !name.is_empty())
        .collect()
}

fn leading_name(path: &str) -> String {
    path.chars()
        .take_while(|character| character.is_ascii_lowercase() || *character == '_')
        .collect()
}

/// The first name of each item of a `{ ... }` group, up to its closing brace.
fn top_level_names(group: &str) -> Vec<String> {
    let mut names = vec![leading_name(group.trim_start())];
    let mut depth = 0;
    for (index, character) in group.char_indices() {
        match character {
            '{' => depth += 1,
            '}' if depth == 0 => break,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                names.push(leading_name(
                    group.get(index + 1..).unwrap_or_default().trim_start(),
                ));
            }
            _ => {}
        }
    }
    names
}

fn layer(module: &str) -> Option<(&'static str, u8)> {
    MODULES
        .iter()
        .find(|(name, _, _)| *name == module)
        .map(|(_, layer, rank)| (*layer, *rank))
}

fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// The top-level module a source file belongs to, or `None` for the facade.
fn owner(path: &Path) -> Option<String> {
    let relative = path.strip_prefix(source_root()).unwrap();
    let first = relative.components().next()?.as_os_str().to_str()?;
    let module = first.strip_suffix(".rs").unwrap_or(first);
    (module != "lib").then(|| module.to_owned())
}

#[test]
fn every_module_belongs_to_a_layer() {
    for path in rust_files(&source_root()) {
        if let Some(module) = owner(&path) {
            assert!(layer(&module).is_some(), "{module} has no layer in MODULES");
        }
    }
}

#[test]
fn layers_depend_only_on_lower_layers() {
    let mut violations = Vec::new();
    for path in rust_files(&source_root()) {
        let Some((own, rank)) = owner(&path).and_then(|module| layer(&module)) else {
            continue;
        };
        for used in crate_modules(&code(&path)) {
            let allowed =
                layer(&used).is_some_and(|(other, other_rank)| other == own || other_rank < rank);
            if !allowed {
                violations.push(format!("{} uses crate::{used}", path.display()));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "layer violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn regulators_do_not_depend_on_each_other() {
    let regulators = source_root().join("regulator");
    let mut violations = Vec::new();
    for directory in fs::read_dir(&regulators).unwrap() {
        let directory = directory.unwrap().path();
        let Some(own) = directory.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !directory.is_dir() {
            continue;
        }
        for path in rust_files(&directory) {
            let code = code(&path);
            let others = code
                .match_indices("crate::regulator::")
                .map(|(index, prefix)| {
                    leading_name(code.get(index + prefix.len()..).unwrap_or_default())
                })
                .filter(|other| is_regulator(&regulators, other) && other != own);
            violations.extend(others.map(|other| format!("{} uses {other}", path.display())));
        }
    }
    assert!(
        violations.is_empty(),
        "regulator dependencies:\n{}",
        violations.join("\n")
    );
}

/// Outside `regulator/`, the library chooses regulators at run time through the
/// registry, so no code names one or its Cargo feature (ADR 0010).
#[test]
fn regulators_are_named_only_in_their_module() {
    let regulators = source_root().join("regulator");
    let names: Vec<String> = fs::read_dir(&regulators)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
        .collect();
    let mut violations = Vec::new();
    for path in rust_files(&source_root()) {
        if path.starts_with(&regulators) {
            continue;
        }
        let code = code(&path);
        for name in &names {
            let module = format!("regulator::{name}");
            let feature = format!("feature = \"{name}\"");
            if code.contains(&module) || code.contains(&feature) {
                violations.push(format!("{} names {name}", path.display()));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "regulators named outside their module:\n{}",
        violations.join("\n")
    );
}

fn is_regulator(regulators: &Path, name: &str) -> bool {
    regulators.join(name).is_dir()
}

#[test]
fn never_allowed_lints_have_no_exceptions() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut violations = Vec::new();
    for path in rust_files(crates) {
        let code = code(&path);
        let exceptions = code
            .match_indices("allow(")
            .chain(code.match_indices("expect("))
            .filter_map(|(index, _)| code.get(index..)?.split(')').next())
            .filter(|attribute| NEVER_ALLOWED.iter().any(|lint| attribute.contains(lint)));
        violations.extend(exceptions.map(|attribute| format!("{}: {attribute})", path.display())));
    }
    assert!(
        violations.is_empty(),
        "exceptions to never-allowed lints:\n{}",
        violations.join("\n")
    );
}
