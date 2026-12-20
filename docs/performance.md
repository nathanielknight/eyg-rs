# Interpreter performance

Run from the workspace root on a quiet machine. Use the same Rust toolchain,
build flags and hardware for both revisions. Keep the benchmark inputs and
harnesses identical. When comparing against an older revision, bring the
benchmark changes to that revision first.

## Save a baseline

```sh
mkdir -p target
cargo bench --locked -p eyg-interpreter --bench interpreter -- --save-baseline before
cargo bench --locked -p eyg-interpreter --bench memory > target/before.tsv
```

## Compare after a change

```sh
cargo bench --locked -p eyg-interpreter --bench interpreter -- --baseline before
cargo bench --locked -p eyg-interpreter --bench memory > target/after.tsv
diff -u target/before.tsv target/after.tsv
```

Keep the same target directory between runs. Criterion reports time per
operation and confidence intervals for the change. Repeat small changes to
check for noise. Append a filter such as `effects_1000` after the baseline
name to focus Criterion on one case. For a quick correctness check run
`cargo bench -p eyg-interpreter --bench interpreter -- --test`.

The memory binary uses the dev dependency `allocation-counter` to count Rust
heap requests on the measuring thread. Each row covers one operation after
warmup. The timing binary and interpreter library don't install the counter.

| Column | What to look for |
| --- | --- |
| `allocations` | Number of allocation requests, including replacement buffers |
| `total_bytes` | Cumulative bytes requested, including short-lived allocations |
| `peak_bytes` | Maximum additional live bytes during the operation |
| `net_bytes` | Change in live bytes after dropping the result and temporary state |

These figures exclude stack space, allocator overhead and resident pages.
Inspect increases in total bytes even when the peak stays flat. A nonzero
net value warrants checking for retained state. The diff shows improvements
as well as regressions and exits with status 1 for either.

## Where to look

Both harnesses use the same programs and check the expected result before
measurement. Evaluation includes machine construction, running a pre-lowered
program and dropping the result. Input generation, JSON encoding and
correctness checks are outside the measurement.

* Compare `fix_1000` with `fix_10000`. Time and allocation traffic should
  grow with the countdown, while peak heap use should stay roughly constant
  for tail calls.
* Compare `list_sum_1000` with `binary_sum_1000`. Both add 1,000 ones with
  the same curried callback. The list case builds cons cells during evaluation
  and the binary case starts with a byte literal.
* Use the list sum as a control for `records_1000` (select and overwrite),
  `strings_1000` (repeated append) and `effects_1000` (handle and resume).
  All four build and fold the same list.
* `lower_list_sum_1000` measures lowering and dropping the program from an
  existing syntax tree. It excludes evaluation and JSON decoding.

## Larger suites

Set `EYG_SUITE` for either harness. The default is `small`. For example,
run these commands to check the larger cases quickly before collecting a
full baseline.

```sh
for suite in large invoice nbody; do
    EYG_SUITE=$suite cargo bench --locked -p eyg-interpreter --bench interpreter -- --quick
    EYG_SUITE=$suite cargo bench --locked -p eyg-interpreter --bench memory
done
```

Use the baseline commands above with the same environment variables on
both revisions and a separate TSV file per suite. For long-running cases
consider `--sample-size 10` in place of `--quick` for repeated measurements.

### Large

* Countdown reaches 100,000 steps. Records, strings and effects run 10,000
  iterations each. Both sums and list lowering use 100,000 elements.
* `multi_shot_10000` handles a choice inside each list-fold iteration. The
  handler resumes the same continuation with 1 and 2 and adds the results.
  This exercises 20,000 resumptions without exponential branching.
* `json_to_sum_100000` decodes a balanced JSON expression with 100,000
  integer leaves, lowers it, evaluates the sum and drops intermediate data.
  Only generation of the JSON string and the correctness check are excluded.

### Invoice and cache size

The host answers a `Rows` effect with a prebuilt persistent list of 500,000
distinct records. EYG reads both fields of every record and sums price
times quantity. A deterministic shuffle scatters record accesses across
the heap. The harness prints a lower bound for the input size on stderr.
The memory TSV measures **additional** heap use during evaluation, excluding
this retained input.

Compare sizes below and above the machine's last-level cache. For example,

```sh
for rows in 1000 100000 500000 1000000; do
    EYG_SUITE=invoice EYG_ROWS=$rows cargo bench --locked -p eyg-interpreter --bench interpreter -- --quick
done
```

Divide elapsed time by row count. Increase `EYG_ROWS` on machines with larger
caches. Size and timing alone cannot establish cache miss rates. Hardware
counters are needed to attribute a slowdown to misses. Cumulative allocated
bytes can be very high even for a tiny working set.

### N-body

`nbody_1000` advances 1,000 unit masses from deterministic 3D positions at
rest by one symplectic Euler step. EYG runs nested list folds, constructs
effect arguments, carries each acceleration vector and builds the output
list. Each step performs 1,000,000 `Gravity` calls (including zero self
contributions) and 1,000 `Advance` calls.

EYG lacks native floating-point arithmetic. The benchmark host uses `f64`
vectors encoded as little-endian binaries. It adds
`delta / (dot(delta, delta) + 0.001)^(3/2)` per pair, then updates velocity
and position with a time step of 0.01. Timing includes the effect boundary,
binary conversions and host arithmetic. An independent Rust reference
updates both bodies of each unordered pair and checks all 6,000 output
components before benchmarking. Use the invoice case for cache pressure,
since the simulation repeatedly visits a relatively small set of bodies.
