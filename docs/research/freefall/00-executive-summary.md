# OpenFall × Freefall: reliability before a rewrite

**Decision.** Keep OpenFall's native Windows/Tauri pipeline. Adopt the principle of checking effects against the application itself before accepting a result. Do not import a second planner, port a macOS controller, or send another paid model request to settle a fact Windows can expose.

A concrete defect justified the work: OpenFall observed a focused editor and implemented a check in its Windows executor, but the execution worker discarded the editor for every typing action. A second defect made it possible for a model to claim a draft was written when an observable field was still unchanged. Both can be tested without touching a real chat.

**Sources.** Clean OpenFall baseline `187a2572e978bba242a273f0b60374a0beac8d7d`; independently cloned Freefall `fa158a33c32015ba89e0bc81e23e38678ca09824`. Upstream is a reference, not a dependency. [Comparison](11-comparison-matrix.md) • [before/after fixture and limitations](13-testing-and-benchmarks.md) • [changes and how to run](14-implementation-report.md).

**What was not established.** No comparative product-wide success rate, private-provider cost, cross-monitor reliability, or overall speedup. In particular, a successful fixture is not evidence that a particular live Antigravity build exposes the same accessibility properties.
