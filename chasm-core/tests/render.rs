//! Seam: rendering. Layout + theme + menu state in, an RGBA framebuffer out.
//! Checked at sample pixels whose colours follow from the inputs by hand.

use chasm_core::layout::layout;
use chasm_core::menu::Item;
use chasm_core::render::{Image, Scene, Theme, render};

const BG: [u8; 3] = [21, 18, 23]; // the laptop's screen_rgb

fn theme() -> Theme {
    Theme {
        screen_rgb: BG,
        ..Theme::default()
    }
}

fn scene() -> Scene<'static> {
    Scene {
        titles: &[],
        icons: &[],
        tool_icons: &[],
        selected: Item::Entry(0),
        countdown: None,
        countdown_label: "Automatic Boot",
        pointer: None,
        starting: false,
        tool_titles: &[],
        notice: false,
        submenu: None,
    }
}

fn draw(theme: &Theme, scene: &Scene, size: (u32, u32)) -> Image {
    let mut fb = Image::solid(size.0, size.1, [0, 0, 0, 255]);
    let l = layout(
        (
            i32::try_from(size.0).unwrap(),
            i32::try_from(size.1).unwrap(),
        ),
        scene.titles.len(),
        scene.tool_icons.len(),
        None,
    );
    render(&mut fb, &l, theme, scene);
    fb
}

#[test]
fn without_a_banner_the_screen_is_screen_rgb() {
    let fb = draw(&theme(), &scene(), (64, 32));
    assert_eq!(fb.pixel(0, 0), [21, 18, 23, 255]);
    assert_eq!(fb.pixel(63, 31), [21, 18, 23, 255]);
}

#[test]
fn a_fillscreen_banner_is_stretched_over_the_whole_screen() {
    // 2x1 banner, red | blue, stretched to 64x32: left half red, right half blue.
    let mut banner = Image::solid(2, 1, [255, 0, 0, 255]);
    banner.set_pixel(1, 0, [0, 0, 255, 255]);
    let t = Theme {
        banner: Some(banner),
        banner_fill: true,
        ..theme()
    };
    let fb = draw(&t, &scene(), (64, 32));
    assert_eq!(fb.pixel(2, 16), [255, 0, 0, 255]);
    assert_eq!(fb.pixel(61, 16), [0, 0, 255, 255]);
}

// At 1920x1080 with two entries: tiles are 144 px at y 468, x 812 and 964;
// icons are 128 px, 8 px in from the tile edge.
const GREEN: [u8; 4] = [0, 255, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

fn two_entries(icons: &[Option<Image>]) -> Scene<'_> {
    Scene {
        titles: &["A", "B"],
        icons,
        ..scene()
    }
}

#[test]
fn entry_icons_are_scaled_to_icon_size_and_centred_in_their_tiles() {
    let icons = [Some(Image::solid(256, 256, GREEN)), None];
    let fb = draw(&theme(), &two_entries(&icons), (1920, 1080));
    assert_eq!(fb.pixel(820, 476), GREEN, "icon's top-left pixel");
    assert_eq!(fb.pixel(947, 603), GREEN, "icon's bottom-right pixel");
    assert_eq!(
        fb.pixel(819, 476),
        [21, 18, 23, 255],
        "just left of the icon"
    );
}

#[test]
fn icon_transparency_shows_the_background() {
    let icons = [Some(Image::solid(128, 128, [255, 255, 255, 0])), None];
    let fb = draw(&theme(), &two_entries(&icons), (1920, 1080));
    assert_eq!(fb.pixel(880, 540), [21, 18, 23, 255]);
}

