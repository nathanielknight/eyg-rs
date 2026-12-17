#![forbid(unsafe_code)]

pub mod builtins;
pub mod error;
pub mod intern;
pub mod lower;
pub mod machine;
pub mod value;

use std::collections::HashMap;

pub use error::{Break, EvalError};
pub use intern::{Interner, Symbol};
pub use lower::{BuiltinId, Node, NodeId, Program};
pub use machine::Machine;
pub use value::{List, Record, Value};

pub trait Handler<HostError> {
    fn handle(&mut self, lift: Value) -> Result<Value, HostError>;
}

impl<F, HostError> Handler<HostError> for F
where
    F: FnMut(Value) -> Result<Value, HostError>,
{
    fn handle(&mut self, lift: Value) -> Result<Value, HostError> {
        (self)(lift)
    }
}

#[derive(Debug)]
pub enum RunError<HostError> {
    Break(Break),
    Host(HostError),
}

/// Run a lowered `Program` to completion, dispatching unhandled effects to `handlers`.
pub fn run_with_handlers<H, HostError>(
    program: &Program,
    handlers: &mut HashMap<String, H>,
) -> Result<Value, RunError<HostError>>
where
    H: Handler<HostError>,
{
    let mut machine = Machine::new(program);
    let mut res = machine.run();
    loop {
        match res {
            Ok(val) => return Ok(val),
            Err(Break::Effect { label, lift }) => {
                if let Some(handler) = handlers.get_mut(&label) {
                    let reply = handler.handle(lift).map_err(RunError::Host)?;
                    res = machine.resume(reply);
                } else {
                    return Err(RunError::Break(Break::Effect { label, lift }));
                }
            }
            Err(other) => return Err(RunError::Break(other)),
        }
    }
}
