//! Test driver for Chasm's VM tests: from when it is loaded, the firmware
//! misbehaves in the way the driver's own file name says
//! (`drivers_x64/blits-fail.efi`). The names are in [`main`].
#![no_std]
#![no_main]
// The whole point is to replace the firmware's function pointers. The
// firmware's tables and protocols are valid while boot services run, this
// driver stays loaded, and firmware runs one thing at a time.
#![allow(unsafe_code, clippy::missing_safety_doc)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use core::ffi::c_void;
use core::sync::atomic::{AtomicUsize, Ordering};

use uefi::prelude::*;
use uefi::proto::loaded_image::LoadedImage;
use uefi::{Guid, Identify, boot, println};
use uefi_raw::protocol::console::{
    GraphicsOutputBltOperation, GraphicsOutputBltPixel, GraphicsOutputProtocol, SimplePointerMode,
    SimplePointerProtocol, SimplePointerState, SimpleTextInputExProtocol, SimpleTextOutputProtocol,
};
use uefi_raw::protocol::file_system::{
    FileAttribute, FileMode, FileProtocolV1, SimpleFileSystemProtocol,
};
use uefi_raw::table::runtime::VariableAttributes;
use uefi_raw::{Boolean, Char16};

#[entry]
fn main() -> Status {
    let Some(fault) = own_name() else {
        return Status::ABORTED;
    };
    println!("hostile-firmware: {fault}");
    // SAFETY: see the top of this file.
    unsafe {
        match fault.as_str() {
            "console-fails" => console_fails(),
            "console-slow" => console_slow(),
            "keyboard-dead" => keyboard_dead(),
            "blits-fail" => graphics(|gop| (*gop).blt = blt_fails),
            "blits-hang" => graphics(|gop| {
                let free = BLTS
                    .iter()
                    .find(|(this, _)| this.load(Ordering::SeqCst) == 0);
                if let Some((this, blt)) = free {
                    this.store(gop as usize, Ordering::SeqCst);
                    blt.store((*gop).blt as usize, Ordering::SeqCst);
                    (*gop).blt = blt_hangs;
                }
            }),
            "modes-fail" => graphics(|gop| (*gop).set_mode = set_mode_fails),
            "modes-lie" => graphics(|gop| (*gop).set_mode = set_mode_lies),
            "variables-full" => variables(set_variable_full),
            "variables-protected" => variables(set_variable_protected),
            "variables-stay" => variables(set_variable_never_deletes),
            "variables-hidden" => hide_variables(),
            "reads-short" => files(open_with_short_reads),
            "disk-read-only" => files(open_read_only),
            "mouse-floods" => return flooding_mouse(),
            _ => return Status::NOT_FOUND,
        }
    }
    Status::SUCCESS
}

/// This driver's file name without `.efi`.
fn own_name() -> Option<String> {
    let image = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).ok()?;
    let path = image.file_path()?.to_string();
    let file = path.rsplit('\\').next()?;
    Some(file.strip_suffix(".efi").unwrap_or(file).to_string())
}

/// Every instance of a protocol, without opening it for good.
unsafe fn each<P>(guid: &'static Guid, mut change: impl FnMut(*mut P)) {
    let Some(table) = uefi::table::system_table_raw() else {
        return;
    };
    let handles = boot::locate_handle_buffer(boot::SearchType::ByProtocol(guid));
    for handle in handles.iter().flat_map(|h| h.iter()) {
        let mut found: *mut c_void = core::ptr::null_mut();
        unsafe {
            let services = table.as_ref().boot_services;
            let status = ((*services).handle_protocol)(handle.as_ptr(), guid, &raw mut found);
            if status.is_success() && !found.is_null() {
                change(found.cast());
            }
        }
    }
}

// Console: every write shows its text (so the serial log keeps it) but
// reports an error, as one 2019 AMI firmware's did once Chasm had the screen.

type OutputString =
    unsafe extern "efiapi" fn(*mut SimpleTextOutputProtocol, *const Char16) -> Status;