#[test]
fn the_selection_image_fills_the_selected_tile_only() {
    let t = Theme {
        selection_big: Some(Image::solid(16, 16, RED)),
        ..theme()
    };
    let icons = [None, None];
    let s = Scene {
        selected: Item::Entry(1),
        ..two_entries(&icons)
    };
    let fb = draw(&t, &s, (1920, 1080));
    assert_eq!(fb.pixel(964, 468), RED, "selected tile corner");
    assert_eq!(fb.pixel(1107, 611), RED, "selected tile far corner");
    assert_eq!(fb.pixel(812, 468), [21, 18, 23, 255], "other tile");
}

#[test]
fn decodes_the_theme_font_strip() {
    let font = Image::decode_png(include_bytes!("fixtures/space-mono-56.png")).unwrap();
    assert_eq!((font.width(), font.height()), (3072, 56));
    // Cell 0 is the space: no ink anywhere in its 32 columns.
    assert!((0..32).all(|x| (0..56).all(|y| font.pixel(x, y)[3] == 0)));
}

#[test]
fn decodes_an_rgba_icon() {
    let icon = Image::decode_png(include_bytes!("fixtures/os_cachy_previous.png")).unwrap();
    assert_eq!((icon.width(), icon.height()), (384, 384));
    assert_eq!(icon.pixel(0, 0)[3], 0, "transparent corner");
}

#[test]
fn rejects_data_that_is_not_a_png() {
    assert_eq!(Image::decode_png(b"not a png"), None);
}

/// A 96-cell font strip, cells 2 px wide and 1 px high, where only 'A'
/// (cell 33) has ink, in its left pixel.
fn tiny_font() -> Image {
    let mut strip = Image::solid(192, 1, [0, 0, 0, 0]);
    strip.set_pixel(66, 0, [0, 0, 0, 255]);
    strip
}

#[test]
fn the_selected_title_is_centred_on_the_text_line_in_light_ink_on_a_dark_screen() {
    // Text line at y 628 (no tools); "A" is 2 px wide, so it starts at x 959.
    let t = Theme {
        font: Some(tiny_font()),
        ..theme()
    };
    let icons = [None, None];
    let s = Scene {
        titles: &["Z", "A"],
        selected: Item::Entry(1),
        ..two_entries(&icons)
    };
    let fb = draw(&t, &s, (1920, 1080));
    assert_eq!(fb.pixel(959, 628), [255, 255, 255, 255]);
    assert_eq!(fb.pixel(960, 628), [21, 18, 23, 255]);
}

#[test]
fn the_countdown_is_one_text_line_below_the_title() {
    // "Automatic Boot in 3 Seconds" is 27 cells of 2 px: starts at 960 - 27 = 933.
    // The tiny font is 1 px high, so the line below the title is 628 + 1 + 4 = 633.
    let t = Theme {
        font: Some(tiny_font()),
        ..theme()
    };
    let icons = [None, None];
    let s = Scene {
        countdown: Some(3),
        ..two_entries(&icons)
    };
    let fb = draw(&t, &s, (1920, 1080));
    assert_eq!(
        fb.pixel(933, 633),
        [255, 255, 255, 255],
        "the 'A' of Automatic"
    );
    assert_eq!(fb.pixel(934, 633), [21, 18, 23, 255]);
}

#[test]
fn the_pointer_is_drawn_at_the_cursor_at_pointer_size() {
    // Pointer size is 16 at 1920x1080 (no mouse_size), top-left at the cursor.
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    let t = Theme {
        pointer: Some(Image::solid(4, 4, BLUE)),
        ..theme()
    };
    let s = Scene {
        pointer: Some((100, 50)),
        ..scene()
    };
    let fb = draw(&t, &s, (1920, 1080));
    assert_eq!(fb.pixel(100, 50), BLUE);
    assert_eq!(fb.pixel(115, 65), BLUE);
    assert_eq!(fb.pixel(116, 66), [21, 18, 23, 255]);
}

