use super::*;
use eyg_interpreter::{Break, List, Record, Value};
use serde_json::json;
use std::rc::Rc;

pub(super) fn applications(bench: &mut Bench) {
    // Scope each choice to one iteration so the number of resumptions is linear.
    let handler = lam(
        "_",
        lam(
            "k",
            binary(
                "int_add",
                app(var("k"), Expr::Integer(1)),
                app(var("k"), Expr::Integer(2)),
            ),
        ),
    );
    let choice = app(Expr::Perform("Choose".into()), Expr::Empty);
    let branch = lam("_", binary("int_multiply", choice, var("item")));
    let both = app(app(Expr::Handle("Choose".into()), handler), branch);
    let total = fold(
        10_000,
        Expr::Integer(0),
        binary("int_add", var("acc"), both),
    );
    evaluate(bench, "multi_shot_10000", total, json!({"integer":30000}));

    // A balanced expression tree exercises the whole JSON-to-result path
    // without making decoder stack depth proportional to input size.
    fn build(json: &mut String, count: usize) {
        if count == 1 {
            json.push_str(r#"{"0":"i","v":1}"#);
        } else {
            json.push_str(r#"{"0":"a","f":{"0":"a","f":{"0":"b","l":"int_add"},"a":"#);
            build(json, count / 2);
            json.push_str(r#"},"a":"#);
            build(json, count - count / 2);
            json.push('}');
        }
    }
    let mut input = String::new();
    build(&mut input, 100_000);
    let run = || {
        let expr = eyg_ir::decode_json(black_box(&input)).unwrap();
        let program = Program::lower(&expr);
        Machine::new(&program).run().unwrap()
    };
    assert!(matches!(run(), Value::Integer(100_000)));
    bench("json_to_sum_100000", &|| {
        black_box(run());
    });
}

pub(super) fn invoice(bench: &mut Bench) {
    let count: usize =
        std::env::var("EYG_ROWS").map_or(500_000, |s| s.parse().expect("invalid EYG_ROWS"));
    assert!(count > 0);
    // Lower bound excludes Rc headers, spare capacity and allocator bookkeeping.
    let per_row = size_of::<eyg_interpreter::value::ConsNode>()
        + size_of::<Record>()
        + 2 * size_of::<(eyg_interpreter::Symbol, Value)>();
    eprintln!(
        "invoice input: at least {} bytes across {count} rows",
        count * per_row
    );
    let field = |name: &str| app(Expr::Select(name.into()), var("row"));
    let amount = binary("int_multiply", field("price"), field("quantity"));
    let rows = app(Expr::Perform("Rows".into()), Expr::Empty);
    let expr = app(
        binary("list_fold", rows, Expr::Integer(0)),
        lam("row", lam("acc", binary("int_add", var("acc"), amount))),
    );
    let program = Program::lower(&expr);
    let [price, quantity] = ["price", "quantity"].map(|key| program.interner.lookup(key).unwrap());
    let mut expected = 0;
    let mut rows = Vec::with_capacity(count);
    for i in 0..count as i64 {
        let (p, q) = (100 + i % 997, 1 + i % 17);
        expected += p * q;
        let row = Record::empty()
            .extend(price, Value::Integer(p))
            .extend(quantity, Value::Integer(q));
        rows.push(Value::Record(Rc::new(row)));
    }
    // Deterministic shuffle decouples traversal order from allocation order.
    let mut seed = 17_u64;
    for i in (1..count).rev() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        rows.swap(i, (seed >> 16) as usize % (i + 1));
    }
    let rows = Value::List(List::from_vec(rows));
    let run = || {
        let mut machine = Machine::new(&program);
        assert!(matches!(machine.run(), Err(Break::Effect {label,..}) if label == "Rows"));
        machine.resume(black_box(rows.clone())).unwrap()
    };
    assert!(matches!(run(), Value::Integer(n) if n == expected));
    bench(&format!("invoice_{count}"), &|| {
        black_box(run());
    });
}
