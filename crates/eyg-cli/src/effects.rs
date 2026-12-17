//! Standard host effects. The interpreter is accessed only through its public API.
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eyg_interpreter::{Handler, Interner, List, Record, Value};

const LABELS: &[&str] = &[
    "StandardOut",
    "StandardError",
    "StandardIn",
    "Env",
    "CWD",
    "Now",
    "Sleep",
    "Exit",
    "ReadFile",
    "WriteFile",
    "AppendFile",
    "DeleteFile",
    "MakeDirectory",
    "ReadDirectory",
];

#[derive(Debug)]
pub enum HostError {
    InvalidInput(&'static str),
    Io(io::Error),
    Exit(i64),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(expected) => {
                write!(f, "incorrect effect argument: expected {expected}")
            }
            Self::Io(err) => write!(f, "{err}"),
            Self::Exit(code) => write!(f, "exit {code}"),
        }
    }
}

pub fn prepare(interner: &mut Interner) {
    for label in ["Some", "None", "Directory", "File", "size", "name", "type"] {
        interner.intern(label);
    }
}

pub fn handlers(interner: &Interner) -> HashMap<String, StandardHandler<'_>> {
    LABELS
        .iter()
        .map(|&label| (label.to_owned(), StandardHandler { label, interner }))
        .collect()
}

pub struct StandardHandler<'a> {
    label: &'static str,
    interner: &'a Interner,
}

fn string(value: &Value) -> Result<&str, HostError> {
    match value {
        Value::String(s) => Ok(s),
        _ => Err(HostError::InvalidInput("string")),
    }
}
fn integer(value: &Value) -> Result<i64, HostError> {
    match value {
        Value::Integer(n) => Ok(*n),
        _ => Err(HostError::InvalidInput("integer")),
    }
}
fn unit(value: &Value) -> Result<(), HostError> {
    match value {
        Value::Record(r) if r.fields.is_empty() => Ok(()),
        _ => Err(HostError::InvalidInput("empty record")),
    }
}
fn text(value: impl Into<String>) -> Value {
    Value::String(Rc::from(value.into()))
}

impl StandardHandler<'_> {
    fn tag(&self, label: &str, value: Value) -> Value {
        Value::tagged(
            self.interner.lookup(label).expect("prepared effect symbol"),
            value,
        )
    }
    fn field<'a>(&self, value: &'a Value, name: &'static str) -> Result<&'a Value, HostError> {
        if let Value::Record(r) = value
            && let Some(label) = self.interner.lookup(name)
            && let Some(value) = r.get(label)
        {
            return Ok(value);
        }
        Err(HostError::InvalidInput(name))
    }
    fn result(&self, result: io::Result<Value>) -> Value {
        match result {
            Ok(v) => Value::ok(v, self.interner),
            Err(e) => {
                // Match the oracle's errno description, not Rust's appended OS code.
                let message = e.to_string();
                let description = message.split(" (os error ").next().unwrap_or(&message);
                self.tag("Error", text(description))
            }
        }
    }
}

