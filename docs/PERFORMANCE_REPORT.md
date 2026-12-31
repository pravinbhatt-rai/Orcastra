# Performance report

## Phase 3 order book

Measured on Apple M4, arm64, 10 logical CPUs, 16 GiB RAM, rustc 1.101.0 (Homebrew). Run `cargo bench -p qe-order-book --bench book` from the root. The release harness uses `Instant`, `black_box`, fixed synthetic books and a single thread. Results are average elapsed nanoseconds per operation from one run, without a warmup or confidence interval.

| Operation | Levels per side | Iterations | ns/op |
|---|---:|---:|---:|
| Snapshot, including book allocation and destruction | 100 | 1,000 | 5,825.9 |
| Snapshot, including book allocation and destruction | 1,000 | 1,000 | 70,919.9 |
| Incremental update | 100 | 100,000 | 561.8 |
| Incremental update | 1,000 | 100,000 | 569.7 |
| Best bid/ask and freshness check | 100 | 1,000,000 | 7.2 |
| Best bid/ask and freshness check | 1,000 | 1,000,000 | 7.7 |
| Top 10 metrics | 100 | 100,000 | 87.7 |
| Top 10 metrics | 1,000 | 100,000 | 93.2 |
| Round-robin update across 100 instruments | 100 | 100,000 | 727.6 |

Incremental and multi-instrument measurements include event construction and UUID generation. The benchmark does not include network I/O, parsing, persistence or concurrent contention. These are local indicative results and do not establish production latency or throughput guarantees.

## Phase 1

The C++ benchmark is a quantity-validation smoke loop. It does not measure matching.

## Phase 4 C++ matching

Run `build/cpp/qe_price_time_benchmark` after the CMake Release build. One measured run used Apple M4 arm64, 10 logical CPUs, 16 GiB RAM, Apple clang 21.0.0 and CMake Release `-O3 -DNDEBUG`. The single-thread workload alternates a resting limit sell with a market IOC buy, one fill per pair. It warms up for 1,000 pairs and measures 100,000 pairs. Throughput includes engine construction and destruction and accepted-ID retention. A separate pass times each submit using steady_clock, including timer overhead. Percentiles use nearest rank.

| Metric | Observed |
|---|---:|
| Orders per second | 8,112,920 |
| Matches per second | 4,056,460 |
| Average submit latency | 104.757 ns |
| p50 | 83 ns |
| p95 | 125 ns |
| p99 | 167 ns |
| p99.9 | 1,375 ns |

Results vary across runs. This workload has one active price level and excludes I/O, concurrency and routing. It does not establish production or HFT performance.
