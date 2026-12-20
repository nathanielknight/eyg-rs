#![forbid(unsafe_code)]

pub mod ast;
pub mod decode;

/// Encode binary data as a DAG-JSON bytes object.
pub fn encode_bytes(bytes: &[u8]) -> serde_json::Value {
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    serde_json::json!({"/": {"bytes": STANDARD_NO_PAD.encode(bytes)}})
}

pub use ast::Expr;
pub use decode::{DecodeError, decode_json, decode_json_value};
