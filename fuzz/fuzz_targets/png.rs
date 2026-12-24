//! Theme images: decoding, scaling, and the screenshot encoder on what
//! comes out.
#![no_main]

use chasm_core::render::Image;
use chasm_core::screenshot::encode_png;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let Some(image) = Image::decode_png(bytes) else {
        return;
    };
    let pixels = image.width() as usize * image.height() as usize;
    assert_eq!(image.pixels().len(), pixels);
    let _ = image.scaled(48, 48);
    if pixels < 10_000 {
        let again = Image::decode_png(&encode_png(&image)).expect("our own PNG");
        assert_eq!(
            (again.width(), again.height()),
            (image.width(), image.height())
        );
    }
});
