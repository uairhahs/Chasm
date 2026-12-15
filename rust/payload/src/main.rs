//! Test payload for chasm's VM tests: prints the path it was loaded from on
//! the console (which OVMF mirrors to the serial port) and powers off;
//! one whose path contains "slow" waits 10 s first.
#![no_std]
#![no_main]

use uefi::boot;
use uefi::prelude::*;
use uefi::println;
use uefi::proto::loaded_image::LoadedImage;
use uefi::runtime::{self, ResetType};

#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();
    let path = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle())
        .ok()
        .and_then(|image| image.file_path().map(alloc::string::ToString::to_string));
    println!("chasm-payload started: {}", path.as_deref().unwrap_or("?"));
    let options = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle())
        .ok()
        .and_then(|image| {
            image
                .load_options_as_cstr16()
                .ok()
                .map(alloc::string::ToString::to_string)
        });
    println!(
        "chasm-payload options: [{}]",
        options.as_deref().unwrap_or("")
    );
    // A "slow" loader keeps the screen as chasm left it, for screenshots.
    if path.as_deref().is_some_and(|p| p.contains("slow")) {
        boot::stall(core::time::Duration::from_secs(10));
    }
    runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None);
    Status::SUCCESS
}

extern crate alloc;
