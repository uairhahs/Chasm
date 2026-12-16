//! Screenshots (F10): what is on screen as a PNG file, as RefindPlus saves
//! them (rEFInd saves uncompressed BMPs: 19 MB for a 3200x2000 menu that is
//! about 200 KB as a PNG).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::render::Image;

/// miniz's zlib level: 6 is zlib's default, a fair trade between time spent
/// in the boot menu and file size.
const LEVEL: u8 = 6;

/// `image` as an 8-bit RGB PNG (alpha dropped: the screen has none).
#[must_use]
pub fn encode_png(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width(), image.height());
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8 bits, RGB, deflate, filters, no interlace
    let idat = miniz_oxide::deflate::compress_to_vec_zlib(&filtered(image), LEVEL);
    let mut out = Vec::with_capacity(idat.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    chunk(&mut out, *b"IHDR", &ihdr);
    chunk(&mut out, *b"IDAT", &idat);
    chunk(&mut out, *b"IEND", &[]);
    out
}

/// Rows of RGB, each led by the filter byte of whichever of None, Sub, Up
/// and Paeth leaves the smallest sum of (signed) bytes: libpng's heuristic.
fn filtered(image: &Image) -> Vec<u8> {
    let w = image.width() as usize;
    let stride = w * 3;
    let rgb: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect();
    let zero = alloc::vec![0; stride];
    let mut out = Vec::with_capacity((stride + 1) * image.height() as usize);
    let mut candidates: [Vec<u8>; 4] = core::array::from_fn(|_| alloc::vec![0; stride]);
    for (y, row) in rgb.chunks_exact(stride.max(1)).enumerate() {
        let up = if y == 0 {
            &zero[..]
        } else {
            &rgb[(y - 1) * stride..y * stride]
        };
        for i in 0..stride {
            let a = if i >= 3 { row[i - 3] } else { 0 };
            let c = if i >= 3 { up[i - 3] } else { 0 };
            let (x, b) = (row[i], up[i]);
            candidates[0][i] = x;
            candidates[1][i] = x.wrapping_sub(a);
            candidates[2][i] = x.wrapping_sub(b);
            candidates[3][i] = x.wrapping_sub(paeth(a, b, c));
        }
        let cost = |v: &Vec<u8>| -> u64 {
            v.iter()
                .map(|&x| u64::from(x.cast_signed().unsigned_abs()))
                .sum()
        };
        let (kind, best) = candidates
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| cost(v))
            .unwrap_or((0, &candidates[0]));
        // PNG filter types: 0 None, 1 Sub, 2 Up, 4 Paeth.
        out.push([0, 1, 2, 4][kind]);
        out.extend_from_slice(best);
    }
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Append one PNG chunk: length, type, data, CRC of type and data.
fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// CRC-32 (ISO 3309), as PNG chunks carry it.
fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut n: u32 = 0;
        while n < 256 {
            let mut c = n;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            table[n as usize] = c;
            n += 1;
        }
        table
    };
    !bytes.iter().fold(!0u32, |c, &b| {
        TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8)
    })
}

/// The first of `screenshot_001.png` .. `screenshot_999.png` not `taken`.
pub fn next_name(mut taken: impl FnMut(&str) -> bool) -> Option<String> {
    (1..=999)
        .map(|n| format!("screenshot_{n:03}.png"))
        .find(|name| !taken(name))
}
