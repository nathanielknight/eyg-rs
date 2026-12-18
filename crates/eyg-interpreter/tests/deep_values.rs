#![forbid(unsafe_code)]

use eyg_interpreter::NodeId;
use eyg_interpreter::value::{
    CapturedCont, Closure, Cont, ContSegment, Env, Frame, Partial, drop_spec_json,
};
use eyg_interpreter::{Interner, List, Record, Value};
use std::rc::Rc;

fn nested(depth: usize, label: eyg_interpreter::Symbol, leaf: i64) -> Value {
    let mut value = Value::Integer(leaf);
    for i in 0..depth {
        value = match i % 3 {
            0 => Value::tagged(label, value),
            1 => Value::Record(Rc::new(Record::empty().extend(label, value))),
            _ => Value::List(List::cons(value, List::nil())),
        };
    }
    value
}

#[test]
fn deeply_nested_data_equality_encoding_and_drop() {
    let mut interner = Interner::new();
    let label = interner.intern("nested");
    let a = nested(100_000, label, 7);
    let b = nested(100_000, label, 7);
    let unequal = nested(100_000, label, 8);
    assert!(a.equals(&b));
    assert!(!a.equals(&unequal));
    let encoded = a.to_spec_json_string(&interner);
    assert!(encoded.contains(r#"{"integer":7}"#));
    assert!(encoded.len() > 1_000_000);
    drop_spec_json(a.to_spec_json(&interner));
    let shared = a.clone();
    drop(a);
    assert!(shared.equals(&b));
    drop((shared, b, unequal));
}

#[test]
fn nested_partial_equality_and_drop() {
    let mut a = Value::Integer(1);
    let mut b = Value::Integer(1);
    for _ in 0..100_000 {
        a = Value::Partial(Rc::new(Partial::Fixed(a)));
        b = Value::Partial(Rc::new(Partial::Fixed(b)));
    }
    assert!(a.equals(&b));
}

#[test]
fn nested_closure_environments_and_continuations_drop() {
    let mut value = Value::Integer(0);
    for i in 0..100_000 {
        value = if i % 2 == 0 {
            Value::Closure(Rc::new(Closure {
                body: NodeId(0),
                env: Env::empty().push(value),
            }))
        } else {
            Value::Continuation(CapturedCont(Rc::new(ContSegment {
                stack: Cont::empty().push(Frame::ApplyToVal { arg: value }),
                len: 1,
            })))
        };
    }
    drop(value);
    let mut stack = Cont::empty().push(Frame::ApplyToVal {
        arg: Value::Integer(1),
    });
    for _ in 0..100_000 {
        stack = Cont::empty().push(Frame::Segment {
            stack,
            remaining: 1,
        });
    }
    let shared = stack.clone();
    assert!(matches!(
        stack.pop(),
        Some(Frame::ApplyToVal {
            arg: Value::Integer(1)
        })
    ));
    drop(shared);
}

#[test]
fn string_encoding_matches_serde_on_shallow_values() {
    let mut interner = Interner::new();
    let label = interner.intern("quote\"\n");
    for value in [
        nested(12, label, 1),
        Value::String(Rc::from("\"\n雪")),
        Value::Binary(Rc::from([0, 255])),
    ] {
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&value.to_spec_json_string(&interner))
                .unwrap(),
            value.to_spec_json(&interner)
        );
    }
}
