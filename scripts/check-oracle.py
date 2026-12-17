#!/usr/bin/env python3
"""Differential smoke checks; not a replacement for the missing spec suites.

Run after `cargo build -p eyg-cli`. Requires the pinned eyg v0.1.0 on PATH.
"""
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ORACLE = os.environ.get("EYG_ORACLE", "eyg")
RUST = os.environ.get("EYG_RS", str(ROOT / "target/debug/eyg-rs"))


def run(args, input=None):
    return subprocess.run(args, input=input, text=True, capture_output=True, timeout=15, cwd=ROOT)


def ir(source):
    parsed = run([ORACLE, "parse", "-c", source])
    assert parsed.returncode == 0, parsed.stderr
    return parsed.stdout


version = run([ORACLE, "--version"])
assert version.returncode == 0 and version.stdout.strip() == "eyg v0.1.0", version
cases = [
    ('!fix((f) -> { 42 })', '42'),
    ('!int_add(9007199254740990, 1)', '9007199254740991'),
    ('!int_divide(-7, 2)', 'Ok(-3)'),
    ('!int_divide(1, 0)', 'Error({})'),
    ('!int_parse("12x")', 'Error({})'),
    ('!int_parse("+12")', 'Ok(12)'),
    ('!int_parse(" 12")', 'Error({})'),
    ('!string_length("👨‍👩‍👧‍👦")', '1'),
    ('!string_split("abc", "")', '{head: "a", tail: ["b", "c"]}'),
    ('!string_replace("abc", "", "-")', '"-a-b-c-"'),
    ('!string_uppercase("straße")', '"STRASSE"'),
    ('!list_fold([1,2], 10, (x) -> { (y) -> { !int_subtract(x,y) } })', '11'),
    ('!binary_fold(!binary_from_integers([1,2]), 10, (x) -> { (y) -> { !int_subtract(x,y) } })', '11'),
    ('handle Foo ((v) -> { (k) -> { !int_add(k(v), k(!int_multiply(v, 10))) } }) ((_) -> { !int_add(perform Foo(2), perform Foo(3)) })', '110'),
]
for source, expected in cases:
    comparison = f'!equal({source}, {expected})'
    oracle = run([ORACLE, "eval", "-c", comparison])
    actual = run([RUST, "eval", "-"], ir(comparison))
    assert oracle.returncode == 0 and oracle.stdout.strip() == 'True({})', (source, oracle.stderr, oracle.stdout)
    assert actual.returncode == 0, (source, actual.stderr)
    assert json.loads(actual.stdout) == {"tagged": {"label": "True", "value": {"record": {}}}}, (source, actual.stdout)

errors = [
    '!int_add(9007199254740991, 1)',
    '!int_subtract(-9007199254740991, 1)',
    '!int_multiply(9007199254740991, 2)',
    '!int_parse("9007199254740992")',
    '!int_parse("99999999999999999999999999999999999999999999999999")',
]
for source in errors:
    oracle = run([ORACLE, "eval", "-c", source])
    actual = run([RUST, "eval", "-"], ir(source))
    assert oracle.returncode != 0 and "integer out of range" in oracle.stderr, oracle
    assert actual.returncode != 0 and "integer out of range" in actual.stderr, actual

for source in ['perform StandardOut("hello")', 'perform StandardError("warning")', 'perform Exit(7)']:
    oracle = run([ORACLE, "run", "-c", source])
    actual = run([RUST, "run", "-"], ir(source))
    assert (actual.returncode, actual.stdout, actual.stderr) == (oracle.returncode, oracle.stdout, oracle.stderr), (source, oracle, actual)
print(f"Passed {len(cases) + len(errors) + 3} oracle differential checks.")
