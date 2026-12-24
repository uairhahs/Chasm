//! Seam: menu + countdown. Events (ticks, keys, pointer reports) in,
//! outcomes (wait, redraw, start an item) out. Time is injected as ticks.
//! Behaviour follows RefindPlus `Main/menu.c` except where noted.

use chasm_core::menu::{Event, Item, Key, Menu, Outcome, PointerReport, Rect};

/// Two entries side by side, one tool below, on a 1000x600 screen.
fn targets() -> Vec<(Rect, Item)> {
    vec![
        (
            Rect {
                x: 100,
                y: 100,
                w: 200,
                h: 200,
            },
            Item::Entry(0),
        ),
        (
            Rect {
                x: 400,
                y: 100,
                w: 200,
                h: 200,
            },
            Item::Entry(1),
        ),
        (
            Rect {
                x: 100,
                y: 400,
                w: 80,
                h: 80,
            },
            Item::Tool(0),
        ),
    ]
}

fn menu(timeout_secs: u32) -> Menu {
    Menu::new(targets(), Item::Entry(0), timeout_secs, (1000, 600))
}

/// Feed `ms` of 100 ms ticks; return the first Start outcome, if any.
fn run_for(menu: &mut Menu, ms: u32) -> Option<Item> {
    (0..ms / 100).find_map(|_| match menu.handle(Event::Tick { ms: 100 }) {
        Outcome::Start(item) => Some(item),
        _ => None,
    })
}

const IDLE: PointerReport = PointerReport {
    dx: 0,
    dy: 0,
    left: false,
};

#[test]
fn default_entry_starts_when_the_countdown_runs_out() {
    let mut m = menu(3);
    assert_eq!(run_for(&mut m, 2900), None);
    assert_eq!(run_for(&mut m, 100), Some(Item::Entry(0)));
}

#[test]
fn moving_the_mouse_cancels_the_countdown() {
    let mut m = menu(3);
    run_for(&mut m, 1000);
    m.handle(Event::Pointer(PointerReport {
        dx: 5,
        dy: 0,
        left: false,
    }));
    assert_eq!(run_for(&mut m, 10_000), None);
}

#[test]
fn idle_pointer_reports_do_not_stop_the_countdown() {
    // The bug chasm exists for: USB receivers report constantly with no
    // movement and no button change, and RefindPlus took each as input.
    let mut m = menu(3);
    let mut started = None;
    for _ in 0..30 {
        m.handle(Event::Pointer(IDLE));
        if let Outcome::Start(item) = m.handle(Event::Tick { ms: 100 }) {
            started = Some(item);
        }
    }
    assert_eq!(started, Some(Item::Entry(0)));
}

fn report(dx: i32, dy: i32, left: bool) -> Event {
    Event::Pointer(PointerReport { dx, dy, left })
}

#[test]
fn clicking_an_entry_starts_it_on_release() {
    // The cursor starts mid-screen (500, 300); move up onto Entry(1).
    let mut m = menu(0);
    m.handle(report(0, -100, false));
    assert_eq!(m.selected(), Item::Entry(1));
    assert_eq!(m.handle(report(0, 0, true)), Outcome::Wait);
    assert_eq!(
        m.handle(report(0, 0, false)),
        Outcome::Start(Item::Entry(1))
    );
}

#[test]
fn releasing_over_empty_space_starts_nothing() {
    let mut m = menu(0);
    m.handle(report(0, 0, true));
    assert_eq!(m.handle(report(0, 0, false)), Outcome::Wait);
}

#[test]
fn the_cursor_stays_on_screen() {
    let mut m = menu(0);
    m.handle(report(-5000, -5000, false));
    assert_eq!(m.pointer(), (0, 0));
    m.handle(report(9000, 9000, false));
    assert_eq!(m.pointer(), (999, 599));
}

