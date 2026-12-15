//! Seam: choosing the GOP mode. RefindPlus (libeg/screen.c) switches to the
//! mode with the largest width + height first (earliest wins a tie), then
//! to an exact `W H` match or a mode number when `resolution` asks.

use chasm_core::config::Resolution;
use chasm_core::screen::pick_mode;

const MODES: &[Option<(u32, u32)>] = &[
    Some((640, 480)),
    Some((1280, 800)),
    None, // QueryMode failed
    Some((1920, 1080)),
    Some((1080, 1920)),
    Some((1024, 768)),
];

#[test]
fn unset_or_max_picks_the_largest_mode_earliest_on_a_tie() {
    assert_eq!(pick_mode(MODES, None), Some(3));
    assert_eq!(pick_mode(MODES, Some(Resolution::Max)), Some(3));
}

#[test]
fn an_exact_size_picks_that_mode() {
    assert_eq!(pick_mode(MODES, Some(Resolution::Size(1024, 768))), Some(5));
}

#[test]
fn a_size_that_is_not_offered_stays_at_the_largest() {
    assert_eq!(
        pick_mode(MODES, Some(Resolution::Size(3200, 2000))),
        Some(3)
    );
}

#[test]
fn a_mode_number_picks_that_mode_if_it_works() {
    assert_eq!(pick_mode(MODES, Some(Resolution::Mode(1))), Some(1));
    assert_eq!(
        pick_mode(MODES, Some(Resolution::Mode(2))),
        Some(3),
        "failed query"
    );
    assert_eq!(
        pick_mode(MODES, Some(Resolution::Mode(9))),
        Some(3),
        "out of range"
    );
}

#[test]
fn no_usable_modes() {
    assert_eq!(pick_mode(&[None], None), None);
    assert_eq!(pick_mode(&[], Some(Resolution::Max)), None);
}
