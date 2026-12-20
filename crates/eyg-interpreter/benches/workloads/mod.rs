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
fn countdown(n: i64) -> Expr {
    let decrement = binary("int_subtract", var("n"), Expr::Integer(1));
    let cases = app(
        app(Expr::Case("Eq".into()), lam("_", Expr::Integer(0))),
        lam("_", app(var("f"), decrement)),
    );
    let body = app(cases, binary("int_compare", var("n"), Expr::Integer(0)));
    app(
        app(Expr::Builtin("fix".into()), lam("f", lam("n", body))),
        Expr::Integer(n),
    )
}

fn sum(builtin: &str, input: Expr) -> Expr {
    app(
        app(app(Expr::Builtin(builtin.into()), input), Expr::Integer(0)),
        lam(
            "item",
            lam("acc", binary("int_add", var("item"), var("acc"))),
        ),
    )
}

mod large;
mod nbody;

fn suite() -> String {
    std::env::var("EYG_SUITE").unwrap_or_else(|_| "small".into())
}

type Bench<'a> = dyn FnMut(&str, &dyn Fn()) + 'a;

fn evaluate(bench: &mut Bench, name: &str, expr: Expr, expected: serde_json::Value) {
    let program = Program::lower(&expr);
    let run = || Machine::new(black_box(&program)).run().unwrap();
    assert_eq!(
        run().to_spec_json_string(&program.interner),
        expected.to_string(),
        "{name}"
    );
    bench(name, &|| {
        black_box(run());
    });
}

// Build inputs and check results outside both measurements.
pub fn for_each(mut bench: impl FnMut(&str, &dyn Fn())) {
    use serde_json::json;
    let (n, size, depths) = match suite().as_str() {
        "small" => (1_000, 1_000, &[1_000, 10_000][..]),
        "large" => (10_000, 100_000, &[100_000][..]),
        "invoice" => return large::invoice(&mut bench),
        "nbody" => return nbody::run(&mut bench),
        other => panic!("unknown EYG_SUITE {other}"),
    };
    for &depth in depths {
        evaluate(
            &mut bench,
            &format!("fix_{depth}"),
            countdown(depth),
            json!({"integer":0}),
        );
    }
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
        n,
        initial,
        app(app(Expr::Overwrite("count".into()), increment), var("acc")),
    );
    let strings = fold(
        n,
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
                n,
                Expr::Integer(0),
                app(Expr::Perform("Tick".into()), var("acc")),
            ),
        ),
    );

    evaluate(
        &mut bench,
        &format!("records_{n}"),
        records,
        json!({"record":{"count":{"integer":n}}}),
    );
    evaluate(
        &mut bench,
        &format!("strings_{n}"),
        strings,
        json!({"string":"x".repeat(n)}),
    );
    evaluate(
        &mut bench,
        &format!("effects_{n}"),
        effects,
        json!({"integer":n}),
    );
    evaluate(
        &mut bench,
        &format!("binary_sum_{size}"),
        sum("binary_fold", Expr::Binary(vec![1; size])),
        json!({"integer":size}),
    );
    let input = sum("list_fold", list(size));
    let program = Program::lower(&input);
    let run = || Machine::new(black_box(&program)).run().unwrap();
    assert!(matches!(run(), eyg_interpreter::Value::Integer(v) if v == size as i64));
    bench(&format!("list_sum_{size}"), &|| {
        black_box(run());
    });
    bench(&format!("lower_list_sum_{size}"), &|| {
        black_box(Program::lower(black_box(&input)));
    });

    if size == 100_000 {
        large::applications(&mut bench);
    }
}
