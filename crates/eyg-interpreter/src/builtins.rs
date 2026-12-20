use std::cmp::Ordering;
use std::rc::Rc;

use unicode_segmentation::UnicodeSegmentation;

use crate::error::EvalError;
use crate::intern::Interner;
use crate::lower::BuiltinId;
use crate::value::{List, Partial, Record, Value};

pub fn eval_builtin_1(id: BuiltinId, arg: Value, interner: &Interner) -> Result<Value, EvalError> {
    match id {
        BuiltinId::Fixed => Ok(Value::Partial(Rc::new(Partial::Fixed(arg)))),
        BuiltinId::IntAbsolute => {
            let n = expect_int(&arg)?;
            checked_integer((n as i128).abs())
        }
        BuiltinId::IntParse => {
            let s = expect_str(&arg)?;
            let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(Value::err_empty(interner));
            }
            let n = s
                .parse::<i128>()
                .map_err(|_| EvalError::IntegerOutOfRange)?;
            Ok(Value::ok(checked_integer(n)?, interner))
        }
        BuiltinId::IntToString => {
            let n = expect_int(&arg)?;
            Ok(Value::String(Rc::from(n.to_string())))
        }
        BuiltinId::StringUppercase => {
            let s = expect_str(&arg)?;
            Ok(Value::String(Rc::from(s.to_uppercase())))
        }
        BuiltinId::StringLowercase => {
            let s = expect_str(&arg)?;
            Ok(Value::String(Rc::from(s.to_lowercase())))
        }
        BuiltinId::StringLength => {
            let s = expect_str(&arg)?;
            let count = s.graphemes(true).count() as i64;
            Ok(Value::Integer(count))
        }
        BuiltinId::StringToBinary => {
            let s = expect_str(&arg)?;
            Ok(Value::Binary(Rc::from(s.as_bytes())))
        }
        BuiltinId::StringFromBinary => {
            let b = expect_binary(&arg)?;
            match std::str::from_utf8(b) {
                Ok(s) => Ok(Value::ok(Value::String(Rc::from(s)), interner)),
                Err(_) => Ok(Value::err_empty(interner)),
            }
        }
        BuiltinId::BinaryFromIntegers => {
            let list = expect_list(&arg)?;
            let mut bytes = Vec::new();
            let mut cur = list;
            while let Some((head, tail)) = cur.uncons() {
                let n = expect_int(head)?;
                bytes.push((n & 0xFF) as u8);
                cur = tail;
            }
            Ok(Value::Binary(Rc::from(bytes)))
        }
        BuiltinId::BinarySize => {
            let b = expect_binary(&arg)?;
            Ok(Value::Integer(b.len() as i64))
        }
        BuiltinId::ListPop => {
            let list = expect_list(&arg)?;
            match list.uncons() {
                Some((head, tail)) => {
                    let rec = Record::empty()
                        .extend(interner.well_known.head, head.clone())
                        .extend(interner.well_known.tail, Value::List(tail.clone()));
                    Ok(Value::ok(Value::Record(Rc::new(rec)), interner))
                }
                None => Ok(Value::err_empty(interner)),
            }
        }
        _ => unreachable!("eval_builtin_1 called with non-unary builtin {id:?}"),
    }
}

