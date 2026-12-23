use std::hint::black_box;

use baselines::HashbrownCsrTable;
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use join_table::{JoinTable, Match};
use unchained::UnchainedTable;

fn probe(c: &mut Criterion) {
    let keys = datagen::unique_keys(500_000, 1_000_000, 0.1, 12873);
    let mut out: Vec<Match> = Vec::new();
    let unchained = UnchainedTable::build(&keys.build);
    let hashbrown = HashbrownCsrTable::build(&keys.build);

    let mut group = c.benchmark_group("probe");
    group.throughput(Throughput::Elements(keys.probe.len() as u64));

    group.bench_function("unchained", |b| {
        b.iter(|| {
            unchained.probe(black_box(&keys.probe), &mut out);
            black_box(&out);
        })
    });
    group.bench_function("hashbrown", |b| {
        b.iter(|| {
            hashbrown.probe(black_box(&keys.probe), &mut out);
            black_box(&out);
        })
    });
    group.finish();
}

criterion_group!(benches, probe);
criterion_main!(benches);
