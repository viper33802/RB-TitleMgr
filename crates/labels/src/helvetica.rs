//! Helvetica (PDF core font) metrics for right-aligning text exactly like fpdf, plus WinAnsi
//! encoding. Label text is digits and uppercased title characters, so the table covers those;
//! anything else falls back to 556/1000 em.

/// Encode to WinAnsi (cp1252); chars outside Latin-1 become '?'.
pub fn win_ansi(s: &str) -> Vec<u8> {
    s.chars().map(|c| if (c as u32) < 0x100 && !(0x80..0xA0).contains(&(c as u32)) { c as u8 } else { b'?' }).collect()
}

/// Width in em (1000 units = 1 em).
pub fn width(bytes: &[u8]) -> f64 {
    bytes.iter().map(|&b| glyph(b) as f64).sum::<f64>() / 1000.0
}

fn glyph(b: u8) -> u16 {
    match b {
        b' ' => 278,
        b'0'..=b'9' => 556,
        b'?' => 556,
        b'A' | b'B' | b'E' | b'K' | b'P' | b'S' | b'V' | b'X' | b'Y' => 667,
        b'C' | b'D' | b'H' | b'N' | b'R' | b'U' => 722,
        b'F' | b'T' | b'Z' => 611,
        b'G' | b'O' | b'Q' => 778,
        b'I' => 278,
        b'J' => 500,
        b'L' => 556,
        b'M' => 833,
        b'W' => 944,
        // Latin-1 uppercase: same widths as their base letters
        0xC0..=0xC5 => 667,
        0xC6 => 1000,
        0xC7 => 722,
        0xC8..=0xCB => 667,
        0xCC..=0xCF => 278,
        0xD0 | 0xD1 => 722,
        0xD2..=0xD6 | 0xD8 => 778,
        0xD9..=0xDC => 722,
        0xDD | 0xDE => 667,
        _ => 556,
    }
}
