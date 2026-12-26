use std::hint::black_box;

use baselines::HashbrownCsrTable;
use criterion::{
    AxisScale, BenchmarkId, Criterion, PlotConfiguration, Throughput, criterion_group,
    criterion_main,
};
use join_table::{JoinTable, Match};
use unchained::{UnchainedNoTagsTable, UnchainedNoTagsU32Table, UnchainedTable};

// DataFusion's benchmarks and CLI use mimalloc. It also keeps where the tables land in memory
// independent of what datagen freed before, which with glibc decided how much of them got huge
// pages.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Unique build keys per table, from fitting in L2 (10K) to DRAM (16M). At 2M hashbrown's control
/// bytes still fit in L3 and the unchained directory does not.
const BUILD_SIZES: [usize; 5] = [10_000, 100_000, 500_000, 2_000_000, 16_000_000];

/// Shares of the probe keys that are build keys.
const HIT_RATES: [f64; 3] = [0.01, 0.1, 1.0];

/// Probe keys per iteration, the elements the throughput counts.
const PROBE_SIZE: usize = 1_000_000;

/// Seed for `datagen`, so every run probes the same keys.
const SEED: u64 = 12873;

/// Probe keys per `probe` call: DataFusion's default `batch_size`, the rows in a record batch.
const BATCH_SIZE: usize = 8192;

fn probe(c: &mut Criterion) {
    for hit_rate in HIT_RATES {
        let mut group = c.benchmark_group(format!("probe-hit-{hit_rate}"));
        group.throughput(Throughput::Elements(PROBE_SIZE as u64));
        group.plot_config(PlotConfiguration::default().summary_scale(AxisScale::Logarithmic));
        for size in BUILD_SIZES {
            let keys = datagen::unique_keys(size, PROBE_SIZE, hit_rate, SEED);
            let mut out: Vec<Match> = Vec::new();
            let unchained = UnchainedTable::build(&keys.build);
            let unchained_no_tags = UnchainedNoTagsTable::build(&keys.build);
            let unchained_no_tags_u32 = UnchainedNoTagsU32Table::build(&keys.build);
            let hashbrown = HashbrownCsrTable::build(&keys.build);

            group.bench_with_input(BenchmarkId::new("unchained", size), &keys, |b, keys| {
                b.iter(|| {
                    for chunk in keys.probe.chunks(BATCH_SIZE) {
                        unchained.probe(black_box(chunk), &mut out);
                        black_box(&out);
                    }
                })
            });
            group.bench_with_input(
                BenchmarkId::new("unchained-no-tags", size),
                &keys,
                |b, keys| {
                    b.iter(|| {
                        for chunk in keys.probe.chunks(BATCH_SIZE) {
                            unchained_no_tags.probe(black_box(chunk), &mut out);
                            black_box(&out);
                        }
                    })
                },
            );
            group.bench_with_input(
                BenchmarkId::new("unchained-no-tags-u32", size),
                &keys,
                |b, keys| {
                    b.iter(|| {
                        for chunk in keys.probe.chunks(BATCH_SIZE) {
                            unchained_no_tags_u32.probe(black_box(chunk), &mut out);
                            black_box(&out);
                        }
                    })
                },
            );
            group.bench_with_input(BenchmarkId::new("hashbrown", size), &keys, |b, keys| {
                b.iter(|| {
                    for chunk in keys.probe.chunks(BATCH_SIZE) {
                        hashbrown.probe(black_box(chunk), &mut out);
                        black_box(&out);
                    }
                })
            });
        }
        group.finish();
    }
}

criterion_group!(benches, probe);
criterion_main!(benches);
