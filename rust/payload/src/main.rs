//! Test payload for chasm's VM tests: prints the path it was loaded from on
//! the console (which OVMF mirrors to the serial port) and powers off.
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
    runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None);
    Status::SUCCESS
}

extern crate alloc;
