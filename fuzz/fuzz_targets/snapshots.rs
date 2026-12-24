//! What chasm-snapshots reads as root: kernel images, snapper's info.xml
//! and its own config.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let _ = chasm_snapshots::pe::uname(bytes);
    if let Ok(text) = core::str::from_utf8(bytes) {
        let _ = chasm_snapshots::info::parse(text);
        let _ = chasm_snapshots::sync::Conf::parse(text);
    }
});
