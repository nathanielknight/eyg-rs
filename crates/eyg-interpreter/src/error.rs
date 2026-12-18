use thiserror::Error;

use crate::value::Value;

#[derive(Debug, Clone, Error)]
pub enum EvalError {
    #[error("integer out of range")]
    IntegerOutOfRange,
    #[error("undefined variable: {0}")]
    UndefinedVariable(String),
    #[error("undefined builtin: {0}")]
    UndefinedBuiltin(String),
    #[error("incorrect term: expected {expected}")]
    IncorrectTerm { expected: &'static str },
    #[error("missing field: {0}")]
    MissingField(String),
    #[error("no matching case for tag: {0}")]
    NoMatchingCase(String),
    #[error("vacant expression (todo)")]
    Vacant,
}

#[derive(Debug, Clone)]
pub enum Break {
    Effect {
        label: String,
        lift: Value,
    },
    UnresolvedReference(String),
    UnresolvedRelease {
        package: String,
        release: Option<i64>,
    },
    Error(EvalError),
}
