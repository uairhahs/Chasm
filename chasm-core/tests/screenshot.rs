//! Seam: screenshots. What is on screen in, a PNG file (as RefindPlus
//! writes with F10) and a free file name out.

use chasm_core::render::Image;
use chasm_core::screenshot::{encode_png, next_name};

fn u32_be(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes(b[i..i + 4].try_into().unwrap())
}

/// 2x2: top row red, blue; bottom row green, white.
fn four_colours() -> Image {
    let mut image = Image::solid(2, 2, [255, 0, 0, 255]);
    image.set_pixel(1, 0, [0, 0, 255, 255]);
    image.set_pixel(0, 1, [0, 255, 0, 255]);
    image.set_pixel(1, 1, [255, 255, 255, 255]);
    image
}

#[test]
fn encodes_an_8_bit_rgb_png() {
    let png = encode_png(&four_colours());
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(
        (u32_be(&png, 16), u32_be(&png, 20)),
        (2, 2),
        "width, height"
    );
    assert_eq!(&png[24..29], &[8, 2, 0, 0, 0], "8-bit RGB, not interlaced");
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
}

#[test]
fn the_png_decodes_to_the_same_pixels() {
    let image = four_colours();
    assert_eq!(Image::decode_png(&encode_png(&image)), Some(image));
}

#[test]
fn a_screen_compresses_well() {
    // A menu-like screen: flat background, a few solid tiles, some noise
    // in one row. Far smaller than the 3 bytes a pixel a BMP takes.
    let (w, h) = (640, 400);
    let mut image = Image::solid(w, h, [30, 30, 40, 255]);
    for x in 100..300 {
        for y in 100..250 {
            image.set_pixel(x, y, [200, x.to_le_bytes()[0], 0, 255]);
        }
    }
    for x in 0..w {
        image.set_pixel(
            x,
            300,
            [
                (x * 37 % 251).to_le_bytes()[0],
                (x * 11 % 241).to_le_bytes()[0],
                9,
                255,
            ],
        );
    }
    let png = encode_png(&image);
    assert!(png.len() < (w * h * 3 / 50) as usize, "{} bytes", png.len());
    assert_eq!(Image::decode_png(&png), Some(image));
}

#[test]
fn names_count_up_from_one_skipping_taken_ones() {
    let taken = ["screenshot_001.png", "screenshot_002.png"];
    assert_eq!(
        next_name(|n| taken.contains(&n)).as_deref(),
        Some("screenshot_003.png")
    );
    assert_eq!(next_name(|_| false).as_deref(), Some("screenshot_001.png"));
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