#[test]
fn arrow_keys_move_within_and_between_rows() {
    let mut m = menu(0);
    m.handle(Event::Key(Key::Right));
    assert_eq!(m.selected(), Item::Entry(1));
    m.handle(Event::Key(Key::Right));
    assert_eq!(m.selected(), Item::Entry(1), "stays on the last entry");
    m.handle(Event::Key(Key::Down));
    assert_eq!(m.selected(), Item::Tool(0));
    m.handle(Event::Key(Key::Up));
    assert_eq!(m.selected(), Item::Entry(0));
}

#[test]
fn enter_starts_the_selection_and_a_key_stops_the_countdown() {
    let mut m = menu(3);
    m.handle(Event::Key(Key::Right));
    assert_eq!(run_for(&mut m, 10_000), None);
    assert_eq!(
        m.handle(Event::Key(Key::Enter)),
        Outcome::Start(Item::Entry(1))
    );
}

#[test]
fn countdown_shows_whole_seconds_and_redraws_when_the_number_changes() {
    let mut m = menu(3);
    assert_eq!(m.countdown(), Some(3));
    assert_eq!(m.handle(Event::Tick { ms: 900 }), Outcome::Wait);
    assert_eq!(m.countdown(), Some(3));
    assert_eq!(m.handle(Event::Tick { ms: 100 }), Outcome::Redraw);
    assert_eq!(m.countdown(), Some(2));
    m.handle(Event::Key(Key::Other));
    assert_eq!(m.countdown(), None);
}

mod default_entry {
    use chasm_core::menu::pick_default;

    const TITLES: [&str; 3] = ["Windows 11", "CachyOS", "CachyOS (previous)"];

    fn pick(selection: &[&str], previous: Option<&str>) -> usize {
        let selection: Vec<String> = selection.iter().map(|s| (*s).to_owned()).collect();
        pick_default(&TITLES, &selection, previous)
    }

    #[test]
    fn plus_picks_the_last_booted_entry() {
        assert_eq!(pick(&["+", "CachyOS"], Some("CachyOS (previous)")), 2);
    }

    #[test]
    fn falls_back_when_the_last_booted_entry_is_gone() {
        // RefindPlus stops at the first element and would land on entry 0.
        assert_eq!(pick(&["+", "CachyOS"], Some("Fedora")), 1);
    }

    #[test]
    fn an_exact_title_beats_a_longer_title_containing_it() {
        assert_eq!(pick(&["+", "CachyOS"], None), 1);
    }

    #[test]
    fn a_partial_title_matches_case_insensitively() {
        assert_eq!(pick(&["windows"], None), 0);
    }

    #[test]
    fn reads_the_previous_boot_name_refindplus_stored() {
        assert_eq!(
            pick(&["+"], Some("Load Manual Stanza: CachyOS (previous)")),
            2
        );
    }

    #[test]
    fn first_entry_when_nothing_matches() {
        assert_eq!(pick(&["Fedora"], None), 0);
    }
}

#[test]
fn an_absolute_pointer_puts_the_cursor_where_it_points() {
    let mut m = menu(3);
    m.handle(Event::Touch {
        x: 800,
        y: 500,
        down: false,
    }); // at rest: baseline
    m.handle(Event::Touch {
        x: 450,
        y: 150,
        down: false,
    });
    assert_eq!((m.pointer(), m.selected()), ((450, 150), Item::Entry(1)));
    assert_eq!(m.countdown(), None, "a real move stops the countdown");
}

#[test]
fn repeated_identical_absolute_reports_are_idle() {
    let mut m = menu(3);
    // A device at rest away from the cursor: its first report is a baseline,
    // not a move (as in chasm's C patch).
    for _ in 0..30 {
        m.handle(Event::Touch {
            x: 800,
            y: 500,
            down: false,
        });
        if let Outcome::Start(item) = m.handle(Event::Tick { ms: 100 }) {
            assert_eq!(item, Item::Entry(0));
            return;
        }
    }
    panic!("countdown never finished");
}

#[test]
fn lifting_off_an_entry_starts_it() {
    let mut m = menu(0);
    m.handle(Event::Touch {
        x: 150,
        y: 150,
        down: true,
    });
    assert_eq!(
        m.handle(Event::Touch {
            x: 150,
            y: 150,
            down: false
        }),
        Outcome::Start(Item::Entry(0))
    );
}

