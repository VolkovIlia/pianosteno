# Catalog search workload

`crates/desktop/examples/catalog_bench.rs` runs 107 deterministic probe queries
against the fixture lexicon (415 entries): empty query, exact codes, single
letters, Cyrillic words, `ё`, space, punctuation, and an adversarial miss
(`zzzz`). Each probe asks for the top 12 results. One process runs 200
iterations (21,400 searches) and prints a digest of every ranked code and
literal; both implementations must print byte-identical output.

The production bundle (25,141 words) uses the same `Catalog::search` path, so
the asymptotic change applies there; this fixture keeps the paired run short and
deterministic on a shared host.

Baseline: `search_full_sort` collects all matches and sorts them.
Candidate: `search` scans once with a bounded top-k insertion (`limit` = 12).
