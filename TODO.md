# TODO

* `HashbrownCsrTable::build`: the copy pass looks every key up again. DataFusion buffers repeats in
  `pending` instead. Do before benchmarking the build.
* `HashbrownCsrTable::build`: `with_capacity(keys.len())` over-allocates with many duplicates.
  Matters for memory in the fanout profiles.
