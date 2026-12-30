# Performance and cost boundaries

**Direct regression result:** the same mock scenario (one unsubmitted type, an unchanged focused field, then a proposed Done) required two provider decisions on baseline and falsely reported completion. The new path performs a local bounded read instead and pauses after one decision. The delayed-update case still needs two decisions. These are deterministic fixture counts, **not** measured live API pricing or a general latency improvement.

**Trace allocation:** a 50-record fixture leaves all 50 UI records intact but returns only 15 to the provider. Previously all 50 were cloned before prompt trimming. This is 35 fewer records cloned for that fixture; the serialized prompt already had the cap, so no token saving is claimed for this change.

OpenFall already records `capture_ms`, `uia_ms`, `jpeg_ms`, JPEG size and element count in `WindowsAgentEnv::observe_once`. Its `examples/bench_pipeline.rs` captures the live desktop: run it only in a controlled test desktop. Freefall's [bench_speed.py](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/scripts/bench_speed.py#L330-L362) includes a simulated fixture, and [BENCHMARKS.md](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/BENCHMARKS.md) separates model-backed from offline timings. They are not comparable to these mock counts.

**Tradeoff:** an extra local observation after a contradiction and additional COM checks before Enter cost time. For live latency, compare paired runs on a disposable desktop, same provider/model and DPI, reporting end-to-end median/p95, bytes, OS actions, fallback rate and model calls. CPU, RSS, token usage, real provider latency and production success rate were not measured here.
