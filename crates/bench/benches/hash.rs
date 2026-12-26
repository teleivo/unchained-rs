use std::hint::black_box;

use baselines::{HashbrownCsrFoldhashTable, HashbrownCsrTable};
use criterion::{
    AxisScale, BenchmarkId, Criterion, PlotConfiguration, Throughput, criterion_group,
    criterion_main,
};
use join_table::{JoinTable, Match};
use unchained::UnchainedTable;

// The same allocator as the probe bench, see there.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Unique build keys per table, the sizes of the probe bench without 500K, where unchained's
/// directory is at the edge of the L3 and results vary by up to 40% between runs.
const BUILD_SIZES: [usize; 4] = [10_000, 100_000, 2_000_000, 16_000_000];

/// Shares of the probe keys that are build keys.
const HIT_RATES: [f64; 3] = [0.01, 0.1, 1.0];

/// Probe keys per iteration, the elements the throughput counts.
const PROBE_SIZE: usize = 1_000_000;

/// Seed for `datagen`, so every run probes the same keys.
const SEED: u64 = 12873;

/// Probe keys per `probe` call: DataFusion's default `batch_size`, the rows in a record batch.
const BATCH_SIZE: usize = 8192;

/// Each table with its own hash, the designs as they would ship: unchained with CRC32 as in the
/// paper, hashbrown with foldhash as in DataFusion's hash join. `hashbrown` with CRC32 links the
/// results to the other benches, where every table hashes with CRC32.
fn hash(c: &mut Criterion) {
    for hit_rate in HIT_RATES {
        let mut group = c.benchmark_group(format!("hash-hit-{hit_rate}"));
        group.throughput(Throughput::Elements(PROBE_SIZE as u64));
        group.plot_config(PlotConfiguration::default().summary_scale(AxisScale::Logarithmic));
        for size in BUILD_SIZES {
            let keys = datagen::unique_keys(size, PROBE_SIZE, hit_rate, SEED);
            let mut out: Vec<Match> = Vec::new();
            let unchained = UnchainedTable::build(&keys.build);
            let hashbrown = HashbrownCsrTable::build(&keys.build);
            let hashbrown_foldhash = HashbrownCsrFoldhashTable::build(&keys.build);

            group.bench_with_input(BenchmarkId::new("unchained", size), &keys, |b, keys| {
                b.iter(|| {
                    for chunk in keys.probe.chunks(BATCH_SIZE) {
                        unchained.probe(black_box(chunk), &mut out);
                        black_box(&out);
                    }
                })
            });
            group.bench_with_input(BenchmarkId::new("hashbrown", size), &keys, |b, keys| {
                b.iter(|| {
                    for chunk in keys.probe.chunks(BATCH_SIZE) {
                        hashbrown.probe(black_box(chunk), &mut out);
                        black_box(&out);
                    }
                })
            });
            group.bench_with_input(
                BenchmarkId::new("hashbrown-foldhash", size),
                &keys,
                |b, keys| {
                    b.iter(|| {
                        for chunk in keys.probe.chunks(BATCH_SIZE) {
                            hashbrown_foldhash.probe(black_box(chunk), &mut out);
                            black_box(&out);
                        }
                    })
                },
            );
        }
        group.finish();
    }
}

criterion_group!(benches, hash);
criterion_main!(benches);
