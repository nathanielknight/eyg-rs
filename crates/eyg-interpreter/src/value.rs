use std::rc::Rc;

use serde_json::{Map, Value as JsonValue, json};

use crate::intern::{Interner, Symbol};
use crate::lower::{BuiltinId, NodeId};

/// Persistent `Rc`-linked environment (slot index 0 = head).
#[derive(Debug, Clone, Default)]
pub struct Env(pub Option<Rc<EnvNode>>);

#[derive(Debug)]
pub struct EnvNode {
    pub value: Value,
    pub parent: Env,
}

impl Env {
    pub fn empty() -> Self {
        Env(None)
    }

    pub fn push(&self, value: Value) -> Self {
        Env(Some(Rc::new(EnvNode {
            value,
            parent: self.clone(),
        })))
    }

    pub fn get(&self, mut index: u32) -> Option<&Value> {
        let mut cur = self.0.as_deref();
        while let Some(node) = cur {
            if index == 0 {
                return Some(&node.value);
            }
            index -= 1;
            cur = node.parent.0.as_deref();
        }
        None
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        if let Some(node) = self.0.take() {
            drain(vec![DropJob::Env(node)]);
        }
    }
}

/// Persistent cons list with iterative `Drop`.
#[derive(Debug, Clone, Default)]
pub struct List(pub Option<Rc<ConsNode>>);

#[derive(Debug)]
pub struct ConsNode {
    pub head: Value,
    pub tail: List,
}

impl List {
    pub fn nil() -> Self {
        List(None)
    }

    pub fn cons(head: Value, tail: List) -> Self {
        List(Some(Rc::new(ConsNode { head, tail })))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn uncons(&self) -> Option<(&Value, &List)> {
        self.0.as_deref().map(|n| (&n.head, &n.tail))
    }

    pub fn from_vec(items: Vec<Value>) -> Self {
        let mut list = List::nil();
        for item in items.into_iter().rev() {
            list = List::cons(item, list);
        }
        list
    }
}

impl Drop for List {
    fn drop(&mut self) {
        if let Some(node) = self.0.take() {
            drain(vec![DropJob::List(node)]);
        }
    }
}

/// Record stored as a small sorted vector of `(Symbol, Value)`.
#[derive(Debug, Clone, Default)]
pub struct Record {
    pub fields: Vec<(Symbol, Value)>,
}

impl Record {
    pub fn empty() -> Self {
        Record { fields: Vec::new() }
    }

    pub fn get(&self, label: Symbol) -> Option<&Value> {
        self.fields
            .binary_search_by_key(&label, |(k, _)| *k)
            .ok()
            .map(|idx| &self.fields[idx].1)
    }

    pub fn extend(&self, label: Symbol, value: Value) -> Self {
        let mut fields = self.fields.clone();
        match fields.binary_search_by_key(&label, |(k, _)| *k) {
            Ok(idx) => fields[idx].1 = value,
            Err(idx) => fields.insert(idx, (label, value)),
        }
        Record { fields }
    }

