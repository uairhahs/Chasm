//! Seam: menu + countdown, the keys beyond arrows and Enter. Behaviour
//! follows RefindPlus `Main/menu.c` (`RunGenericMenu`, `UpdateScroll`) and
//! `Main/scan.c` (shortcut digits).

use chasm_core::menu::{Event, Item, Key, Menu, Outcome, Rect};

fn tile(x: i32, y: i32) -> Rect {
    Rect { x, y, w: 50, h: 50 }
}

/// Three entries in the top row, two tools below.
fn menu() -> Menu {
    let targets = vec![
        (tile(0, 0), Item::Entry(0)),
        (tile(60, 0), Item::Entry(1)),
        (tile(120, 0), Item::Entry(2)),
        (tile(0, 100), Item::Tool(0)),
        (tile(60, 100), Item::Tool(1)),
    ];
    Menu::new(targets, Item::Entry(1), 5, (400, 300))
}

fn press(m: &mut Menu, key: Key) -> Outcome {
    m.handle(Event::Key(key))
}

#[test]
fn home_and_end_go_to_the_first_and_last_item_across_both_rows() {
    let mut m = menu();
    press(&mut m, Key::End);
    assert_eq!(m.selected(), Item::Tool(1));
    press(&mut m, Key::Home);
    assert_eq!(m.selected(), Item::Entry(0));
}

#[test]
fn home_from_the_tools_row_goes_to_the_first_entry() {
    let mut m = menu();
    press(&mut m, Key::Down);
    assert!(matches!(m.selected(), Item::Tool(_)));
    press(&mut m, Key::Home);
    assert_eq!(m.selected(), Item::Entry(0));
}

#[test]
fn page_down_walks_to_the_last_entry_then_the_tools() {
    let mut m = menu();
    press(&mut m, Key::PageDown);
    assert_eq!(m.selected(), Item::Entry(2), "a page is the whole row");
    press(&mut m, Key::PageDown);
    assert_eq!(
        m.selected(),
        Item::Tool(0),
        "from the last entry: first tool"
    );
    press(&mut m, Key::PageDown);
    assert_eq!(m.selected(), Item::Tool(1), "within tools: last tool");
}

#[test]
fn page_up_walks_back_through_the_tools_to_the_first_entry() {
    let mut m = menu();
    press(&mut m, Key::End);
    press(&mut m, Key::PageUp);
    assert_eq!(m.selected(), Item::Tool(0), "within tools: first tool");
    press(&mut m, Key::PageUp);
    assert_eq!(
        m.selected(),
        Item::Entry(2),
        "from the first tool: last entry"
    );
    press(&mut m, Key::PageUp);
    assert_eq!(m.selected(), Item::Entry(0));
}

#[test]
fn page_down_without_tools_stops_on_the_last_entry() {
    let targets = vec![(tile(0, 0), Item::Entry(0)), (tile(60, 0), Item::Entry(1))];
    let mut m = Menu::new(targets, Item::Entry(0), 0, (400, 300));
    press(&mut m, Key::PageDown);
    press(&mut m, Key::PageDown);
    assert_eq!(m.selected(), Item::Entry(1));
}

#[test]
fn a_shortcut_key_starts_its_item_straight_away() {
    let mut m = menu().with_shortcuts(vec![('1', Item::Entry(0)), ('Z', Item::Tool(1))]);
    assert_eq!(
        press(&mut m, Key::Char('1')),
        Outcome::Start(Item::Entry(0))
    );
    let mut m = menu().with_shortcuts(vec![('Z', Item::Tool(1))]);
    assert_eq!(
        press(&mut m, Key::Char('z')),
        Outcome::Start(Item::Tool(1)),
        "letters match either case"
    );
}

#[test]
fn a_key_with_no_shortcut_only_stops_the_countdown() {
    let mut m = menu().with_shortcuts(vec![('1', Item::Entry(0))]);
    assert_eq!(press(&mut m, Key::Char('7')), Outcome::Redraw);
    assert_eq!(m.countdown(), None);
    assert_eq!(m.selected(), Item::Entry(1));
}

#[test]
fn back_on_the_main_menu_only_stops_the_countdown() {
    let mut m = menu();
    assert_eq!(press(&mut m, Key::Back), Outcome::Redraw);
    assert_eq!(m.countdown(), None);
    assert_eq!(m.selected(), Item::Entry(1));
}

/// RefindPlus `Main/scan.c`: digits 1-9 go to the first nine entries in
/// the top row, in order; Shutdown gets `Z` and About `A`.
#[test]
fn shortcuts_are_digits_for_the_first_nine_entries_z_for_shutdown_and_a_for_about() {
    use chasm_core::config::Tool;
    use chasm_core::menu::shortcuts;
    let s = shortcuts(11, &[Tool::Reboot, Tool::Shutdown]);
    assert_eq!(s.first(), Some(&('1', Item::Entry(0))));
    assert!(s.contains(&('9', Item::Entry(8))));
    assert!(!s.iter().any(|&(_, item)| item == Item::Entry(9)));
    assert!(s.contains(&('Z', Item::Tool(1))));
    assert_eq!(s.len(), 10);
    let s = shortcuts(1, &[Tool::About, Tool::Shutdown]);
    assert!(s.contains(&('A', Item::Tool(0))));
    assert!(s.contains(&('Z', Item::Tool(1))));
}
