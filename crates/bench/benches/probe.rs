use std::hint::black_box;

use baselines::HashbrownCsrTable;
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use join_table::{JoinTable, Match};
use unchained::UnchainedTable;

// DataFusion's benchmarks and CLI use mimalloc. It also keeps where the tables land in memory
// independent of what datagen freed before, which with glibc decided how much of them got huge
// pages.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Probe keys per `probe` call: DataFusion's default `batch_size`, the rows in a record batch.
const BATCH_SIZE: usize = 8192;

fn probe(c: &mut Criterion) {
    let keys = datagen::unique_keys(500_000, 1_000_000, 0.1, 12873);
    let mut out: Vec<Match> = Vec::new();

    let mut group = c.benchmark_group("probe");
    group.throughput(Throughput::Elements(keys.probe.len() as u64));

    group.bench_function("unchained", |b| {
        let unchained = UnchainedTable::build(&keys.build);
        b.iter(|| {
            for chunk in keys.probe.chunks(BATCH_SIZE) {
                unchained.probe(black_box(chunk), &mut out);
                black_box(&out);
            }
        })
    });
    group.bench_function("hashbrown", |b| {
        let hashbrown = HashbrownCsrTable::build(&keys.build);
        b.iter(|| {
            for chunk in keys.probe.chunks(BATCH_SIZE) {
                hashbrown.probe(black_box(chunk), &mut out);
                black_box(&out);
            }
        })
    });
    group.finish();
}

criterion_group!(benches, probe);
criterion_main!(benches);
