# Interpreter review follow-up

## Oracle findings

The installed `eyg v0.1.0` oracle rejects integer results outside ±(2^53−1),
rather than returning arbitrary JS-number arithmetic results. Examples:

- `!int_multiply(9007199254740991, 2)` → integer out of range
- `!int_parse("9007199254740992")` → integer out of range
- `!int_parse("12x")` → `Error({})`
- `!fix((f) -> { 42 })` → `42` (not a delayed partial)
- `!fixed((f) -> { 42 })` → a partial application

Arithmetic uses wide intermediate calculations and checks the safe range.
`fix` is evaluated by the machine; `fixed` retains delayed application.
Lowering uses an explicit work stack. Captured continuations share a persistent
stack plus a logical length; resumption installs a segment in constant time.
Handler lookup still walks the stack, and consuming a shared segment has
bookkeeping costs; no claim of constant-time effect dispatch is intended.

## Completed follow-up

### Runtime-value stack safety

- Structural equality uses a worklist, including partial applications.
- Runtime destruction drains ownership edges iteratively across tags, records,
  list heads/tails, partial applications, closure environments, and continuation
  frames/segments. Shared `Rc` payloads remain intact until their last owner drops.
- Spec JSON construction is iterative. `Value::to_spec_json_string` also handles
  serialization and temporary cleanup without native recursion; the CLI uses it.
- Tests cover 100,000-level mixed data, partials, captured environments, and
  nested continuation segments, including shared ownership and unequal leaves.

**Embedding caveat:** `to_spec_json` still returns the third-party
`serde_json::Value` type. Its ordinary serialization, cloning, equality, and
Drop are recursive. For deep results, use `to_spec_json_string`, or dispose of a
returned JSON tree using `eyg_interpreter::value::drop_spec_json`. Derived Debug
formatting is not a stack-safe rendering API; use the spec-string encoder for
untrusted deep values.

### Standard CLI effects

The oracle documents `eval` as side-effect-free and provides `run` for effects.
Accordingly, `eyg-rs eval <IR.json|->` stays pure, while
`eyg-rs run <IR.json|->` enables these confirmed effects through
`run_with_handlers` and public `Handler` implementations:

| Effect | Lift | Reply |
|---|---|---|
| StandardOut / StandardError | string | `{}` (writes without adding newline) |
| StandardIn | `{}` | `Ok(binary)` / `Error(string)` |
| Env | string | `Some(string)` / `None({})` |
| CWD | `{}` | `Ok(string)` / `Error(string)` |
| Now | `{}` | Unix timestamp in milliseconds |
| Sleep | integer milliseconds | `{}` |
| Exit | integer | terminates without resuming |
| ReadFile | `{path: string, offset: int, limit: int}` | `Ok(binary)` / `Error(string)` |
| WriteFile / AppendFile | `{path: string, contents: binary}` | `Ok({})` / `Error(string)` |
| DeleteFile / MakeDirectory | string path | `Ok({})` / `Error(string)` |
| ReadDirectory | string path | `Ok(list)` / `Error(string)` |

ReadDirectory entries are sorted by name and contain `name` and `type` fields;
`type` is `Directory({})` or `File({size: integer})`. MakeDirectory creates
missing parents and succeeds for an existing directory. Negative read offsets
or limits return `Error("Invalid argument")`. StandardIn follows the oracle's
UTF-8 replacement decoding before converting input back to binary. Sleep follows
Node/Bun's clamping of non-positive or >32-bit delays to 1ms (without warnings).

`run` does not print the final value, so StandardOut remains uncontaminated.
Paths resolve relative to the process working directory; this is an explicit
IR-host convention, not the oracle's source-module origin resolver.
If IR is read from stdin, StandardIn sees EOF; use an IR file to leave stdin
available to the program. `run` is **not sandboxed**: it can read environment
variables and read/write files with the caller's permissions. Use pure `eval`
or a restricted embedding host for untrusted programs.

Contracts were checked against the installed oracle, including its bundled
standard effect interfaces, and with live probes. Tests cover handler dispatch,
file round trips and errors, argument validation, process output/exit status,
and stdin ownership/UTF-8 behavior.

### Benchmarks and differential checks

Criterion benchmarks now cover 10,000-step `fix` recursion and 1,000-step record,
string-building, and deep-handler workloads. Each workload checks its result
before timing. Only evaluation is timed (plus result destruction); IR decoding
and lowering are outside the measurement. Criterion is an architecture-approved
dev dependency, with default features disabled.

```sh
cargo test --workspace
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo build -p eyg-cli
python3 scripts/check-oracle.py
cargo bench -p eyg-interpreter --bench interpreter
```

The differential script checks the pinned oracle version and runs 22 cases,
covering arithmetic boundaries, fixed points, strings, folds, deep multi-shot
handlers, and CLI stdout/stderr/exit. It fails explicitly if the oracle is absent
or disagrees; these smoke checks are not a full conformance suite.

A short VM smoke benchmark (10 samples, 0.1s warmup, 0.2s requested measurement)
produced approximate median estimates: fix 23.4ms, records 1.98ms, strings 1.61ms,
effects 13.5ms. These are not stable performance baselines. Run the default
longer benchmark before making optimization decisions. Criterion writes reports
under `target/criterion`; no performance gates or CI configuration were changed.

## Upstream spec checks

Run from the repository root. The checkout stays in the ignored `tmp/` directory.

```sh
./scripts/fetch-specs.sh
cargo run --locked -p eyg-interpreter --example check_specs -- tmp/eyg-lang/spec
```

This revision has 107 evaluation cases. The runner compares results and breaks,
checks each effect label and payload in order, and resumes with the supplied reply.
It also decodes all 21 IR inputs. CID hashing remains deferred per `ARCHITECTURE.md`.

Binary results use DAG-JSON objects such as `{"binary":{"/":{"bytes":"/w"}}}`.
The decoder also accepts legacy byte arrays. The new `base64` dependency provides
standard unpadded encoding and strict decoding, including validation of unused
bits in the last character.

## Still outstanding / blocked

- The oracle's broader computer harness also contains Random, Flip, DecodeJSON,
  EYGParse, Fetch, CreateKey, Hash, and Sign. These remain unhandled rather than
  providing guessed semantics. Network/crypto implementations need dependency
  review; parsing and other effect contracts need their own coverage. Abort also
  remains an unhandled break, as in the oracle computer harness.
- OS-specific error strings and non-UTF-8 filesystem/environment behavior need
  cross-platform differential coverage. The current checks target this Linux VM.
- CI benchmark artifact collection is not installed: architecture instructions
  prohibit changing CI configuration in this task. The benchmark command and
  report directory above are ready for an authorized CI integration.
