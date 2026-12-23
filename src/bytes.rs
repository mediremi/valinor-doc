//! Numbers and parts of a file, the lowest byte first. What isn't there makes
//! the file unreadable.

use crate::{Refusal, Result};

pub fn slice(bytes: &[u8], at: usize, length: usize) -> Result<&[u8]> {
    at.checked_add(length)
        .and_then(|end| bytes.get(at..end))
        .ok_or(Refusal::Unreadable)
}

pub fn u8_at(bytes: &[u8], at: usize) -> Result<u8> {
    bytes.get(at).copied().ok_or(Refusal::Unreadable)
}

pub fn u16_at(bytes: &[u8], at: usize) -> Result<u16> {
    let two = slice(bytes, at, 2)?;
    Ok(u16::from_le_bytes([two[0], two[1]]))
}

pub fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u16_at(bytes, at)? as u32 | (u16_at(bytes, at.saturating_add(2))? as u32) << 16)
}

pub fn usize_at(bytes: &[u8], at: usize) -> Result<usize> {
    Ok(u32_at(bytes, at)? as usize)
}