mod motion {
    use chasm_core::menu::Motion;

    #[test]
    fn movement_is_scaled_by_speed_over_device_resolution() {
        // RefindPlus: pixels = counts * mouse_speed / resolution.
        assert_eq!(Motion::default().scale((1, -3), 16, (8, 8)), (2, -6));
    }

    #[test]
    fn a_device_reporting_zero_resolution_does_not_divide_by_zero() {
        // The spec allows 0 ("not supported"); RefindPlus divides by it.
        assert_eq!(Motion::default().scale((3, 0), 4, (0, 0)), (12, 0));
    }

    #[test]
    fn fractions_of_a_pixel_carry_over_to_the_next_report() {
        // Half a pixel per report: RefindPlus drops it every time.
        let mut m = Motion::default();
        assert_eq!(m.scale((1, 0), 4, (8, 8)), (0, 0));
        assert_eq!(m.scale((1, 0), 4, (8, 8)), (1, 0));
    }
}

#[test]
fn the_pointer_shows_only_once_a_pointer_has_been_used() {
    let mut m = menu(3);
    assert!(!m.pointer_visible());
    m.handle(Event::Pointer(IDLE));
    assert!(!m.pointer_visible(), "idle reports do not reveal it");
    m.handle(report(3, 0, false));
    assert!(m.pointer_visible());
}

mod previous_boot {
    use chasm_core::menu::{pick_default, previous_boot};

    /// UTF-16LE with a terminating NUL, as RefindPlus's `EfivarSetRaw` writes
    /// `StoreLoaderName (Entry->me.Title)` to `vars\PreviousBoot`.
    fn utf16z(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    #[test]
    fn reads_the_file_refindplus_wrote() {
        let bytes = utf16z("Load Manual Stanza: CachyOS (previous)");
        assert_eq!(
            previous_boot::decode(&bytes).as_deref(),
            Some("Load Manual Stanza: CachyOS (previous)")
        );
    }

    #[test]
    fn writes_what_refindplus_would_write_for_a_manual_entry() {
        assert_eq!(
            previous_boot::encode("CachyOS"),
            utf16z("Load Manual Stanza: CachyOS")
        );
    }

    #[test]
    fn what_is_written_selects_the_same_entry_again() {
        let titles = ["CachyOS", "CachyOS (previous)"];
        let stored = previous_boot::decode(&previous_boot::encode("CachyOS (previous)"));
        assert_eq!(
            pick_default(&titles, &["+".to_owned()], stored.as_deref()),
            1
        );
    }

    #[test]
    fn rejects_empty_or_odd_length_data() {
        assert_eq!(previous_boot::decode(&[]), None);
        assert_eq!(previous_boot::decode(&[0x41]), None);
    }
}

#[test]
fn the_countdown_starts_the_default_only_once() {
    // If the default fails to start, chasm returns to the menu; the countdown
    // must not fire again every tick.
    let mut m = menu(1);
    assert!(matches!(
        m.handle(Event::Tick { ms: 1000 }),
        Outcome::Start(_)
    ));
    assert_eq!(m.handle(Event::Tick { ms: 10 }), Outcome::Wait);
    assert_eq!(m.countdown(), None);
}

mod absolute {
    use chasm_core::menu::{AbsoluteRange, absolute_to_screen};

    const RANGE: AbsoluteRange = AbsoluteRange {
        min: (0, 0),
        max: (32767, 32767),
    };

    #[test]
    fn the_device_range_maps_onto_the_whole_screen() {
        assert_eq!(
            absolute_to_screen((0, 0), RANGE, (1920, 1080)),
            Some((0, 0))
        );
        assert_eq!(
            absolute_to_screen((32767, 32767), RANGE, (1920, 1080)),
            Some((1919, 1079))
        );
    }

    #[test]
    fn the_middle_of_the_range_is_the_middle_of_the_screen() {
        // 16384 * 1919 / 32767 = 959.53 -> 959; 16384 * 1079 / 32767 = 539.5 -> 539.
        assert_eq!(
            absolute_to_screen((16384, 16384), RANGE, (1920, 1080)),
            Some((959, 539))
        );
    }

