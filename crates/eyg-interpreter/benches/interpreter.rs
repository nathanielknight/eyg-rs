#![forbid(unsafe_code)]
use criterion::{Criterion, criterion_group, criterion_main};
use eyg_interpreter::{Machine, Program};
use eyg_ir::Expr;
use std::hint::black_box;

fn app(f: Expr, a: Expr) -> Expr {
    Expr::Apply {
        func: Box::new(f),
        arg: Box::new(a),
    }
}
fn lam(name: &str, body: Expr) -> Expr {
    Expr::Lambda {
        param: name.into(),
        body: Box::new(body),
    }
}
fn var(name: &str) -> Expr {
    Expr::Variable(name.into())
}
fn binary(name: &str, a: Expr, b: Expr) -> Expr {
    app(app(Expr::Builtin(name.into()), a), b)
}
fn list(n: usize) -> Expr {
    (0..n).fold(Expr::Tail, |tail, _| {
        app(app(Expr::Cons, Expr::Integer(1)), tail)
    })
}
fn fold(n: usize, initial: Expr, body: Expr) -> Expr {
    app(
        app(app(Expr::Builtin("list_fold".into()), list(n)), initial),
        lam("item", lam("acc", body)),
    )
}
fn workloads() -> Vec<(&'static str, Expr)> {
    let decrement = binary("int_subtract", var("n"), Expr::Integer(1));
    let cases = app(
        app(Expr::Case("Eq".into()), lam("_", Expr::Integer(0))),
        lam("_", app(var("f"), decrement)),
    );
    let body = app(cases, binary("int_compare", var("n"), Expr::Integer(0)));
    let recursion = app(
        app(Expr::Builtin("fix".into()), lam("f", lam("n", body))),
        Expr::Integer(10_000),
    );

    let initial = app(
        app(Expr::Extend("count".into()), Expr::Integer(0)),
        Expr::Empty,
    );
    let increment = binary(
        "int_add",
        app(Expr::Select("count".into()), var("acc")),
        Expr::Integer(1),
    );
    let records = fold(
        1_000,
        initial,
        app(app(Expr::Overwrite("count".into()), increment), var("acc")),
    );
    let strings = fold(
        1_000,
        Expr::String(String::new()),
        binary("string_append", var("acc"), Expr::String("x".into())),
    );
    let handler = lam(
        "v",
        lam(
            "k",
            app(var("k"), binary("int_add", var("v"), Expr::Integer(1))),
        ),
    );
    let effects = app(
        app(Expr::Handle("Tick".into()), handler),
        lam(
            "_",
            fold(
                1_000,
                Expr::Integer(0),
                app(Expr::Perform("Tick".into()), var("acc")),
            ),
        ),
    );
    vec![
        ("fix_10000", recursion),
        ("records_1000", records),
        ("strings_1000", strings),
        ("effects_1000", effects),
    ]
}
fn benchmarks(c: &mut Criterion) {
    for (name, expr) in workloads() {
        let program = Program::lower(&expr);
        // Fail early rather than measuring an error path.
        let value = Machine::new(&program)
            .run()
            .expect("benchmark program succeeds");
        let encoded = value.to_spec_json_string(&program.interner);
        match name {
            "fix_10000" => assert_eq!(encoded, r#"{"integer":0}"#),
            "records_1000" => assert_eq!(encoded, r#"{"record":{"count":{"integer":1000}}}"#),
            "effects_1000" => assert_eq!(encoded, r#"{"integer":1000}"#),
            "strings_1000" => {
                assert_eq!(encoded, format!(r#"{{"string":"{}"}}"#, "x".repeat(1000)))
            }
            _ => unreachable!(),
        }
        c.bench_function(name, |b| {
            b.iter(|| black_box(Machine::new(black_box(&program)).run().unwrap()))
        });
    }
}
criterion_group!(benches, benchmarks);
criterion_main!(benches);
