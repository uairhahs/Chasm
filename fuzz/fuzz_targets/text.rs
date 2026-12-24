//! Boot loader entries, loader.conf and version numbers.
#![no_main]

use std::cmp::Ordering;

use chasm_core::menu::Item;
use chasm_core::{bli, bls, linux};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (&str, &str, &str)| {
    let (a, b, c) = input;
    let _ = bls::parse(a, b);
    let _ = bls::split_counter(a);
    let _ = bli::loader_conf(b);
    let _ = linux::find_numbers(a);
    let _ = linux::capitalised(a);
    // What the OS asks for may be a pattern.
    let _ = bli::find(&[(a.to_owned(), Item::Entry(0))], b);
    // An order that isn't one makes a sort panic.
    let cmp = bls::version_cmp;
    assert_eq!(cmp(a, a), Ordering::Equal);
    assert_eq!(cmp(a, b), cmp(b, a).reverse());
    if cmp(a, b).is_le() && cmp(b, c).is_le() {
        assert!(cmp(a, c).is_le(), "{a:?} <= {b:?} <= {c:?}");
    }
});
