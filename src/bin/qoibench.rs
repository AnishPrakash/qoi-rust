// src/bin/qoibench.rs
//! Benchmark tool for the QOI Rust port.
//! Mirrors the methodology of qoibench.c from the original C repository.
//!
//! Reports p99 encode/decode latency and throughput (megapixels/sec) per image,
//! then writes aggregate results to bench/results.json.
//!
//! Mirrors these aspects of qoibench.c:
//!   - One warmup run before timed iterations (matches BENCHMARK_FN i=0 skip)
//!   - Roundtrip verification before benchmarking (matches opt_noverify=false default)
//!   - Reports encode size, decode size, and compression ratio
//!   - Recurses into subdirectories (matches default opt_norecurse=0 behavior)
//!   - Prints per-image stats and a grand total
//!
//! Divergences from qoibench.c (documented in DECISIONS.md §10):
//!   - Reports p99 latency instead of arithmetic mean — more honest for tail latency
//!   - Uses std::time::Instant (CLOCK_MONOTONIC equivalent) instead of platform ns()
//!   - No libpng/stbi comparison — only QOI is benchmarked (we port the codec, not the harness)
//!   - Outputs bench/results.json for machine-readable submission artifact
//!
//! Usage: qoibench <runs> <images_directory>
//! Example: qoibench 50 tests/images/

use std::{
    env, fs,
    io::BufReader,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

// ── Types ─────────────────────────────────────────────────────────────────────

struct BenchResult {
    filename:      String,
    width:         u32,
    height:        u32,
    raw_bytes:     usize,
    encoded_bytes: usize,
    encode_p99:    Duration,
    decode_p99:    Duration,
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Return the p-th percentile of a sorted vector of durations.
/// Mirrors the implicit "average over N runs" in qoibench.c's BENCHMARK_FN
/// but uses the 99th percentile instead of mean to expose tail latency.
///
/// DECISIONS.md §10: We use p99 rather than average because averages hide
/// tail latencies. p99 reflects worst-case frame time, which matters for
/// real-time pipelines. The C benchmark uses a simple average (sum / runs).
fn percentile(mut times: Vec<Duration>, p: f64) -> Duration {
    if times.is_empty() {
        return Duration::ZERO;
    }
    times.sort_unstable();
    let idx = ((times.len() as f64 - 1.0) * p / 100.0).round() as usize;
    times[idx]
}

// ── PNG loading ───────────────────────────────────────────────────────────────

/// Load a PNG file into raw pixel bytes, returning (pixels, width, height, channels).
///
/// Mirrors the stbi_load() call in qoibench.c. Non-RGB/RGBA color types
/// (grayscale, indexed, etc.) are treated as RGBA by requesting 4-channel
/// output, matching qoibench.c's "if channels != 3, channels = 4" logic.
fn load_png(path: &Path) -> Option<(Vec<u8>, u32, u32, u8)> {
    let file = fs::File::open(path).ok()?;
    let decoder = png::Decoder::new(BufReader::new(file));
    let mut reader = decoder.read_info().ok()?;

    // Determine output channel count: RGB=3, everything else treated as RGBA=4.
    // This matches qoibench.c: `if (channels != 3) { channels = 4; }`
    let channels: u8 = match reader.info().color_type {
        png::ColorType::Rgb => 3,
        _                   => 4,
    };

    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame_info = reader.next_frame(&mut buf).ok()?;
    let pixel_bytes = frame_info.buffer_size();
    buf.truncate(pixel_bytes);

    Some((buf, frame_info.width, frame_info.height, channels))
}

// ── Image benchmark ───────────────────────────────────────────────────────────

/// Benchmark a single PNG file: load pixels, encode to QOI, verify roundtrip,
/// then time N encode and N decode iterations (with one warmup each).
///
/// Returns None if the file cannot be read or the roundtrip fails.
fn bench_image(path: &Path, runs: usize) -> Option<BenchResult> {
    // ── Load PNG ──────────────────────────────────────────────────────────────
    let (pixels, width, height, channels) = load_png(path)?;
    let raw_bytes = pixels.len();

    let desc = qoi::QoiDesc {
        width,
        height,
        channels,
        colorspace: qoi::QOI_SRGB,
    };

    // ── Pre-encode (not timed) ────────────────────────────────────────────────
    // Mirrors qoibench.c: qoi_encode() called once outside the benchmark loop
    // to produce `encoded_qoi` for the decode benchmark.
    let encoded = qoi::encode(&pixels, &desc).ok()?;
    let encoded_bytes = encoded.len();

    // ── Roundtrip verification ────────────────────────────────────────────────
    // Mirrors qoibench.c's opt_noverify=false default:
    //   qoi_desc dc;
    //   void *pixels_qoi = qoi_decode(encoded_qoi, encoded_qoi_size, &dc, channels);
    //   if (memcmp(pixels, pixels_qoi, w * h * channels) != 0) { ERROR(...); }
    let (decoded, _desc) = qoi::decode(&encoded, channels).ok()?;
    if pixels != decoded.as_slice() {
        eprintln!(
            "ROUNDTRIP MISMATCH for {:?} — skipping",
            path.file_name().unwrap_or_default()
        );
        return None;
    }

    // ── Encode benchmark ──────────────────────────────────────────────────────
    // One warmup run excluded from timing, matching BENCHMARK_FN's i=0 iteration.
    let _ = qoi::encode(&pixels, &desc);

    let encode_times: Vec<Duration> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            let _ = qoi::encode(&pixels, &desc).unwrap();
            t.elapsed()
        })
        .collect();

    let encode_p99 = percentile(encode_times, 99.0);

    // ── Decode benchmark ──────────────────────────────────────────────────────
    // One warmup run excluded from timing.
    let _ = qoi::decode(&encoded, channels);

    let decode_times: Vec<Duration> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            let _ = qoi::decode(&encoded, channels).unwrap();
            t.elapsed()
        })
        .collect();

    let decode_p99 = percentile(decode_times, 99.0);

    Some(BenchResult {
        filename: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        width,
        height,
        raw_bytes,
        encoded_bytes,
        encode_p99,
        decode_p99,
    })
}

