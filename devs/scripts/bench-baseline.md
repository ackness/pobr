# Optional Rust Performance Benchmarks

Run only when investigating performance or validating performance changes—not as a routine per-PR gate:

```bash
mise exec -- cargo bench -p pobr-build --features benchmarks --bench perform_bench
mise exec -- cargo bench -p pobr-calc --features benchmarks --bench mod_db_bench
mise exec -- cargo bench -p pobr-rules --features benchmarks --bench mod_parser_bench
```

Criterion saves per-checkout history under `target/criterion/`. Compare under identical toolchain, profile, features, inputs, and host conditions; observe compile time separately from benchmark time, and never clear build caches just to measure. Behavior-preserving optimizations must also verify output equivalence via assertions or full output comparisons—lower latency alone does not prove correctness.

For real WASM and build-corpus measurements see [Development and CI Workflow](../../docs/development-workflow.md#slow-builds-and-on-demand-reports); for bundle-size measurements see [WASM Package](../../docs/wasm-package.md). Keep raw samples and local reports in gitignored `.cache/`.
