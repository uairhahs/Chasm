//! Seam: layout. Screen size and item counts in, tile rectangles out.
//! Expected numbers are worked by hand from RefindPlus `Main/menu.c`
//! (`GetStateInfo`, `ComputeRow0PosY`, tile = icon * 9/8 or * 4/3, 8 px apart,
//! rows 16 px apart) and `Main/screenmgt.c` (`FixIconScale`).

use chasm_core::layout::layout;
use chasm_core::menu::{Item, Rect};

fn xs(rects: &[Rect]) -> Vec<i32> {
    rects.iter().map(|r| r.x).collect()
}

#[test]
fn laptop_panel_doubles_icons_and_centres_both_rows() {
    // 3200x2000 is HiDPI: big icons 256 (tile 288), small 96 (tile 128).
    let l = layout((3200, 2000), 4, 6, Some(48));
    assert_eq!(xs(&l.entries), [1012, 1308, 1604, 1900]);
    assert!(
        l.entries
            .iter()
            .all(|r| r.y == 856 && r.w == 288 && r.h == 288)
    );
    assert_eq!(xs(&l.tools), [1196, 1332, 1468, 1604, 1740, 1876]);
    assert!(l.tools.iter().all(|r| r.y == 1160 && r.w == 128));
    assert_eq!((l.big_icon, l.small_icon, l.pointer), (256, 96, 96));
}

#[test]
fn full_hd_keeps_default_icon_sizes() {
    let l = layout((1920, 1080), 4, 6, None);
    assert_eq!((l.big_icon, l.small_icon, l.pointer), (128, 48, 16));
    assert_eq!((l.entries[0].x, l.entries[0].y), (660, 468));
}

#[test]
fn small_screens_halve_icon_sizes() {
    let l = layout((1024, 768), 4, 0, None);
    assert_eq!((l.big_icon, l.small_icon), (64, 24));
    assert_eq!((l.entries[0].x, l.entries[0].y), (356, 348));
}

#[test]
fn targets_are_the_tiles_tagged_with_their_items() {
    let l = layout((1920, 1080), 2, 1, None);
    let items: Vec<Item> = l.targets().into_iter().map(|(_, i)| i).collect();
    assert_eq!(items, [Item::Entry(0), Item::Entry(1), Item::Tool(0)]);
    assert_eq!(l.targets()[1].0, l.entries[1]);
}

#[test]
fn the_text_line_sits_below_the_tools_row_or_in_its_place() {
    // Row 1 is at 468 + 144 + 16 = 628; small tiles are 64.
    assert_eq!(layout((1920, 1080), 2, 0, None).text_y, 628);
    assert_eq!(layout((1920, 1080), 2, 3, None).text_y, 628 + 64 + 16);
}

/// A slip in the config must not ask for a pointer bigger than memory.
#[test]
fn a_huge_mouse_size_is_cut_to_512() {
    assert_eq!(layout((1920, 1080), 1, 0, Some(u32::MAX)).pointer, 512);
    assert_eq!(layout((6400, 4000), 1, 0, Some(u32::MAX)).pointer, 2048);
}
