// fuzz/fuzz_targets/fuzz_decode.rs
//! Portable fuzz harness for qoi::decode — mirrors qoifuzz.c.
//!
//! Runs on Linux, macOS, and Windows (MINGW64/MSVC) without requiring libFuzzer,
//! cargo-fuzz, or nightly. Uses a deterministic PRNG (xorshift64) seeded from the
//! system clock to generate millions of random byte sequences and feed them to the
//! decoder, checking the invariants that qoifuzz.c checks.
//!
//! Invariants checked (same as qoifuzz.c):
//!   1. decode() never panics on any input, no matter how malformed.
//!   2. A successful decode always roundtrips: decode → encode → decode → same pixels.
//!
//! Usage: cargo run --release --manifest-path fuzz/Cargo.toml --bin fuzz_decode -- [seconds]

use std::{env, time::{Duration, Instant}};

struct Xorshift64(u64);

impl Xorshift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0xdeadbeef_cafebabe } else { seed })
    }

    #[inline]
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn fill(&mut self, buf: &mut [u8]) {
        let len = buf.len();
        let mut i = 0;
        while i + 8 <= len {
            let v = self.next().to_le_bytes();
            buf[i..i + 8].copy_from_slice(&v);
            i += 8;
        }
        if i < len {
            let remaining = len - i;
            let v = self.next().to_le_bytes();
            buf[i..].copy_from_slice(&v[..remaining]);
        }
    }
}

#[inline(never)]
fn fuzz_one(data: &[u8]) {
    if data.len() < 4 {
        return;
    }

    let channels_raw = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let channels: u8 = match channels_raw % 5 {
        3 => 3,
        4 => 4,
        _ => 0,
    };
    let payload = &data[4..];

    let result = qoi::decode(payload, channels);

    if let Ok((pixels, desc)) = result {
        let reencoded = qoi::encode(&pixels, &desc)
            .expect("re-encoding decoded pixels must always succeed");
        let (redecoded, _) = qoi::decode(&reencoded, desc.channels)
            .expect("re-encoded output must be valid QOI");
        assert_eq!(
            pixels, redecoded,
            "ROUNDTRIP MISMATCH: decode → encode → decode produced different pixels\n\
             channels={channels}, payload_len={}\n\
             desc: {}×{} ch={} cs={}",
            payload.len(), desc.width, desc.height, desc.channels, desc.colorspace,
        );
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let deadline = Duration::from_secs(seconds);

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234567890abcdef);

    let mut rng = Xorshift64::new(seed);
    let start   = Instant::now();
    let mut iterations: u64 = 0;
    let mut buf = vec![0u8; 65536];
    let buf_cap = buf.len();

    println!("=== fuzz_decode: {seconds}s (seed=0x{seed:016x}) ===");

    loop {
        if start.elapsed() >= deadline {
            break;
        }

        let len = match rng.next() % 8 {
            0 => 0usize,
            1 => (rng.next() % 4)     as usize,
            2 => (rng.next() % 14)    as usize,
            3 => (rng.next() % 32)    as usize,
            4 => (rng.next() % 256)   as usize,
            5 => (rng.next() % 4096)  as usize,
            6 => (rng.next() % 16384) as usize,
            _ => (rng.next() % 65536) as usize,
        };

        let clamped = len.min(buf_cap);
        rng.fill(&mut buf[..clamped]);
        fuzz_one(&buf[..clamped]);

        iterations += 1;

        if iterations % 200_000 == 0 {
            let elapsed = start.elapsed().as_secs_f64();
            eprintln!(
                "  [{elapsed:>5.1}s] {iterations} iterations ({:.0} iter/s)",
                iterations as f64 / elapsed.max(0.001),
            );
        }
    }

    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "Done {iterations} iterations in {elapsed:.1}s ({:.0} iter/s) — zero panics, zero divergences.",
        iterations as f64 / elapsed.max(0.001),
    );
}