// ── Directory walker ──────────────────────────────────────────────────────────

/// Collect all .png files under `dir`, recursing into subdirectories.
/// Mirrors qoibench.c's benchmark_directory() recursive DT_DIR traversal
/// (default behavior when opt_norecurse=0).
fn collect_pngs(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return paths;
    };
    let mut subdirs: Vec<PathBuf> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            subdirs.push(path);
        } else if path.extension().and_then(|e| e.to_str()) == Some("png") {
            paths.push(path);
        }
    }

    // Recurse after collecting the current directory (breadth-first within level).
    for sub in subdirs {
        paths.extend(collect_pngs(&sub));
    }

    paths.sort(); // deterministic order
    paths
}

// ── Reporting ─────────────────────────────────────────────────────────────────

fn print_header() {
    println!(
        "{:<44} {:>10}  {:>12}  {:>12}  {:>12}  {:>12}  {:>7}",
        "file", "pixels", "enc_p99_ms", "dec_p99_ms", "enc_Mpps", "dec_Mpps", "ratio"
    );
    println!("{}", "-".repeat(120));
}

fn print_result(r: &BenchResult) {
    let px      = r.width as f64 * r.height as f64;
    let enc_ms  = r.encode_p99.as_secs_f64() * 1000.0;
    let dec_ms  = r.decode_p99.as_secs_f64() * 1000.0;

    // Throughput: megapixels per second.
    // Matches qoibench.c: `px / ((double)res.libs[i].encode_time / 1000.0)`
    // where encode_time is in nanoseconds. We use Duration::as_secs_f64() × 1e6.
    let enc_mpps = if r.encode_p99.is_zero() { 0.0 } else { px / (r.encode_p99.as_secs_f64() * 1e6) };
    let dec_mpps = if r.decode_p99.is_zero() { 0.0 } else { px / (r.decode_p99.as_secs_f64() * 1e6) };
    let ratio    = r.encoded_bytes as f64 / r.raw_bytes as f64 * 100.0;

    println!(
        "{:<44} {:>10}  {:>12.3}  {:>12.3}  {:>12.3}  {:>12.3}  {:>6.1}%",
        // Truncate long filenames for alignment.
        if r.filename.len() > 44 { &r.filename[..44] } else { &r.filename },
        r.width as usize * r.height as usize,
        enc_ms,
        dec_ms,
        enc_mpps,
        dec_mpps,
        ratio,
    );
}