    pub fn overwrite(&self, label: Symbol, value: Value) -> Option<Self> {
        let idx = self.fields.binary_search_by_key(&label, |(k, _)| *k).ok()?;
        let mut fields = self.fields.clone();
        fields[idx].1 = value;
        Some(Record { fields })
    }
}

#[derive(Debug, Clone)]
pub struct Tagged {
    pub label: Symbol,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub struct Closure {
    pub body: NodeId,
    pub env: Env,
}

#[derive(Debug, Clone)]
pub enum Partial {
    Cons0,
    Cons1(Value),
    Extend0(Symbol),
    Extend1(Symbol, Value),
    Select0(Symbol),
    Overwrite0(Symbol),
    Overwrite1(Symbol, Value),
    Tag0(Symbol),
    Case0(Symbol),
    Case1(Symbol, Value),
    Case2(Symbol, Value, Value),
    NoCases0,
    Perform0(Symbol),
    Handle0(Symbol),
    Handle1(Symbol, Value),
    Builtin0(BuiltinId),
    Builtin1(BuiltinId, Value),
    Builtin2(BuiltinId, Value, Value),
    Fixed(Value),
}

/// Continuation frame for the CEK machine.
#[derive(Debug, Clone)]
pub enum Frame {
    /// A shared delimited stack segment; expanded lazily by `Cont::pop`.
    Segment {
        stack: Cont,
        remaining: usize,
    },
    /// Finished evaluating `func`, now evaluate `arg` in `env`.
    ApplyArg {
        arg: NodeId,
        env: Env,
    },
    /// Finished evaluating `arg`, now apply `func` to it.
    ApplyFunc {
        func: Value,
    },
    /// Finished evaluating `func`, now apply it to an already-evaluated `arg`.
    ApplyToVal {
        arg: Value,
    },
    /// Finished evaluating `let` value, now evaluate `then` with value pushed onto `env`.
    LetThen {
        then: NodeId,
        env: Env,
    },
    /// Fused 1-arg operations.
    FusedTag(Symbol),
    FusedPerform(Symbol),
    FusedSelect(Symbol),
    FusedBuiltin1(BuiltinId),
    /// Fused 2-arg operations: first arg evaluated, now eval second arg.
    FusedConsArg2 {
        arg2: NodeId,
        env: Env,
    },
    FusedConsFinish {
        head: Value,
    },
    FusedExtendArg2 {
        label: Symbol,
        arg2: NodeId,
        env: Env,
    },
    FusedExtendFinish {
        label: Symbol,
        val: Value,
    },
    FusedOverwriteArg2 {
        label: Symbol,
        arg2: NodeId,
        env: Env,
    },
    FusedOverwriteFinish {
        label: Symbol,
        val: Value,
    },
    FusedBuiltin2Arg2 {
        id: BuiltinId,
        arg2: NodeId,
        env: Env,
    },
    FusedBuiltin2Finish {
        id: BuiltinId,
        arg1: Value,
    },
    /// Deep effect handler frame.
    Handle {
        label: Symbol,
        handler: Value,
    },
    /// Internal frame for `list_fold` iteration.
    ListFold {
        rest: List,
        func: Value,
    },
    /// Internal frame for `binary_fold` iteration.
    BinaryFold {
        bytes: Rc<[u8]>,
        index: usize,
        func: Value,
    },
}

/// Persistent `Rc`-linked continuation stack (cheap to clone for multi-shot).
#[derive(Debug, Clone, Default)]
pub struct Cont(pub Option<Rc<ContNode>>);

#[derive(Debug)]
pub struct ContNode {
    pub frame: Frame,
    pub next: Cont,
}

impl Cont {
    pub fn empty() -> Self {
        Cont(None)
    }

    pub fn push(&self, frame: Frame) -> Self {
        Cont(Some(Rc::new(ContNode {
            frame,
            next: self.clone(),
        })))
    }

    pub fn pop(&mut self) -> Option<Frame> {
        let mut current = std::mem::take(self);
        let mut pending = Vec::new();
        loop {
            let rc = current.0.take()?;
            let frame = match Rc::try_unwrap(rc) {
                Ok(node) => {
                    current.0 = node.next.0.clone();
                    node.frame
                }
                Err(rc) => {
                    current.0 = rc.next.0.clone();
                    rc.frame.clone()
                }
            };
            if let Frame::Segment { stack, remaining } = frame {
                if remaining == 0 {
                    continue;
                }
                pending.push((current, remaining - 1));
                current = stack;
                continue;
            }
            while let Some((outer, remaining)) = pending.pop() {
                current = if remaining == 0 {
                    outer
                } else {
                    outer.push(Frame::Segment {
                        stack: current,
                        remaining,
                    })
                };
            }
            *self = current;
            return Some(frame);
        }
    }

    pub fn push_captured(&self, captured: &CapturedCont) -> Self {
        self.push(Frame::Segment {
            stack: captured.0.stack.clone(),
            remaining: captured.0.len,
        })
    }
}

impl Drop for Cont {
    fn drop(&mut self) {
        if let Some(node) = self.0.take() {
            drain(vec![DropJob::Cont(node)]);
        }
    }
}

/// Shared stack and logical frame count delimiting a captured continuation.
#[derive(Debug, Clone)]
pub struct CapturedCont(pub Rc<ContSegment>);

#[derive(Debug)]
pub struct ContSegment {
    pub stack: Cont,
    pub len: usize,
}

#[derive(Debug, Clone)]
pub enum Value {
    Integer(i64),
    String(Rc<str>),
    Binary(Rc<[u8]>),
    List(List),
    Record(Rc<Record>),
    Tagged(Rc<Tagged>),
    Closure(Rc<Closure>),
    Partial(Rc<Partial>),
    Continuation(CapturedCont),
}

impl Value {
    pub fn empty_record() -> Self {
        Value::Record(Rc::new(Record::empty()))
    }

