// fuzz/fuzz_targets/fuzz_roundtrip.rs
//! Portable fuzz harness for the encode → decode roundtrip.
//!
//! Generates random valid image descriptors and pixel buffers, encodes them,
//! then asserts that decoding the output produces identical pixels.
//! No libFuzzer, no nightly, no DLL dependencies.
//!
//! Usage: cargo run --release --manifest-path fuzz/Cargo.toml --bin fuzz_roundtrip -- [seconds]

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
fn fuzz_one(rng: &mut Xorshift64) {
    let channels:   u8  = if rng.next() % 2 == 0 { 3 } else { 4 };
    let colorspace: u8  = (rng.next() % 2) as u8;
    let width:      u32 = (rng.next() % 64 + 1) as u32;
    let height:     u32 = (rng.next() % 64 + 1) as u32;

    let pixel_count = width as usize * height as usize * channels as usize;
    let mut pixels = vec![0u8; pixel_count];
    rng.fill(&mut pixels);

    let desc = qoi::QoiDesc { width, height, channels, colorspace };

    let encoded = qoi::encode(&pixels, &desc)
        .unwrap_or_else(|e| panic!(
            "encode failed for valid params ({}×{} ch={} cs={}): {e:?}",
            width, height, channels, colorspace,
        ));

    let (decoded, _) = qoi::decode(&encoded, channels)
        .unwrap_or_else(|e| panic!(
            "decode rejected encoder output ({}×{} ch={} cs={}): {e:?}",
            width, height, channels, colorspace,
        ));

    assert_eq!(
        pixels.as_slice(),
        decoded.as_slice(),
        "ROUNDTRIP MISMATCH for {}×{} ch={} cs={}",
        width, height, channels, colorspace,
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let deadline = Duration::from_secs(seconds);

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0xfeedface_deadbeef);

    let mut rng     = Xorshift64::new(seed);
    let start       = Instant::now();
    let mut iterations: u64 = 0;

    println!("=== fuzz_roundtrip: {seconds}s (seed=0x{seed:016x}) ===");

    loop {
        if start.elapsed() >= deadline {
            break;
        }

        fuzz_one(&mut rng);
        iterations += 1;

        if iterations % 100_000 == 0 {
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