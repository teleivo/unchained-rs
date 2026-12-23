# TODO

* Write-up: `HashbrownCsrTable` sizes its table for every build row, not every distinct key, as
  DataFusion does (`HashTable::with_capacity(key_array.len())` in `IntegerDirectory::build`). Memory
  for the fanout profiles includes slots for duplicates; sizing to distinct keys is a variant.
* `datagen::unique_keys`: the `HashSet` of build keys needs over 1.6 GB at 100M keys. If builds get
  that large, derive keys from a bijection on `u64` (splitmix64 finalizer of `seed` and index):
  distinct by construction, and misses from indices past `build_size` are never build keys.
