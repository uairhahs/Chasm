//! Screenshots (F10): what is on screen as a BMP file, as RefindPlus saves them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::render::Image;

/// `image` as an uncompressed 24-bit BMP: bottom-up rows of BGR, each
/// padded to a multiple of 4 bytes.
#[must_use]
pub fn encode_bmp(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width(), image.height());
    let row = (w * 3).div_ceil(4) * 4;
    let data = row * h;
    let mut out = Vec::with_capacity(54 + data as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + data).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]); // no compression
    out.extend_from_slice(&data.to_le_bytes());
    out.extend_from_slice(&[0; 16]); // resolution, palette
    let pixels = image.pixels();
    for y in (0..h).rev() {
        let start = (y * w) as usize;
        for &[r, g, b, _] in &pixels[start..start + w as usize] {
            out.extend_from_slice(&[b, g, r]);
        }
        out.resize(out.len() + (row - w * 3) as usize, 0);
    }
    out
}

/// The first of `screenshot_001.bmp` .. `screenshot_999.bmp` not `taken`.
pub fn next_name(mut taken: impl FnMut(&str) -> bool) -> Option<String> {
    (1..=999)
        .map(|n| format!("screenshot_{n:03}.bmp"))
        .find(|name| !taken(name))
}
