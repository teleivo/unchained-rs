use std::hint::black_box;

use baselines::HashbrownCsrTable;
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use join_table::{JoinTable, Match};
use unchained::UnchainedTable;

// The same allocator as the probe bench, see there.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Build rows per table, duplicates included, as in the fanout bench.
const BUILD_SIZES: [usize; 2] = [100_000, 16_000_000];

/// Build rows per distinct key on average, so exponent 0 is fanout 16 of the fanout bench.
const AVERAGE_FANOUT: usize = 16;

/// Zipf exponents of the key counts. 0 gives every key the same count; at 1.5 the hottest key holds
/// about a third of the rows and most keys appear once.
const EXPONENTS: [f64; 4] = [0.0, 0.5, 1.0, 1.5];

/// Shares of the probe keys that are build keys. A hit picks a distinct key uniformly, not weighted
/// by its count.
const HIT_RATES: [f64; 2] = [0.1, 1.0];

/// Probe keys per iteration, the elements the throughput counts.
const PROBE_SIZE: usize = 1_000_000;

/// Seed for `datagen`, so every run probes the same keys.
const SEED: u64 = 12873;

/// Probe keys per `probe` call: DataFusion's default `batch_size`, the rows in a record batch.
const BATCH_SIZE: usize = 8192;

fn zipf(c: &mut Criterion) {
    for size in BUILD_SIZES {
        for hit_rate in HIT_RATES {
            let mut group = c.benchmark_group(format!("zipf-{size}-hit-{hit_rate}"));
            group.throughput(Throughput::Elements(PROBE_SIZE as u64));
            for exponent in EXPONENTS {
                let keys = datagen::zipf_keys(
                    size,
                    size / AVERAGE_FANOUT,
                    exponent,
                    PROBE_SIZE,
                    hit_rate,
                    SEED,
                );
                let mut out: Vec<Match> = Vec::new();
                let unchained = UnchainedTable::build(&keys.build);
                let hashbrown = HashbrownCsrTable::build(&keys.build);

                group.bench_with_input(
                    BenchmarkId::new("unchained", exponent),
                    &keys,
                    |b, keys| {
                        b.iter(|| {
                            for chunk in keys.probe.chunks(BATCH_SIZE) {
                                unchained.probe(black_box(chunk), &mut out);
                                black_box(&out);
                            }
                        })
                    },
                );
                group.bench_with_input(
                    BenchmarkId::new("hashbrown", exponent),
                    &keys,
                    |b, keys| {
                        b.iter(|| {
                            for chunk in keys.probe.chunks(BATCH_SIZE) {
                                hashbrown.probe(black_box(chunk), &mut out);
                                black_box(&out);
                            }
                        })
                    },
                );
            }
            group.finish();
        }
    }
}

criterion_group!(benches, zipf);
criterion_main!(benches);
