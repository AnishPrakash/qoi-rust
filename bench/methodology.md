# Benchmark Methodology

## Tool
`qoibench` — a Rust port of `qoibench.c` from the original C repository
(phoboslab/qoi). Located at `src/bin/qoibench.rs`.

## Metric
**p99 latency** (99th percentile of all measured run times) per image, across
the configured number of runs. Throughput in megapixels/second is derived from
p99 latency as: `(width × height pixels) / (p99_latency_seconds × 1,000,000)`.

## Why p99 instead of average
Averages hide tail latencies. p99 is what matters for real-time pipelines
where worst-case frame encode time determines whether a deadline is met.
The C reference reports averages; we report p99 to give a more honest
picture of performance under real conditions.

## Warmup
One warmup iteration is executed before measurement begins, matching the
warmup semantics of `BENCHMARK_FN` in `qoibench.c` (the `i=0` iteration
that is excluded from the time accumulator).

## Timer
`std::time::Instant` — monotonic clock, nanosecond resolution on Linux.
Equivalent to `CLOCK_MONOTONIC` used in the Linux branch of `qoibench.c`.

## Image corpus
The official QOI test image suite from <https://qoiformat.org/benchmark/>,
covering a representative mix of photographic and synthetic images in
both RGB and RGBA formats.

## What is excluded
- File I/O: pixels are loaded once from disk before timing begins.
- PNG encode/decode: only QOI encode and decode are timed.

## Hardware
_(Fill in after running: CPU model, RAM, OS, kernel version, governor setting)_

## Confounders
- CPU frequency scaling may affect results. Set `performance` governor before
  running serious benchmarks: `sudo cpupower frequency-set -g performance`.
- Avoid running other CPU-intensive processes during the benchmark run.