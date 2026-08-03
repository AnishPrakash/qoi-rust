// src/io.rs
//! File-level I/O wrappers.
//! Mirrors `qoi_read()` and `qoi_write()` from qoi.h.

use std::fs;
use std::io::Write;

use crate::decode::decode;
use crate::encode::encode;
use crate::types::{QoiDesc, QoiError};

/// Read a QOI file from disk and decode it.
///
/// Analogous to `qoi_read()` in C.
///
/// # Arguments
/// - `path`     — Path to the `.qoi` file.
/// - `channels` — Output channel override: `0` = from file header, `3` = RGB, `4` = RGBA.
///
/// # Returns
/// `Ok((pixels, desc))` or `Err(QoiError::IoError)` if the file cannot be read.
pub fn read_file(path: &str, channels: u8) -> Result<(Vec<u8>, QoiDesc), QoiError> {
    let data = fs::read(path).map_err(|_| QoiError::IoError)?;
    decode(&data, channels)
}

/// Encode pixels and write a QOI file to disk.
///
/// Analogous to `qoi_write()` in C.
///
/// # Returns
/// `Ok(bytes_written)` or `Err(QoiError)`.
pub fn write_file(path: &str, pixels: &[u8], desc: &QoiDesc) -> Result<usize, QoiError> {
    let encoded = encode(pixels, desc)?;
    let len = encoded.len();
    let mut file = fs::File::create(path).map_err(|_| QoiError::IoError)?;
    file.write_all(&encoded).map_err(|_| QoiError::IoError)?;
    Ok(len)
}