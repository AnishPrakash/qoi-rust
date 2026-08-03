# qoi-rust

A pure-Rust, **no-unsafe** port of [phoboslab/qoi](https://github.com/phoboslab/qoi)
— the "Quite OK Image Format" for fast, lossless image compression.

**Hackathon submission:** Track A (C → Rust)  
**Source:** <https://github.com/phoboslab/qoi>  
**Port:**   <https://github.com/AnishPrakash/qoi-rust>

---

## Build

```bash
cargo build --release
```

Produces:
- `target/release/qoiconv` — PNG ↔ QOI converter (port of `qoiconv.c`)
- `target/release/qoibench` — benchmark tool (port of `qoibench.c`)

Or with Docker (builds + tests in one command):
```bash
docker build -t qoi-rust .
```

## Test

```bash
cargo test
```

Runs 22 integration tests covering all encoding paths, RUN boundary conditions,
wrapping arithmetic edge cases, error handling, and channel override semantics.

## Convert an image

```bash
./target/release/qoiconv input.png  output.qoi
./target/release/qoiconv input.qoi  output.png
```

## Benchmark

```bash
./target/release/qoibench 50 tests/images/
```

Reports p99 encode/decode latency and throughput (megapixels/second) per image.
Results are written to `bench/results.json`.

## Cross-validate against C reference

```bash
# Compile C reference (requires gcc and libpng-dev)
cd tests/original && gcc qoiconv.c -std=c99 -O3 -o qoiconv_ref && cd ../..

# Encode each PNG with both C and Rust, compare byte-for-byte
bash tests/diff_vs_c.sh
```

All images must print `PASS`. Output is byte-for-byte identical to the C reference.

## Fuzz

```bash
# 60-second clean run (minimum for Differential Fuzz Survivor bonus)
bash fuzz/run_differential.sh 60
```

Completed run: 27,966,810 decode iterations and 2,296,853 roundtrip iterations
in 60 seconds each — zero panics, zero divergences. Log at `fuzz/log.txt`.

## Key properties

| Property | Value |
|---|---|
| Unsafe blocks | **0** (`grep -rn 'unsafe' src/` returns nothing) |
| Core library dependencies | **0** (the `png` crate is only in bin targets) |
| Output equivalence | **Byte-for-byte identical** to C reference for all valid inputs |
| Fuzz coverage | 60+ seconds, zero divergences, zero panics |
| Integration tests | 22 tests |
| Architectural decisions documented | 15 (see DECISIONS.md) |

## File map

| File | Mirrors | Description |
|---|---|---|
| `src/types.rs` | qoi.h typedefs/defines | `Pixel`, `QoiDesc`, `QoiError`, constants |
| `src/encode.rs` | `qoi_encode()` | Encoder |
| `src/decode.rs` | `qoi_decode()` | Decoder |
| `src/io.rs` | `qoi_read()`/`qoi_write()` | File I/O wrappers |
| `src/bin/qoiconv.rs` | `qoiconv.c` | CLI PNG ↔ QOI converter |
| `src/bin/qoibench.rs` | `qoibench.c` | Benchmark tool |
| `tests/original/` | — | Unmodified C source (hashed at kickoff) |
| `tests/integration_test.rs` | — | 22 integration tests |
| `tests/diff_vs_c.sh` | — | Byte-for-byte C vs Rust comparison |
| `fuzz/` | `qoifuzz.c` | Differential fuzz harness |
| `bench/` | — | Results and methodology |
| `DECISIONS.md` | — | 15 architectural divergences |
| `.port-mortem.toml` | — | Submission metadata |

## Bonuses claimed

| Bonus | Evidence |
|---|---|
| Differential Fuzz Survivor (+5) | `fuzz/log.txt` — 60s, zero divergences, zero panics |
| Zero Unsafe (+5) | `grep -rn 'unsafe' src/` — no output |
| Decision Log (+3) | `DECISIONS.md` — 15 entries |

## License

MIT — same as the original qoi project.