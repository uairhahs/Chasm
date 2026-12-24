//! Seam: Chasm's built-in theme and About screen (`chasm_core::builtin`,
//! `render::render_about`, `menu::AboutClose`).

use chasm_core::builtin;
use chasm_core::layout::layout;
use chasm_core::menu::{AboutClose, Event, Key, PointerReport};
use chasm_core::render::{About, FONT_CELLS, Image, Theme, render_about};

const BG: [u8; 3] = builtin::SCREEN_RGB;

fn decode(bytes: &[u8]) -> Image {
    Image::decode_png(bytes).expect("built-in PNG decodes")
}

#[test]
fn every_built_in_image_decodes_at_its_hidpi_size() {
    for (bytes, size) in [
        (builtin::EMBLEM, 256),
        (builtin::SELECTION_BIG, 288),
        (builtin::SELECTION_SMALL, 128),
        (builtin::POINTER, 96),
    ] {
        let image = decode(bytes);
        assert_eq!((image.width(), image.height()), (size, size));
    }
    for name in ["os_linux", "os_win", "os_efi", "os_unknown", "os_chasm"] {
        assert_eq!(
            decode(builtin::icon(name).expect(name)).width(),
            256,
            "{name}"
        );
    }
    for name in [
        "func_about",
        "func_bootorder",
        "func_exit",
        "func_firmware",
        "func_reset",
        "func_shutdown",
        "tool_memtest",
        "tool_part",
        "tool_shell",
    ] {
        assert_eq!(
            decode(builtin::icon(name).expect(name)).width(),
            96,
            "{name}"
        );
    }
    let font = decode(builtin::FONT);
    assert_eq!(font.height(), 64);
    assert_eq!(font.width() % FONT_CELLS, 0, "whole cells");
}

#[test]
fn windows_versions_share_one_icon_and_unknown_names_get_os_unknown() {
    assert_eq!(builtin::icon("os_win11"), builtin::icon("os_win"));
    assert_eq!(builtin::icon("os_win8"), builtin::icon("os_win"));
    assert_eq!(builtin::icon("os_grub"), None);
    assert_eq!(
        builtin::entry_icon(&["os_grub", "os_linux"]),
        builtin::icon("os_linux").unwrap(),
        "the first name with a built-in icon"
    );
    assert_eq!(
        builtin::entry_icon(&["os_clover"]),
        builtin::icon("os_unknown").unwrap()
    );
    assert_eq!(
        builtin::entry_icon(&[] as &[&str]),
        builtin::icon("os_unknown").unwrap()
    );
}

#[test]
fn the_built_in_font_is_a_fortieth_of_the_screen_between_16_and_64_px() {
    assert_eq!(builtin::font_height(480), 16);
    assert_eq!(builtin::font_height(1080), 27);
    assert_eq!(builtin::font_height(2000), 50);
    assert_eq!(builtin::font_height(4320), 64);
    for screen in [600, 1080, 2000, 2160] {
        let font = builtin::font(screen).expect("font");
        assert_eq!(font.height(), builtin::font_height(screen));
        assert_eq!(font.width() % FONT_CELLS, 0, "whole cells at {screen}");
    }
}

#[test]
fn built_in_glyphs_advance_by_their_ink_width_and_the_space_by_a_quarter_height() {
    let font = decode(builtin::FONT);
    let advances = builtin::font_advances(&font);
    assert_eq!(advances.len(), usize::try_from(FONT_CELLS).unwrap());
    let at = |c: char| advances[usize::try_from(u32::from(c) - 32).unwrap()];
    assert_eq!(at(' '), 16, "a quarter of 64");
    assert!(at('i') < at('n'), "i {} n {}", at('i'), at('n'));
    assert!(at('n') < at('M'), "n {} M {}", at('n'), at('M'));
    let cell = font.width() / FONT_CELLS;
    assert!(
        advances.iter().all(|&a| a > 0 && a <= cell + 6),
        "every glyph advances, none past its cell and gap"
    );
}

#[test]
fn about_lines_name_chasm_its_origins_licence_and_the_machine() {
    let lines = builtin::about_lines("0.2.0", "EDK II 1.00", "2.70", Some((1280, 800)));
    assert_eq!(lines[0], "Chasm 0.2.0");
    let text = lines.join("\n");
    for needle in [
        "memory-safe",
        "RefindPlus by Dayo Akanji",
        "rEFInd by Roderick W. Smith",
        "rEFIt by Christoph Pfisterer",
        "GNU GPL, version 3 or later",
        "Firmware: EDK II 1.00, UEFI 2.70",
        "Screen: 1280 x 800",
    ] {
        assert!(text.contains(needle), "{needle:?} in\n{text}");
    }
}

fn about_theme(with_font: bool) -> Theme {
    let font = with_font.then(|| builtin::font(800).unwrap());
    let font_advances = font.as_ref().map(builtin::font_advances);
    Theme {
        screen_rgb: BG,
        font,
        font_advances,
        ..Theme::default()
    }
}

