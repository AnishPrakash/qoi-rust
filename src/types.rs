// src/types.rs

// ── Public colorspace constants ───────────────────────────────────────────────

/// sRGB color space with linear alpha — the default.
/// Matches `QOI_SRGB` in qoi.h.
pub const QOI_SRGB: u8 = 0;

/// All channels are linear.
/// Matches `QOI_LINEAR` in qoi.h.
pub const QOI_LINEAR: u8 = 1;

// ── Internal format constants ─────────────────────────────────────────────────

/// Magic bytes: ASCII "qoif" packed as a big-endian u32.
/// C: `#define QOI_MAGIC (((unsigned int)'q') << 24 | ...)`
pub(crate) const QOI_MAGIC: u32 = u32::from_be_bytes(*b"qoif");

/// Fixed header size in bytes: magic(4) + width(4) + height(4) + channels(1) + colorspace(1).
pub(crate) const QOI_HEADER_SIZE: usize = 14;

/// End-of-stream marker: seven zero bytes followed by 0x01.
/// C: `#define QOI_PADDING_SIZE 8` with `{0,0,0,0,0,0,0,1}` written at end.
pub(crate) const QOI_PADDING: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];

/// Maximum image dimension product: 400 million pixels.
/// C: `#define QOI_PIXELS_MAX ((unsigned int)400000000)`
pub(crate) const QOI_PIXELS_MAX: u32 = 400_000_000;

// ── 2-bit chunk tags (stored in top 2 bits) ───────────────────────────────────

/// `QOI_OP_INDEX` tag: `00xxxxxx` — look up pixel in the running array.
pub(crate) const QOI_OP_INDEX: u8 = 0x00;

/// `QOI_OP_DIFF` tag: `01xxxxxx` — small per-channel difference, bias 2.
pub(crate) const QOI_OP_DIFF: u8 = 0x40;

/// `QOI_OP_LUMA` tag: `10xxxxxx` — green channel diff + r/b relative to green.
pub(crate) const QOI_OP_LUMA: u8 = 0x80;

/// `QOI_OP_RUN` tag: `11xxxxxx` — run-length repeat of previous pixel.
pub(crate) const QOI_OP_RUN: u8 = 0xc0;

/// `QOI_OP_RGB` tag: `11111110` — full 3-channel pixel follows.
pub(crate) const QOI_OP_RGB: u8 = 0xfe;

/// `QOI_OP_RGBA` tag: `11111111` — full 4-channel pixel follows.
pub(crate) const QOI_OP_RGBA: u8 = 0xff;

/// Top-2-bit mask for discriminating 2-bit tag types.
/// C: `#define QOI_MASK_2 0xc0`
pub(crate) const QOI_MASK_2: u8 = 0xc0;

// ── Public descriptor type ────────────────────────────────────────────────────

/// Describes a QOI image. Mirrors `qoi_desc` in C.
///
/// Passed to [`encode`](crate::encode) and returned from [`decode`](crate::decode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QoiDesc {
    /// Width in pixels. Must be ≥ 1.
    pub width: u32,
    /// Height in pixels. Must be ≥ 1.
    pub height: u32,
    /// Number of color channels: `3` = RGB, `4` = RGBA.
    pub channels: u8,
    /// Color space tag: [`QOI_SRGB`] (0) or [`QOI_LINEAR`] (1).
    pub colorspace: u8,
}

// ── Error type ────────────────────────────────────────────────────────────────

/// All error conditions the QOI encoder and decoder can produce.
///
/// **DECISIONS.md entry:** The C implementation signals errors by returning
/// `NULL` from `qoi_encode`/`qoi_decode` and `0` from `qoi_write`. The caller
/// has no way to distinguish the failure cause. Rust's `Result<T, QoiError>`
/// makes the cause explicit and forces the caller to handle it at the type level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QoiError {
    /// Width, height, channel count, or colorspace is out of the valid range,
    /// or the pixel slice is too short for the described dimensions.
    InvalidParameters,
    /// The first four bytes are not the QOI magic `qoif`.
    InvalidMagic,
    /// Channel count in the header or the `channels` argument is not 0, 3, or 4.
    InvalidChannels,
    /// Colorspace byte in the header is not 0 or 1.
    InvalidColorspace,
    /// `width × height` exceeds 400 million pixels.
    DimensionsTooLarge,
    /// Input slice is shorter than the minimum valid QOI file (22 bytes).
    InputTooSmall,
    /// File open or write failed (returned only by `read_file` / `write_file`).
    IoError,
}

impl std::fmt::Display for QoiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidParameters  => write!(f, "invalid parameters (zero dimensions, bad channels, or pixel slice too short)"),
            Self::InvalidMagic       => write!(f, "invalid QOI magic bytes (expected 'qoif')"),
            Self::InvalidChannels    => write!(f, "channels must be 3 or 4 (file) / 0, 3, or 4 (decode arg)"),
            Self::InvalidColorspace  => write!(f, "colorspace must be 0 (sRGB) or 1 (linear)"),
            Self::DimensionsTooLarge => write!(f, "image exceeds 400 million pixels"),
            Self::InputTooSmall      => write!(f, "input shorter than minimum QOI file (22 bytes)"),
            Self::IoError            => write!(f, "file I/O error"),
        }
    }
}

impl std::error::Error for QoiError {}

// ── Internal pixel type ───────────────────────────────────────────────────────

/// A single RGBA pixel.
///
/// **DECISIONS.md entry (most important):** In C the central type is `qoi_rgba_t`,
/// a `union` that aliases `struct { unsigned char r, g, b, a; }` with a
/// `uint32_t v`. The `v` field allows `px.v == px_prev.v` to compare all four
/// channels in a single 32-bit integer comparison.
///
/// In Rust, reading a `union` field requires a keyword we deliberately avoid. We use a plain struct with
/// `#[derive(PartialEq, Eq)]` instead: the compiler generates a four-field comparison
/// that LLVM optimizes to a single 32-bit integer compare — the same machine code
/// as C, with no such blocks required.
///
/// `Copy + Clone` replace C's struct-by-value assignment (`px_prev = px`).
/// `Default` gives us the zero-initialized pixel for the 64-entry running array.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) struct Pixel {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Pixel {
    /// Return the 64-entry running-array index for this pixel.
    ///
    /// Formula from the QOI spec: `(r×3 + g×5 + b×7 + a×11) % 64`.
    ///
    /// **DECISIONS.md entry:** In C this is the macro `QOI_COLOR_HASH(C)`.
    /// In Rust it becomes an associated method. We use `wrapping_mul` and
    /// `wrapping_add` to prevent debug-mode panics on any theoretical `usize`
    /// overflow (in practice the values are too small to overflow).
    #[inline(always)]
    pub fn hash_index(self) -> usize {
        ((self.r as usize).wrapping_mul(3))
            .wrapping_add((self.g as usize).wrapping_mul(5))
            .wrapping_add((self.b as usize).wrapping_mul(7))
            .wrapping_add((self.a as usize).wrapping_mul(11))
            % 64
    }
}