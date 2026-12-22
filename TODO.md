# TODO

* `UnchainedTable::probe`: remove the `slot > 0` branch with a leading 0 in the directory, as in
  `HashbrownCsrTable::offsets`.
* `HashbrownCsrTable::build`: the copy pass looks every key up again. DataFusion buffers repeats in
  `pending` instead. Do before benchmarking the build.
* `HashbrownCsrTable::build`: `with_capacity(keys.len())` over-allocates with many duplicates.
  Matters for memory in the fanout profiles.