/// Rows of `fb` with any pixel other than the background.
fn inked_rows(fb: &Image) -> Vec<u32> {
    (0..fb.height())
        .filter(|&y| (0..fb.width()).any(|x| fb.pixel(x, y)[..3] != BG))
        .collect()
}

#[test]
fn the_about_screen_centres_the_emblem_over_its_lines_and_hints_at_the_bottom() {
    let (w, h) = (1280, 800);
    let l = layout((1280, 800), 1, 0, None);
    let emblem = decode(builtin::EMBLEM).scaled(l.big_icon, l.big_icon);
    let lines = ["Chasm 0.2.0", "", "Licensed under the GNU GPL"];
    let about = About {
        emblem: Some(&emblem),
        lines: &lines,
        hint: builtin::ABOUT_HINT,
    };
    let mut fb = Image::solid(w, h, [0, 0, 0, 255]);
    render_about(&mut fb, &about_theme(true), &about);
    assert_eq!(fb.pixel(2, 2)[..3], BG, "background");
    // The emblem's ring is centred horizontally.
    let ring_row = (0..h)
        .find(|&y| (0..w).any(|x| fb.pixel(x, y)[..3] != BG))
        .expect("something drawn");
    let ink: Vec<u32> = (0..w)
        .filter(|&x| fb.pixel(x, ring_row + 2)[..3] != BG)
        .collect();
    let mid = u32::midpoint(ink[0], ink[ink.len() - 1]);
    assert!(mid.abs_diff(w / 2) <= 2, "emblem centred: {mid}");
    let rows = inked_rows(&fb);
    let last = *rows.last().unwrap();
    assert!(last > h - h / 8, "hint near the bottom: {last}");
    assert!(last < h, "hint on screen");
}

#[test]
fn without_a_font_the_about_screen_still_shows_the_emblem() {
    let l = layout((1280, 800), 1, 0, None);
    let emblem = decode(builtin::EMBLEM).scaled(l.big_icon, l.big_icon);
    let about = About {
        emblem: Some(&emblem),
        lines: &["Chasm"],
        hint: builtin::ABOUT_HINT,
    };
    let mut fb = Image::solid(1280, 800, [0, 0, 0, 255]);
    render_about(&mut fb, &about_theme(false), &about);
    let rows = inked_rows(&fb);
    assert!(!rows.is_empty(), "emblem drawn");
    let span = rows.last().unwrap() - rows.first().unwrap() + 1;
    assert!(span <= l.big_icon, "only the emblem: {span} rows");
}

#[test]
fn proportional_text_is_narrower_than_the_same_text_in_whole_cells() {
    let lines = ["iiiiiiiiii"];
    let about = About {
        emblem: None,
        lines: &lines,
        hint: "",
    };
    let width = |theme: &Theme| {
        let mut fb = Image::solid(1280, 800, [0, 0, 0, 255]);
        render_about(&mut fb, theme, &about);
        let cols: Vec<u32> = (0..1280)
            .filter(|&x| (0..800).any(|y| fb.pixel(x, y)[..3] != BG))
            .collect();
        cols.last().unwrap() - cols.first().unwrap()
    };
    let proportional = about_theme(true);
    let monospace = Theme {
        font_advances: None,
        ..proportional.clone()
    };
    assert!(
        width(&proportional) * 2 < width(&monospace),
        "proportional {} monospace {}",
        width(&proportional),
        width(&monospace)
    );
}

#[test]
fn any_key_but_f10_closes_the_about_screen() {
    let mut close = AboutClose::default();
    assert!(!close.on(&Event::Tick { ms: 50 }));
    assert!(
        !close.on(&Event::Key(Key::Screenshot)),
        "F10 takes a screenshot"
    );
    assert!(close.on(&Event::Key(Key::Back)));
    assert!(AboutClose::default().on(&Event::Key(Key::Char('x'))));
}

#[test]
fn a_click_closes_the_about_screen_only_after_the_choosing_button_is_released() {
    let held = Event::Pointer(PointerReport {
        dx: 0,
        dy: 0,
        left: true,
    });
    let up = Event::Pointer(PointerReport {
        dx: 3,
        dy: 0,
        left: false,
    });
    let mut close = AboutClose::default();
    assert!(!close.on(&held), "still down from choosing About");
    assert!(!close.on(&up), "moving doesn't close it");
    assert!(close.on(&held), "a new click does");

    let mut close = AboutClose::default();
    assert!(!close.on(&Event::Touch {
        x: 5,
        y: 5,
        down: true
    }));
    assert!(!close.on(&Event::Touch {
        x: 5,
        y: 5,
        down: false
    }));
    assert!(close.on(&Event::Touch {
        x: 5,
        y: 5,
        down: true
    }));
}

