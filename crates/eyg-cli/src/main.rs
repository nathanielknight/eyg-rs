#![forbid(unsafe_code)]

use std::io::{self, Read};
use std::process::ExitCode;

use eyg_interpreter::{Break, Machine, Program, RunError, run_with_handlers};

mod effects;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 || !matches!(args[1].as_str(), "eval" | "run") {
        eprintln!("usage: eyg-rs <eval|run> <IR.json|->");
        return ExitCode::from(2);
    }

    let input = if args[2] == "-" {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input).map(|_| input)
    } else {
        std::fs::read_to_string(&args[2])
    };
    let input = match input {
        Ok(input) => input,
        Err(err) => {
            eprintln!("failed to read IR: {err}");
            return ExitCode::from(1);
        }
    };

    let expr = match eyg_ir::decode_json(&input) {
        Ok(expr) => expr,
        Err(err) => {
            eprintln!("decode error: {err}");
            return ExitCode::from(1);
        }
    };

    let mut program = Program::lower(&expr);
    let result = if args[1] == "run" {
        effects::prepare(&mut program.interner);
        run_with_handlers(&program, &mut effects::handlers(&program.interner))
    } else {
        Machine::new(&program).run().map_err(RunError::Break)
    };
    let result = match result {
        Ok(value) => Ok(value),
        Err(RunError::Break(reason)) => Err(reason),
        Err(RunError::Host(effects::HostError::Exit(code))) => return ExitCode::from(code as u8),
        Err(RunError::Host(err)) => {
            eprintln!("host error: {err}");
            return ExitCode::from(1);
        }
    };
    match result {
        Ok(val) => {
            if args[1] == "eval" {
                println!("{}", val.to_spec_json_string(&program.interner));
            }
            ExitCode::SUCCESS
        }
        Err(Break::Effect { label, lift }) => {
            eprintln!(
                "unhandled effect {label}({})",
                lift.to_spec_json_string(&program.interner)
            );
            ExitCode::from(1)
        }
        Err(Break::UnresolvedReference(cid)) => {
            eprintln!("unresolved reference: {cid}");
            ExitCode::from(1)
        }
        Err(Break::UnresolvedRelease { package, release }) => {
            eprintln!("unresolved release: @{package} ({release:?})");
            ExitCode::from(1)
        }
        Err(Break::Error(err)) => {
            eprintln!("runtime error: {err}");
            ExitCode::from(1)
        }
    }
}