static OUTPUT: AtomicUsize = AtomicUsize::new(0);

/// Every write takes 0.3 s, as on a laptop with a 3200x2000 panel or worse.
unsafe fn console_slow() {
    unsafe extern "efiapi" fn slow(
        this: *mut SimpleTextOutputProtocol,
        text: *const Char16,
    ) -> Status {
        boot::stall(core::time::Duration::from_millis(300));
        unsafe {
            let original: OutputString = core::mem::transmute(OUTPUT.load(Ordering::SeqCst));
            original(this, text)
        }
    }
    unsafe {
        let table = uefi::table::system_table_raw().expect("a system table");
        let stdout = (*table.as_ptr()).stdout;
        OUTPUT.store((*stdout).output_string as usize, Ordering::SeqCst);
        (*stdout).output_string = slow;
    }
}

unsafe fn console_fails() {
    if let Some(table) = uefi::table::system_table_raw() {
        unsafe {
            let stdout = table.as_ref().stdout;
            OUTPUT.store((*stdout).output_string as usize, Ordering::SeqCst);
            (*stdout).output_string = output_fails;
        }
    }
}

unsafe extern "efiapi" fn output_fails(
    this: *mut SimpleTextOutputProtocol,
    text: *const Char16,
) -> Status {
    unsafe {
        let original: OutputString = core::mem::transmute(OUTPUT.load(Ordering::SeqCst));
        let _ = original(this, text);
    }
    Status::DEVICE_ERROR
}

// Graphics.

/// The console never has a key; the keyboards themselves still do.
unsafe fn keyboard_dead() {
    unsafe extern "efiapi" fn no_key<P, K>(_: *mut P, _: *mut K) -> Status {
        Status::NOT_READY
    }
    let Some(table) = uefi::table::system_table_raw() else {
        return;
    };
    unsafe {
        let table = table.as_ref();
        (*table.stdin).read_key_stroke = no_key;
        let mut console: *mut c_void = core::ptr::null_mut();
        let _ = ((*table.boot_services).handle_protocol)(
            table.stdin_handle,
            &SimpleTextInputExProtocol::GUID,
            &raw mut console,
        );
        if !console.is_null() {
            (*console.cast::<SimpleTextInputExProtocol>()).read_key_stroke_ex = no_key;
        }
    }
}

unsafe fn graphics(change: impl FnMut(*mut GraphicsOutputProtocol)) {
    unsafe { each(&uefi::proto::console::gop::GraphicsOutput::GUID, change) }
}

type Blt = unsafe extern "efiapi" fn(
    *mut GraphicsOutputProtocol,
    *mut GraphicsOutputBltPixel,
    GraphicsOutputBltOperation,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
) -> Status;
/// Each graphics output and its own `Blt`: the firmware's console output
/// draws on the others through theirs.
static BLTS: [(AtomicUsize, AtomicUsize); 8] =
    [const { (AtomicUsize::new(0), AtomicUsize::new(0)) }; 8];

unsafe extern "efiapi" fn blt_fails(
    _: *mut GraphicsOutputProtocol,
    _: *mut GraphicsOutputBltPixel,
    _: GraphicsOutputBltOperation,
    _: usize,
    _: usize,
    _: usize,
    _: usize,
    _: usize,
    _: usize,
    _: usize,
) -> Status {
    Status::DEVICE_ERROR
}

/// Hangs on a big image, such as Chasm's first frame; the firmware's text
/// console, which draws letter by letter, still works.
unsafe extern "efiapi" fn blt_hangs(
    this: *mut GraphicsOutputProtocol,
    buffer: *mut GraphicsOutputBltPixel,
    operation: GraphicsOutputBltOperation,
    sx: usize,
    sy: usize,
    dx: usize,
    dy: usize,
    width: usize,
    height: usize,
    delta: usize,
) -> Status {
    if operation == GraphicsOutputBltOperation::BLT_BUFFER_TO_VIDEO && width * height > 100_000 {
        loop {
            boot::stall(core::time::Duration::from_secs(1));
        }
    }
    let Some((_, blt)) = BLTS
        .iter()
        .find(|(gop, _)| gop.load(Ordering::SeqCst) == this as usize)
    else {
        return Status::DEVICE_ERROR;
    };
    unsafe {
        let original: Blt = core::mem::transmute(blt.load(Ordering::SeqCst));
        original(
            this, buffer, operation, sx, sy, dx, dy, width, height, delta,
        )
    }
}

