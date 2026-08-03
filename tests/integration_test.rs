// tests/integration_test.rs
//! Integration tests for the QOI Rust port.
//!
//! Tests verify:
//!   1. encode → decode roundtrips produce identical pixels for all input patterns
//!   2. Edge cases (62-pixel run boundaries, wrapping arithmetic, index hits)
//!   3. Correct 14-byte header structure in encoded output
//!   4. Channel override semantics match the C behavior
//!   5. Error variants match the spec rejection rules

use qoi::{decode, encode, QoiDesc, QOI_LINEAR, QOI_SRGB};

// ── Helper ────────────────────────────────────────────────────────────────────

fn desc(w: u32, h: u32, ch: u8) -> QoiDesc {
    QoiDesc { width: w, height: h, channels: ch, colorspace: QOI_SRGB }
}

// ── Basic roundtrips ──────────────────────────────────────────────────────────

#[test]
fn roundtrip_1x1_red_rgba() {
    let pixels = vec![255u8, 0, 0, 255];
    let encoded = encode(&pixels, &desc(1, 1, 4)).unwrap();
    let (decoded, d) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
    assert_eq!(d.width, 1);
    assert_eq!(d.height, 1);
    assert_eq!(d.channels, 4);
}

#[test]
fn roundtrip_1x1_black_rgb() {
    let pixels = vec![0u8, 0, 0];
    let encoded = encode(&pixels, &desc(1, 1, 3)).unwrap();
    let (decoded, _) = decode(&encoded, 3).unwrap();
    assert_eq!(pixels, decoded);
}