#[test]
fn tool_icons_are_centred_in_the_tool_tiles() {
    // One entry and one tool at 1920x1080: the tool tile is 64 px at x 928, y 628;
    // the 48 px icon starts 8 px in.
    let tools = [Some(Image::solid(48, 48, GREEN))];
    let s = Scene {
        titles: &["A"],
        tool_icons: &tools,
        ..scene()
    };
    let fb = draw(&theme(), &s, (1920, 1080));
    assert_eq!(fb.pixel(936, 636), GREEN);
    assert_eq!(fb.pixel(935, 636), [21, 18, 23, 255]);
}

mod pointer_patch {
    use super::*;
    use chasm_core::render::pointer_patch;

    const BLUE: [u8; 4] = [0, 0, 255, 200];

    fn pointer_theme() -> Theme {
        Theme {
            pointer: Some(Image::solid(16, 16, BLUE)),
            ..theme()
        }
    }

    #[test]
    fn a_patch_matches_the_same_area_of_a_full_redraw() {
        let icons = [Some(Image::solid(128, 128, GREEN)), None];
        let at = (812, 470); // over the first tile, so it blends with an icon
        let full = draw(
            &pointer_theme(),
            &Scene {
                pointer: Some(at),
                ..two_entries(&icons)
            },
            (1920, 1080),
        );
        let base = draw(&pointer_theme(), &two_entries(&icons), (1920, 1080));
        let pointer = pointer_theme().pointer.unwrap();
        let (x, y, patch) = pointer_patch(&base, &pointer, at, 16).unwrap();
        assert_eq!((x, y, patch.width(), patch.height()), (812, 470, 16, 16));
        for py in 0..16 {
            for px in 0..16 {
                assert_eq!(
                    patch.pixel(px, py),
                    full.pixel(812 + px, 470 + py),
                    "({px}, {py})"
                );
            }
        }
    }

    #[test]
    fn a_patch_at_the_edge_is_clipped_to_the_screen() {
        let base = draw(&theme(), &scene(), (1920, 1080));
        let pointer = Image::solid(16, 16, BLUE);
        let (x, y, patch) = pointer_patch(&base, &pointer, (1910, 1075), 16).unwrap();
        assert_eq!((x, y, patch.width(), patch.height()), (1910, 1075, 10, 5));
        assert!(pointer_patch(&base, &pointer, (1920, 0), 16).is_none());
    }

    #[test]
    fn restoring_is_a_patch_without_the_pointer() {
        let base = draw(&theme(), &scene(), (1920, 1080));
        let region = base.region(100, 50, 16, 16).unwrap();
        assert_eq!(region.pixel(0, 0), base.pixel(100, 50));
        assert_eq!(region.pixel(15, 15), base.pixel(115, 65));
    }
}

/// Seam: repainting only what changed. Repainting the areas
/// `changed_areas` names must give exactly a full redraw's pixels.
mod repaint {
    use super::*;
    use chasm_core::layout::Layout;
    use chasm_core::menu::Rect;
    use chasm_core::render::{changed_areas, compose, render_area};

    const SIZE: (u32, u32) = (1280, 800);

    /// Everything translucent over a gradient, so a wrongly restored or
    /// twice-blended pixel shows up as a different colour.
    fn rich_theme() -> Theme {
        let mut banner = Image::solid(SIZE.0, SIZE.1, [0, 0, 0, 255]);
        for y in 0..SIZE.1 {
            for x in 0..SIZE.0 {
                let c = |n: u32| u8::try_from(n % 256).unwrap();
                banner.set_pixel(x, y, [c(x), c(y), c(x + y), 255]);
            }
        }
        // Font: 3 px high cells of 2 px; each glyph's ink depends on its
        // cell, so different digits look different.
        let mut font = Image::solid(192, 3, [0, 0, 0, 0]);
        for cell in 0..96 {
            font.set_pixel(cell * 2, cell % 3, [0, 0, 0, 200]);
            if cell % 2 == 1 {
                font.set_pixel(cell * 2 + 1, (cell + 1) % 3, [0, 0, 0, 200]);
            }
        }
        Theme {
            title: Some("Chasm: Safe Mode"),
            banner: Some(banner),
            banner_fill: true,
            selection_big: Some(Image::solid(8, 8, [255, 0, 0, 128])),
            selection_small: Some(Image::solid(8, 8, [0, 0, 255, 128])),
            font: Some(font),
            pointer: Some(Image::solid(16, 16, [255, 255, 0, 160])),
            ..theme()
        }
    }

