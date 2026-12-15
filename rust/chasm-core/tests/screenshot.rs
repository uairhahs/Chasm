//! Seam: screenshots. What is on screen in, a BMP file (as RefindPlus
//! writes with F10) and a free file name out.

use chasm_core::render::Image;
use chasm_core::screenshot::{encode_bmp, next_name};

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

#[test]
fn encodes_a_bottom_up_24_bit_bmp_with_padded_rows() {
    // 2x2: top row red, blue; bottom row green, white. Rows of 2 px are
    // 6 bytes, padded to 8; the bottom row is stored first, as BGR.
    let mut image = Image::solid(2, 2, [255, 0, 0, 255]);
    image.set_pixel(1, 0, [0, 0, 255, 255]);
    image.set_pixel(0, 1, [0, 255, 0, 255]);
    image.set_pixel(1, 1, [255, 255, 255, 255]);
    let bmp = encode_bmp(&image);
    assert_eq!(&bmp[0..2], b"BM");
    assert_eq!(u32_at(&bmp, 2), 54 + 16, "file size");
    assert_eq!(u32_at(&bmp, 10), 54, "pixel data offset");
    assert_eq!(u32_at(&bmp, 14), 40, "info header size");
    assert_eq!(
        (u32_at(&bmp, 18), u32_at(&bmp, 22)),
        (2, 2),
        "width, height"
    );
    assert_eq!(u16::from_le_bytes([bmp[28], bmp[29]]), 24, "bits per pixel");
    assert_eq!(
        &bmp[54..],
        &[
            0, 255, 0, 255, 255, 255, 0, 0, // bottom row: green, white, padding
            0, 0, 255, 255, 0, 0, 0, 0, // top row: red, blue, padding
        ]
    );
}

#[test]
fn names_count_up_from_one_skipping_taken_ones() {
    let taken = ["screenshot_001.bmp", "screenshot_002.bmp"];
    assert_eq!(
        next_name(|n| taken.contains(&n)).as_deref(),
        Some("screenshot_003.bmp")
    );
    assert_eq!(next_name(|_| false).as_deref(), Some("screenshot_001.bmp"));
    assert_eq!(next_name(|_| true), None);
}

#[test]
fn an_image_can_be_built_from_captured_pixels() {
    let image = Image::from_rgba(2, 1, vec![[1, 2, 3, 255], [4, 5, 6, 255]]).unwrap();
    assert_eq!(image.pixel(1, 0), [4, 5, 6, 255]);
    assert_eq!(
        Image::from_rgba(2, 2, vec![[0; 4]; 3]),
        None,
        "wrong pixel count"
    );
}
