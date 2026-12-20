use std::collections::HashMap;

use eyg_interpreter::{Break, EvalError, Machine, Program, Value, run_with_handlers};
use eyg_ir::Expr;
use serde_json::json;

fn eval_json(ir_json: &str) -> Result<serde_json::Value, Break> {
    let expr = eyg_ir::decode_json(ir_json).expect("valid IR JSON");
    let program = Program::lower(&expr);
    let mut machine = Machine::new(&program);
    let val = machine.run()?;
    Ok(val.to_spec_json(&program.interner))
}

fn eval_expr(expr: &Expr) -> Result<serde_json::Value, Break> {
    let program = Program::lower(expr);
    let mut machine = Machine::new(&program);
    let val = machine.run()?;
    Ok(val.to_spec_json(&program.interner))
}

fn app(f: Expr, a: Expr) -> Expr {
    Expr::Apply {
        func: Box::new(f),
        arg: Box::new(a),
    }
}

fn lam(p: &str, b: Expr) -> Expr {
    Expr::Lambda {
        param: p.into(),
        body: Box::new(b),
    }
}

fn let_(n: &str, v: Expr, t: Expr) -> Expr {
    Expr::Let {
        name: n.into(),
        value: Box::new(v),
        then: Box::new(t),
    }
}

fn var(n: &str) -> Expr {
    Expr::Variable(n.into())
}

#[test]
fn arithmetic_and_builtins() {
    // !int_add(10, !int_multiply(3, 4)) => 22
    let e = app(
        app(Expr::Builtin("int_add".into()), Expr::Integer(10)),
        app(
            app(Expr::Builtin("int_multiply".into()), Expr::Integer(3)),
            Expr::Integer(4),
        ),
    );
    assert_eq!(eval_expr(&e).unwrap(), json!({"integer": 22}));

    // !int_divide(-7, 2) => Ok(-3)
    let e = app(
        app(Expr::Builtin("int_divide".into()), Expr::Integer(-7)),
        Expr::Integer(2),
    );
    assert_eq!(
        eval_expr(&e).unwrap(),
        json!({"tagged": {"label": "Ok", "value": {"integer": -3}}})
    );

    // !int_divide(1, 0) => Error({})
    let e = app(
        app(Expr::Builtin("int_divide".into()), Expr::Integer(1)),
        Expr::Integer(0),
    );
    assert_eq!(
        eval_expr(&e).unwrap(),
        json!({"tagged": {"label": "Error", "value": {"record": {}}}})
    );
}

#[test]
fn string_graphemes_and_split() {
    // "👨‍👩‍👧‍👦" is 1 grapheme cluster
    let e = app(
        Expr::Builtin("string_length".into()),
        Expr::String("👨‍👩‍👧‍👦".into()),
    );
    assert_eq!(eval_expr(&e).unwrap(), json!({"integer": 1}));

    // !string_split("abc", "") => {head: "a", tail: ["b", "c"]}
    let e = app(
        app(
            Expr::Builtin("string_split".into()),
            Expr::String("abc".into()),
        ),
        Expr::String("".into()),
    );
    assert_eq!(
        eval_expr(&e).unwrap(),
        json!({"record": {"head": {"string": "a"}, "tail": {"list": [{"string": "b"}, {"string": "c"}]}}})
    );
}

#[test]
fn records_extend_select_overwrite() {
    // { a: 1, b: 2 } then overwrite a := 99 then select a
    let r = app(
        app(Expr::Extend("a".into()), Expr::Integer(1)),
        app(app(Expr::Extend("b".into()), Expr::Integer(2)), Expr::Empty),
    );
    let r2 = app(app(Expr::Overwrite("a".into()), Expr::Integer(99)), r);
    let sel = app(Expr::Select("a".into()), r2);
    assert_eq!(eval_expr(&sel).unwrap(), json!({"integer": 99}));

    // Missing field
    let missing = app(Expr::Select("nope".into()), Expr::Empty);
    assert!(matches!(
        eval_expr(&missing),
        Err(Break::Error(EvalError::MissingField(f))) if f == "nope"
    ));
}

#[test]
fn list_fold_and_binary_fold() {
    // [1, 2, 3]
    let list = app(
        app(Expr::Cons, Expr::Integer(1)),
        app(
            app(Expr::Cons, Expr::Integer(2)),
            app(app(Expr::Cons, Expr::Integer(3)), Expr::Tail),
        ),
    );
    let sum_fn = lam(
        "el",
        lam(
            "acc",
            app(app(Expr::Builtin("int_add".into()), var("el")), var("acc")),
        ),
    );
    let fold = app(
        app(
            app(Expr::Builtin("list_fold".into()), list),
            Expr::Integer(0),
        ),
        sum_fn,
    );
    assert_eq!(eval_expr(&fold).unwrap(), json!({"integer": 6}));
}

