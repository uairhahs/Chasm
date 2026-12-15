//! Seam: config + menu, `timeout -1` (RefindPlus's `DirectBoot`) and
//! `shutdown_after_timeout`. RefindPlus `Main/config.c`, `Main/main.c` and
//! `Main/menu.c`; the sample config documents both.

use chasm_core::config::{self, Config};
use chasm_core::menu::{Event, Item, Key, Menu, Outcome, Rect, direct_boot};

fn parse(text: &str) -> Config {
    config::parse(text, &mut |_| None)
}

#[test]
fn a_negative_timeout_is_direct_boot_with_no_countdown() {
    let c = parse("timeout -1\n");
    assert!(c.direct_boot);
    assert_eq!(c.timeout, Some(0));
    let c = parse("timeout 5\n");
    assert!(!c.direct_boot);
    assert_eq!(c.timeout, Some(5));
}

#[test]
fn shutdown_after_timeout_is_read() {
    assert!(parse("shutdown_after_timeout\n").shutdown_after_timeout);
    assert!(parse("shutdown_after_timeout true\n").shutdown_after_timeout);
    assert!(!parse("shutdown_after_timeout false\n").shutdown_after_timeout);
    assert!(!parse("timeout 5\n").shutdown_after_timeout);
}

const SHORTCUTS: [(char, Item); 2] = [('1', Item::Entry(0)), ('2', Item::Entry(1))];

#[test]
fn direct_boot_with_no_key_starts_the_default() {
    assert_eq!(
        direct_boot(None, &SHORTCUTS, Item::Entry(1)),
        Some(Item::Entry(1))
    );
}

#[test]
fn direct_boot_with_a_shortcut_key_starts_that_item() {
    assert_eq!(
        direct_boot(Some(Key::Char('1')), &SHORTCUTS, Item::Entry(1)),
        Some(Item::Entry(0))
    );
}

#[test]
fn direct_boot_with_any_other_key_shows_the_menu() {
    for key in [Key::Back, Key::Char('9'), Key::Down, Key::Enter] {
        assert_eq!(
            direct_boot(Some(key), &SHORTCUTS, Item::Entry(1)),
            None,
            "{key:?}"
        );
    }
}

fn menu() -> Menu {
    let tile = Rect {
        x: 0,
        y: 0,
        w: 10,
        h: 10,
    };
    Menu::new(vec![(tile, Item::Entry(0))], Item::Entry(0), 2, (100, 100))
}

#[test]
fn with_shutdown_after_timeout_the_countdown_shuts_down() {
    let mut m = menu().shutdown_on_timeout();
    assert_eq!(m.handle(Event::Tick { ms: 1000 }), Outcome::Redraw);
    assert_eq!(m.handle(Event::Tick { ms: 1000 }), Outcome::Shutdown);
}

#[test]
fn with_shutdown_after_timeout_enter_still_starts_the_selection() {
    let mut m = menu().shutdown_on_timeout();
    assert_eq!(
        m.handle(Event::Key(Key::Enter)),
        Outcome::Start(Item::Entry(0))
    );
}
