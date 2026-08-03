// src/bin/qoiconv.rs
//! Command-line image converter: PNG ↔ QOI.
//! Direct port of qoiconv.c from the original C repository.
//!
//! Usage:  qoiconv <infile> <outfile>
//! Examples:
//!   qoiconv input.png  output.qoi
//!   qoiconv input.qoi  output.png

use std::{env, process};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: qoiconv <infile> <outfile>");
        eprintln!("Examples:");
        eprintln!("  qoiconv input.png output.qoi");
        eprintln!("  qoiconv input.qoi output.png");
        process::exit(1);
    }

    let in_path  = &args[1];
    let out_path = &args[2];

    // ── Decode input file ─────────────────────────────────────────────────────
    let (pixels, width, height, channels) =
        if in_path.ends_with(".png") {
            load_png(in_path)
        } else if in_path.ends_with(".qoi") {
            let (px, desc) = qoi::read_file(in_path, 0).unwrap_or_else(|e| {
                eprintln!("Error decoding {}: {}", in_path, e);
                process::exit(1);
            });
            (px, desc.width, desc.height, desc.channels)
        } else {
            eprintln!("Unsupported input format (expected .png or .qoi)");
            process::exit(1);
        };

    // ── Encode output file ────────────────────────────────────────────────────
    if out_path.ends_with(".qoi") {
        let desc = qoi::QoiDesc {
            width,
            height,
            channels,
            colorspace: qoi::QOI_SRGB,
        };
        qoi::write_file(out_path, &pixels, &desc).unwrap_or_else(|e| {
            eprintln!("Error encoding {}: {}", out_path, e);
            process::exit(1);
        });
    } else if out_path.ends_with(".png") {
        save_png(out_path, &pixels, width, height, channels);
    } else {
        eprintln!("Unsupported output format (expected .png or .qoi)");
        process::exit(1);
    }

    println!("Converted: {} → {}", in_path, out_path);
}

/// Load a PNG file and return (pixels, width, height, channels).
/// Mirrors stbi_load() + stbi_info() behavior in qoiconv.c:
/// forces channels to 4 for anything that isn't plain RGB.
fn load_png(path: &str) -> (Vec<u8>, u32, u32, u8) {
    use std::fs::File;
    use std::io::BufReader;

    let file = File::open(path).unwrap_or_else(|e| {
        eprintln!("Cannot open {}: {}", path, e);
        process::exit(1);
    });

    let decoder = png::Decoder::new(BufReader::new(file));
    let mut reader = decoder.read_info().unwrap_or_else(|e| {
        eprintln!("Cannot read PNG header {}: {}", path, e);
        process::exit(1);
    });

    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap_or_else(|e| {
        eprintln!("Cannot decode PNG {}: {}", path, e);
        process::exit(1);
    });

    // Mirror qoiconv.c: force RGBA for anything that isn't plain RGB.
    // `if(channels != 3) { channels = 4; }` in C.
    let channels = match info.color_type {
        png::ColorType::Rgb  => 3u8,
        png::ColorType::Rgba => 4u8,
        _                    => 4u8,
    };

    let pixels = buf[..info.buffer_size()].to_vec();
    (pixels, info.width, info.height, channels)
}

/// Write raw pixels to a PNG file.
fn save_png(path: &str, pixels: &[u8], width: u32, height: u32, channels: u8) {
    use std::fs::File;
    use std::io::BufWriter;

    let file = File::create(path).unwrap_or_else(|e| {
        eprintln!("Cannot create {}: {}", path, e);
        process::exit(1);
    });

    let color_type = if channels == 3 {
        png::ColorType::Rgb
    } else {
        png::ColorType::Rgba
    };

    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(color_type);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap_or_else(|e| {
        eprintln!("Cannot write PNG header {}: {}", path, e);
        process::exit(1);
    });
    writer.write_image_data(pixels).unwrap_or_else(|e| {
        eprintln!("Cannot write PNG data {}: {}", path, e);
        process::exit(1);
    });
}