    fn geometry() -> Layout {
        layout(
            (
                i32::try_from(SIZE.0).unwrap(),
                i32::try_from(SIZE.1).unwrap(),
            ),
            3,
            2,
            None,
        )
    }

    fn full(theme: &Theme, scene: &Scene) -> Image {
        let mut fb = Image::solid(SIZE.0, SIZE.1, [0, 0, 0, 255]);
        render(&mut fb, &geometry(), theme, scene);
        fb
    }

    fn icons() -> [Option<Image>; 3] {
        core::array::from_fn(|_| Some(Image::solid(64, 64, [0, 255, 0, 100])))
    }

    fn tool_icons() -> [Option<Image>; 2] {
        core::array::from_fn(|_| Some(Image::solid(24, 24, [255, 0, 255, 100])))
    }

    fn assert_same(got: &Image, want: &Image) {
        let diff = (0..want.height())
            .flat_map(|y| (0..want.width()).map(move |x| (x, y)))
            .find(|&(x, y)| got.pixel(x, y) != want.pixel(x, y));
        if let Some((x, y)) = diff {
            panic!(
                "first difference at ({x}, {y}): {:?} != {:?}",
                got.pixel(x, y),
                want.pixel(x, y)
            );
        }
    }

    /// Repaint `before` into `after` area by area; returns the areas.
    fn repaint(theme: &Theme, before: &Scene, after: &Scene) -> Vec<Rect> {
        let mut fb = full(theme, before);
        let areas = changed_areas(SIZE, &geometry(), theme, before, after);
        for &area in &areas {
            render_area(&mut fb, &geometry(), theme, after, area);
        }
        assert_same(&fb, &full(theme, after));
        areas
    }

    fn scene<'a>(icons: &'a [Option<Image>], tools: &'a [Option<Image>]) -> Scene<'a> {
        Scene {
            titles: &["CachyOS", "Windows", "Previous"],
            icons,
            tool_icons: tools,
            selected: Item::Entry(0),
            countdown: Some(3),
            countdown_label: "Automatic Boot",
            pointer: None,
            starting: false,
            tool_titles: &["Reboot", "Shutdown"],
            notice: false,
            submenu: None,
        }
    }

    #[test]
    fn hovering_another_entry_repaints_a_small_part_of_the_screen() {
        let (i, t) = (icons(), tool_icons());
        let before = scene(&i, &t);
        let after = Scene {
            selected: Item::Entry(1),
            countdown: None,
            countdown_label: "Automatic Boot",
            ..before
        };
        let areas = repaint(&rich_theme(), &before, &after);
        let painted: i64 = areas.iter().map(|a| i64::from(a.w) * i64::from(a.h)).sum();
        let screen = i64::from(SIZE.0) * i64::from(SIZE.1);
        assert!(painted * 10 < screen, "{painted} of {screen} pixels");
    }

    #[test]
    fn a_countdown_step_matches_a_full_redraw() {
        let (i, t) = (icons(), tool_icons());
        let before = scene(&i, &t);
        let after = Scene {
            countdown: Some(2),
            ..before
        };
        repaint(&rich_theme(), &before, &after);
    }

    #[test]
    fn moving_from_an_entry_to_a_tool_matches_a_full_redraw() {
        let (i, t) = (icons(), tool_icons());
        let before = Scene {
            selected: Item::Entry(2),
            countdown: None,
            countdown_label: "Automatic Boot",
            ..scene(&i, &t)
        };
        let after = Scene {
            selected: Item::Tool(1),
            ..before
        };
        repaint(&rich_theme(), &before, &after);
    }

