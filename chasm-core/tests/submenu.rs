//! Seam: menu + countdown, submenus. RefindPlus `Main/config.c`
//! (`AddSubmenu`) and `Main/scan.c` (`InitializeSubScreen`): an entry with
//! `submenuentry` blocks gets a screen listing "the entry with default
//! options", each submenu entry, then "Return to Main Menu". Tab, `+`,
//! Insert and F2 open it; Esc, Backspace and Space go back.

use chasm_core::menu::{Event, Item, Key, Menu, Outcome, PointerReport, Rect};

fn tile(x: i32, y: i32) -> Rect {
    Rect { x, y, w: 50, h: 50 }
}

/// Entry 0 has two submenu entries; entry 1 has none.
fn menu() -> Menu {
    let targets = vec![(tile(0, 0), Item::Entry(0)), (tile(60, 0), Item::Entry(1))];
    Menu::new(targets, Item::Entry(0), 5, (400, 300)).with_submenus(vec![2, 0])
}

fn press(m: &mut Menu, key: Key) -> Outcome {
    m.handle(Event::Key(key))
}

#[test]
fn details_keys_open_the_selected_entrys_submenu() {
    // Tab, `+`, Insert and F2 all arrive as `Key::Details`.
    let mut m = menu();
    assert_eq!(press(&mut m, Key::Details), Outcome::Redraw);
    assert_eq!(m.submenu(), Some((0, 0)), "entry 0, first row selected");
    assert_eq!(m.countdown(), None);
}

#[test]
fn an_entry_without_submenu_entries_has_no_submenu() {
    let mut m = menu();
    press(&mut m, Key::Right);
    press(&mut m, Key::Details);
    assert_eq!(m.submenu(), None);
}

#[test]
fn the_rows_are_default_options_each_submenu_entry_then_return() {
    let mut m = menu();
    press(&mut m, Key::Details);
    assert_eq!(press(&mut m, Key::Enter), Outcome::Start(Item::Entry(0)));

    let mut m = menu();
    press(&mut m, Key::Details);
    press(&mut m, Key::Down);
    assert_eq!(press(&mut m, Key::Enter), Outcome::Start(Item::Sub(0, 0)));

    let mut m = menu();
    press(&mut m, Key::Details);
    press(&mut m, Key::End);
    assert_eq!(m.submenu(), Some((0, 3)), "Return is the last row");
    assert_eq!(press(&mut m, Key::Enter), Outcome::Redraw);
    assert_eq!(m.submenu(), None);
    assert_eq!(m.selected(), Item::Entry(0));
}

#[test]
fn moving_stays_within_the_rows() {
    let mut m = menu();
    press(&mut m, Key::Details);
    press(&mut m, Key::Up);
    assert_eq!(m.submenu(), Some((0, 0)));
    for _ in 0..10 {
        press(&mut m, Key::Down);
    }
    assert_eq!(m.submenu(), Some((0, 3)));
    press(&mut m, Key::Home);
    assert_eq!(m.submenu(), Some((0, 0)));
    press(&mut m, Key::PageDown);
    assert_eq!(m.submenu(), Some((0, 3)));
    press(&mut m, Key::PageUp);
    assert_eq!(m.submenu(), Some((0, 0)));
}

#[test]
fn back_closes_the_submenu() {
    let mut m = menu();
    press(&mut m, Key::Details);
    assert_eq!(press(&mut m, Key::Back), Outcome::Redraw);
    assert_eq!(m.submenu(), None);
    assert_eq!(m.selected(), Item::Entry(0));
}

#[test]
fn shortcuts_do_nothing_inside_a_submenu() {
    let mut m = menu().with_shortcuts(vec![('2', Item::Entry(1))]);
    press(&mut m, Key::Details);
    assert_eq!(press(&mut m, Key::Char('2')), Outcome::Wait);
    assert_eq!(m.submenu(), Some((0, 0)));
}

/// Rows the caller laid out for the open submenu, for the pointer.
fn rows() -> Vec<Rect> {
    (0..4)
        .map(|i| Rect {
            x: 100,
            y: 100 + 20 * i,
            w: 200,
            h: 20,
        })
        .collect()
}

fn pointer(dx: i32, dy: i32, left: bool) -> Event {
    Event::Pointer(PointerReport { dx, dy, left })
}

#[test]
fn the_pointer_selects_and_clicks_submenu_rows() {
    let mut m = menu();
    press(&mut m, Key::Details);
    m.set_submenu_rows(rows());
    // The cursor starts at the centre (200, 150): row 2 (y 140..160).
    m.handle(pointer(0, 1, false));
    assert_eq!(m.submenu(), Some((0, 2)));
    m.handle(pointer(0, 0, true));
    assert_eq!(
        m.handle(pointer(0, 0, false)),
        Outcome::Start(Item::Sub(0, 1))
    );
}

#[test]
fn clicking_return_closes_the_submenu() {
    let mut m = menu();
    press(&mut m, Key::Details);
    m.set_submenu_rows(rows());
    m.handle(pointer(0, 20, true));
    assert_eq!(m.handle(pointer(0, 0, false)), Outcome::Redraw);
    assert_eq!(m.submenu(), None);
}

#[test]
fn main_menu_tiles_are_not_clickable_while_a_submenu_is_open() {
    let mut m = menu();
    press(&mut m, Key::Details);
    m.set_submenu_rows(rows());
    // Move to entry 1's tile (60..110, 0..50) and click.
    m.handle(pointer(-120, -125, true));
    assert_ne!(
        m.handle(pointer(0, 0, false)),
        Outcome::Start(Item::Entry(1))
    );
    assert!(m.submenu().is_some());
}