#[test]
fn manual_entries_get_a_built_in_icon_from_ostype_or_loader() {
    use builtin::guess_icon;
    assert_eq!(guess_icon(Some('L'), Some(r"\x.efi")), Some("os_linux"));
    assert_eq!(guess_icon(Some('W'), None), Some("os_win"));
    assert_eq!(
        guess_icon(None, Some(r"\EFI\Microsoft\Boot\bootmgfw.efi")),
        Some("os_win")
    );
    assert_eq!(
        guess_icon(None, Some("/EFI/Linux/cachyos.efi")),
        Some("os_linux")
    );
    assert_eq!(guess_icon(None, Some(r"\vmlinuz-linux")), Some("os_linux"));
    assert_eq!(guess_icon(None, Some(r"\EFI\tools\x.efi")), None);
    assert_eq!(guess_icon(Some('M'), None), None);
}

#[test]
fn the_built_in_banner_has_terraces_a_glow_from_below_and_the_wordmark_above_the_row() {
    let (w, h) = (1600, 1000);
    let banner = builtin::banner((w, h), 80, 400);
    assert_eq!((banner.width(), banner.height()), (w, h));
    assert_eq!(banner.pixel(800, 2)[..3], BG, "plain at the top");
    let strata = [29, 25, 35];
    assert_eq!(banner.pixel(10, 200)[..3], strata, "a left terrace");
    assert_eq!(banner.pixel(w - 10, 200)[..3], strata, "its mirror");
    assert_eq!(
        banner.pixel(600, 900)[..3],
        strata,
        "the lowest terrace steps in"
    );
    let floor = banner.pixel(800, h - 1);
    assert!(
        floor[2] > BG[2] + 50 && floor[0] > BG[0] + 30,
        "violet glow at the floor: {floor:?}"
    );
    let higher = banner.pixel(800, 500);
    assert!(higher[2] < floor[2], "fading upwards: {higher:?}");
    let light = |y0: u32, y1: u32| {
        (y0..y1)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| banner.pixel(x, y)[..3].iter().all(|&c| c > 150))
            .count()
    };
    assert!(light(160, 240) > 500, "the wordmark, centred on y = 200");
    assert_eq!(light(0, 150), 0, "nothing above it");
    assert_eq!(light(250, h), 0, "nothing light below it");
    let plain = builtin::banner((w, h), 0, 400);
    assert_eq!(
        (0..w)
            .flat_map(|x| (160..240).map(move |y| (x, y)))
            .filter(|&(x, y)| plain.pixel(x, y)[..3].iter().all(|&c| c > 150))
            .count(),
        0,
        "no wordmark at size 0"
    );
}

#[test]
fn the_wordmark_is_256_px_high() {
    let mark = decode(builtin::WORDMARK);
    assert_eq!(mark.height(), 256);
    assert!(mark.width() > mark.height() * 4, "a wide lockup");
}

/// A monospace strip like a large theme font (Space Mono at 56 px: cells
/// 34 wide), every glyph a solid block so the ink shows each cell.
fn block_font(cell: u32, height: u32) -> Theme {
    Theme {
        screen_rgb: BG,
        font: Some(Image::solid(
            cell * FONT_CELLS,
            height,
            [255, 255, 255, 255],
        )),
        font_advances: None,
        ..Theme::default()
    }
}

fn inked_cols(fb: &Image) -> Vec<u32> {
    (0..fb.width())
        .filter(|&x| (0..fb.height()).any(|y| fb.pixel(x, y)[..3] != BG))
        .collect()
}

#[test]
fn about_text_too_wide_for_the_screen_is_drawn_smaller_to_fit() {
    let (w, h) = (1920, 1200);
    let lines = [
        "Chasm 0.2.0",
        "Based on RefindPlus by Dayo Akanji, rEFInd by Roderick W. Smith",
    ];
    let about = About {
        emblem: None,
        lines: &lines,
        hint: builtin::ABOUT_HINT,
    };
    let mut fb = Image::solid(w, h, [0, 0, 0, 255]);
    render_about(&mut fb, &block_font(34, 56), &about);
    let cols = inked_cols(&fb);
    let (first, last) = (cols[0], *cols.last().unwrap());
    // 64 cells of 34 px would be 2176 px; it now fits with a margin.
    assert!(first >= w / 40 && last <= w - w / 40, "{first}..{last}");
    assert!(u32::midpoint(first, last).abs_diff(w / 2) <= 2, "centred");
    let rows = inked_rows(&fb);
    assert!(*rows.last().unwrap() < h, "on screen");
}

#[test]
fn about_text_that_fits_keeps_the_font_s_size() {
    let about = About {
        emblem: None,
        lines: &["Chasm"],
        hint: "",
    };
    let mut fb = Image::solid(1920, 1200, [0, 0, 0, 255]);
    render_about(&mut fb, &block_font(34, 56), &about);
    let cols = inked_cols(&fb);
    assert_eq!(cols.last().unwrap() - cols[0] + 1, 5 * 34);
    let rows = inked_rows(&fb);
    assert_eq!(rows.last().unwrap() - rows[0] + 1, 56);
}

#[test]
fn the_about_screen_says_when_there_is_only_text() {
    let lines = builtin::about_lines("0.2.0", "EDK II 1.00", "2.70", None);
    assert_eq!(lines.last().map(String::as_str), Some("Screen: text only"));
}
