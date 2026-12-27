//! Helpers shared by the hostile tests and the timed tests.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(10);

pub fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fuzz/hostile")
        .join(name)
}

/// Runs `command`. If the test binary asserts time (`crate::asserts_time`), kills it and
/// fails when it runs longer than [`LIMIT`].
fn run(mut command: Command) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !crate::asserts_time() {
        return child.wait_with_output().unwrap();
    }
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
pub fn ixtick(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ixtick"));
    command.args(args);
    run(command)
}

/// Runs `ixtick` with `args` under a 2 GB address space limit, so that an attack that
/// exhausts memory fails alone instead of taking the machine down.
#[cfg(unix)]
pub fn contained(args: &[&str]) -> Output {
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