pub fn eval_builtin_2(
    id: BuiltinId,
    a: Value,
    b: Value,
    interner: &Interner,
) -> Result<Value, EvalError> {
    match id {
        BuiltinId::Equal => Ok(Value::bool_val(a.equals(&b), interner)),
        BuiltinId::IntAdd => {
            let x = expect_int(&a)?;
            let y = expect_int(&b)?;
            checked_integer((x as i128) + (y as i128))
        }
        BuiltinId::IntSubtract => {
            let x = expect_int(&a)?;
            let y = expect_int(&b)?;
            checked_integer((x as i128) - (y as i128))
        }
        BuiltinId::IntMultiply => {
            let x = expect_int(&a)?;
            let y = expect_int(&b)?;
            checked_integer((x as i128) * (y as i128))
        }
        BuiltinId::IntDivide => {
            let x = expect_int(&a)?;
            let y = expect_int(&b)?;
            if y == 0 {
                Ok(Value::err_empty(interner))
            } else {
                Ok(Value::ok(
                    checked_integer((x as i128) / (y as i128))?,
                    interner,
                ))
            }
        }
        BuiltinId::IntCompare | BuiltinId::BinaryCompare => {
            let order = if id == BuiltinId::IntCompare {
                expect_int(&a)?.cmp(&expect_int(&b)?)
            } else {
                expect_binary(&a)?.cmp(expect_binary(&b)?)
            };
            let sym = match order {
                Ordering::Less => interner.well_known.lt,
                Ordering::Equal => interner.well_known.eq,
                Ordering::Greater => interner.well_known.gt,
            };
            Ok(Value::tagged(sym, Value::empty_record()))
        }
        BuiltinId::StringAppend => {
            let x = expect_str(&a)?;
            let y = expect_str(&b)?;
            let mut out = String::with_capacity(x.len() + y.len());
            out.push_str(x);
            out.push_str(y);
            Ok(Value::String(Rc::from(out)))
        }
        BuiltinId::StringSplit => {
            let s = expect_str(&a)?;
            let sep = expect_str(&b)?;
            let (head, tail_vec): (Value, Vec<Value>) = if sep.is_empty() {
                if s.is_empty() {
                    (Value::String(Rc::from("")), Vec::new())
                } else {
                    let mut gs = s.graphemes(true);
                    let first = gs.next().unwrap_or("");
                    let rest = gs.map(|g| Value::String(Rc::from(g))).collect();
                    (Value::String(Rc::from(first)), rest)
                }
            } else {
                let mut parts = s.split(sep);
                let first = parts.next().unwrap_or("");
                let rest = parts.map(|p| Value::String(Rc::from(p))).collect();
                (Value::String(Rc::from(first)), rest)
            };
            let rec = Record::empty()
                .extend(interner.well_known.head, head)
                .extend(
                    interner.well_known.tail,
                    Value::List(List::from_vec(tail_vec)),
                );
            Ok(Value::Record(Rc::new(rec)))
        }
        BuiltinId::StringSplitOnce => {
            let s = expect_str(&a)?;
            let sep = expect_str(&b)?;
            match s.split_once(sep) {
                Some((pre, post)) => {
                    let rec = Record::empty()
                        .extend(interner.well_known.pre, Value::String(Rc::from(pre)))
                        .extend(interner.well_known.post, Value::String(Rc::from(post)));
                    Ok(Value::ok(Value::Record(Rc::new(rec)), interner))
                }
                None => Ok(Value::err_empty(interner)),
            }
        }
        BuiltinId::StringStartsWith => {
            let s = expect_str(&a)?;
            let prefix = expect_str(&b)?;
            Ok(Value::bool_val(s.starts_with(prefix), interner))
        }
        BuiltinId::StringEndsWith => {
            let s = expect_str(&a)?;
            let suffix = expect_str(&b)?;
            Ok(Value::bool_val(s.ends_with(suffix), interner))
        }
        BuiltinId::BinaryConcat => {
            let x = expect_binary(&a)?;
            let y = expect_binary(&b)?;
            let mut out = Vec::with_capacity(x.len() + y.len());
            out.extend_from_slice(x);
            out.extend_from_slice(y);
            Ok(Value::Binary(Rc::from(out)))
        }
        _ => unreachable!("eval_builtin_2 called with non-binary builtin {id:?}"),
    }
}

pub fn eval_builtin_3_pure(
    id: BuiltinId,
    a: Value,
    b: Value,
    c: Value,
) -> Result<Value, EvalError> {
    match id {
        BuiltinId::StringReplace => {
            let s = expect_str(&a)?;
            let from = expect_str(&b)?;
            let to = expect_str(&c)?;
            Ok(Value::String(Rc::from(s.replace(from, to))))
        }
        _ => unreachable!("eval_builtin_3_pure called with {id:?}"),
    }
}

pub fn expect_int(v: &Value) -> Result<i64, EvalError> {
    match v {
        Value::Integer(n) => Ok(*n),
        _ => Err(EvalError::IncorrectTerm {
            expected: "integer",
        }),
    }
}

pub fn expect_str(v: &Value) -> Result<&str, EvalError> {
    match v {
        Value::String(s) => Ok(s),
        _ => Err(EvalError::IncorrectTerm { expected: "string" }),
    }
}

pub fn expect_binary(v: &Value) -> Result<&Rc<[u8]>, EvalError> {
    match v {
        Value::Binary(b) => Ok(b),
        _ => Err(EvalError::IncorrectTerm { expected: "binary" }),
    }
}

pub fn expect_list(v: &Value) -> Result<&List, EvalError> {
    match v {
        Value::List(l) => Ok(l),
        _ => Err(EvalError::IncorrectTerm { expected: "list" }),
    }
}

/// The oracle rejects results outside JavaScript's safe integer range.
pub fn checked_integer(n: i128) -> Result<Value, EvalError> {
    const MAX: i128 = (1_i128 << 53) - 1;
    if !(-MAX..=MAX).contains(&n) {
        return Err(EvalError::IntegerOutOfRange);
    }
    Ok(Value::Integer(n as i64))
}
