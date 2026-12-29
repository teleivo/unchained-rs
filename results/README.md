# Results

The numbers behind the findings in the [README](../README.md). Times are medians. Benchmark times
are in ns per probe row, counters are per probe row, and DataFusion times are in ms.

| File | Backs | How it was measured |
| --- | --- | --- |
| `probe.csv` | Cache size, tags, unique keys | `cargo bench --bench probe`; run 1 is from before the tables without tags existed |
| `load.csv` | Load factor | `cargo bench --bench load`; `hashbrown-2x` has twice the capacity, `load-build` is ns per build row |
| `fanout.csv` | Repeated keys | `cargo bench --bench fanout` |
| `zipf.csv` | Skew | `cargo bench --bench zipf`; an average of 16 rows per key, `exponent` 0 is no skew |
| `counters.csv` | Branch mispredicts and cache misses | `perf stat`, one table per process |
| `datafusion-joins.csv` | Lower load factor in DataFusion | 10M probe rows, one partition; `fanout` is rows per key |
| `datafusion-imdb.csv` | IMDb queries | 113 queries, 12 partitions, with a 60% limit |
| `datafusion-load-factor.patch` | Both DataFusion experiments | Applies to DataFusion `3f47099ee`; the IMDb run used 60% instead of 75% |

Don't rank the tables at 500K keys. Unchained's 8 MB directory is at the edge of the 12 MB L3 cache
there, and its time moved by 40% between runs of the same code.

On whether the tags cost anything when every probe hits, `probe.csv` and `counters.csv` disagree:
without tags, the benchmark is 2% to 12% faster, but the cycle counts are the same or up to 5%
higher.

The check with passes was a separate throwaway program, in ns per probe row:

| Build keys | Hit rate | unchained | hashbrown-2x |
| ---: | ---: | ---: | ---: |
| 86K | 10% | 9.0 | 9.3 |
| 114K | 1% | 5.9 | 7.4 |
| 114K | 10% | 9.5 | 9.9 |
| 3.6M | 10% | 22.2 | 15.3 |

The memory comparison is calculated, not measured. Unchained needs 8 bytes per slot and 16 per row,
hashbrown 17 bytes per bucket.

## Setup

Intel i7-10750H, turbo off, performance governor, single-threaded runs pinned to one core, Linux
6.12, rustc 1.100.1, December 2026.
