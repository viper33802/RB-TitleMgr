//! Column value codecs. Every codec may be delta/prefix-compressed against the
//! previous entry's value of the same column within one B-tree node.
//! See docs/vistadb3-format.md.

use crate::{Error, Result};

#[inline]
pub(crate) fn u16_at(b: &[u8], o: usize) -> Result<u16> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or(Error::Truncated(o))
}
#[inline]
pub(crate) fn u32_at(b: &[u8], o: usize) -> Result<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or(Error::Truncated(o))
}
#[inline]
pub(crate) fn i32_at(b: &[u8], o: usize) -> Result<i32> {
    u32_at(b, o).map(|v| v as i32)
}
#[inline]
pub(crate) fn u64_at(b: &[u8], o: usize) -> Result<u64> {
    b.get(o..o + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap())).ok_or(Error::Truncated(o))
}
#[inline]
pub(crate) fn byte_at(b: &[u8], o: usize) -> Result<u8> {
    b.get(o).copied().ok_or(Error::Truncated(o))
}
#[inline]
pub(crate) fn slice(b: &[u8], o: usize, n: usize) -> Result<&[u8]> {
    b.get(o..o + n).ok_or(Error::Truncated(o))
}

fn le_partial(b: &[u8], o: usize, n: usize) -> Result<u64> {
    let s = slice(b, o, n)?;
    let mut buf = [0u8; 8];
    buf[..n].copy_from_slice(s);
    Ok(u64::from_le_bytes(buf))
}

/// Int (4-byte) codec (`im`). First entry: raw i32. Later entries: low 3 bits = byte count - 1,
/// bit 3 = complemented (negative) delta, delta in bits 4+; >4 bytes => 1 prefix byte + raw i32 delta.
pub(crate) fn read_int(b: &[u8], o: usize, prev: Option<i32>) -> Result<(i32, usize)> {
    let Some(prev) = prev else { return Ok((i32_at(b, o)?, o + 4)) };
    let b0 = byte_at(b, o)?;
    let n = (b0 & 7) as usize + 1;
    if n > 4 {
        return Ok((prev.wrapping_add(i32_at(b, o + 1)?), o + 5));
    }
    let mut v = (le_partial(b, o, n)? as u32) >> 4;
    if b0 & 8 != 0 {
        v = !v;
    }
    Ok((prev.wrapping_add(v as i32), o + n))
}

/// BigInt (8-byte) codec (`km`). Same scheme with a 4-bit length, sign in bit 4, delta in bits 5+.
pub(crate) fn read_bigint(b: &[u8], o: usize, prev: Option<i64>) -> Result<(i64, usize)> {
    let Some(prev) = prev else { return Ok((u64_at(b, o)? as i64, o + 8)) };
    let b0 = byte_at(b, o)?;
    let n = (b0 & 0xF) as usize + 1;
    if n > 8 {
        return Ok((prev.wrapping_add(u64_at(b, o + 1)? as i64), o + 9));
    }
    let mut v = le_partial(b, o, n)? >> 5;
    if b0 & 0x10 != 0 {
        v = !v;
    }
    Ok((prev.wrapping_add(v as i64), o + n))
}

/// Text encodings used by string columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Windows1252,
    Utf8,
    Utf16Le,
}

impl TextEncoding {
    pub(crate) fn from_code_page(cp: u16) -> Self {
        match cp {
            65001 => Self::Utf8,
            1200 => Self::Utf16Le,
            _ => Self::Windows1252,
        }
    }
    pub(crate) fn decode(self, bytes: &[u8]) -> String {
        match self {
            Self::Windows1252 => encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
            Self::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Self::Utf16Le => {
                let u: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&u)
            }
        }
    }
}

/// Char-family codec (`ke`): first entry (or maxLen <= 2) `u16 len` + bytes; later entries
/// `u16 (len+2)` + `u16 sharedPrefixChars` + suffix bytes.
pub(crate) fn read_string(
    b: &[u8],
    o: usize,
    prev: Option<&str>,
    enc: TextEncoding,
    max_len: u16,
) -> Result<(String, usize)> {
    let len = u16_at(b, o)? as usize;
    let o = o + 2;
    match prev {
        Some(prev) if max_len > 2 => {
            let pre = u16_at(b, o)? as usize;
            let len = len.checked_sub(2).ok_or(Error::Corrupt("string length < 2"))?;
            let suffix = enc.decode(slice(b, o + 2, len)?);
            let s = if pre > 0 {
                let mut s: String = prev.chars().take(pre).collect();
                s.push_str(&suffix);
                s
            } else {
                suffix
            };
            Ok((s, o + 2 + len))
        }
        _ => Ok((enc.decode(slice(b, o, len)?), o + len)),
    }
}
