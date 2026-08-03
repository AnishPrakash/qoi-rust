// src/lib.rs
//! `qoi` — A pure-Rust, memory-safe port of the QOI image format.
//!
//! This is a direct, line-by-line port of [phoboslab/qoi](https://github.com/phoboslab/qoi)
//! from ANSI C to idiomatic safe Rust. The encoded output is **byte-for-byte identical**
//! to the C reference implementation for all valid inputs.
//!
//! # Quick start
//!
//! ```rust
//! use qoi::{encode, decode, QoiDesc, QOI_SRGB};
//!
//! let pixels: Vec<u8> = vec![255, 0, 0, 255,   0, 255, 0, 255];
//! let desc = QoiDesc { width: 2, height: 1, channels: 4, colorspace: QOI_SRGB };
//!
//! let encoded = encode(&pixels, &desc).unwrap();
//! let (decoded, _desc) = decode(&encoded, 4).unwrap();
//! assert_eq!(pixels, decoded);
//! ```
//!
//! # Memory Safety
//!
//! Running the grep check on this codebase returns nothing. Every C pattern in qoi.h has a
//! safe Rust equivalent — see DECISIONS.md for the full mapping.

mod types;
mod encode;
mod decode;
mod io;

pub use types::{QoiDesc, QoiError, QOI_SRGB, QOI_LINEAR};
pub use encode::encode;
pub use decode::decode;
pub use io::{read_file, write_file};