unsafe extern "efiapi" fn set_mode_fails(_: *mut GraphicsOutputProtocol, _: u32) -> Status {
    Status::DEVICE_ERROR
}

/// Says the mode is set and leaves the old one.
unsafe extern "efiapi" fn set_mode_lies(_: *mut GraphicsOutputProtocol, _: u32) -> Status {
    Status::SUCCESS
}

// Variables.

type SetVariable = unsafe extern "efiapi" fn(
    *const Char16,
    *const Guid,
    VariableAttributes,
    usize,
    *const u8,
) -> Status;
static SET_VARIABLE: AtomicUsize = AtomicUsize::new(0);

unsafe fn variables(replacement: SetVariable) {
    if let Some(table) = uefi::table::system_table_raw() {
        unsafe {
            let services = table.as_ref().runtime_services;
            SET_VARIABLE.store((*services).set_variable as usize, Ordering::SeqCst);
            (*services).set_variable = replacement;
        }
    }
}

unsafe fn set_variable(
    name: *const Char16,
    vendor: *const Guid,
    attributes: VariableAttributes,
    size: usize,
    data: *const u8,
) -> Status {
    unsafe {
        let original: SetVariable = core::mem::transmute(SET_VARIABLE.load(Ordering::SeqCst));
        original(name, vendor, attributes, size, data)
    }
}

unsafe extern "efiapi" fn set_variable_full(
    name: *const Char16,
    vendor: *const Guid,
    attributes: VariableAttributes,
    size: usize,
    data: *const u8,
) -> Status {
    if size > 0 && attributes.contains(VariableAttributes::NON_VOLATILE) {
        return Status::OUT_OF_RESOURCES;
    }
    unsafe { set_variable(name, vendor, attributes, size, data) }
}

unsafe extern "efiapi" fn set_variable_protected(
    _: *const Char16,
    _: *const Guid,
    _: VariableAttributes,
    _: usize,
    _: *const u8,
) -> Status {
    Status::WRITE_PROTECTED
}

unsafe extern "efiapi" fn set_variable_never_deletes(
    name: *const Char16,
    vendor: *const Guid,
    attributes: VariableAttributes,
    size: usize,
    data: *const u8,
) -> Status {
    if size == 0 {
        return Status::DEVICE_ERROR;
    }
    unsafe { set_variable(name, vendor, attributes, size, data) }
}

/// Listing variables finds none, though each can still be read by name; an
/// Insyde firmware lists only a few of its own.
unsafe fn hide_variables() {
    unsafe extern "efiapi" fn none(_: *mut usize, _: *mut u16, _: *mut Guid) -> Status {
        Status::NOT_FOUND
    }
    if let Some(table) = uefi::table::system_table_raw() {
        unsafe { (*table.as_ref().runtime_services).get_next_variable_name = none }
    }
}

// Files. The firmware's FAT driver gives every open file a table of its
// own, so each is changed as it is opened.

type OpenVolume =
    unsafe extern "efiapi" fn(*mut SimpleFileSystemProtocol, *mut *mut FileProtocolV1) -> Status;
type Open = unsafe extern "efiapi" fn(
    *mut FileProtocolV1,
    *mut *mut FileProtocolV1,
    *const Char16,
    FileMode,
    FileAttribute,
) -> Status;
type Read = unsafe extern "efiapi" fn(*mut FileProtocolV1, *mut usize, *mut c_void) -> Status;
static OPEN_VOLUME: AtomicUsize = AtomicUsize::new(0);
static OPEN: AtomicUsize = AtomicUsize::new(0);
static HOSTILE_OPEN: AtomicUsize = AtomicUsize::new(0);
static READ: AtomicUsize = AtomicUsize::new(0);