#[test]
fn deep_tail_recursion_with_fix() {
    // fix(\f -> \n -> match int_compare(n, 0) { Eq(_) -> 0 | _ -> f(n - 1) })(50_000)
    let matcher = app(
        app(Expr::Case("Eq".into()), lam("_", Expr::Integer(0))),
        lam(
            "_",
            app(
                var("f"),
                app(
                    app(Expr::Builtin("int_subtract".into()), var("n")),
                    Expr::Integer(1),
                ),
            ),
        ),
    );
    let body = app(
        matcher,
        app(
            app(Expr::Builtin("int_compare".into()), var("n")),
            Expr::Integer(0),
        ),
    );
    let countdown = app(Expr::Builtin("fix".into()), lam("f", lam("n", body)));
    let e = app(countdown, Expr::Integer(50_000));
    assert_eq!(eval_expr(&e).unwrap(), json!({"integer": 0}));
}

#[test]
fn deep_handler_and_multi_shot_continuation() {
    // Multi-shot: handler(v)(k) = int_add(k(v), k(int_multiply(v, 10)))
    // exec(_) = int_add(perform Choose(2), perform Choose(3))
    // First Choose(2) resumes with 2 and 20:
    //   With 2: second Choose(3) resumes with 3 and 30 => (2+3) + (2+30) = 5 + 32 = 37
    //   With 20: second Choose(3) resumes with 3 and 30 => (20+3) + (20+30) = 23 + 50 = 73
    // Total = 37 + 73 = 110!
    // This tests BOTH multi-shot continuations AND deep handlers (handler stays installed after resumption)!
    let handler = lam(
        "v",
        lam(
            "k",
            app(
                app(Expr::Builtin("int_add".into()), app(var("k"), var("v"))),
                app(
                    var("k"),
                    app(
                        app(Expr::Builtin("int_multiply".into()), var("v")),
                        Expr::Integer(10),
                    ),
                ),
            ),
        ),
    );
    let exec = lam(
        "_",
        app(
            app(
                Expr::Builtin("int_add".into()),
                app(Expr::Perform("Choose".into()), Expr::Integer(2)),
            ),
            app(Expr::Perform("Choose".into()), Expr::Integer(3)),
        ),
    );
    let e = app(app(Expr::Handle("Choose".into()), handler), exec);
    assert_eq!(eval_expr(&e).unwrap(), json!({"integer": 110}));
}

#[test]
fn unhandled_effect_break_resume_and_handlers_api() {
    // int_add(perform Ask(1), perform Ask(2))
    let e = app(
        app(
            Expr::Builtin("int_add".into()),
            app(Expr::Perform("Ask".into()), Expr::Integer(1)),
        ),
        app(Expr::Perform("Ask".into()), Expr::Integer(2)),
    );
    let program = Program::lower(&e);

    // 1. Direct break/resume
    let mut m = Machine::new(&program);
    let mut res = m.run();
    let mut replies = vec![Value::Integer(10), Value::Integer(20)].into_iter();
    let val = loop {
        match res {
            Ok(v) => break v,
            Err(Break::Effect { label, .. }) => {
                assert_eq!(label, "Ask");
                res = m.resume(replies.next().unwrap());
            }
            Err(other) => panic!("unexpected break: {other:?}"),
        }
    };
    assert_eq!(val.to_spec_json(&program.interner), json!({"integer": 30}));

    // 2. Convenience run_with_handlers
    let mut handlers = HashMap::new();
    handlers.insert("Ask".to_string(), |lift: Value| -> Result<Value, ()> {
        match lift {
            Value::Integer(n) => Ok(Value::Integer(n * 100)),
            _ => Err(()),
        }
    });
    let val = run_with_handlers(&program, &mut handlers).unwrap();
    assert_eq!(val.to_spec_json(&program.interner), json!({"integer": 300}));
}

#[test]
fn closure_and_partial_equality() {
    // let f = (x) -> x in equal(f, f) => True
    let e = let_(
        "f",
        lam("x", var("x")),
        app(app(Expr::Builtin("equal".into()), var("f")), var("f")),
    );
    assert_eq!(
        eval_expr(&e).unwrap(),
        json!({"tagged": {"label": "True", "value": {"record": {}}}})
    );

    // equal((x) -> x, (x) -> x) => False
    let e = app(
        app(Expr::Builtin("equal".into()), lam("x", var("x"))),
        lam("x", var("x")),
    );
    assert_eq!(
        eval_expr(&e).unwrap(),
        json!({"tagged": {"label": "False", "value": {"record": {}}}})
    );

    // equal(int_add(1), int_add(1)) => True
    let e = app(
        app(
            Expr::Builtin("equal".into()),
            app(Expr::Builtin("int_add".into()), Expr::Integer(1)),
        ),
        app(Expr::Builtin("int_add".into()), Expr::Integer(1)),
    );
    assert_eq!(
        eval_expr(&e).unwrap(),
        json!({"tagged": {"label": "True", "value": {"record": {}}}})
    );
}