/// Serialize one BenchResult to a JSON object string (no external dependencies).
/// DECISIONS.md §11: We hand-roll minimal JSON rather than pulling in serde,
/// keeping the binary dependency count at zero for the core codec and minimal
/// for the tools. The output format is intentionally simple: one object per line
/// inside a top-level array, readable by any JSON parser.
fn result_to_json(r: &BenchResult, runs: usize) -> String {
    let px       = r.width as f64 * r.height as f64;
    let enc_ms   = r.encode_p99.as_secs_f64() * 1000.0;
    let dec_ms   = r.decode_p99.as_secs_f64() * 1000.0;
    let enc_mpps = if r.encode_p99.is_zero() { 0.0 } else { px / (r.encode_p99.as_secs_f64() * 1e6) };
    let dec_mpps = if r.decode_p99.is_zero() { 0.0 } else { px / (r.decode_p99.as_secs_f64() * 1e6) };

    format!(
        "    {{\"file\":\"{}\",\"width\":{},\"height\":{},\"raw_bytes\":{},\
\"encoded_bytes\":{},\"runs\":{},\
\"encode_p99_ms\":{:.4},\"decode_p99_ms\":{:.4},\
\"encode_mpps\":{:.4},\"decode_mpps\":{:.4},\
\"compression_ratio\":{:.4}}}",
        // Escape backslashes and double-quotes so the filename is valid JSON.
        r.filename.replace('\\', "\\\\").replace('"', "\\\""),
        r.width,
        r.height,
        r.raw_bytes,
        r.encoded_bytes,
        runs,
        enc_ms,
        dec_ms,
        enc_mpps,
        dec_mpps,
        r.encoded_bytes as f64 / r.raw_bytes as f64,
    )
}

/// Write bench/results.json with all per-image results plus a grand-total summary.
fn write_results_json(results: &[BenchResult], runs: usize) {
    let total_raw: usize = results.iter().map(|r| r.raw_bytes).sum();
    let total_enc: usize = results.iter().map(|r| r.encoded_bytes).sum();
    let enc_p99_all = percentile(results.iter().map(|r| r.encode_p99).collect(), 99.0);
    let dec_p99_all = percentile(results.iter().map(|r| r.decode_p99).collect(), 99.0);

    let image_lines: Vec<String> = results.iter().map(|r| result_to_json(r, runs)).collect();

    let json = format!(
        "{{\n  \"runs\": {},\n  \"image_count\": {},\n  \
\"overall_encode_p99_ms\": {:.4},\n  \
\"overall_decode_p99_ms\": {:.4},\n  \
\"total_raw_bytes\": {},\n  \
\"total_encoded_bytes\": {},\n  \
\"overall_compression_ratio\": {:.4},\n  \
\"images\": [\n{}\n  ]\n}}",
        runs,
        results.len(),
        enc_p99_all.as_secs_f64() * 1000.0,
        dec_p99_all.as_secs_f64() * 1000.0,
        total_raw,
        total_enc,
        total_enc as f64 / total_raw.max(1) as f64,
        image_lines.join(",\n"),
    );

    // Create bench/ directory if it doesn't exist.
    fs::create_dir_all("bench").ok();
    match fs::write("bench/results.json", &json) {
        Ok(())   => println!("\nResults written to bench/results.json"),
        Err(e)   => eprintln!("\nWarning: could not write bench/results.json: {e}"),
    }
}

