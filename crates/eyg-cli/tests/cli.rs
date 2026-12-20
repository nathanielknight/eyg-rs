#![forbid(unsafe_code)]
use serde_json::json;
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn cli(mode: &str, input: serde_json::Value) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_eyg-rs"))
        .args([mode, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}
fn perform(label: &str, value: serde_json::Value) -> serde_json::Value {
    json!({"0":"a", "f":{"0":"p", "l":label}, "a":value})
}
#[test]
fn eval_is_pure_and_run_enables_effects() {
    let input = perform("StandardOut", json!({"0":"s","v":"hello"}));
    let pure = cli("eval", input.clone());
    assert!(!pure.status.success());
    assert!(pure.stdout.is_empty());
    let run = cli("run", input);
    assert!(run.status.success());
    assert_eq!(run.stdout, b"hello");
    assert!(run.stderr.is_empty());
}
#[test]
fn stderr_exit_unknown_and_invalid_effects() {
    let output = cli(
        "run",
        perform("StandardError", json!({"0":"s","v":"warning"})),
    );
    assert!(output.status.success());
    assert_eq!(output.stderr, b"warning");
    assert!(output.stdout.is_empty());
    assert_eq!(
        cli("run", perform("Exit", json!({"0":"i","v":7})))
            .status
            .code(),
        Some(7)
    );
    assert!(
        !cli("run", perform("StandardOut", json!({"0":"i","v":1})))
            .status
            .success()
    );
    assert!(
        !cli("run", perform("Unknown", json!({"0":"u"})))
            .status
            .success()
    );
}

#[test]
fn file_input_leaves_stdin_available_and_normalizes_invalid_utf8() {
    let path = std::env::temp_dir().join(format!("eyg-cli-stdin-{}.json", std::process::id()));
    let program = perform("Reveal", perform("StandardIn", json!({"0":"u"})));
    std::fs::write(&path, program.to_string()).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_eyg-rs"))
        .arg("run")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&[0xff]).unwrap();
    let result = child.wait_with_output().unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!result.status.success());
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains(r#"{"binary":{"/":{"bytes":"77+9"}}}"#)
    );
}