#[test]
fn unresolved_reference_and_errors() {
    let r = eval_json(r##"{"0":"#","l":{"/":"bafyreig123"}}"##);
    assert!(matches!(r, Err(Break::UnresolvedReference(cid)) if cid == "bafyreig123"));

    let u = eval_json(r#"{"0":"v","l":"missing_var"}"#);
    assert!(matches!(
        u,
        Err(Break::Error(EvalError::UndefinedVariable(name))) if name == "missing_var"
    ));

    let b = eval_json(r#"{"0":"b","l":"no_such_builtin"}"#);
    assert!(matches!(
        b,
        Err(Break::Error(EvalError::UndefinedBuiltin(name))) if name == "no_such_builtin"
    ));

    let z = eval_json(r#"{"0":"z"}"#);
    assert!(matches!(z, Err(Break::Error(EvalError::Vacant))));
}

#[test]
fn fix_evaluates_immediately_in_fused_and_first_class_forms() {
    let f = lam("self", Expr::Integer(42));
    assert_eq!(
        eval_expr(&app(Expr::Builtin("fix".into()), f.clone())).unwrap(),
        json!({"integer":42})
    );
    let e = let_("fixer", Expr::Builtin("fix".into()), app(var("fixer"), f));
    assert_eq!(eval_expr(&e).unwrap(), json!({"integer":42}));
    let e = app(
        Expr::Builtin("fix".into()),
        lam("self", app(Expr::Perform("Now".into()), Expr::Empty)),
    );
    assert!(matches!(eval_expr(&e), Err(Break::Effect { label, .. }) if label == "Now"));
}

#[test]
fn safe_integer_boundaries() {
    for (name, a, b) in [
        ("int_add", 9007199254740991, 1),
        ("int_subtract", -9007199254740991, 1),
        ("int_multiply", 9007199254740991, 2),
    ] {
        let e = app(
            app(Expr::Builtin(name.into()), Expr::Integer(a)),
            Expr::Integer(b),
        );
        assert!(matches!(
            eval_expr(&e),
            Err(Break::Error(EvalError::IntegerOutOfRange))
        ));
    }
    for text in [
        "9007199254740992",
        "-9007199254740992",
        "99999999999999999999999999999999999999999999999999",
    ] {
        let e = app(Expr::Builtin("int_parse".into()), Expr::String(text.into()));
        assert!(matches!(
            eval_expr(&e),
            Err(Break::Error(EvalError::IntegerOutOfRange))
        ));
    }
    assert_eq!(
        eval_expr(&Expr::Integer(9007199254740991)).unwrap(),
        json!({"integer":9007199254740991i64})
    );
}

#[test]
fn decode_lower_evaluate_and_drop_100k_lambdas() {
    let depth = 100_000;
    let input = format!(
        "{}{}{}",
        r#"{"0":"f","l":"x","b":"#.repeat(depth),
        r#"{"0":"v","l":"x"}"#,
        "}".repeat(depth)
    );
    let expr = eyg_ir::decode_json(&input).unwrap();
    let program = Program::lower(&expr);
    assert!(matches!(
        Machine::new(&program).run(),
        Ok(Value::Closure(_))
    ));
}

#[test]
fn binary_fold_uses_byte_then_accumulator_order() {
    let f = lam(
        "byte",
        lam(
            "acc",
            app(
                app(Expr::Builtin("int_subtract".into()), var("byte")),
                var("acc"),
            ),
        ),
    );
    let e = app(
        app(
            app(
                Expr::Builtin("binary_fold".into()),
                Expr::Binary(vec![1, 2]),
            ),
            Expr::Integer(10),
        ),
        f,
    );
    assert_eq!(eval_expr(&e).unwrap(), json!({"integer":11}));
}

#[test]
fn binary_literals_round_trip_through_let() {
    let ir = r#"{"0":"l","l":"x","v":{"v":{"/":{"bytes":"+/8"}},"0":"x"},"t":{"0":"v","l":"x"}}"#;
    assert_eq!(
        eval_json(ir).unwrap(),
        json!({"binary":{"/":{"bytes":"+/8"}}})
    );
}

#[test]
fn binary_compare_orders_unsigned_bytes_and_prefixes() {
    for (left, right, label) in [
        (vec![], vec![], "Eq"),
        (vec![127, 255], vec![128], "Lt"),
        (vec![0, 1], vec![0], "Gt"),
    ] {
        let partial = app(Expr::Builtin("binary_compare".into()), Expr::Binary(left));
        let expr = let_("compare", partial, app(var("compare"), Expr::Binary(right)));
        assert_eq!(
            eval_expr(&expr).unwrap(),
            json!({"tagged":{"label":label,"value":{"record":{}}}})
        );
    }
}
