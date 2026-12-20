#![forbid(unsafe_code)]

mod workloads;

use criterion::{Criterion, criterion_group, criterion_main};

fn benchmarks(c: &mut Criterion) {
    workloads::for_each(|name, run| {
        c.bench_function(name, |b| b.iter(run));
    });
}

criterion_group!(benches, benchmarks);
criterion_main!(benches);