    #[test]
    fn a_non_zero_minimum_is_respected() {
        let r = AbsoluteRange {
            min: (100, 200),
            max: (1100, 1200),
        };
        assert_eq!(
            absolute_to_screen((100, 200), r, (1001, 1001)),
            Some((0, 0))
        );
        assert_eq!(
            absolute_to_screen((600, 700), r, (1001, 1001)),
            Some((500, 500))
        );
    }

    #[test]
    fn values_outside_the_range_are_clamped() {
        let r = AbsoluteRange {
            min: (100, 100),
            max: (200, 200),
        };
        assert_eq!(absolute_to_screen((0, 999), r, (101, 101)), Some((0, 100)));
    }

    #[test]
    fn an_empty_range_is_ignored_instead_of_dividing_by_zero() {
        let r = AbsoluteRange {
            min: (0, 0),
            max: (0, 32767),
        };
        assert_eq!(absolute_to_screen((0, 5), r, (1920, 1080)), None);
    }
}

mod poll {
    use super::*;

    /// Three docked receivers, each reporting nothing new on every poll:
    /// what the laptop's firmware mouse driver hands over.
    const RECEIVERS: [Event; 3] = [Event::Pointer(IDLE); 3];

    #[test]
    fn time_passes_even_when_every_poll_has_input() {
        let mut m = menu(2);
        let started = (1..=200).find_map(|n| match m.poll(&RECEIVERS, 10) {
            Outcome::Start(item) => Some((n, item)),
            _ => None,
        });
        assert_eq!(started, Some((200, Item::Entry(0))));
    }

    #[test]
    fn a_poll_with_movement_redraws() {
        let mut m = menu(2);
        assert_eq!(m.poll(&[report(5, 0, false)], 10), Outcome::Redraw);
    }

    #[test]
    fn a_poll_with_nothing_new_and_no_visible_change_waits() {
        let mut m = menu(2);
        assert_eq!(m.poll(&RECEIVERS, 10), Outcome::Wait);
    }

    #[test]
    fn a_start_from_input_comes_before_the_tick() {
        let mut m = menu(2);
        m.poll(&[Event::Key(Key::Right)], 10);
        assert_eq!(
            m.poll(&[Event::Key(Key::Enter)], 10),
            Outcome::Start(Item::Entry(1))
        );
    }
}

/// Seam: merging every report a device had queued in one poll. Firmware
/// mouse drivers can queue reports (the laptop's receivers add idle ones
/// thousands of times a second), so chasm drains the queue each poll.
mod coalesce {
    use chasm_core::menu::{PointerReport, coalesce};

    fn r(dx: i32, dy: i32, left: bool) -> PointerReport {
        PointerReport { dx, dy, left }
    }

    #[test]
    fn idle_reads_give_nothing() {
        assert_eq!(coalesce(&[r(0, 0, false); 500], false), []);
    }

    #[test]
    fn movement_is_summed() {
        let reads = [r(3, 0, false), r(0, 0, false), r(4, -1, false)];
        assert_eq!(coalesce(&reads, false), [r(7, -1, false)]);
    }

    #[test]
    fn a_click_inside_one_poll_is_kept() {
        let reads = [r(0, 0, true), r(0, 0, false)];
        assert_eq!(coalesce(&reads, false), [r(0, 0, true), r(0, 0, false)]);
    }

    #[test]
    fn movement_before_a_press_comes_first() {
        let reads = [r(2, 0, false), r(0, 0, true), r(1, 0, true)];
        assert_eq!(coalesce(&reads, false), [r(2, 0, false), r(1, 0, true)]);
    }

    #[test]
    fn a_release_after_the_previous_poll_is_seen() {
        assert_eq!(coalesce(&[r(0, 0, false)], true), [r(0, 0, false)]);
    }
}

/// laptop: the firmware's mouse driver handed over a click (down, up, no
/// movement) in the menu's very first poll, and the countdown line stayed
/// on screen although the countdown had stopped.
mod startup_click {
    use super::*;

