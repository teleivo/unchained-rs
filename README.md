# unchained-rs

An exploration of the paper
[Simple, Efficient, and Robust Hash Tables for Join Processing](https://db.in.tum.de/~birler/papers/hashtable.pdf)
(Birler, Schmidt, Fent, Neumann, DaMoN 2024). Built for learning.

This repo implements the paper's unchained hash table in Rust and evaluates it against the hash
table in [DataFusion](https://github.com/apache/datafusion)'s hash join. The benchmarks don't run
DataFusion itself. They compare against a reimplementation of its table for integer keys, built on
[hashbrown](https://github.com/rust-lang/hashbrown).

![How a probe reads the unchained table and SwissTable + CSR](assets/hash-tables.svg)

Unchained's directory has one entry per slot: where the slot's tuples end, and a 16-bit Bloom filter
built from the tags (4 bits each) of its keys. hashbrown is a SwissTable: it checks one control byte
per bucket before reading an entry. Like DataFusion, I store the rows of repeated keys separately,
in CSR form (`offsets` and `rows`), and call the combination hashbrown + CSR. Load is the number of
keys per slot or bucket.

## Findings

Unchained clearly wins in one case: keys that repeat without heavy skew, in a table too big for the
cache. On unique keys, hashbrown is faster when most probes hit, and with enough spare capacity it
also keeps up when most miss. I wouldn't replace DataFusion's table with it, especially since
DataFusion [now stores the rows of repeated keys next to each
other](https://github.com/apache/datafusion/pull/27746) too.

The table benchmarks are single-threaded and only time finding the matching rows for 1M probe keys.

**Cache size:** at 2M build keys and 1% hits, unchained is 1.7× to 1.9× slower. hashbrown's control
bytes (4 MB) fit in my laptop's L3 cache, unchained's directory (32 MB) doesn't.

**Tags:** at 1% and 10% hits, unchained without tags is 1.5× to 3.4× slower, even with a directory
half the size. Tags save branch mispredicts rather than cache misses. When every probe hits, they
cost little or nothing. In the paper they take no extra space, as they use the 16 unused bits of a
64-bit pointer. My directory holds offsets instead of pointers. Those would fit in 4 bytes, so the
tags double its size, but they are still worth it.

**Load:** at 87% load and 1% hits, hashbrown is 3.8× slower, because misses have to search further
for an empty bucket. With twice the capacity, it matches (within 2.3%) or beats unchained at all six
sizes I tried, 60K to 28M build keys, but needs 1.6× to 2.2× its memory.

**Unique keys:** when every probe hits, hashbrown is 1.4× to 2.8× faster. It stops at the first
match, while unchained scans the whole slot, because its build doesn't record whether a key repeats.

**Repeated keys:** with 16M rows and every probe hitting, unchained is 2.1× faster at 2 rows per
key, because hashbrown + CSR needs two more random reads. At 16 rows per key they are about even,
because unchained compares the key of every row, while hashbrown + CSR compares it once and then
copies 4-byte row numbers. In cache, hashbrown wins from 8 rows per key.

**Skew:** with 16M rows spread over 1M keys by a Zipf distribution, unchained is 1.3× faster at mild
skew (exponent 0.5), about even at 1 and 1.6× slower at 1.5. By then 97% of keys appear only once,
so it is close to the unique case. I didn't test probes that favor the hot key.

**Lower load in DataFusion:** I doubled its table's capacity when it would be more than 75% full. A
join built to hit the worst case (114K build rows, 10% hits) went from 256 to 99 ms, but some large
joins got up to 16% slower. A version with a 60% limit made no overall difference on the 113 IMDb
queries.

The numbers behind these findings are in [results](results).

### Limits

* All numbers are from one laptop (Intel i7-10750H, 12 MB L3 cache, turbo off), with `u64` keys and
  no parallel builds.
* The paper's table holds whole build tuples, so a match already has the other columns. Like
  DataFusion, I store row numbers, but I don't time fetching the columns, a possible advantage of
  the paper's design.
* The baseline leaves out DataFusion's path for dense integer keys, which skips hashing.
* The baseline finishes one key before starting the next. DataFusion hashes a whole batch, then
  looks up every key, then copies the rows. With both tables working like that, unchained was 1.25×
  faster than hashbrown with twice the capacity in one of four [quick checks](results).

For whole queries, see Maxim Rusanov's [study of contiguous hash
joins](https://github.com/rusanoph/unchained-hash-join-research) in DuckDB and DataFusion.

## Usage

Needs an x86-64 CPU with SSE4.2.

```sh
cargo test --workspace
cargo bench --bench probe
```

The other benchmarks are in [crates/bench/benches](crates/bench/benches).

## Disclaimer

I wrote this for my personal learning and it is provided as-is without warranty. Feel free to use
it!

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any
additional terms or conditions.
