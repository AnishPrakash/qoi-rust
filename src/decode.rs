// src/decode.rs
use crate::types::*;

/// Decode QOI-encoded data back into raw pixel bytes.
///
/// # Arguments
/// - `data`     — The complete QOI file as a byte slice: header + chunks + 8-byte padding.
/// - `channels` — Output channel override:
///                `0` = use channel count from the file header,
///                `3` = force RGB output,
///                `4` = force RGBA output.
///
/// # Returns
/// `Ok((Vec<u8>, QoiDesc))` — raw pixel bytes and the descriptor parsed from the header.
///
/// If `channels` is non-zero (override), the **returned** `QoiDesc.channels` still
/// reflects the **file's** stored channel count, not the override. This matches the
/// C behavior: `desc->channels` is always what the file claims.
///
/// `Err(QoiError)` — if the input is invalid, too short, or has a bad header.
///
/// # Behavioral equivalence
/// For all valid QOI files, this function produces output identical to `qoi_decode()` in C.
/// For invalid inputs it returns `Err` rather than `NULL`, but never panics or reads out
/// of bounds — even on adversarial input.
pub fn decode(data: &[u8], channels: u8) -> Result<(Vec<u8>, QoiDesc), QoiError> {
    // ── Parameter validation ─────────────────────────────────────────────────
    if channels != 0 && channels != 3 && channels != 4 {
        return Err(QoiError::InvalidChannels);
    }

    // Minimum valid QOI file: 14-byte header + 8-byte padding = 22 bytes.
    if data.len() < QOI_HEADER_SIZE + QOI_PADDING.len() {
        return Err(QoiError::InputTooSmall);
    }

    // ── Parse header ─────────────────────────────────────────────────────────
    // DECISIONS.md: C uses a hand-rolled qoi_read_32() that advances a pointer
    // and accumulates bytes with shifts and ORs. We use from_be_bytes() with
    // array literals — bounds-safe, intent-explicit, identical codegen.
    let magic      = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
    let width      = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    let height     = u32::from_be_bytes([data[8], data[9], data[10], data[11]]);
    let file_channels   = data[12];
    let file_colorspace = data[13];

    // ── Header validation ────────────────────────────────────────────────────
    if magic != QOI_MAGIC {
        return Err(QoiError::InvalidMagic);
    }
    if file_channels < 3 || file_channels > 4 {
        return Err(QoiError::InvalidChannels);
    }
    if file_colorspace > 1 {
        return Err(QoiError::InvalidColorspace);
    }
    if width == 0 || height == 0 {
        return Err(QoiError::InvalidParameters);
    }
    if height >= QOI_PIXELS_MAX / width {
        return Err(QoiError::DimensionsTooLarge);
    }

    // ── Determine output channel count ───────────────────────────────────────
    // DECISIONS.md: C mutates its local `channels` variable in the zero case.
    // We use a separate `out_ch` to separate the caller's override from the
    // file's stored channel count, making the intent visible.
    let out_ch = if channels == 0 {
        file_channels as usize
    } else {
        channels as usize
    };

    // The returned descriptor always reflects what the FILE says.
    let desc = QoiDesc {
        width,
        height,
        channels: file_channels,
        colorspace: file_colorspace,
    };

    // ── Output buffer ────────────────────────────────────────────────────────
    let px_count = width as usize * height as usize;
    let mut pixels = vec![0u8; px_count * out_ch];

    // ── Decoder state ─────────────────────────────────────────────────────────
    let mut index = [Pixel::default(); 64]; // 64-entry running array
    let mut px    = Pixel { r: 0, g: 0, b: 0, a: 255 }; // initial pixel per spec
    let mut run: u32 = 0; // pixels remaining in current run

    // Stop reading chunks at data.len() - 8 (past the end marker).
    let chunks_len = data.len() - QOI_PADDING.len();
    let mut p = QOI_HEADER_SIZE; // byte cursor into data[]

    // ── Main decoding loop ────────────────────────────────────────────────────
    for px_idx in 0..px_count {
        if run > 0 {
            // Still inside a run — reuse current `px`, decrement counter.
            run -= 1;
        } else if p < chunks_len {
            let b1 = data[p];
            p += 1;

            if b1 == QOI_OP_RGB {
                // ── RGB chunk: three channel bytes follow ─────────────────────
                px.r = data[p]; p += 1;
                px.g = data[p]; p += 1;
                px.b = data[p]; p += 1;
                // alpha is inherited from the previous pixel (unchanged)

            } else if b1 == QOI_OP_RGBA {
                // ── RGBA chunk: four channel bytes follow ─────────────────────
                px.r = data[p]; p += 1;
                px.g = data[p]; p += 1;
                px.b = data[p]; p += 1;
                px.a = data[p]; p += 1;

            } else if (b1 & QOI_MASK_2) == QOI_OP_INDEX {
                // ── INDEX chunk: look up a previously stored pixel ────────────
                px = index[(b1 & 0x3f) as usize];

            } else if (b1 & QOI_MASK_2) == QOI_OP_DIFF {
                // ── DIFF chunk: small per-channel diffs, bias 2 ───────────────
                // DECISIONS.md: In C `px.rgba.r += ((b1>>4)&0x03) - 2` uses
                // unsigned char arithmetic that wraps silently. In Rust, u8 + i32
                // would panic in debug mode. We cast to i8 to get the signed value
                // (-2,-1,0,1), then to u8 for wrapping_add (treating -2 as 254, etc.).
                // This produces the same two's-complement result as C.
                let dr = ((b1 >> 4) & 0x03) as i8 - 2;
                let dg = ((b1 >> 2) & 0x03) as i8 - 2;
                let db =  (b1       & 0x03) as i8 - 2;
                px.r = px.r.wrapping_add(dr as u8);
                px.g = px.g.wrapping_add(dg as u8);
                px.b = px.b.wrapping_add(db as u8);

            } else if (b1 & QOI_MASK_2) == QOI_OP_LUMA {
                // ── LUMA chunk: green diff + r/b relative to green ────────────
                // vg:   green delta, 6 bits, bias 32
                // b2 high nibble: dr - dg, 4 bits, bias 8
                // b2 low  nibble: db - dg, 4 bits, bias 8
                let b2 = data[p] as i32; p += 1;
                let vg = (b1 & 0x3f) as i32 - 32;
                let dr = vg - 8 + ((b2 >> 4) & 0x0f);
                let db = vg - 8 +  (b2       & 0x0f);
                // i32 → u8 cast truncates to the low 8 bits, identical to C's
                // unsigned char wrap-around on `px.rgba.r += ...`.
                px.r = px.r.wrapping_add(dr as u8);
                px.g = px.g.wrapping_add(vg as u8);
                px.b = px.b.wrapping_add(db as u8);

            } else if (b1 & QOI_MASK_2) == QOI_OP_RUN {
                // ── RUN chunk: repeat previous pixel ─────────────────────────
                // Stored value has bias -1: value 0 = 1 repeat (the current pixel
                // write below counts as the first occurrence). After loading,
                // `run` holds the count of *additional* pixels to skip.
                run = (b1 & 0x3f) as u32;
            }

            // DECISIONS.md (important): index update is INSIDE `else if p < chunks_len`,
            // NOT inside `if run > 0`. Placing it outside would desync the running
            // array during RUN + INDEX sequences and produce wrong output.
            index[px.hash_index()] = px;
        }

        // ── Write current pixel to output buffer ──────────────────────────────
        let base = px_idx * out_ch;
        pixels[base]     = px.r;
        pixels[base + 1] = px.g;
        pixels[base + 2] = px.b;
        if out_ch == 4 {
            pixels[base + 3] = px.a;
        }
    }

    Ok((pixels, desc))
}