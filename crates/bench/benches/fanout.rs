use std::hint::black_box;

use baselines::HashbrownCsrTable;
use criterion::{
    AxisScale, BenchmarkId, Criterion, PlotConfiguration, Throughput, criterion_group,
    criterion_main,
};
use join_table::{JoinTable, Match};
use unchained::UnchainedTable;

// The same allocator as the probe bench, see there.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Build rows per table, duplicates included. The unchained directory is sized by rows, so it stays
/// the same for every fanout: 1 MB at 100K fits in L3, 256 MB at 16M is far outside it. Both are
/// multiples of every fanout.
const BUILD_SIZES: [usize; 2] = [100_000, 16_000_000];

/// Build rows per distinct key. 1 is the unique keys of the probe bench.
const FANOUTS: [usize; 5] = [1, 2, 4, 8, 16];

/// Shares of the probe keys that are build keys. Each hit matches `fanout` build rows.
const HIT_RATES: [f64; 2] = [0.1, 1.0];

/// Probe keys per iteration, the elements the throughput counts.
const PROBE_SIZE: usize = 1_000_000;

/// Seed for `datagen`, so every run probes the same keys.
const SEED: u64 = 12873;

/// Probe keys per `probe` call: DataFusion's default `batch_size`, the rows in a record batch.
const BATCH_SIZE: usize = 8192;

fn fanout(c: &mut Criterion) {
    for size in BUILD_SIZES {
        for hit_rate in HIT_RATES {
            let mut group = c.benchmark_group(format!("fanout-{size}-hit-{hit_rate}"));
            group.throughput(Throughput::Elements(PROBE_SIZE as u64));
            group.plot_config(PlotConfiguration::default().summary_scale(AxisScale::Logarithmic));
            for fanout in FANOUTS {
                let keys = datagen::fanout_keys(size, fanout, PROBE_SIZE, hit_rate, SEED);
                let mut out: Vec<Match> = Vec::new();
                let unchained = UnchainedTable::build(&keys.build);
                let hashbrown = HashbrownCsrTable::build(&keys.build);

                group.bench_with_input(BenchmarkId::new("unchained", fanout), &keys, |b, keys| {
                    b.iter(|| {
                        for chunk in keys.probe.chunks(BATCH_SIZE) {
                            unchained.probe(black_box(chunk), &mut out);
                            black_box(&out);
                        }
                    })
                });
                group.bench_with_input(BenchmarkId::new("hashbrown", fanout), &keys, |b, keys| {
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
}

criterion_group!(benches, fanout);
criterion_main!(benches);