impl Handler<HostError> for StandardHandler<'_> {
    fn handle(&mut self, lift: Value) -> Result<Value, HostError> {
        let empty = Value::empty_record;
        let result = match self.label {
            "StandardOut" => {
                io::stdout()
                    .write_all(string(&lift)?.as_bytes())
                    .map_err(HostError::Io)?;
                io::stdout().flush().map_err(HostError::Io)?;
                empty()
            }
            "StandardError" => {
                io::stderr()
                    .write_all(string(&lift)?.as_bytes())
                    .map_err(HostError::Io)?;
                empty()
            }
            "StandardIn" => {
                unit(&lift)?;
                let mut bytes = Vec::new();
                self.result(
                    io::stdin().read_to_end(&mut bytes).map(|_| {
                        Value::Binary(Rc::from(String::from_utf8_lossy(&bytes).as_bytes()))
                    }),
                )
            }
            "Env" => match std::env::var(string(&lift)?) {
                Ok(s) => self.tag("Some", text(s)),
                Err(_) => self.tag("None", empty()),
            },
            "CWD" => {
                unit(&lift)?;
                self.result(std::env::current_dir().map(|p| text(p.to_string_lossy())))
            }
            "Now" => {
                unit(&lift)?;
                let millis = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| HostError::InvalidInput("time after Unix epoch"))?
                    .as_millis();
                eyg_interpreter::builtins::checked_integer(millis as i128)
                    .map_err(|_| HostError::InvalidInput("safe integer timestamp"))?
            }
            "Sleep" => {
                let millis = integer(&lift)?;
                // Node/Bun timers clamp non-positive and overflowing delays to 1ms.
                let millis = if (1..=i32::MAX as i64).contains(&millis) {
                    millis as u64
                } else {
                    1
                };
                std::thread::sleep(Duration::from_millis(millis));
                empty()
            }
            "Exit" => return Err(HostError::Exit(integer(&lift)?)),
            "ReadFile" => {
                let path = string(self.field(&lift, "path")?)?;
                let offset = integer(self.field(&lift, "offset")?)?;
                let limit = integer(self.field(&lift, "limit")?)?;
                if offset < 0 || limit < 0 {
                    return Ok(self.tag("Error", text("Invalid argument")));
                }
                self.result((|| {
                    let mut file = File::open(path)?;
                    file.seek(SeekFrom::Start(offset as u64))?;
                    let mut bytes = Vec::new();
                    file.take(limit as u64).read_to_end(&mut bytes)?;
                    Ok(Value::Binary(Rc::from(bytes)))
                })())
            }
            "WriteFile" | "AppendFile" => {
                let path = string(self.field(&lift, "path")?)?;
                let Value::Binary(bytes) = self.field(&lift, "contents")? else {
                    return Err(HostError::InvalidInput("binary contents"));
                };
                let append = self.label == "AppendFile";
                self.result(
                    OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(!append)
                        .append(append)
                        .open(path)
                        .and_then(|mut file| file.write_all(bytes))
                        .map(|_| empty()),
                )
            }
            "DeleteFile" => self.result(fs::remove_file(string(&lift)?).map(|_| empty())),
            "MakeDirectory" => self.result(fs::create_dir_all(string(&lift)?).map(|_| empty())),
            "ReadDirectory" => {
                let result = fs::read_dir(string(&lift)?).map(|entries| {
                    let mut entries = entries
                        .filter_map(Result::ok)
                        .filter_map(|entry| {
                            let metadata = entry.metadata().ok()?;
                            let kind = if metadata.is_dir() {
                                self.tag("Directory", empty())
                            } else if metadata.is_file() {
                                let size = eyg_interpreter::builtins::checked_integer(
                                    metadata.len() as i128,
                                )
                                .ok()?;
                                self.tag(
                                    "File",
                                    Value::Record(Rc::new(
                                        Record::empty()
                                            .extend(self.interner.lookup("size").unwrap(), size),
                                    )),
                                )
                            } else {
                                return None;
                            };
                            Some((entry.file_name().to_string_lossy().into_owned(), kind))
                        })
                        .collect::<Vec<_>>();
                    entries.sort_by(|a, b| a.0.cmp(&b.0));
                    Value::List(List::from_vec(
                        entries
                            .into_iter()
                            .map(|(name, kind)| {
                                Value::Record(Rc::new(
                                    Record::empty()
                                        .extend(self.interner.lookup("name").unwrap(), text(name))
                                        .extend(self.interner.lookup("type").unwrap(), kind),
                                ))
                            })
                            .collect(),
                    ))
                });
                self.result(result)
            }
            _ => unreachable!("registered standard effect"),
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eyg_interpreter::{Program, run_with_handlers};
    use eyg_ir::Expr;

    fn run(label: &str, arg: Expr) -> Value {
        let expr = Expr::Apply {
            func: Box::new(Expr::Perform(label.into())),
            arg: Box::new(arg),
        };
        let mut program = Program::lower(&expr);
        prepare(&mut program.interner);
        run_with_handlers(&program, &mut handlers(&program.interner)).unwrap()
    }

    #[test]
    fn standard_effects_use_embedding_api() {
        let value = run("Env", Expr::String("__EYG_TEST_MISSING_482042__".into()));
        assert!(matches!(value, Value::Tagged(_)));
        assert!(matches!(run("Now", Expr::Empty), Value::Integer(n) if n > 0));
        assert!(matches!(run("Sleep", Expr::Integer(0)), Value::Record(_)));
        let value = run("CWD", Expr::Empty);
        let Value::Tagged(t) = value else {
            panic!("expected Ok")
        };
        assert!(
            matches!(&t.value, Value::String(p) if p.as_ref() == std::env::current_dir().unwrap().to_str().unwrap())
        );
    }

    #[test]
    fn file_effects_round_trip_and_validate_arguments() {
        let mut interner = Interner::new();
        prepare(&mut interner);
        let path_sym = interner.intern("path");
        let contents = interner.intern("contents");
        let offset = interner.intern("offset");
        let limit = interner.intern("limit");
        let dir = std::env::temp_dir().join(format!("eyg-effects-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.join("data").to_str().unwrap().to_owned();
        let mut handlers = handlers(&interner);
        let request = |fields: Vec<_>| {
            Value::Record(Rc::new(
                fields
                    .into_iter()
                    .fold(Record::empty(), |r, (k, v)| r.extend(k, v)),
            ))
        };
        for (effect, bytes) in [
            ("WriteFile", b"abc".as_slice()),
            ("AppendFile", b"def".as_slice()),
        ] {
            let reply = handlers
                .get_mut(effect)
                .unwrap()
                .handle(request(vec![
                    (path_sym, text(&path)),
                    (contents, Value::Binary(Rc::from(bytes))),
                ]))
                .unwrap();
            assert!(reply.equals(&Value::ok(Value::empty_record(), &interner)));
        }
        let reply = handlers
            .get_mut("ReadFile")
            .unwrap()
            .handle(request(vec![
                (path_sym, text(&path)),
                (offset, Value::Integer(2)),
                (limit, Value::Integer(2)),
            ]))
            .unwrap();
        assert!(reply.equals(&Value::ok(
            Value::Binary(Rc::from(b"cd".as_slice())),
            &interner
        )));
        let reply = handlers
            .get_mut("ReadFile")
            .unwrap()
            .handle(request(vec![
                (path_sym, text(&path)),
                (offset, Value::Integer(-1)),
                (limit, Value::Integer(2)),
            ]))
            .unwrap();
        assert!(reply.equals(&Value::tagged(
            interner.well_known.error,
            text("Invalid argument")
        )));
        assert!(
            handlers
                .get_mut("WriteFile")
                .unwrap()
                .handle(Value::Integer(1))
                .is_err()
        );
        assert!(
            handlers
                .get_mut("DeleteFile")
                .unwrap()
                .handle(text(&path))
                .unwrap()
                .equals(&Value::ok(Value::empty_record(), &interner))
        );
        let missing = handlers
            .get_mut("ReadFile")
            .unwrap()
            .handle(request(vec![
                (path_sym, text(&path)),
                (offset, Value::Integer(0)),
                (limit, Value::Integer(1)),
            ]))
            .unwrap();
        assert!(missing.equals(&Value::tagged(
            interner.well_known.error,
            text("No such file or directory")
        )));
    }
}