    pub fn tagged(label: Symbol, value: Value) -> Self {
        Value::Tagged(Rc::new(Tagged { label, value }))
    }

    pub fn bool_val(b: bool, interner: &Interner) -> Self {
        let sym = if b {
            interner.well_known.r#true
        } else {
            interner.well_known.r#false
        };
        Value::tagged(sym, Value::empty_record())
    }

    pub fn ok(value: Value, interner: &Interner) -> Self {
        Value::tagged(interner.well_known.ok, value)
    }

    pub fn err_empty(interner: &Interner) -> Self {
        Value::tagged(interner.well_known.error, Value::empty_record())
    }

    pub fn equals(&self, other: &Value) -> bool {
        let mut pending = vec![(self, other)];
        while let Some((left, right)) = pending.pop() {
            let equal = match (left, right) {
                (Value::Integer(a), Value::Integer(b)) => a == b,
                (Value::String(a), Value::String(b)) => a == b,
                (Value::Binary(a), Value::Binary(b)) => a == b,
                (Value::List(a), Value::List(b)) => {
                    let mut ca = a;
                    let mut cb = b;
                    loop {
                        match (ca.uncons(), cb.uncons()) {
                            (None, None) => break true,
                            (Some((ha, ta)), Some((hb, tb))) => {
                                pending.push((ha, hb));
                                ca = ta;
                                cb = tb;
                            }
                            _ => break false,
                        }
                    }
                }
                (Value::Record(a), Value::Record(b)) => {
                    a.fields.len() == b.fields.len()
                        && a.fields
                            .iter()
                            .zip(b.fields.iter())
                            .all(|((ka, va), (kb, vb))| {
                                pending.push((va, vb));
                                ka == kb
                            })
                }
                (Value::Tagged(a), Value::Tagged(b)) => {
                    pending.push((&a.value, &b.value));
                    a.label == b.label
                }
                (Value::Closure(a), Value::Closure(b)) => Rc::ptr_eq(a, b),
                (Value::Partial(a), Value::Partial(b)) => partial_equals(a, b, &mut pending),
                (Value::Continuation(a), Value::Continuation(b)) => Rc::ptr_eq(&a.0, &b.0),
                _ => false,
            };
            if !equal {
                return false;
            }
        }
        true
    }

    /// Encode into spec JSON without recursive traversal.
    ///
    /// `serde_json::Value` itself has recursive serialization and destruction.
    /// For deeply nested results prefer `to_spec_json_string`, or dispose of
    /// this tree using `drop_spec_json` instead of ordinary `drop`.
    pub fn to_spec_json(&self, interner: &Interner) -> JsonValue {
        enum Work<'a> {
            Visit(&'a Value),
            List(usize),
            Record(Vec<Symbol>),
            Tag(Symbol),
        }
        let mut work = vec![Work::Visit(self)];
        let mut results = Vec::new();
        while let Some(task) = work.pop() {
            match task {
                Work::Visit(value) => match value {
                    Value::Integer(n) => results.push(json!({"integer": n})),
                    Value::String(s) => results.push(json!({"string": s.as_ref()})),
                    Value::Binary(b) => results.push(object("binary", eyg_ir::encode_bytes(b))),
                    Value::Closure(_) => results.push(json!({"closure": true})),
                    Value::Partial(_) => results.push(json!({"partial": true})),
                    Value::Continuation(_) => results.push(json!({"continuation": true})),
                    Value::Tagged(t) => {
                        work.push(Work::Tag(t.label));
                        work.push(Work::Visit(&t.value));
                    }
                    Value::Record(r) => {
                        work.push(Work::Record(r.fields.iter().map(|(k, _)| *k).collect()));
                        work.extend(r.fields.iter().rev().map(|(_, v)| Work::Visit(v)));
                    }
                    Value::List(list) => {
                        let mut children = Vec::new();
                        let mut cur = list;
                        while let Some((head, tail)) = cur.uncons() {
                            children.push(head);
                            cur = tail;
                        }
                        work.push(Work::List(children.len()));
                        work.extend(children.into_iter().rev().map(Work::Visit));
                    }
                },
                Work::List(len) => {
                    let items = results.split_off(results.len() - len);
                    results.push(object("list", JsonValue::Array(items)));
                }
                Work::Record(keys) => {
                    let values = results.split_off(results.len() - keys.len());
                    let fields = keys
                        .into_iter()
                        .zip(values)
                        .map(|(k, v)| (interner.resolve(k).to_owned(), v))
                        .collect();
                    results.push(object("record", JsonValue::Object(fields)));
                }
                Work::Tag(label) => {
                    let value = results.pop().unwrap();
                    let mut tagged = Map::new();
                    tagged.insert(
                        "label".into(),
                        JsonValue::String(interner.resolve(label).to_owned()),
                    );
                    tagged.insert("value".into(), value);
                    results.push(object("tagged", JsonValue::Object(tagged)));
                }
            }
        }
        results.pop().unwrap()
    }

