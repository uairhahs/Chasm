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
    // What the boot manager reported through systemd's Boot Loader
    // Interface, as an OS would read it.
    for name in [cstr16!("LoaderEntrySelected"), cstr16!("LoaderInfo")] {
        if let Some(value) = loader_variable(name) {
            println!("chasm-payload {name}: {value}");
        }
    }
    // The snapshot Chasm handed over, as an initramfs would read it.
    let chasm = runtime::VariableVendor(uefi::guid!("566b7a8d-3efe-4971-b945-33f954bd69d8"));
    match runtime::get_variable_boxed(cstr16!("ChasmRootSubvol"), &chasm) {
        Ok((data, attrs)) => println!(
            "chasm-payload ChasmRootSubvol: {} volatile={}",
            core::str::from_utf8(&data).unwrap_or("?"),
            !attrs.contains(runtime::VariableAttributes::NON_VOLATILE)
        ),
        Err(_) => println!("chasm-payload ChasmRootSubvol: none"),
    }
    if let Some(pcrs) = read_pcrs() {
        println!("chasm-payload pcrs: {pcrs}");
        print_event_log();
    }
    // A "slow" loader keeps the screen as chasm left it, for screenshots.
    if path.as_deref().is_some_and(|p| p.contains("slow")) {
        boot::stall(core::time::Duration::from_secs(10));
    }
    runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None);
    Status::SUCCESS
}

extern crate alloc;

/// A string variable under systemd's Boot Loader Interface vendor GUID.
fn loader_variable(name: &uefi::CStr16) -> Option<alloc::string::String> {
    let vendor = runtime::VariableVendor(uefi::guid!("4a67b082-0a4c-41cf-b6c7-440b29bb8c4f"));
    let (data, _) = runtime::get_variable_boxed(name, &vendor).ok()?;
    let units: alloc::vec::Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    alloc::string::String::from_utf16(&units).ok()
}

/// One line per TPM event log entry for PCRs 0-7: PCR, event type, and the
/// event data (hex, first 48 bytes), so tests can say which event differs.
fn print_event_log() {
    use core::fmt::Write;
    use uefi::proto::tcg::v2::Tcg;
    let Ok(handle) = boot::get_handle_for_protocol::<Tcg>() else {
        return;
    };
    let Ok(mut tcg) = boot::open_protocol_exclusive::<Tcg>(handle) else {
        return;
    };
    let Ok(log) = tcg.get_event_log_v2() else {
        return;
    };
    for event in log.iter() {
        let pcr = event.pcr_index().0;
        if pcr > 7 && pcr != 12 {
            continue;
        }
        let mut data = alloc::string::String::new();
        for b in event.event_data().iter().take(48) {
            let _ = write!(data, "{b:02x}");
        }
        println!(
            "chasm-payload event: pcr {pcr} type {:#x} len {} data {data}",
            event.event_type().0,
            event.event_data().len()
        );
    }
}

/// SHA-256 PCRs 0-7 as `0=<hex> 1=<hex> ...`, read with `TPM2_PCR_Read`
/// through `EFI_TCG2_PROTOCOL`; `None` without a TPM.
fn read_pcrs() -> Option<alloc::string::String> {
    use core::fmt::Write;
    use uefi::proto::tcg::v2::Tcg;
    let handle = boot::get_handle_for_protocol::<Tcg>().ok()?;
    let mut tcg = boot::open_protocol_exclusive::<Tcg>(handle).ok()?;
    // TPM_ST_NO_SESSIONS, size 20, TPM_CC_PCR_Read; one selection:
    // SHA-256 (0x000B), 3 bitmap bytes, PCRs 0-7.
    let command: [u8; 20] = [
        0x80, 0x01, 0, 0, 0, 20, 0, 0, 0x01, 0x7e, 0, 0, 0, 1, 0x00, 0x0b, 3, 0xff, 0, 0,
    ];
    let mut response = [0u8; 512];
    tcg.submit_command(&command, &mut response).ok()?;
    // Header (10), update counter (4), selection (4 + 2 + 1 + 3), digest count (4).
    let rc = u32::from_be_bytes(response[6..10].try_into().ok()?);
    if rc != 0 {
        return None;
    }
    let count = u32::from_be_bytes(response[24..28].try_into().ok()?);
    let mut at = 28;
    let mut out = alloc::string::String::new();
    for pcr in 0..count {
        let size = usize::from(u16::from_be_bytes(response[at..at + 2].try_into().ok()?));
        at += 2;
        let _ = write!(out, "{pcr}=");
        for b in &response[at..at + size] {
            let _ = write!(out, "{b:02x}");
        }
        out.push(' ');
        at += size;
    }
    Some(out.trim_end().into())
}
