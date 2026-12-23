# TODO

* `HashbrownCsrTable::build`: `with_capacity(keys.len())` over-allocates with many duplicates.
  Matters for memory in the fanout profiles.
