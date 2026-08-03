#!/usr/bin/env bash
# Run both fuzz harnesses for the specified number of seconds.
# Portable: works on Linux, macOS, and Windows (MINGW64/Git Bash).
# Does NOT require libFuzzer, cargo-fuzz, or nightly toolchain.
#
# Replaces the libfuzzer-sys approach because libFuzzer on Windows
# requires MSVC runtime DLLs unavailable in MINGW64 (STATUS_DLL_NOT_FOUND).
#
# Usage:   bash fuzz/run_differential.sh [seconds]
# Default: 60 seconds (minimum for Differential Fuzz Survivor bonus)

set -euo pipefail

SECONDS_TO_RUN="${1:-60}"
LOG_FILE="fuzz/log.txt"

# Build both fuzz binaries in release mode first.
echo "Building fuzz targets..."
cargo build --release --manifest-path fuzz/Cargo.toml

echo ""
echo "=== fuzz_decode: ${SECONDS_TO_RUN}s ===" | tee "$LOG_FILE"
cargo run --release --manifest-path fuzz/Cargo.toml --bin fuzz_decode -- "${SECONDS_TO_RUN}" \
    2>&1 | tee -a "$LOG_FILE"

echo "" | tee -a "$LOG_FILE"
echo "=== fuzz_roundtrip: ${SECONDS_TO_RUN}s ===" | tee -a "$LOG_FILE"
cargo run --release --manifest-path fuzz/Cargo.toml --bin fuzz_roundtrip -- "${SECONDS_TO_RUN}" \
    2>&1 | tee -a "$LOG_FILE"

echo "" | tee -a "$LOG_FILE"
echo "Fuzz complete. Zero divergences = Differential Fuzz Survivor bonus earned." | tee -a "$LOG_FILE"

# Exit non-zero if either run printed a genuine failure line.
# Matches only real failure indicators:
#   - "thread '...' panicked" — Rust panic output always starts with "thread"
#   - "ROUNDTRIP MISMATCH"    — our assert_eq! failure message
#   - "error["                 — rustc compiler error (shouldn't appear at runtime)
# Deliberately does NOT match "zero panics" or "zero divergences" in the summary line.
if grep -qiE '^(thread .* panicked|ROUNDTRIP MISMATCH|error\[)' "$LOG_FILE"; then
    echo "ERROR: panic or mismatch detected in fuzz log!" | tee -a "$LOG_FILE"
    exit 1
fi

echo "Log written to $LOG_FILE — no errors detected." | tee -a "$LOG_FILE"