unsafe fn files(replacement: Open) {
    HOSTILE_OPEN.store(replacement as usize, Ordering::SeqCst);
    unsafe {
        each(
            &uefi::proto::media::fs::SimpleFileSystem::GUID,
            |fs: *mut SimpleFileSystemProtocol| {
                OPEN_VOLUME.store((*fs).open_volume as usize, Ordering::SeqCst);
                (*fs).open_volume = open_volume;
            },
        );
    }
}

unsafe extern "efiapi" fn open_volume(
    this: *mut SimpleFileSystemProtocol,
    root: *mut *mut FileProtocolV1,
) -> Status {
    unsafe {
        let original: OpenVolume = core::mem::transmute(OPEN_VOLUME.load(Ordering::SeqCst));
        let status = original(this, root);
        if status.is_success() {
            OPEN.store((**root).open as usize, Ordering::SeqCst);
            READ.store((**root).read as usize, Ordering::SeqCst);
            (**root).open =
                core::mem::transmute::<usize, Open>(HOSTILE_OPEN.load(Ordering::SeqCst));
        }
        status
    }
}

unsafe extern "efiapi" fn open_with_short_reads(
    this: *mut FileProtocolV1,
    file: *mut *mut FileProtocolV1,
    name: *const Char16,
    mode: FileMode,
    attributes: FileAttribute,
) -> Status {
    unsafe {
        let original: Open = core::mem::transmute(OPEN.load(Ordering::SeqCst));
        let status = original(this, file, name, mode, attributes);
        if status.is_success() {
            (**file).open = open_with_short_reads;
            (**file).read = short_read;
        }
        status
    }
}

/// At most 4 KiB at a time, however much is asked for.
unsafe extern "efiapi" fn short_read(
    this: *mut FileProtocolV1,
    size: *mut usize,
    buffer: *mut c_void,
) -> Status {
    unsafe {
        *size = (*size).min(4096);
        let original: Read = core::mem::transmute(READ.load(Ordering::SeqCst));
        original(this, size, buffer)
    }
}

unsafe extern "efiapi" fn open_read_only(
    this: *mut FileProtocolV1,
    file: *mut *mut FileProtocolV1,
    name: *const Char16,
    mode: FileMode,
    attributes: FileAttribute,
) -> Status {
    if mode.contains(FileMode::WRITE) {
        return Status::WRITE_PROTECTED;
    }
    unsafe {
        let original: Open = core::mem::transmute(OPEN.load(Ordering::SeqCst));
        let status = original(this, file, name, mode, attributes);
        if status.is_success() {
            (**file).open = open_read_only;
        }
        status
    }
}

// Pointer: a mouse that always has another report, of no movement at all.

fn flooding_mouse() -> Status {
    unsafe extern "efiapi" fn reset(_: *mut SimplePointerProtocol, _: Boolean) -> Status {
        Status::SUCCESS
    }
    unsafe extern "efiapi" fn get_state(
        _: *mut SimplePointerProtocol,
        state: *mut SimplePointerState,
    ) -> Status {
        unsafe { state.write(SimplePointerState::default()) };
        Status::SUCCESS
    }
    let mode = Box::leak(Box::new(SimplePointerMode {
        resolution_x: 8,
        resolution_y: 8,
        resolution_z: 0,
        left_button: true.into(),
        right_button: true.into(),
    }));
    let mouse = Box::leak(Box::new(SimplePointerProtocol {
        reset,
        get_state,
        wait_for_input: core::ptr::null_mut(),
        mode,
    }));
    let guid = &uefi::proto::console::pointer::Pointer::GUID;
    // SAFETY: the interface is what the GUID stands for and is never freed.
    match unsafe { boot::install_protocol_interface(None, guid, core::ptr::from_mut(mouse).cast()) }
    {
        Ok(_) => Status::SUCCESS,
        Err(e) => e.status(),
    }
}
