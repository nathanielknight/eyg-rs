use std::rc::Rc;

use crate::builtins::{
    eval_builtin_1, eval_builtin_2, eval_builtin_3_pure, expect_binary, expect_list,
};
use crate::error::{Break, EvalError};
use crate::intern::Symbol;
use crate::lower::{BuiltinId, Node, NodeId, Program};
use crate::value::{CapturedCont, Closure, Cont, ContSegment, Env, Frame, List, Partial, Value};

enum State {
    Eval(NodeId, Env),
    Return(Value),
    Apply(Value, Value),
    Suspended,
    Done,
}

pub struct Machine<'p> {
    program: &'p Program,
    state: State,
    cont: Cont,
}

impl<'p> Machine<'p> {
    pub fn new(program: &'p Program) -> Self {
        Self {
            program,
            state: State::Eval(program.root, Env::empty()),
            cont: Cont::empty(),
        }
    }

    pub fn resume(&mut self, reply: Value) -> Result<Value, Break> {
        debug_assert!(matches!(self.state, State::Suspended));
        self.state = State::Return(reply);
        self.run()
    }

    pub fn run(&mut self) -> Result<Value, Break> {
        loop {
            let state = std::mem::replace(&mut self.state, State::Done);
            match state {
                State::Eval(node_id, env) => self.step_eval(node_id, env)?,
                State::Return(val) => {
                    if let Some(res) = self.step_return(val)? {
                        self.state = State::Done;
                        return Ok(res);
                    }
                }
                State::Apply(func, arg) => self.step_apply(func, arg)?,
                State::Suspended => {
                    self.state = State::Suspended;
                    return Err(Break::Error(EvalError::IncorrectTerm {
                        expected: "resume() call on suspended machine",
                    }));
                }
                State::Done => {
                    return Err(Break::Error(EvalError::IncorrectTerm {
                        expected: "running machine",
                    }));
                }
            }
        }
    }

