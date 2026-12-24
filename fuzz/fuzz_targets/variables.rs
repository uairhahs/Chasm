//! What firmware variables, SMBIOS tables and Chasm's own state files hold: any firmware,
//! OS or full disk may have written them.
#![no_main]

use chasm_core::bootnext::{self, LoadOption};
use chasm_core::menu::previous_boot;
use chasm_core::recovery::{self, BadDrivers};
use chasm_core::{bli, smbios};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Some(option) = LoadOption::decode(bytes) {
        assert_eq!(LoadOption::decode(&option.encode()).as_ref(), Some(&option));
    }
    let _ = bootnext::file_path_text(bytes);
    let order = bootnext::parse_order(bytes);
    assert_eq!(
        bootnext::parse_order(&bootnext::encode_order(&order)),
        order
    );
    let _ = bootnext::free_number(&order);
    let _ = bli::decode(bytes);
    let _ = smbios::table(bytes);
    let _ = smbios::machine(bytes);
    let _ = previous_boot::decode(bytes);
    let _ = recovery::plan(Some(bytes));
    let _ = recovery::stage(bytes);
    if let Ok(text) = core::str::from_utf8(bytes) {
        let _ = bootnext::parse_var_name(text);
        let once = BadDrivers::parse(text).encode();
        // A line loses a return at its end; no file name has one.
        if !once.contains('\r') {
            assert_eq!(BadDrivers::parse(&once).encode(), once);
        }
    }
});
