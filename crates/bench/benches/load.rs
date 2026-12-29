use std::hint::black_box;

use baselines::{HashbrownCsrHalfLoadTable, HashbrownCsrTable};
use criterion::{
    AxisScale, BatchSize, BenchmarkGroup, BenchmarkId, Criterion, PlotConfiguration, Throughput,
    criterion_group, criterion_main, measurement::WallTime,
};
use datagen::JoinKeys;
use join_table::{JoinTable, Match};
use unchained::UnchainedTable;

// The same allocator as the probe bench, see there.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Unique build keys per table, chosen by the load factor they give hashbrown. The first four share
/// 131,072 buckets, at 46%, 66%, 76% and 87% load. 3.6M and 28M are at 86% and 83%, with control
/// bytes that fit in L3 and that do not. `hashbrown-2x` halves each of these.
const BUILD_SIZES: [usize; 6] = [60_000, 86_000, 100_000, 114_000, 3_600_000, 28_000_000];

/// Shares of the probe keys that are build keys.
const HIT_RATES: [f64; 3] = [0.01, 0.1, 1.0];

/// Probe keys per iteration, the elements the throughput counts.
const PROBE_SIZE: usize = 1_000_000;

/// Seed for `datagen`, so every run probes the same keys.
const SEED: u64 = 12873;

/// Probe keys per `probe` call: DataFusion's default `batch_size`, the rows in a record batch.
const BATCH_SIZE: usize = 8192;

/// Whether hashbrown gets faster with twice the capacity, compared to unchained.
fn load_probe(c: &mut Criterion) {
    for hit_rate in HIT_RATES {
        let mut group = c.benchmark_group(format!("load-hit-{hit_rate}"));
        group.throughput(Throughput::Elements(PROBE_SIZE as u64));
        group.plot_config(PlotConfiguration::default().summary_scale(AxisScale::Logarithmic));
        for size in BUILD_SIZES {
            let keys = datagen::unique_keys(size, PROBE_SIZE, hit_rate, SEED);
            bench_probe::<UnchainedTable>(&mut group, "unchained", size, &keys);
            bench_probe::<HashbrownCsrTable>(&mut group, "hashbrown", size, &keys);
            bench_probe::<HashbrownCsrHalfLoadTable>(&mut group, "hashbrown-2x", size, &keys);
        }
        group.finish();
    }
}

/// What the larger table costs to build.
fn load_build(c: &mut Criterion) {
    let mut group = c.benchmark_group("load-build");
    group.sample_size(10);
    group.plot_config(PlotConfiguration::default().summary_scale(AxisScale::Logarithmic));
    for size in BUILD_SIZES {
        group.throughput(Throughput::Elements(size as u64));
        let keys = datagen::unique_keys(size, 0, 0.0, SEED).build;
        bench_build::<UnchainedTable>(&mut group, "unchained", size, &keys);
        bench_build::<HashbrownCsrTable>(&mut group, "hashbrown", size, &keys);
        bench_build::<HashbrownCsrHalfLoadTable>(&mut group, "hashbrown-2x", size, &keys);
    }
    group.finish();
}

fn bench_probe<T: JoinTable>(
    group: &mut BenchmarkGroup<'_, WallTime>,
    name: &str,
    size: usize,
    keys: &JoinKeys,
) {
    let table = T::build(&keys.build);
    let mut out: Vec<Match> = Vec::new();
    group.bench_with_input(BenchmarkId::new(name, size), keys, |b, keys| {
        b.iter(|| {
            for chunk in keys.probe.chunks(BATCH_SIZE) {
                table.probe(black_box(chunk), &mut out);
                black_box(&out);
            }
        })
    });
}

fn bench_build<T: JoinTable>(
    group: &mut BenchmarkGroup<'_, WallTime>,
    name: &str,
    size: usize,
    keys: &[u64],
) {
    group.bench_with_input(BenchmarkId::new(name, size), keys, |b, keys| {
        b.iter_batched(
            || (),
            |()| T::build(black_box(keys)),
            BatchSize::PerIteration,
        )
    });
}

criterion_group!(benches, load_probe, load_build);
criterion_main!(benches);