    #[test]
    fn the_screenshot_notice_matches_a_full_redraw() {
        let (i, t) = (icons(), tool_icons());
        let before = scene(&i, &t);
        let after = Scene {
            notice: true,
            ..before
        };
        repaint(&rich_theme(), &before, &after);
        repaint(&rich_theme(), &after, &before);
    }

    #[test]
    fn nothing_changed_repaints_nothing() {
        let (i, t) = (icons(), tool_icons());
        let s = scene(&i, &t);
        assert_eq!(changed_areas(SIZE, &geometry(), &rich_theme(), &s, &s), []);
    }

    #[test]
    fn a_composed_area_shows_the_pointer_where_it_overlaps() {
        // The pointer (96..104) straddles the area's corner (100): only the overlap is drawn.
        let theme = rich_theme();
        let (i, t) = (icons(), tool_icons());
        let s = scene(&i, &t);
        let frame = full(&theme, &s);
        let with_pointer = full(
            &theme,
            &Scene {
                pointer: Some((96, 96)),
                ..s
            },
        );
        let area = Rect {
            x: 100,
            y: 100,
            w: 50,
            h: 40,
        };
        let pointer = theme.pointer.as_ref().unwrap();
        let size = geometry().pointer; // 8 px at 1280x800
        assert_eq!(size, 8);
        let (x, y, shown) = compose(&frame, area, Some((pointer, (96, 96), size))).unwrap();
        assert_eq!((x, y, shown.width(), shown.height()), (100, 100, 50, 40));
        assert_same(&shown, &with_pointer.region(100, 100, 50, 40).unwrap());
        let (_, _, plain) = compose(&frame, area, None).unwrap();
        assert_same(&plain, &frame.region(100, 100, 50, 40).unwrap());
    }
}

/// Seam: the start screen, shown the moment an item is chosen and left on
/// screen for the loader (so a graphics hand-over never re-shows the menu).
mod starting {
    use super::*;
    use chasm_core::render::changed_areas;

    fn starting_scene(icons: &[Option<Image>]) -> Scene<'_> {
        Scene {
            titles: &["Z", "A"],
            selected: Item::Entry(1),
            countdown: Some(3),
            starting: true,
            ..two_entries(icons)
        }
    }

    #[test]
    fn shows_only_the_chosen_icon_centred_and_starting_its_title() {
        let t = Theme {
            font: Some(tiny_font()),
            ..theme()
        };
        let icons = [
            Some(Image::solid(128, 128, GREEN)),
            Some(Image::solid(128, 128, GREEN)),
        ];
        let fb = draw(&t, &starting_scene(&icons), (1920, 1080));
        assert_eq!(
            fb.pixel(880, 540),
            [21, 18, 23, 255],
            "other entry's icon is gone"
        );
        // Centred: the 144 px tile at x 888, its 128 px icon from 896 to 1023.
        assert_eq!(fb.pixel(896, 540), GREEN, "chosen icon's left edge");
        assert_eq!(fb.pixel(1023, 540), GREEN, "chosen icon's right edge");
        assert_eq!(
            fb.pixel(1030, 540),
            [21, 18, 23, 255],
            "not in its own tile"
        );
        // "Starting A": 10 cells of 2 px from 960 - 10 = 950; 'A' is cell 9 at 968.
        assert_eq!(
            fb.pixel(968, 628),
            [255, 255, 255, 255],
            "the 'A' of the title"
        );
        // No countdown line below it ("Automatic..." would ink x 933, y 633).
        assert_eq!(fb.pixel(933, 633), [21, 18, 23, 255], "no countdown");
    }

    #[test]
    fn the_chosen_tile_has_no_selection_highlight() {
        // A selection image filling the 144 px tile, and no icon: any red in
        // the centred tile is the highlight.
        const RED: [u8; 4] = [255, 0, 0, 255];
        let t = Theme {
            selection_big: Some(Image::solid(144, 144, RED)),
            ..theme()
        };
        let icons = [None, None];
        let fb = draw(&t, &starting_scene(&icons), (1920, 1080));
        // The centred tile spans x 888..1031; its corner and middle.
        assert_eq!(fb.pixel(889, 540), [21, 18, 23, 255], "tile's left edge");
        assert_eq!(fb.pixel(960, 540), [21, 18, 23, 255], "tile's middle");
    }

    #[test]
    fn switching_to_it_repaints_the_whole_screen() {
        let icons = [None, None];
        let after = starting_scene(&icons);
        let before = Scene {
            starting: false,
            ..after
        };
        let l = layout((1920, 1080), 2, 0, None);
        let full = chasm_core::menu::Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(
            changed_areas((1920, 1080), &l, &theme(), &before, &after),
            [full]
        );
    }
}

