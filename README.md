# unchained-rs

An exploration of the paper
[Simple, Efficient, and Robust Hash Tables for Join Processing](https://db.in.tum.de/~birler/papers/hashtable.pdf)
(Birler, Schmidt, Fent, Neumann, DaMoN 2024). Built for learning.

This repo implements the paper's unchained hash table in Rust and evaluates it against the hash
table in [DataFusion](https://github.com/apache/datafusion)'s hash join. The benchmarks don't run
DataFusion itself. They compare against a reimplementation of its table for integer keys, built on
[hashbrown](https://github.com/rust-lang/hashbrown).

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