    fn step_eval(&mut self, node_id: NodeId, env: Env) -> Result<(), Break> {
        match self.program.node(node_id) {
            Node::Var(idx) => {
                let val = env.get(*idx).cloned().ok_or_else(|| {
                    Break::Error(EvalError::UndefinedVariable(format!("slot#{idx}")))
                })?;
                self.state = State::Return(val);
            }
            Node::UnboundVar(sym) => {
                return Err(Break::Error(EvalError::UndefinedVariable(
                    self.program.interner.resolve(*sym).to_string(),
                )));
            }
            Node::Lambda { body } => {
                let closure = Value::Closure(Rc::new(Closure { body: *body, env }));
                self.state = State::Return(closure);
            }
            Node::Apply { func, arg } => {
                self.cont = self.cont.push(Frame::ApplyArg {
                    arg: *arg,
                    env: env.clone(),
                });
                self.state = State::Eval(*func, env);
            }
            Node::Let { value, then } => {
                self.cont = self.cont.push(Frame::LetThen {
                    then: *then,
                    env: env.clone(),
                });
                self.state = State::Eval(*value, env);
            }
            Node::Integer(n) => {
                self.state = State::Return(
                    crate::builtins::checked_integer(*n as i128).map_err(Break::Error)?,
                )
            }
            Node::String(s) => self.state = State::Return(Value::String(Rc::from(s.as_str()))),
            Node::Binary(b) => self.state = State::Return(Value::Binary(Rc::from(b.as_slice()))),
            Node::Builtin(id) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Builtin0(*id))));
            }
            Node::UndefinedBuiltin(sym) => {
                return Err(Break::Error(EvalError::UndefinedBuiltin(
                    self.program.interner.resolve(*sym).to_string(),
                )));
            }
            Node::Tail => self.state = State::Return(Value::List(List::nil())),
            Node::Cons => self.state = State::Return(Value::Partial(Rc::new(Partial::Cons0))),
            Node::Empty => self.state = State::Return(Value::empty_record()),
            Node::Extend(l) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Extend0(*l))));
            }
            Node::Select(l) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Select0(*l))));
            }
            Node::Overwrite(l) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Overwrite0(*l))));
            }
            Node::Tag(l) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Tag0(*l))));
            }
            Node::Case(l) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Case0(*l))));
            }
            Node::NoCases => self.state = State::Return(Value::Partial(Rc::new(Partial::NoCases0))),
            Node::Perform(l) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Perform0(*l))));
            }
            Node::Handle(l) => {
                self.state = State::Return(Value::Partial(Rc::new(Partial::Handle0(*l))));
            }
            Node::Vacant => return Err(Break::Error(EvalError::Vacant)),
            Node::Reference(cid) => return Err(Break::UnresolvedReference(cid.clone())),
            Node::Release { package, release } => {
                return Err(Break::UnresolvedRelease {
                    package: package.clone(),
                    release: *release,
                });
            }

            // Fused saturated operations
            Node::FusedTag(l, arg) => {
                self.cont = self.cont.push(Frame::FusedTag(*l));
                self.state = State::Eval(*arg, env);
            }
            Node::FusedPerform(l, arg) => {
                self.cont = self.cont.push(Frame::FusedPerform(*l));
                self.state = State::Eval(*arg, env);
            }
            Node::FusedSelect(l, arg) => {
                self.cont = self.cont.push(Frame::FusedSelect(*l));
                self.state = State::Eval(*arg, env);
            }
            Node::FusedBuiltin1(id, arg) => {
                self.cont = self.cont.push(Frame::FusedBuiltin1(*id));
                self.state = State::Eval(*arg, env);
            }
            Node::FusedCons(h, t) => {
                self.cont = self.cont.push(Frame::FusedConsArg2 {
                    arg2: *t,
                    env: env.clone(),
                });
                self.state = State::Eval(*h, env);
            }
            Node::FusedExtend(l, v, r) => {
                self.cont = self.cont.push(Frame::FusedExtendArg2 {
                    label: *l,
                    arg2: *r,
                    env: env.clone(),
                });
                self.state = State::Eval(*v, env);
            }
            Node::FusedOverwrite(l, v, r) => {
                self.cont = self.cont.push(Frame::FusedOverwriteArg2 {
                    label: *l,
                    arg2: *r,
                    env: env.clone(),
                });
                self.state = State::Eval(*v, env);
            }
            Node::FusedBuiltin2(id, a1, a2) => {
                self.cont = self.cont.push(Frame::FusedBuiltin2Arg2 {
                    id: *id,
                    arg2: *a2,
                    env: env.clone(),
                });
                self.state = State::Eval(*a1, env);
            }
        }
        Ok(())
    }

    fn step_return(&mut self, val: Value) -> Result<Option<Value>, Break> {
        let Some(frame) = self.cont.pop() else {
            return Ok(Some(val));
        };

        match frame {
            Frame::Segment { .. } => unreachable!("segments expanded by Cont::pop"),
            Frame::ApplyArg { arg, env } => {
                self.cont = self.cont.push(Frame::ApplyFunc { func: val });
                self.state = State::Eval(arg, env);
            }
            Frame::ApplyFunc { func } => {
                self.state = State::Apply(func, val);
            }
            Frame::ApplyToVal { arg } => {
                self.state = State::Apply(val, arg);
            }
            Frame::LetThen { then, env } => {
                self.state = State::Eval(then, env.push(val));
            }
            Frame::FusedTag(label) => {
                self.state = State::Return(Value::tagged(label, val));
            }
            Frame::FusedPerform(label) => {
                self.do_perform(label, val)?;
            }
            Frame::FusedSelect(label) => {
                let res = self.do_select(label, val)?;
                self.state = State::Return(res);
            }
            Frame::FusedBuiltin1(id) => {
                self.apply_unary_builtin(id, val)?;
            }
            Frame::FusedConsArg2 { arg2, env } => {
                self.cont = self.cont.push(Frame::FusedConsFinish { head: val });
                self.state = State::Eval(arg2, env);
            }
            Frame::FusedConsFinish { head } => {
                let tail = expect_list(&val).map_err(Break::Error)?;
                self.state = State::Return(Value::List(List::cons(head, tail.clone())));
            }
            Frame::FusedExtendArg2 { label, arg2, env } => {
                self.cont = self.cont.push(Frame::FusedExtendFinish { label, val });
                self.state = State::Eval(arg2, env);
            }
            Frame::FusedExtendFinish {
                label,
                val: field_val,
            } => {
                let res = self.do_extend(label, field_val, val)?;
                self.state = State::Return(res);
            }
            Frame::FusedOverwriteArg2 { label, arg2, env } => {
                self.cont = self.cont.push(Frame::FusedOverwriteFinish { label, val });
                self.state = State::Eval(arg2, env);
            }
            Frame::FusedOverwriteFinish {
                label,
                val: field_val,
            } => {
                let res = self.do_overwrite(label, field_val, val)?;
                self.state = State::Return(res);
            }
            Frame::FusedBuiltin2Arg2 { id, arg2, env } => {
                self.cont = self.cont.push(Frame::FusedBuiltin2Finish { id, arg1: val });
                self.state = State::Eval(arg2, env);
            }
            Frame::FusedBuiltin2Finish { id, arg1 } => {
                let res =
                    eval_builtin_2(id, arg1, val, &self.program.interner).map_err(Break::Error)?;
                self.state = State::Return(res);
            }
            Frame::Handle { .. } => {
                // Normal return through a handler frame: discard handler and keep returning.
                self.state = State::Return(val);
            }
            Frame::ListFold { rest, func } => {
                self.step_list_fold(rest, val, func);
            }
            Frame::BinaryFold { bytes, index, func } => {
                self.step_binary_fold(bytes, index, val, func);
            }
        }
        Ok(None)
    }

    fn step_apply(&mut self, func: Value, arg: Value) -> Result<(), Break> {
        match func {
            Value::Closure(closure) => {
                self.state = State::Eval(closure.body, closure.env.push(arg));
            }
            Value::Continuation(captured) => {
                self.cont = self.cont.push_captured(&captured);
                self.state = State::Return(arg);
            }
            Value::Partial(partial) => match partial.as_ref() {
                Partial::Cons0 => {
                    self.state = State::Return(Value::Partial(Rc::new(Partial::Cons1(arg))));
                }
                Partial::Cons1(head) => {
                    let tail = expect_list(&arg).map_err(Break::Error)?;
                    self.state = State::Return(Value::List(List::cons(head.clone(), tail.clone())));
                }
                Partial::Extend0(label) => {
                    self.state =
                        State::Return(Value::Partial(Rc::new(Partial::Extend1(*label, arg))));
                }
                Partial::Extend1(label, val) => {
                    let res = self.do_extend(*label, val.clone(), arg)?;
                    self.state = State::Return(res);
                }
                Partial::Select0(label) => {
                    let res = self.do_select(*label, arg)?;
                    self.state = State::Return(res);
                }
                Partial::Overwrite0(label) => {
                    self.state =
                        State::Return(Value::Partial(Rc::new(Partial::Overwrite1(*label, arg))));
                }
                Partial::Overwrite1(label, val) => {
                    let res = self.do_overwrite(*label, val.clone(), arg)?;
                    self.state = State::Return(res);
                }
                Partial::Tag0(label) => {
                    self.state = State::Return(Value::tagged(*label, arg));
                }
                Partial::Case0(label) => {
                    self.state =
                        State::Return(Value::Partial(Rc::new(Partial::Case1(*label, arg))));
                }
                Partial::Case1(label, branch) => {
                    self.state = State::Return(Value::Partial(Rc::new(Partial::Case2(
                        *label,
                        branch.clone(),
                        arg,
                    ))));
                }
                Partial::Case2(label, branch, otherwise) => match &arg {
                    Value::Tagged(tagged) => {
                        if tagged.label == *label {
                            self.state = State::Apply(branch.clone(), tagged.value.clone());
                        } else {
                            self.state = State::Apply(otherwise.clone(), arg);
                        }
                    }
                    _ => {
                        return Err(Break::Error(EvalError::IncorrectTerm {
                            expected: "tagged value",
                        }));
                    }
                },
                Partial::NoCases0 => match &arg {
                    Value::Tagged(tagged) => {
                        return Err(Break::Error(EvalError::NoMatchingCase(
                            self.program.interner.resolve(tagged.label).to_string(),
                        )));
                    }
                    _ => {
                        return Err(Break::Error(EvalError::IncorrectTerm {
                            expected: "tagged value",
                        }));
                    }
                },
                Partial::Perform0(label) => {
                    self.do_perform(*label, arg)?;
                }
                Partial::Handle0(label) => {
                    self.state =
                        State::Return(Value::Partial(Rc::new(Partial::Handle1(*label, arg))));
                }
                Partial::Handle1(label, handler) => {
                    self.cont = self.cont.push(Frame::Handle {
                        label: *label,
                        handler: handler.clone(),
                    });
                    self.state = State::Apply(arg, Value::empty_record());
                }
                Partial::Fixed(f) => {
                    let fixed_val = Value::Partial(partial.clone());
                    self.cont = self.cont.push(Frame::ApplyToVal { arg });
                    self.state = State::Apply(f.clone(), fixed_val);
                }
                Partial::Builtin0(id) => {
                    if id.arity() == 1 {
                        self.apply_unary_builtin(*id, arg)?;
                    } else {
                        self.state =
                            State::Return(Value::Partial(Rc::new(Partial::Builtin1(*id, arg))));
                    }
                }
                Partial::Builtin1(id, a1) => {
                    if id.arity() == 2 {
                        let res = eval_builtin_2(*id, a1.clone(), arg, &self.program.interner)
                            .map_err(Break::Error)?;
                        self.state = State::Return(res);
                    } else {
                        self.state = State::Return(Value::Partial(Rc::new(Partial::Builtin2(
                            *id,
                            a1.clone(),
                            arg,
                        ))));
                    }
                }
                Partial::Builtin2(id, a1, a2) => match id {
                    BuiltinId::ListFold => {
                        let list = expect_list(a1).map_err(Break::Error)?.clone();
                        self.step_list_fold(list, a2.clone(), arg);
                    }
                    BuiltinId::BinaryFold => {
                        let bytes = expect_binary(a1).map_err(Break::Error)?.clone();
                        self.step_binary_fold(bytes, 0, a2.clone(), arg);
                    }
                    _ => {
                        let res = eval_builtin_3_pure(*id, a1.clone(), a2.clone(), arg)
                            .map_err(Break::Error)?;
                        self.state = State::Return(res);
                    }
                },
            },
            _ => {
                return Err(Break::Error(EvalError::IncorrectTerm {
                    expected: "function",
                }));
            }
        }
        Ok(())
    }

    fn apply_unary_builtin(&mut self, id: BuiltinId, arg: Value) -> Result<(), Break> {
        if id == BuiltinId::Fix {
            let recursive = Value::Partial(Rc::new(Partial::Fixed(arg.clone())));
            self.state = State::Apply(arg, recursive);
        } else {
            self.state = State::Return(
                eval_builtin_1(id, arg, &self.program.interner).map_err(Break::Error)?,
            );
        }
        Ok(())
    }

    fn step_list_fold(&mut self, list: List, acc: Value, func: Value) {
        match list.uncons() {
            Some((head, tail)) => {
                let head = head.clone();
                let tail = tail.clone();
                self.cont = self.cont.push(Frame::ListFold {
                    rest: tail,
                    func: func.clone(),
                });
                self.cont = self.cont.push(Frame::ApplyToVal { arg: acc });
                self.state = State::Apply(func, head);
            }
            None => {
                self.state = State::Return(acc);
            }
        }
    }

    fn step_binary_fold(&mut self, bytes: Rc<[u8]>, index: usize, acc: Value, func: Value) {
        if index < bytes.len() {
            let byte = Value::Integer(bytes[index] as i64);
            self.cont = self.cont.push(Frame::BinaryFold {
                bytes,
                index: index + 1,
                func: func.clone(),
            });
            self.cont = self.cont.push(Frame::ApplyToVal { arg: acc });
            self.state = State::Apply(func, byte);
        } else {
            self.state = State::Return(acc);
        }
    }

    fn do_perform(&mut self, label: Symbol, lift: Value) -> Result<(), Break> {
        let original = self.cont.clone();
        let mut search = original.clone();
        let mut len = 0;
        while let Some(frame) = search.pop() {
            len += 1;
            if let Frame::Handle {
                label: h_label,
                handler,
            } = frame
                && h_label == label
            {
                // Share the original segment, including the deep handler.
                let k = Value::Continuation(CapturedCont(Rc::new(ContSegment {
                    stack: original,
                    len,
                })));
                self.cont = search.push(Frame::ApplyToVal { arg: k });
                self.state = State::Apply(handler, lift);
                return Ok(());
            }
        }

        // Leave the original stack untouched when suspending for the host.
        self.state = State::Suspended;
        Err(Break::Effect {
            label: self.program.interner.resolve(label).to_string(),
            lift,
        })
    }

    fn do_select(&self, label: Symbol, rec_val: Value) -> Result<Value, Break> {
        match rec_val {
            Value::Record(rec) => rec.get(label).cloned().ok_or_else(|| {
                Break::Error(EvalError::MissingField(
                    self.program.interner.resolve(label).to_string(),
                ))
            }),
            _ => Err(Break::Error(EvalError::IncorrectTerm {
                expected: "record",
            })),
        }
    }

    fn do_extend(&self, label: Symbol, field_val: Value, rec_val: Value) -> Result<Value, Break> {
        match rec_val {
            Value::Record(rec) => Ok(Value::Record(Rc::new(rec.extend(label, field_val)))),
            _ => Err(Break::Error(EvalError::IncorrectTerm {
                expected: "record",
            })),
        }
    }

    fn do_overwrite(
        &self,
        label: Symbol,
        field_val: Value,
        rec_val: Value,
    ) -> Result<Value, Break> {
        match rec_val {
            Value::Record(rec) => rec
                .overwrite(label, field_val)
                .map(|r| Value::Record(Rc::new(r)))
                .ok_or_else(|| {
                    Break::Error(EvalError::MissingField(
                        self.program.interner.resolve(label).to_string(),
                    ))
                }),
            _ => Err(Break::Error(EvalError::IncorrectTerm {
                expected: "record",
            })),
        }
    }
}