#[test]
fn decodes_palette_transparency() {
    // Palette PNG with a tRNS chunk, as the rectilinear selection images are:
    // index 0 black and fully transparent, index 1 purple at alpha 56.
    let image = Image::decode_png(include_bytes!("fixtures/palette-trns.png")).unwrap();
    assert_eq!((image.width(), image.height()), (4, 2));
    assert_eq!(image.pixel(0, 0)[3], 0, "transparent palette entry");
    assert_eq!(
        image.pixel(3, 1),
        [196, 159, 246, 56],
        "translucent palette entry"
    );
}

#[test]
fn a_selected_tool_shows_its_title_on_the_text_line() {
    // One entry and one tool at 1920x1080: the text line is at y 708
    // (tool row at 628, 64 px tiles, 16 px spacing). "A" is 2 px wide: x 959.
    let t = Theme {
        font: Some(tiny_font()),
        ..theme()
    };
    let s = Scene {
        titles: &["Z"],
        tool_titles: &["A"],
        tool_icons: &[None],
        selected: Item::Tool(0),
        ..scene()
    };
    let fb = draw(&t, &s, (1920, 1080));
    assert_eq!(fb.pixel(959, 708), [255, 255, 255, 255]);
}

/// After F10 saves a screenshot, a small camera icon shows in the top-right
/// corner for a moment (chasm's own drawing, not firmware console text).
mod screenshot_notice {
    use super::*;
    use chasm_core::render::{changed_areas, notice_area};

    fn with_notice(notice: bool) -> Scene<'static> {
        Scene { notice, ..scene() }
    }

    #[test]
    fn the_notice_sits_in_the_top_right_corner_at_tool_icon_size() {
        let l = layout((1920, 1080), 0, 0, None);
        let area = notice_area(1920, &l);
        // Tool icons are 48 px at 1920x1080; 16 px in from the corner.
        assert_eq!(
            (area.x, area.y, area.w, area.h),
            (1920 - 16 - 48, 16, 48, 48)
        );
    }

    #[test]
    fn the_camera_is_drawn_only_while_the_notice_is_on() {
        let l = layout((1920, 1080), 0, 0, None);
        let a = notice_area(1920, &l);
        let (x, y) = (u32::try_from(a.x).unwrap(), u32::try_from(a.y).unwrap());
        let body = (x + 6, y + a.h.unsigned_abs() * 3 / 4); // lower left of the body
        let lens = (x + a.w.unsigned_abs() / 2, y + a.h.unsigned_abs() * 9 / 16);
        let on = draw(&theme(), &with_notice(true), (1920, 1080));
        assert_eq!(
            on.pixel(body.0, body.1)[..3],
            [255, 255, 255][..],
            "camera body"
        );
        assert_eq!(
            on.pixel(lens.0, lens.1),
            [21, 18, 23, 255],
            "lens shows the background"
        );
        let off = draw(&theme(), &with_notice(false), (1920, 1080));
        assert_eq!(off.pixel(body.0, body.1), [21, 18, 23, 255]);
    }

    #[test]
    fn turning_the_notice_on_or_off_repaints_its_corner() {
        let l = layout((1920, 1080), 0, 0, None);
        let areas = changed_areas(
            (1920, 1080),
            &l,
            &theme(),
            &with_notice(false),
            &with_notice(true),
        );
        assert_eq!(areas, [notice_area(1920, &l)]);
    }
}

