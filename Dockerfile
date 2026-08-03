# Dockerfile

# ── Stage 1: Build ────────────────────────────────────────────────────────────
FROM rust:1.79-slim AS builder

WORKDIR /build

# Install system-level dependencies required by the `png` crate (libpng headers)
RUN apt-get update && \
    apt-get install -y --no-install-recommends \
        pkg-config \
        libpng-dev \
    && rm -rf /var/lib/apt/lists/*

# Copy manifests first so that cargo dependency fetching is cached independently
# of source changes (layer cache optimization).
COPY Cargo.toml ./
COPY src/ ./src/
COPY tests/ ./tests/

# Build release binaries
RUN cargo build --release

# Run all integration tests (must all pass before the image is accepted)
RUN cargo test --release

# Confirm zero unsafe blocks
# Confirm zero unsafe blocks (ignores comments and doc strings)
RUN sh -c 'count=$(grep -rn "unsafe" src/ | grep -vE "^\S+:\s*//" | wc -l); echo "Unsafe blocks: $count"; [ "$count" -eq 0 ]'

# ── Stage 2: Minimal runtime image ───────────────────────────────────────────
FROM debian:bookworm-slim

# Install libpng runtime library (linked by the png crate)
RUN apt-get update && \
    apt-get install -y --no-install-recommends libpng16-16 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /build/target/release/qoiconv  /usr/local/bin/qoiconv
COPY --from=builder /build/target/release/qoibench /usr/local/bin/qoibench

# Default entrypoint: qoiconv usage
ENTRYPOINT ["/usr/local/bin/qoiconv"]
CMD []