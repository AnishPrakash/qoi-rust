#!/usr/bin/env bash
# Cross-validate Rust encoder/decoder output against the C reference.
# For each PNG in tests/images/, encode with C and Rust, then diff the .qoi files.
# All must match byte-for-byte.
#
# Usage: bash tests/diff_vs_c.sh [images_dir]
# Default images dir: tests/images/

set -euo pipefail

IMAGES_DIR="${1:-tests/images}"
C_CONV="tests/original/qoiconv_ref"
RUST_CONV="./target/release/qoiconv"
PASS=0
FAIL=0

if [ ! -f "$C_CONV" ]; then
    echo "ERROR: C reference binary not found."
    echo "Run: cd tests/original && gcc qoiconv.c -std=c99 -O3 -o qoiconv_ref"
    exit 1
fi

if [ ! -f "$RUST_CONV" ]; then
    echo "ERROR: Rust binary not found."
    echo "Run: cargo build --release"
    exit 1
fi

echo "Comparing C vs Rust encoder output on all PNGs in ${IMAGES_DIR}/"
echo "---"

for PNG in "$IMAGES_DIR"/*.png; do
    [ -f "$PNG" ] || continue
    BASE=$(basename "$PNG" .png)

    C_QOI="/tmp/${BASE}_c.qoi"
    RUST_QOI="/tmp/${BASE}_rust.qoi"

    # Encode with C reference
    "$C_CONV" "$PNG" "$C_QOI" 2>/dev/null

    # Encode with Rust
    "$RUST_CONV" "$PNG" "$RUST_QOI" 2>/dev/null

    if diff -q "$C_QOI" "$RUST_QOI" > /dev/null 2>&1; then
        echo "PASS: $BASE"
        PASS=$((PASS + 1))
    else
        echo "FAIL: $BASE — encoded output diverges!"
        echo "  C size:    $(wc -c < "$C_QOI") bytes"
        echo "  Rust size: $(wc -c < "$RUST_QOI") bytes"
        echo "  C sha256:    $(sha256sum "$C_QOI"    | awk '{print $1}')"
        echo "  Rust sha256: $(sha256sum "$RUST_QOI" | awk '{print $1}')"
        # Show the first difference with xxd
        echo "  First differing bytes (xxd diff, first 4 lines):"
        diff <(xxd "$C_QOI") <(xxd "$RUST_QOI") | head -4 || true
        FAIL=$((FAIL + 1))
    fi

    rm -f "$C_QOI" "$RUST_QOI"
done

echo ""
echo "Result: $PASS passed, $FAIL failed"
[ $FAIL -eq 0 ] && exit 0 || exit 1