/// Seam: the submenu screen. RefindPlus `ComputeSubScreenWindowSize` and
/// `GraphicsMenuStyle`: a window centred on the screen, the entry's icon on
/// the left, the title, then one text row per item; the selected row is a
/// white bar. Nothing of the main menu shows.
mod submenu {
    use super::*;
    use chasm_core::layout::submenu;
    use chasm_core::render::Submenu;

    const ROWS: [&str; 3] = [
        "Load Linux with Default Options",
        "Fallback initramfs",
        "Return to Main Menu",
    ];

    #[test]
    fn the_window_is_centred_and_rows_stack_one_line_apart() {
        let lengths: Vec<usize> = ROWS.iter().map(|r| r.len()).collect();
        let l = submenu((1920, 1080), (14, 28), 30, &lengths, 128);
        // Widest row 31 chars: (31 + 2) * 14 = 462 px of row, plus the
        // icon, twice the 16 px icon spacing, and one cell.
        assert_eq!(l.window.w, 462 + 128 + 32 + 14);
        assert_eq!(l.window.x, (1920 - l.window.w) / 2);
        assert_eq!(l.rows.len(), 3);
        let line = 28 + 4;
        for pair in l.rows.windows(2) {
            assert_eq!(pair[1].y - pair[0].y, line);
        }
        assert!(l.rows.iter().all(|r| r.w == 462 && r.h == line));
        assert_eq!(
            l.rows[0].x,
            l.window.x + 128 + 32,
            "rows start right of the icon"
        );
        assert!(l.rows[0].y > l.window.y, "the title comes first");
        assert!(l.icon.x >= l.window.x && l.icon.w == 128);
        let bottom = l.rows[2].y + l.rows[2].h;
        assert!(bottom <= l.window.y + l.window.h);
    }

    #[test]
    fn a_short_menu_is_at_least_twenty_cells_wide() {
        let l = submenu((1920, 1080), (10, 20), 4, &[3, 4], 0);
        assert_eq!(l.rows[0].w, (20 + 2) * 10);
    }

    fn open<'a>(selected: usize) -> Scene<'a> {
        Scene {
            submenu: Some(Submenu {
                title: "Boot Options for Linux",
                rows: &ROWS,
                selected,
                icon: None,
                hints: false,
            }),
            ..scene()
        }
    }

    fn rows_of(fb_size: (u32, u32)) -> Vec<chasm_core::menu::Rect> {
        let cell = (2, 1);
        let lengths: Vec<usize> = ROWS.iter().map(|r| r.len()).collect();
        let size = (
            i32::try_from(fb_size.0).unwrap(),
            i32::try_from(fb_size.1).unwrap(),
        );
        submenu(size, cell, "Boot Options for Linux".len(), &lengths, 0).rows
    }

    #[test]
    fn the_selected_row_is_a_white_bar_and_the_others_are_background() {
        let t = Theme {
            font: Some(tiny_font()),
            ..theme()
        };
        let fb = draw(&t, &open(1), (1920, 1080));
        let rows = rows_of((1920, 1080));
        // Bottom-right corner of each row: no text there.
        let corner = |r: &chasm_core::menu::Rect| {
            fb.pixel(
                u32::try_from(r.x + r.w - 1).unwrap(),
                u32::try_from(r.y + r.h - 1).unwrap(),
            )
        };
        assert_eq!(corner(&rows[1]), [255, 255, 255, 255]);
        assert_eq!(corner(&rows[0]), [21, 18, 23, 255]);
        assert_eq!(corner(&rows[2]), [21, 18, 23, 255]);
    }