// ── Entry point ───────────────────────────────────────────────────────────────

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 3 {
        eprintln!("Usage: qoibench <runs> <images_directory>");
        eprintln!();
        eprintln!("Arguments:");
        eprintln!("  runs   Number of timed iterations per image (try 50)");
        eprintln!("  dir    Directory containing .png files (searched recursively)");
        eprintln!();
        eprintln!("Examples:");
        eprintln!("  qoibench 10 tests/images/");
        eprintln!("  qoibench 1  tests/images/");
        std::process::exit(1);
    }

    let runs: usize = args[1].parse().unwrap_or_else(|_| {
        eprintln!("Error: '{}' is not a valid run count (must be a positive integer)", args[1]);
        std::process::exit(1);
    });
    if runs == 0 {
        eprintln!("Error: runs must be >= 1");
        std::process::exit(1);
    }

    let dir = Path::new(&args[2]);
    if !dir.is_dir() {
        eprintln!("Error: {:?} is not a directory", dir);
        std::process::exit(1);
    }

    // Collect all PNG files (recursive, sorted).
    let png_paths = collect_pngs(dir);
    if png_paths.is_empty() {
        println!("No .png files found in {:?}", dir);
        std::process::exit(0);
    }

    println!(
        "Benchmarking {} PNG files in {:?} — {} runs each\n",
        png_paths.len(),
        dir,
        runs,
    );

    print_header();

    let mut results: Vec<BenchResult> = Vec::new();
    let mut skipped = 0usize;

    for path in &png_paths {
        match bench_image(path, runs) {
            Some(r) => {
                print_result(&r);
                results.push(r);
            }
            None => {
                eprintln!("  (skipped: {:?})", path.file_name().unwrap_or_default());
                skipped += 1;
            }
        }
    }

    if results.is_empty() {
        println!("No images could be benchmarked.");
        std::process::exit(1);
    }

    // ── Grand total ───────────────────────────────────────────────────────────
    // Mirrors qoibench.c's "Grand total for <path>" section.
    println!("{}", "=".repeat(120));

    let total_raw: usize  = results.iter().map(|r| r.raw_bytes).sum();
    let total_enc: usize  = results.iter().map(|r| r.encoded_bytes).sum();
    let enc_p99_all = percentile(results.iter().map(|r| r.encode_p99).collect(), 99.0);
    let dec_p99_all = percentile(results.iter().map(|r| r.decode_p99).collect(), 99.0);

    // Compute grand total Mpps using p99 across all images.
    let total_px: f64 = results.iter().map(|r| r.width as f64 * r.height as f64).sum();
    let enc_mpps_total = if enc_p99_all.is_zero() { 0.0 } else { total_px / (enc_p99_all.as_secs_f64() * 1e6) };
    let dec_mpps_total = if dec_p99_all.is_zero() { 0.0 } else { total_px / (dec_p99_all.as_secs_f64() * 1e6) };
    let ratio_total = total_enc as f64 / total_raw.max(1) as f64 * 100.0;

    println!(
        "{:<44} {:>10}  {:>12.3}  {:>12.3}  {:>12.3}  {:>12.3}  {:>6.1}%",
        format!("TOTAL ({} images, {} skipped)", results.len(), skipped),
        total_px as usize,
        enc_p99_all.as_secs_f64() * 1000.0,
        dec_p99_all.as_secs_f64() * 1000.0,
        enc_mpps_total,
        dec_mpps_total,
        ratio_total,
    );

    // ── Write results.json ────────────────────────────────────────────────────
    write_results_json(&results, runs);
}