    /// Stack-safe spec encoding, including serialization and temporary cleanup.
    pub fn to_spec_json_string(&self, interner: &Interner) -> String {
        enum Work {
            Value(JsonValue),
            Text(&'static str),
        }
        let mut work = vec![Work::Value(self.to_spec_json(interner))];
        let mut output = String::new();
        while let Some(task) = work.pop() {
            match task {
                Work::Text(text) => output.push_str(text),
                Work::Value(value) => match value {
                    JsonValue::Array(items) => {
                        output.push('[');
                        work.push(Work::Text("]"));
                        for (i, item) in items.into_iter().enumerate().rev() {
                            work.push(Work::Value(item));
                            if i > 0 {
                                work.push(Work::Text(","));
                            }
                        }
                    }
                    JsonValue::Object(fields) => {
                        output.push('{');
                        work.push(Work::Text("}"));
                        for (i, (key, value)) in fields
                            .into_iter()
                            .collect::<Vec<_>>()
                            .into_iter()
                            .enumerate()
                            .rev()
                        {
                            work.push(Work::Value(value));
                            work.push(Work::Text(":"));
                            work.push(Work::Value(JsonValue::String(key)));
                            if i > 0 {
                                work.push(Work::Text(","));
                            }
                        }
                    }
                    scalar => output.push_str(&scalar.to_string()),
                },
            }
        }
        output
    }
}

fn object(key: &str, value: JsonValue) -> JsonValue {
    let mut map = Map::new();
    map.insert(key.into(), value);
    JsonValue::Object(map)
}

/// Dispose of a deeply nested spec JSON tree without serde_json's recursive Drop.
pub fn drop_spec_json(value: JsonValue) {
    let mut work = vec![value];
    while let Some(value) = work.pop() {
        match value {
            JsonValue::Array(items) => work.extend(items),
            JsonValue::Object(fields) => work.extend(fields.into_values()),
            _ => {}
        }
    }
}

fn partial_equals<'a>(
    a: &'a Partial,
    b: &'a Partial,
    pending: &mut Vec<(&'a Value, &'a Value)>,
) -> bool {
    let mut child = |a, b| {
        pending.push((a, b));
        true
    };
    match (a, b) {
        (Partial::Cons0, Partial::Cons0) => true,
        (Partial::Cons1(x), Partial::Cons1(y)) => child(x, y),
        (Partial::Extend0(l1), Partial::Extend0(l2)) => l1 == l2,
        (Partial::Extend1(l1, v1), Partial::Extend1(l2, v2)) => l1 == l2 && child(v1, v2),
        (Partial::Select0(l1), Partial::Select0(l2)) => l1 == l2,
        (Partial::Overwrite0(l1), Partial::Overwrite0(l2)) => l1 == l2,
        (Partial::Overwrite1(l1, v1), Partial::Overwrite1(l2, v2)) => l1 == l2 && child(v1, v2),
        (Partial::Tag0(l1), Partial::Tag0(l2)) => l1 == l2,
        (Partial::Case0(l1), Partial::Case0(l2)) => l1 == l2,
        (Partial::Case1(l1, b1), Partial::Case1(l2, b2)) => l1 == l2 && child(b1, b2),
        (Partial::Case2(l1, b1, o1), Partial::Case2(l2, b2, o2)) => {
            l1 == l2 && child(b1, b2) && child(o1, o2)
        }
        (Partial::NoCases0, Partial::NoCases0) => true,
        (Partial::Perform0(l1), Partial::Perform0(l2)) => l1 == l2,
        (Partial::Handle0(l1), Partial::Handle0(l2)) => l1 == l2,
        (Partial::Handle1(l1, h1), Partial::Handle1(l2, h2)) => l1 == l2 && child(h1, h2),
        (Partial::Builtin0(b1), Partial::Builtin0(b2)) => b1 == b2,
        (Partial::Builtin1(b1, v1), Partial::Builtin1(b2, v2)) => b1 == b2 && child(v1, v2),
        (Partial::Builtin2(b1, v1, w1), Partial::Builtin2(b2, v2, w2)) => {
            b1 == b2 && child(v1, v2) && child(w1, w2)
        }
        (Partial::Fixed(f1), Partial::Fixed(f2)) => child(f1, f2),
        _ => false,
    }
}

// All ownership edges are drained through one explicit worklist. Payload Drop
// implementations also protect hosts that hold public Rc payloads directly.
enum DropJob {
    Value(Value),
    Env(Rc<EnvNode>),
    List(Rc<ConsNode>),
    Cont(Rc<ContNode>),
    Frame(Frame),
}

fn take_value(value: &mut Value) -> Value {
    std::mem::replace(value, Value::Integer(0))
}

fn partial_children(p: &mut Partial, jobs: &mut Vec<DropJob>) {
    match p {
        Partial::Cons1(v)
        | Partial::Fixed(v)
        | Partial::Extend1(_, v)
        | Partial::Overwrite1(_, v)
        | Partial::Case1(_, v)
        | Partial::Handle1(_, v)
        | Partial::Builtin1(_, v) => {
            jobs.push(DropJob::Value(take_value(v)));
        }
        Partial::Case2(_, a, b) | Partial::Builtin2(_, a, b) => {
            jobs.push(DropJob::Value(take_value(a)));
            jobs.push(DropJob::Value(take_value(b)));
        }
        _ => {}
    }
}

impl Drop for Tagged {
    fn drop(&mut self) {
        drain(vec![DropJob::Value(take_value(&mut self.value))]);
    }
}
impl Drop for Record {
    fn drop(&mut self) {
        drain(
            std::mem::take(&mut self.fields)
                .into_iter()
                .map(|(_, v)| DropJob::Value(v))
                .collect(),
        );
    }
}
impl Drop for Closure {
    fn drop(&mut self) {
        if let Some(node) = self.env.0.take() {
            drain(vec![DropJob::Env(node)]);
        }
    }
}
impl Drop for Partial {
    fn drop(&mut self) {
        let mut jobs = Vec::new();
        partial_children(self, &mut jobs);
        drain(jobs);
    }
}

fn drain(mut jobs: Vec<DropJob>) {
    while let Some(job) = jobs.pop() {
        match job {
            DropJob::Value(v) => match v {
                Value::List(mut list) => {
                    if let Some(node) = list.0.take() {
                        jobs.push(DropJob::List(node));
                    }
                }
                Value::Record(rc) => {
                    if let Ok(mut record) = Rc::try_unwrap(rc) {
                        jobs.extend(
                            std::mem::take(&mut record.fields)
                                .into_iter()
                                .map(|(_, v)| DropJob::Value(v)),
                        );
                    }
                }
                Value::Tagged(rc) => {
                    if let Ok(mut tagged) = Rc::try_unwrap(rc) {
                        jobs.push(DropJob::Value(take_value(&mut tagged.value)));
                    }
                }
                Value::Closure(rc) => {
                    if let Ok(mut closure) = Rc::try_unwrap(rc)
                        && let Some(node) = closure.env.0.take()
                    {
                        jobs.push(DropJob::Env(node));
                    }
                }
                Value::Partial(rc) => {
                    if let Ok(mut partial) = Rc::try_unwrap(rc) {
                        partial_children(&mut partial, &mut jobs);
                    }
                }
                Value::Continuation(captured) => {
                    if let Ok(mut segment) = Rc::try_unwrap(captured.0)
                        && let Some(node) = segment.stack.0.take()
                    {
                        jobs.push(DropJob::Cont(node));
                    }
                }
                _ => {}
            },
            DropJob::Env(rc) => {
                if let Ok(mut node) = Rc::try_unwrap(rc) {
                    jobs.push(DropJob::Value(node.value));
                    if let Some(parent) = node.parent.0.take() {
                        jobs.push(DropJob::Env(parent));
                    }
                }
            }
            DropJob::List(rc) => {
                if let Ok(mut node) = Rc::try_unwrap(rc) {
                    jobs.push(DropJob::Value(node.head));
                    if let Some(tail) = node.tail.0.take() {
                        jobs.push(DropJob::List(tail));
                    }
                }
            }
            DropJob::Cont(rc) => {
                if let Ok(mut node) = Rc::try_unwrap(rc) {
                    jobs.push(DropJob::Frame(node.frame));
                    if let Some(next) = node.next.0.take() {
                        jobs.push(DropJob::Cont(next));
                    }
                }
            }
            DropJob::Frame(frame) => match frame {
                Frame::Segment { mut stack, .. } => {
                    if let Some(node) = stack.0.take() {
                        jobs.push(DropJob::Cont(node));
                    }
                }
                Frame::ApplyArg { mut env, .. }
                | Frame::LetThen { mut env, .. }
                | Frame::FusedConsArg2 { mut env, .. }
                | Frame::FusedExtendArg2 { mut env, .. }
                | Frame::FusedOverwriteArg2 { mut env, .. }
                | Frame::FusedBuiltin2Arg2 { mut env, .. } => {
                    if let Some(node) = env.0.take() {
                        jobs.push(DropJob::Env(node));
                    }
                }
                Frame::ApplyFunc { func: v }
                | Frame::ApplyToVal { arg: v }
                | Frame::FusedConsFinish { head: v }
                | Frame::FusedExtendFinish { val: v, .. }
                | Frame::FusedOverwriteFinish { val: v, .. }
                | Frame::FusedBuiltin2Finish { arg1: v, .. }
                | Frame::Handle { handler: v, .. }
                | Frame::BinaryFold { func: v, .. } => jobs.push(DropJob::Value(v)),
                Frame::ListFold { mut rest, func } => {
                    jobs.push(DropJob::Value(func));
                    if let Some(node) = rest.0.take() {
                        jobs.push(DropJob::List(node));
                    }
                }
                Frame::FusedTag(_)
                | Frame::FusedPerform(_)
                | Frame::FusedSelect(_)
                | Frame::FusedBuiltin1(_) => {}
            },
        }
    }
}

#[cfg(test)]
mod continuation_tests {
    use super::*;

    #[test]
    fn captured_segment_shares_stack_and_stops_at_delimiter() {
        let outside = Cont::empty().push(Frame::ApplyToVal {
            arg: Value::Integer(99),
        });
        let stack = outside.push(Frame::ApplyToVal {
            arg: Value::Integer(1),
        });
        let captured = CapturedCont(Rc::new(ContSegment {
            stack: stack.clone(),
            len: 1,
        }));
        let caller = Cont::empty().push(Frame::ApplyToVal {
            arg: Value::Integer(2),
        });
        for _ in 0..2 {
            let mut resumed = caller.push_captured(&captured);
            match &resumed.0.as_ref().unwrap().frame {
                Frame::Segment { stack: shared, .. } => assert!(Rc::ptr_eq(
                    shared.0.as_ref().unwrap(),
                    stack.0.as_ref().unwrap()
                )),
                _ => panic!("expected shared segment"),
            }
            assert!(matches!(
                resumed.pop(),
                Some(Frame::ApplyToVal {
                    arg: Value::Integer(1)
                })
            ));
            assert!(matches!(
                resumed.pop(),
                Some(Frame::ApplyToVal {
                    arg: Value::Integer(2)
                })
            ));
            assert!(resumed.pop().is_none());
        }
    }
}