    #[test]
    fn a_click_that_stops_the_countdown_redraws() {
        let mut m = menu(3);
        assert_eq!(m.handle(report(0, 0, true)), Outcome::Redraw);
        assert_eq!(m.countdown(), None);
    }

    #[test]
    fn pointer_input_while_the_menu_settles_is_ignored() {
        let mut m = menu(3).settling(300);
        assert_eq!(
            m.poll(&[report(0, 0, true), report(0, 0, false)], 10),
            Outcome::Wait
        );
        assert_eq!(m.countdown(), Some(3), "the countdown keeps running");
        assert_eq!(run_for(&mut m, 2900), None);
        assert_eq!(run_for(&mut m, 100), Some(Item::Entry(0)));
    }

    #[test]
    fn pointer_input_after_settling_counts() {
        let mut m = menu(3).settling(300);
        for _ in 0..30 {
            m.poll(&[], 10);
        }
        m.poll(&[report(5, 0, false)], 10);
        assert_eq!(m.countdown(), None);
    }

    #[test]
    fn keys_count_while_settling() {
        let mut m = menu(3).settling(300);
        m.poll(&[Event::Key(Key::Right)], 10);
        assert_eq!(m.countdown(), None);
        assert_eq!(m.selected(), Item::Entry(1));
    }
}

/// On the laptop a small movement (4-12 px) arrived about 0.6 s after the
/// menu appeared with nobody touching the mouse, and the pointer popped up
/// over the icons. A hidden pointer wakes only after moving a deliberate
/// distance; then it is where all the movement put it.
#[test]
fn a_small_drift_does_not_wake_a_hidden_pointer() {
    let mut m = menu(3).waking_after(40);
    assert_eq!(m.handle(report(-4, 4, false)), Outcome::Wait);
    assert_eq!(m.handle(report(-12, -8, false)), Outcome::Wait);
    assert!(!m.pointer_visible());
    assert_eq!(m.countdown(), Some(3), "the countdown keeps running");
    assert_eq!(m.selected(), Item::Entry(0));
}

#[test]
fn a_deliberate_move_wakes_the_pointer_where_the_movement_put_it() {
    let mut m = menu(3).waking_after(40);
    m.handle(report(-12, -8, false));
    assert_eq!(m.handle(report(30, 0, false)), Outcome::Redraw);
    assert!(m.pointer_visible());
    assert_eq!(m.pointer(), (500 - 12 + 30, 300 - 8));
    assert_eq!(m.countdown(), None);
}

#[test]
fn a_click_always_wakes_the_pointer() {
    let mut m = menu(3).waking_after(40);
    m.handle(report(0, 0, true));
    assert!(m.pointer_visible());
    assert_eq!(m.countdown(), None);
}

#[test]
fn once_awake_every_movement_counts() {
    let mut m = menu(3).waking_after(40);
    m.handle(report(50, 0, false));
    assert_eq!(m.handle(report(1, 0, false)), Outcome::Redraw);
    assert_eq!(m.pointer(), (551, 300));
}

/// The text menu shows entries and tools as one list, so the arrow keys go
/// through it row by row, not from the entries' row to the tools' row.
#[test]
fn as_a_list_the_arrow_keys_go_row_by_row() {
    let mut menu = menu(0);
    let entries = targets()
        .iter()
        .filter(|(_, i)| matches!(i, Item::Entry(_)))
        .count();
    let tools = targets().len() - entries;
    let all: Vec<Item> = (0..entries)
        .map(Item::Entry)
        .chain((0..tools).map(Item::Tool))
        .collect();
    menu.as_list();
    for item in &all[1..] {
        menu.handle(Event::Key(Key::Down));
        assert_eq!(menu.selected(), *item);
    }
    menu.handle(Event::Key(Key::Down));
    assert_eq!(menu.selected(), all[all.len() - 1]);
    for item in all.iter().rev().skip(1) {
        menu.handle(Event::Key(Key::Up));
        assert_eq!(menu.selected(), *item);
    }
    menu.handle(Event::Key(Key::Up));
    assert_eq!(menu.selected(), all[0]);
}
