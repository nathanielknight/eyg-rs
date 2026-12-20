use std::fmt;

use serde::de::{self, Deserialize, DeserializeSeed, Deserializer, MapAccess, Visitor};
use thiserror::Error;

use crate::ast::Expr;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unknown IR node tag: {0}")]
    UnknownTag(String),
    #[error("missing required field `{field}` for node `{tag}`")]
    MissingField { tag: String, field: &'static str },
    #[error("invalid field `{field}` for node `{tag}`: {message}")]
    InvalidField {
        tag: String,
        field: &'static str,
        message: String,
    },
}

/// Decode an EYG IR JSON string into an `Expr`.
///
/// Disables `serde_json`'s recursion limit and uses `serde_stacker` so
/// arbitrarily deep trees (e.g. 100,000+ levels) decode without stack overflow.
pub fn decode_json(input: &str) -> Result<Expr, DecodeError> {
    let mut de = serde_json::Deserializer::from_str(input);
    de.disable_recursion_limit();
    let stacker = serde_stacker::Deserializer::new(&mut de);
    let expr = ExprSeed.deserialize(stacker).map_err(map_serde_err)?;
    de.end().map_err(DecodeError::Json)?;
    Ok(expr)
}

/// Decode an EYG IR `serde_json::Value` into an `Expr`.
pub fn decode_json_value(value: &serde_json::Value) -> Result<Expr, DecodeError> {
    let stacker = serde_stacker::Deserializer::new(value);
    ExprSeed.deserialize(stacker).map_err(map_serde_err)
}

fn map_serde_err(err: serde_json::Error) -> DecodeError {
    let msg = err.to_string();
    if let Some(rest) = msg.strip_prefix("UNKNOWN_TAG:") {
        let tag = rest.split(" at line ").next().unwrap_or(rest);
        return DecodeError::UnknownTag(tag.to_string());
    }
    DecodeError::Json(err)
}

struct ExprSeed;

impl<'de> DeserializeSeed<'de> for ExprSeed {
    type Value = Expr;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(ExprVisitor)
    }
}

impl<'de> Deserialize<'de> for Expr {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        ExprSeed.deserialize(deserializer)
    }
}

struct ExprVisitor;

impl<'de> Visitor<'de> for ExprVisitor {
    type Value = Expr;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an EYG IR node JSON object")
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let first = map.next_key()?;
        ExprVisitor::decode_node(map, first)
    }
}

