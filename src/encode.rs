// src/encode.rs
use crate::types::*;

/// Encode raw pixel data into the QOI binary format.
///
/// # Arguments
/// - `pixels`  — Raw pixel bytes, row-major, top-to-bottom.
///               Length must be at least `width × height × channels`.
/// - `desc`    — Image descriptor (width, height, channels, colorspace).
///
/// # Returns
/// `Ok(Vec<u8>)` — the complete QOI file: 14-byte header + chunk stream + 8-byte padding.
/// `Err(QoiError)` — if any parameter violates the spec.
///
/// The output is **byte-for-byte identical** to `qoi_encode()` in C for all valid inputs.
pub fn encode(pixels: &[u8], desc: &QoiDesc) -> Result<Vec<u8>, QoiError> {
    // ── Parameter validation ─────────────────────────────────────────────────
    // Mirrors the guard block at the top of qoi_encode() in C verbatim.
    if desc.width == 0
        || desc.height == 0
        || desc.channels < 3
        || desc.channels > 4
        || desc.colorspace > 1
    {
        return Err(QoiError::InvalidParameters);
    }

    // Guard: width × height must not overflow u32 (mirrors C's check).
    // Uses division to avoid the overflow itself: if height >= MAX/width, reject.
    if desc.height >= QOI_PIXELS_MAX / desc.width {
        return Err(QoiError::DimensionsTooLarge);
    }

    let channels = desc.channels as usize;
    let px_count = desc.width as usize * desc.height as usize;
    let required_input = px_count * channels;

    if pixels.len() < required_input {
        return Err(QoiError::InvalidParameters);
    }

    // ── Output buffer ────────────────────────────────────────────────────────
    // DECISIONS.md: C calls malloc(max_size) once with:
    //   max_size = width × height × (channels + 1) + HEADER_SIZE + PADDING_SIZE
    // We mirror this with Vec::with_capacity(max_size). The pre-allocation
    // eliminates all reallocations. The Vec is returned directly as the output
    // — no separate pointer + length needed, no caller-side free().
    let max_size = px_count * (channels + 1) + QOI_HEADER_SIZE + QOI_PADDING.len();
    let mut out: Vec<u8> = Vec::with_capacity(max_size);

    // ── Write 14-byte header ─────────────────────────────────────────────────
    // DECISIONS.md: C uses a hand-rolled qoi_write_32() that does four
    // byte assignments with manual bit-shifts. Rust's to_be_bytes() expresses
    // the big-endian intent directly and the compiler generates identical code.
    out.extend_from_slice(&QOI_MAGIC.to_be_bytes());   // 4 bytes: "qoif"
    out.extend_from_slice(&desc.width.to_be_bytes());   // 4 bytes
    out.extend_from_slice(&desc.height.to_be_bytes());  // 4 bytes
    out.push(desc.channels);                             // 1 byte
    out.push(desc.colorspace);                          // 1 byte
    // Header total: 14 bytes ✓

    // ── Encoder state ────────────────────────────────────────────────────────
    // 64-entry running array, zero-initialized.
    // C: `qoi_rgba_t index[64]; QOI_ZEROARR(index);`
    let mut index = [Pixel::default(); 64];

    // Run-length counter: number of consecutive pixels matching px_prev.
    let mut run: u32 = 0;

    // Initial "previous pixel" from the spec: {r:0, g:0, b:0, a:255}.
    // C: `qoi_rgba_t px_prev = {.rgba = {.r = 0, .g = 0, .b = 0, .a = 255}}`
    let mut px_prev = Pixel { r: 0, g: 0, b: 0, a: 255 };
    let mut px = px_prev;

    // Index of the last pixel (for detecting end-of-image run flush).
    let px_end = px_count - 1;

    // ── Main encoding loop ────────────────────────────────────────────────────
    // DECISIONS.md: C iterates with a raw byte-offset:
    //   `for (px_pos = 0; px_pos < px_len; px_pos += channels)`
    // We use .chunks_exact(channels).enumerate(). This:
    //   (a) makes the "N bytes per pixel" invariant explicit in the type
    //   (b) eliminates manual offset arithmetic
    //   (c) bounds-checks every pixel access
    //   (d) gives us px_idx for the px_end flush condition
    for (px_idx, chunk) in pixels[..required_input]
        .chunks_exact(channels)
        .enumerate()
    {
        // Load current pixel from the chunk.
        // When channels == 3, px.a stays at px_prev.a (alpha unchanged in RGB mode).
        px.r = chunk[0];
        px.g = chunk[1];
        px.b = chunk[2];
        if channels == 4 {
            px.a = chunk[3];
        }

        if px == px_prev {
            // ── RUN path ─────────────────────────────────────────────────────
            run += 1;
            // Flush run when:
            //   (a) It reaches the maximum of 62 (6 bits → stored as 0..61)
            //   (b) We are at the last pixel (flush before the end marker)
            // The spec stores run - 1 (bias of -1), so 1 run → byte 0, 62 runs → byte 61.
            if run == 62 || px_idx == px_end {
                out.push(QOI_OP_RUN | (run as u8 - 1));
                run = 0;
            }
        } else {
            // ── Non-run paths ─────────────────────────────────────────────────

            // Flush any pending run before encoding the different pixel.
            if run > 0 {
                out.push(QOI_OP_RUN | (run as u8 - 1));
                run = 0;
            }

            let index_pos = px.hash_index();

            if index[index_pos] == px {
                // ── INDEX path ────────────────────────────────────────────────
                // This pixel was seen before and hashes to this slot.
                out.push(QOI_OP_INDEX | index_pos as u8);
            } else {
                // Update the running array with the new pixel.
                index[index_pos] = px;

                if px.a == px_prev.a {
                    // Alpha unchanged → try DIFF or LUMA before falling back to RGB.

                    // DECISIONS.md: C uses `signed char` arithmetic which wraps silently.
                    // Rust u8 arithmetic panics in debug mode. We use wrapping_sub to
                    // compute the difference, then cast to i8 for the signed interpretation.
                    let vr = (px.r.wrapping_sub(px_prev.r)) as i8;
                    let vg = (px.g.wrapping_sub(px_prev.g)) as i8;
                    let vb = (px.b.wrapping_sub(px_prev.b)) as i8;

                    // Luma: green-relative diffs (r minus green, b minus green).
                    let vg_r = vr.wrapping_sub(vg); // dr - dg
                    let vg_b = vb.wrapping_sub(vg); // db - dg

                    if vr > -3 && vr < 2 && vg > -3 && vg < 2 && vb > -3 && vb < 2 {
                        // ── DIFF path ─────────────────────────────────────────
                        // Each channel diff fits in 2 bits with bias 2 (range -2..1 → 0..3).
                        out.push(
                            QOI_OP_DIFF
                                | ((vr + 2) as u8) << 4
                                | ((vg + 2) as u8) << 2
                                | (vb + 2) as u8,
                        );
                    } else if vg_r > -9
                        && vg_r < 8
                        && vg > -33
                        && vg < 32
                        && vg_b > -9
                        && vg_b < 8
                    {
                        // ── LUMA path ─────────────────────────────────────────
                        // Green diff: 6 bits, bias 32 (range -32..31 → 0..63).
                        // r and b diffs relative to green: 4 bits, bias 8 (range -8..7 → 0..15).
                        out.push(QOI_OP_LUMA | (vg + 32) as u8);
                        out.push(((vg_r + 8) as u8) << 4 | (vg_b + 8) as u8);
                    } else {
                        // ── RGB path ──────────────────────────────────────────
                        out.push(QOI_OP_RGB);
                        out.push(px.r);
                        out.push(px.g);
                        out.push(px.b);
                    }
                } else {
                    // ── RGBA path ─────────────────────────────────────────────
                    // Alpha changed — must emit all four channels.
                    out.push(QOI_OP_RGBA);
                    out.push(px.r);
                    out.push(px.g);
                    out.push(px.b);
                    out.push(px.a);
                }
            }
        }

        px_prev = px;
    }

    // ── End marker ────────────────────────────────────────────────────────────
    // Seven zero bytes followed by 0x01. Written verbatim from QOI_PADDING.
    out.extend_from_slice(&QOI_PADDING);

    Ok(out)
}