    #[test]
    fn the_main_menu_is_hidden_behind_a_submenu() {
        let t = Theme {
            font: Some(tiny_font()),
            ..theme()
        };
        let icons = [Some(Image::solid(4, 4, GREEN)), None];
        let s = Scene {
            countdown: Some(3),
            ..Scene {
                titles: &["A", "B"],
                icons: &icons,
                ..open(0)
            }
        };
        let fb = draw(&t, &s, (1920, 1080));
        // Entry 0's icon (x 820..948, y 476..604) is outside the window.
        assert_eq!(fb.pixel(830, 480), [21, 18, 23, 255]);
    }

    #[test]
    fn moving_the_submenu_selection_redraws_just_the_two_rows() {
        use chasm_core::render::changed_areas;
        let t = Theme {
            font: Some(tiny_font()),
            ..theme()
        };
        let l = layout((1920, 1080), 0, 0, None);
        let rows = rows_of((1920, 1080));
        let areas = changed_areas((1920, 1080), &l, &t, &open(0), &open(2));
        assert_eq!(areas, vec![rows[0], rows[2]]);
    }

    #[test]
    fn opening_or_closing_a_submenu_redraws_everything() {
        use chasm_core::render::changed_areas;
        let t = theme();
        let l = layout((1920, 1080), 0, 0, None);
        let full = chasm_core::menu::Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(
            changed_areas((1920, 1080), &l, &t, &scene(), &open(0)),
            vec![full]
        );
        assert_eq!(
            changed_areas((1920, 1080), &l, &t, &open(0), &scene()),
            vec![full]
        );
    }
}

#[test]
fn the_countdown_label_can_say_shutdown() {
    // "Shutdown in 3 Seconds" is 21 cells of 2 px: starts at 960 - 21 = 939.
    let t = Theme {
        font: Some(tiny_font()),
        ..theme()
    };
    let icons = [None, None];
    let s = Scene {
        countdown: Some(3),
        countdown_label: "Shutdown",
        ..two_entries(&icons)
    };
    let fb = draw(&t, &s, (1920, 1080));
    // The tiny font draws only 'A' (cell 33); "Shutdown in 3 Seconds" has
    // none, so the countdown line is empty where "Automatic" had its 'A'.
    assert_eq!(fb.pixel(933, 633), [21, 18, 23, 255]);
}

/// Someone who gets the plain look of a safe start must see why.
#[test]
fn a_title_shows_above_the_entries_and_nowhere_else() {
    let size = (1280, 800);
    let plain = Theme {
        font: chasm_core::builtin::font(chasm_core::builtin::font_height(size.1)),
        ..theme()
    };
    let titled = Theme {
        title: Some(chasm_core::recovery::SAFE_TITLE),
        ..plain.clone()
    };
    let icons = [None, None];
    let scene = Scene {
        titles: &["CachyOS", "Windows"],
        icons: &icons,
        ..scene()
    };
    let (without, with) = (draw(&plain, &scene, size), draw(&titled, &scene, size));
    let row = layout((1280, 800), 2, 0, None).entries[0].y.unsigned_abs();
    let ink: Vec<(u32, u32)> = (0..size.1)
        .flat_map(|y| (0..size.0).map(move |x| (x, y)))
        .filter(|&(x, y)| without.pixel(x, y) != with.pixel(x, y))
        .collect();
    assert_ne!(ink, []);
    assert!(ink.iter().all(|&(_, y)| y > row / 2 && y < row));
    let left = ink.iter().map(|p| p.0).min().unwrap();
    let right = size.0 - ink.iter().map(|p| p.0).max().unwrap();
    assert!(left.abs_diff(right) < 12, "{left} {right}");
}