impl ExprVisitor {
    fn decode_node<'de, A: MapAccess<'de>>(
        mut map: A,
        first: Option<String>,
    ) -> Result<Expr, A::Error> {
        let mut tag: Option<String> = None;
        let mut label_str: Option<String> = None;
        let mut label_link: Option<String> = None;
        let mut body: Option<Box<Expr>> = None;
        let mut func: Option<Box<Expr>> = None;
        let mut arg: Option<Box<Expr>> = None;
        let mut value_expr: Option<Box<Expr>> = None;
        let mut value_int: Option<i64> = None;
        let mut value_str: Option<String> = None;
        let mut value_bytes: Option<Vec<u8>> = None;
        let mut then_expr: Option<Box<Expr>> = None;
        let mut package: Option<String> = None;
        let mut release: Option<i64> = None;

        let mut next = first;
        while let Some(key) = next {
            match key.as_str() {
                "0" => {
                    tag = Some(map.next_value::<String>()?);
                }
                "l" => {
                    let v = map.next_value::<LabelOrLink>()?;
                    match v {
                        LabelOrLink::Str(s) => label_str = Some(s),
                        LabelOrLink::Link(s) => label_link = Some(s),
                    }
                }
                "b" => {
                    body = Some(Box::new(map.next_value_seed(ExprSeed)?));
                }
                "f" => {
                    func = Some(Box::new(map.next_value_seed(ExprSeed)?));
                }
                "a" => {
                    arg = Some(Box::new(map.next_value_seed(ExprSeed)?));
                }
                "t" => {
                    then_expr = Some(Box::new(map.next_value_seed(ExprSeed)?));
                }
                "v" => match map.next_value::<VField>()? {
                    VField::Expr(e) => value_expr = Some(e),
                    VField::Int(n) => value_int = Some(n),
                    VField::Str(s) => value_str = Some(s),
                    VField::Bytes(b) => value_bytes = Some(b),
                },
                "p" => {
                    package = Some(map.next_value::<String>()?);
                }
                "r" => {
                    release = Some(map.next_value::<i64>()?);
                }
                _ => {
                    let _: de::IgnoredAny = map.next_value()?;
                }
            }
            next = map.next_key()?;
        }

        let tag = tag.ok_or_else(|| de::Error::missing_field("0"))?;
        match tag.as_str() {
            "v" => Ok(Expr::Variable(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "f" => Ok(Expr::Lambda {
                param: label_str.ok_or_else(|| de::Error::missing_field("l"))?,
                body: body.ok_or_else(|| de::Error::missing_field("b"))?,
            }),
            "a" => Ok(Expr::Apply {
                func: func.ok_or_else(|| de::Error::missing_field("f"))?,
                arg: arg.ok_or_else(|| de::Error::missing_field("a"))?,
            }),
            "l" => Ok(Expr::Let {
                name: label_str.ok_or_else(|| de::Error::missing_field("l"))?,
                value: value_expr.ok_or_else(|| de::Error::missing_field("v"))?,
                then: then_expr.ok_or_else(|| de::Error::missing_field("t"))?,
            }),
            "i" => Ok(Expr::Integer(
                value_int.ok_or_else(|| de::Error::missing_field("v"))?,
            )),
            "s" => Ok(Expr::String(
                value_str.ok_or_else(|| de::Error::missing_field("v"))?,
            )),
            "x" => {
                if let Some(bytes) = value_bytes {
                    Ok(Expr::Binary(bytes))
                } else {
                    Err(de::Error::missing_field("v"))
                }
            }
            "b" => Ok(Expr::Builtin(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "ta" => Ok(Expr::Tail),
            "c" => Ok(Expr::Cons),
            "u" => Ok(Expr::Empty),
            "e" => Ok(Expr::Extend(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "g" => Ok(Expr::Select(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "o" => Ok(Expr::Overwrite(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "t" => Ok(Expr::Tag(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "m" => Ok(Expr::Case(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "n" => Ok(Expr::NoCases),
            "p" => Ok(Expr::Perform(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "h" => Ok(Expr::Handle(
                label_str.ok_or_else(|| de::Error::missing_field("l"))?,
            )),
            "z" => Ok(Expr::Vacant),
            "#" => {
                let cid = label_link
                    .or(label_str)
                    .ok_or_else(|| de::Error::missing_field("l"))?;
                Ok(Expr::Reference(cid))
            }
            "@" => Ok(Expr::Release {
                package: package.ok_or_else(|| de::Error::missing_field("p"))?,
                release,
                cid: label_link,
            }),
            other => Err(de::Error::custom(format!("UNKNOWN_TAG:{other}"))),
        }
    }
}

enum LabelOrLink {
    Str(String),
    Link(String),
}

impl<'de> Deserialize<'de> for LabelOrLink {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = LabelOrLink;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string label or DAG-JSON link object {\"/\": \"...\"}")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(LabelOrLink::Str(v.to_string()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(LabelOrLink::Str(v))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut cid: Option<String> = None;
                while let Some(k) = map.next_key::<String>()? {
                    if k == "/" {
                        cid = Some(map.next_value()?);
                    } else {
                        let _: de::IgnoredAny = map.next_value()?;
                    }
                }
                cid.map(LabelOrLink::Link)
                    .ok_or_else(|| de::Error::missing_field("/"))
            }
        }
        deserializer.deserialize_any(V)
    }
}

enum VField {
    Expr(Box<Expr>),
    Int(i64),
    Str(String),
    Bytes(Vec<u8>),
}

impl<'de> Deserialize<'de> for VField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = VField;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an integer, string, byte array, or nested IR node")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(VField::Int(v))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                i64::try_from(v)
                    .map(VField::Int)
                    .map_err(|_| de::Error::custom("integer out of i64 range"))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(VField::Str(v.to_string()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(VField::Str(v))
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut bytes = Vec::new();
                while let Some(b) = seq.next_element::<u8>()? {
                    bytes.push(b);
                }
                Ok(VField::Bytes(bytes))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                // A let binding and a binary both use an object under "v".
                // Dispatch on the reserved DAG-JSON key without buffering the subtree.
                let first = map.next_key::<String>()?;
                if first.as_deref() == Some("/") {
                    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};

                    #[derive(serde::Deserialize)]
                    #[serde(deny_unknown_fields)]
                    struct Bytes {
                        bytes: String,
                    }

                    let data = map.next_value::<Bytes>()?;
                    if map.next_key::<de::IgnoredAny>()?.is_some() {
                        return Err(de::Error::custom("unexpected field in DAG-JSON bytes"));
                    }
                    return STANDARD_NO_PAD
                        .decode(data.bytes)
                        .map(VField::Bytes)
                        .map_err(de::Error::custom);
                }
                let expr = ExprVisitor::decode_node(map, first)?;
                Ok(VField::Expr(Box::new(expr)))
            }
        }
        deserializer.deserialize_any(V)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_unknown_tag_names_tag() {
        let err = decode_json(r#"{"0":"bogus"}"#).unwrap_err();
        match err {
            DecodeError::UnknownTag(t) => assert_eq!(t, "bogus"),
            other => panic!("expected UnknownTag, got {other:?}"),
        }
    }

    #[test]
    fn decode_dag_bytes() {
        for invalid in ["/w==", "a", "!!", "/x"] {
            let node = serde_json::json!({"0":"x","v":{"/":{"bytes":invalid}}});
            assert!(decode_json_value(&node).is_err());
        }
        assert_eq!(
            decode_json(r#"{"0":"x","v":[255]}"#).unwrap(),
            Expr::Binary(vec![255])
        );
    }

    #[test]
    fn decode_reference_and_release() {
        let linked = decode_json(r#"{"0":"@","p":"std","r":2,"l":{"/":"abc"}}"#).unwrap();
        assert!(matches!(&linked, Expr::Release {cid: Some(cid), ..} if cid == "abc"));
        let e = decode_json(r##"{"0":"#","l":{"/":"bafyreig123"}}"##).unwrap();
        assert_eq!(e, Expr::Reference("bafyreig123".into()));

        let e = decode_json(r#"{"0":"@","p":"std","r":2}"#).unwrap();
        assert_eq!(
            e,
            Expr::Release {
                package: "std".into(),
                release: Some(2),
                cid: None,
            }
        );
    }

    #[test]
    fn decode_and_drop_100k_deep_expression() {
        let depth = 100_000;
        let mut json = String::with_capacity(depth * 24 + 16);
        for _ in 0..depth {
            json.push_str(r#"{"0":"f","l":"x","b":"#);
        }
        json.push_str(r#"{"0":"v","l":"x"}"#);
        for _ in 0..depth {
            json.push('}');
        }

        let expr = decode_json(&json).expect("100k-deep decode should succeed");
        drop(expr); // Must not overflow the stack!
    }
}