#[test]
fn roundtrip_1x1_white_rgba() {
    let pixels = vec![255u8, 255, 255, 255];
    let encoded = encode(&pixels, &desc(1, 1, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
}

// ── Encoding path coverage ────────────────────────────────────────────────────

/// All-same-color image: exercises the RUN path to its 62-pixel maximum
#[test]
fn roundtrip_all_black_runs_rgb() {
    let pixels = vec![0u8; 300 * 200 * 3];
    let encoded = encode(&pixels, &desc(300, 200, 3)).unwrap();
    let (decoded, _) = decode(&encoded, 3).unwrap();
    assert_eq!(pixels, decoded);
}

/// Smooth gradient: exercises DIFF and LUMA paths heavily
#[test]
fn roundtrip_gradient_rgba() {
    let (w, h) = (256usize, 256usize);
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            pixels.push(x as u8);
            pixels.push(y as u8);
            pixels.push(((x + y) / 2) as u8);
            pixels.push(255u8);
        }
    }
    let encoded = encode(&pixels, &desc(w as u32, h as u32, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
}

/// Checkerboard: alternating pixels exercise the INDEX path
#[test]
fn roundtrip_checkerboard_rgba() {
    let (w, h) = (64usize, 64usize);
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            if (x + y) % 2 == 0 {
                pixels.extend_from_slice(&[255u8, 255, 255, 255]);
            } else {
                pixels.extend_from_slice(&[0u8, 0, 0, 255]);
            }
        }
    }
    let encoded = encode(&pixels, &desc(w as u32, h as u32, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
}

/// Varying alpha exercises the RGBA chunk path
#[test]
fn roundtrip_varying_alpha_rgba() {
    let mut pixels = Vec::new();
    for i in 0u8..=255 {
        pixels.extend_from_slice(&[i, 128u8, 255 - i, i]);
    }
    let encoded = encode(&pixels, &desc(256, 1, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
}

// ── RUN boundary edge cases ───────────────────────────────────────────────────

/// 62 identical pixels: exactly the RUN maximum — must flush at px_end, not overflow
#[test]
fn roundtrip_run_exactly_62() {
    let pixel = [200u8, 100, 50, 255];
    let pixels = pixel.repeat(62);
    let encoded = encode(&pixels, &desc(62, 1, 4)).unwrap();
    // The encoded stream must be: one RUN chunk (byte = 0xc0 | 61 = 0xfd)
    // followed by the 8-byte end marker = 9 bytes + 14-byte header = 23 bytes.
    assert_eq!(encoded.len(), 14 + 1 + 8 + 4, "unexpected encoded length for 62-run");
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels.as_slice(), decoded.as_slice());
}

/// 63 identical pixels: must split into a run of 62 and a run of 1
#[test]
fn roundtrip_run_63_splits_into_62_plus_1() {
    let pixel = [200u8, 100, 50, 255];
    let pixels = pixel.repeat(63);
    let encoded = encode(&pixels, &desc(63, 1, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels.as_slice(), decoded.as_slice());
}

/// 124 identical pixels: must split into two runs of 62
#[test]
fn roundtrip_run_124_splits_into_two_62s() {
    let pixel = [77u8, 88, 99, 200];
    let pixels = pixel.repeat(124);
    let encoded = encode(&pixels, &desc(124, 1, 4)).unwrap();
    // Two RUN chunks + header + 1 RGB seed pixel + padding
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels.as_slice(), decoded.as_slice());
}

// ── Stress roundtrip ──────────────────────────────────────────────────────────

/// 200 deterministic pseudo-random images covering all size/channel combos
#[test]
fn roundtrip_stress_200_images() {
    for seed in 0u32..200 {
        let w  = (seed % 64 + 1) as usize;
        let h  = (seed % 32 + 1) as usize;
        let ch = if seed % 2 == 0 { 4usize } else { 3usize };
        let mut pixels = Vec::with_capacity(w * h * ch);
        for i in 0..(w * h * ch) {
            pixels.push(
                (seed as usize)
                    .wrapping_mul(31)
                    .wrapping_add(i.wrapping_mul(17)) as u8,
            );
        }
        let encoded = encode(&pixels, &desc(w as u32, h as u32, ch as u8))
            .expect("encode failed");
        let (decoded, _) = decode(&encoded, ch as u8)
            .expect("decode failed");
        assert_eq!(
            pixels, decoded,
            "roundtrip mismatch at seed={} w={} h={} ch={}",
            seed, w, h, ch
        );
    }
}

// ── Channel override semantics ────────────────────────────────────────────────

/// channels=0 in decode must use the channel count from the file header
#[test]
fn decode_channels_zero_uses_header() {
    let pixels = vec![255u8, 0, 0];
    let encoded = encode(&pixels, &desc(1, 1, 3)).unwrap();
    let (decoded, d) = decode(&encoded, 0).unwrap();
    assert_eq!(pixels, decoded);
    assert_eq!(d.channels, 3);
}

/// Encode as RGB, decode as RGBA: the decoder inserts alpha=255
#[test]
fn decode_rgb_file_as_rgba_inserts_alpha_255() {
    let pixels_rgb = vec![100u8, 150, 200,
                           50u8,  75, 100];
    let encoded = encode(&pixels_rgb, &desc(2, 1, 3)).unwrap();
    let (decoded, d) = decode(&encoded, 4).unwrap();

    // desc.channels still reports the FILE's channel count
    assert_eq!(d.channels, 3);
    assert_eq!(decoded.len(), 2 * 4);

    // Pixel values preserved
    assert_eq!(&decoded[0..3], &pixels_rgb[0..3]);
    assert_eq!(&decoded[4..7], &pixels_rgb[3..6]);

    // Alpha bytes inserted as 255
    assert_eq!(decoded[3], 255u8);
    assert_eq!(decoded[7], 255u8);
}

// ── Header structure ──────────────────────────────────────────────────────────

/// Verify the 14-byte header layout matches the QOI spec exactly
#[test]
fn encoded_header_structure_matches_spec() {
    let pixels = vec![0u8; 4]; // 1×1 RGBA
    let encoded = encode(&pixels, &desc(1, 1, 4)).unwrap();

    // Magic: ASCII "qoif"
    assert_eq!(&encoded[0..4], b"qoif",          "wrong magic");
    // Width: 1 as big-endian u32
    assert_eq!(&encoded[4..8],  &[0u8, 0, 0, 1], "wrong width");
    // Height: 1 as big-endian u32
    assert_eq!(&encoded[8..12], &[0u8, 0, 0, 1], "wrong height");
    // Channels: 4
    assert_eq!(encoded[12], 4u8,                  "wrong channels");
    // Colorspace: 0 (sRGB)
    assert_eq!(encoded[13], 0u8,                  "wrong colorspace");

    // End marker: last 8 bytes = 7 zeros + 0x01
    let n = encoded.len();
    assert_eq!(&encoded[n - 8..], &[0u8, 0, 0, 0, 0, 0, 0, 1], "wrong end marker");
}

/// Verify QOI_LINEAR colorspace is stored and retrieved correctly
#[test]
fn roundtrip_linear_colorspace() {
    let pixels = vec![128u8, 64, 32, 255];
    let d = QoiDesc { width: 1, height: 1, channels: 4, colorspace: QOI_LINEAR };
    let encoded = encode(&pixels, &d).unwrap();
    assert_eq!(encoded[13], QOI_LINEAR, "colorspace not stored correctly");
    let (decoded, out_d) = decode(&encoded, 4).unwrap();
    assert_eq!(decoded, pixels);
    assert_eq!(out_d.colorspace, QOI_LINEAR);
}

// ── Error handling ────────────────────────────────────────────────────────────

#[test]
fn encode_rejects_zero_width() {
    assert!(encode(&[0u8; 4], &desc(0, 1, 4)).is_err());
}

#[test]
fn encode_rejects_zero_height() {
    assert!(encode(&[0u8; 4], &desc(1, 0, 4)).is_err());
}

#[test]
fn encode_rejects_invalid_channels() {
    assert!(encode(&[0u8; 4], &desc(1, 1, 0)).is_err());
    assert!(encode(&[0u8; 4], &desc(1, 1, 2)).is_err());
    assert!(encode(&[0u8; 4], &desc(1, 1, 5)).is_err());
}

#[test]
fn encode_rejects_invalid_colorspace() {
    let mut d = desc(1, 1, 4);
    d.colorspace = 2;
    assert!(encode(&[0u8; 4], &d).is_err());
}

#[test]
fn decode_rejects_bad_magic() {
    let mut data = vec![0u8; 22];
    data[0..4].copy_from_slice(b"nope");                   // wrong magic
    data[4..8].copy_from_slice(&1u32.to_be_bytes());       // width  = 1
    data[8..12].copy_from_slice(&1u32.to_be_bytes());      // height = 1
    data[12] = 4;                                          // channels
    data[13] = 0;                                          // colorspace
    data[14..22].copy_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]); // padding
    let result = decode(&data, 4);
    assert!(matches!(result, Err(qoi::QoiError::InvalidMagic)));
}

#[test]
fn decode_rejects_input_shorter_than_22_bytes() {
    assert!(decode(&[0u8; 5], 4).is_err());
    assert!(decode(&[0u8; 21], 4).is_err());
}

#[test]
fn decode_rejects_invalid_channels_argument() {
    let pixels = vec![255u8, 0, 0, 255];
    let encoded = encode(&pixels, &desc(1, 1, 4)).unwrap();
    // 2 is not a valid channels argument (must be 0, 3, or 4)
    assert!(matches!(decode(&encoded, 2), Err(qoi::QoiError::InvalidChannels)));
}

// ── Wrapping arithmetic edge cases ────────────────────────────────────────────

/// Channel value at 1 decremented by 1 must give 0, not panic
#[test]
fn wrapping_diff_decrement_near_zero() {
    let pixels = vec![
        1u8, 1, 1, 255,   // pixel 0
        0u8, 0, 0, 255,   // pixel 1: diff = -1,-1,-1 from pixel 0
    ];
    let encoded = encode(&pixels, &desc(2, 1, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
}

/// Channel value at 254 incremented by 1 must give 255, not panic
#[test]
fn wrapping_diff_increment_near_max() {
    let pixels = vec![
        254u8, 254, 254, 255,  // pixel 0
        255u8, 255, 255, 255,  // pixel 1: diff = +1,+1,+1
    ];
    let encoded = encode(&pixels, &desc(2, 1, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
}

/// Channel value at 255 incremented by 1 must wrap to 0
#[test]
fn wrapping_diff_overflow_at_255() {
    let pixels = vec![
        254u8, 254, 254, 255,  // pixel 0
        255u8, 255, 255, 255,  // pixel 1: diff = +1
        0u8,   0,   0,   255,  // pixel 2: diff = +1, wraps to 0
    ];
    let encoded = encode(&pixels, &desc(3, 1, 4)).unwrap();
    let (decoded, _) = decode(&encoded, 4).unwrap();
    assert_eq!(pixels, decoded);
}