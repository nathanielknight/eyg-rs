#![forbid(unsafe_code)]

//! Run with cargo run -p eyg-interpreter --example check_specs -- tmp/eyg-lang/spec
use std::{
    env, fs,
    path::{Path, PathBuf},
};

use eyg_interpreter::{Break, EvalError, Machine, Program, Value};
use serde_json::{Value as Json, json};

fn suite(path: &Path) -> Vec<Json> {
    let data = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let cases: Vec<Json> = serde_json::from_slice(&data).unwrap();
    assert!(!cases.is_empty(), "empty suite {}", path.display());
    cases
}

fn reply(value: &Json) -> Value {
    if let Some(n) = value["integer"].as_i64() {
        Value::Integer(n)
    } else if let Some(s) = value["string"].as_str() {
        Value::String(s.into())
    } else if value == &json!({"record": {}}) {
        Value::empty_record()
    } else {
        panic!("unsupported effect reply {value}")
    }
}

fn evaluate(case: &Json) {
    let name = &case["name"];
    let expr = eyg_ir::decode_json_value(&case["source"]).unwrap_or_else(|e| panic!("{name}: {e}"));
    let program = Program::lower(&expr);
    let mut machine = Machine::new(&program);
    let mut result = machine.run();
    if let Some(effects) = case.get("effects") {
        for effect in effects.as_array().unwrap() {
            let Err(Break::Effect { label, lift }) = result else {
                panic!("{name}: expected {effect}, got {result:?}");
            };
            assert_eq!(label, effect["label"], "{name}");
            assert_eq!(
                lift.to_spec_json(&program.interner),
                effect["lift"],
                "{name}"
            );
            result = machine.resume(reply(&effect["reply"]));
        }
    }
    let actual = match result {
        Ok(value) => json!({"value": value.to_spec_json(&program.interner)}),
        Err(Break::Error(EvalError::UndefinedVariable(v))) => {
            json!({"break":{"UndefinedVariable":v}})
        }
        Err(Break::Error(EvalError::UndefinedBuiltin(b))) => {
            json!({"break":{"UndefinedBuiltin":b}})
        }
        Err(Break::Error(EvalError::Vacant)) => json!({"break":{"NotImplemented":""}}),
        Err(other) => panic!("{name}: unexpected break {other:?}"),
    };
    let expected = if let Some(error) = case.get("break") {
        json!({"break":error})
    } else {
        json!({"value":case["value"]})
    };
    assert_eq!(actual, expected, "{name}");
}

fn main() {
    let root = PathBuf::from(
        env::args_os()
            .nth(1)
            .expect("expected path to eyg-lang/spec"),
    );
    let ir = suite(&root.join("ir_suite.json"));
    for case in &ir {
        eyg_ir::decode_json_value(&case["source"])
            .unwrap_or_else(|e| panic!("{}: {e}", case["name"]));
    }
    println!("Decoded {} IR cases (CID hashing deferred)", ir.len());
    let mut count = 0;
    for entry in fs::read_dir(root.join("evaluation")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let cases = suite(&path);
            for case in &cases {
                evaluate(case);
            }
            println!("{} passed in {}", cases.len(), path.display());
            count += cases.len();
        }
    }
    assert!(count > 0, "no evaluation cases");
}
