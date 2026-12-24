//! Seam: config parsing. Text of config.conf (+ includes) in, typed settings out.
//! Expected values come from the files themselves and RefindPlus's tokenizer
//! (`Main/config.c`: `ReadTokenLine`, `KeepReading`).

use chasm_core::config::{self, Config};

const LAPTOP: &str = include_str!("fixtures/laptop-config.conf");
const THEME: &str = include_str!("fixtures/rectilinear-theme.conf");

fn parse_laptop() -> Config {
    config::parse(LAPTOP, &mut |path| {
        (path == r"themes\rectilinear\theme.conf").then(|| THEME.to_owned())
    })
}

#[test]
fn laptop_timeout_is_three_seconds() {
    assert_eq!(parse_laptop().timeout, Some(3));
}

#[test]
fn laptop_has_its_four_manual_entries_in_file_order() {
    let titles: Vec<_> = parse_laptop()
        .entries
        .iter()
        .map(|e| e.title.clone())
        .collect();
    assert_eq!(
        titles,
        ["CachyOS", "CachyOS (previous)", "Windows 11", "Arch Repair"]
    );
}

#[test]
fn stanza_fields_are_read_with_unix_slashes_turned_into_backslashes() {
    let config = parse_laptop();
    let cachy = &config.entries[0];
    assert_eq!(cachy.loader.as_deref(), Some(r"\EFI\Linux\cachyos.efi"));
    assert_eq!(
        cachy.icon.as_deref(),
        Some(r"\EFI\refind\themes\rectilinear\icons\os_cachy_default.png")
    );
    assert_eq!(cachy.ostype, Some('L'));
    let windows = &config.entries[2];
    assert_eq!(
        windows.volume,
        ["UUID", "D0E8FF3D-C4C0-474F-B610-BECAD73FFE44"]
    );
    assert_eq!(windows.ostype, None);
}

#[test]
fn ostype_without_a_value_is_ignored_not_a_crash() {
    // RefindPlus reads TokenList[1] here without checking the count.
    let config = config::parse("menuentry X {\n ostype\n loader /a.efi\n}\n", &mut |_| None);
    assert_eq!(config.entries[0].ostype, None);
    assert_eq!(config.entries[0].loader.as_deref(), Some(r"\a.efi"));
}

#[test]
fn later_lines_override_the_included_theme() {
    // theme.conf sets space-mono-28; the laptop's config sets space-mono-56 after the include.
    let config = parse_laptop();
    assert_eq!(
        config.font.as_deref(),
        Some(r"themes\rectilinear\fonts\space-mono-56.png")
    );
    assert_eq!(
        config.selection_big.as_deref(),
        Some(r"themes\rectilinear\icons\selection_big.png")
    );
}

#[test]
fn included_files_cannot_include_further_files() {
    let mut asked = Vec::new();
    config::parse("include a.conf\n", &mut |path| {
        asked.push(path.to_owned());
        (path == "a.conf").then(|| "include b.conf\ntimeout 7\n".to_owned())
    });
    assert_eq!(asked, ["a.conf"]);
}

#[test]
fn default_selection_is_a_list_with_plus_for_the_last_booted_entry() {
    assert_eq!(parse_laptop().default_selection, ["+", "CachyOS"]);
}

#[test]
fn unquoted_default_selection_is_read_the_same() {
    // RefindPlus drops this form (HandleString wants exactly two tokens) and
    // ends up with no default at all.
    let config = config::parse("default_selection +,CachyOS\n", &mut |_| None);
    assert_eq!(config.default_selection, ["+", "CachyOS"]);
}

use chasm_core::config::{BannerScale, Tool};

#[test]
fn laptop_mouse_settings() {
    let config = parse_laptop();
    assert!(config.enable_mouse);
    assert_eq!(config.mouse_size, Some(48));
    assert_eq!(config.mouse_speed, Some(16));
}

#[test]
fn mouse_speed_is_clamped_to_1_through_32() {
    let fast = config::parse("mouse_speed 99\n", &mut |_| None);
    let slow = config::parse("mouse_speed 0\n", &mut |_| None);
    assert_eq!((fast.mouse_speed, slow.mouse_speed), (Some(32), Some(1)));
}

#[test]
fn laptop_tools_row_in_order() {
    use Tool::*;
    assert_eq!(
        parse_laptop().showtools,
        [Shell, Gdisk, Memtest, Reboot, Shutdown, Firmware]
    );
}

#[test]
fn repeated_and_unknown_tools_are_dropped() {
    let config = config::parse("showtools reboot, bogus, reboot, shell\n", &mut |_| None);
    assert_eq!(config.showtools, [Tool::Reboot, Tool::Shell]);
}

#[test]
fn laptop_screen_and_theme_settings() {
    let config = parse_laptop();
    assert_eq!(config.screen_rgb, Some([21, 18, 23]));
    assert_eq!(
        config.banner.as_deref(),
        Some(r"themes\rectilinear\background.png")
    );
    assert_eq!(config.banner_scale, BannerScale::FillScreen);
    assert_eq!(
        config.icons_dir.as_deref(),
        Some(r"themes\rectilinear\icons")
    );
    assert!(config.hide_hints);
    assert!(config.decline_help_text);
    assert!(!config.use_nvram);
}

#[test]
fn screen_rgb_out_of_range_is_ignored() {
    assert_eq!(
        config::parse("screen_rgb 300 0 0\n", &mut |_| None).screen_rgb,
        None
    );
}

#[test]
fn tools_use_the_refindplus_icon_names() {
    assert_eq!(Tool::Reboot.icon_name(), "func_reset");
    assert_eq!(Tool::Gdisk.icon_name(), "tool_part");
}

#[test]
fn enable_touch_turns_on_touch_and_turns_off_the_mouse() {
    // RefindPlus config.c: touch and mouse are exclusive, touch wins.
    let c = config::parse("enable_mouse\nenable_touch\n", &mut |_| None);
    assert!(c.enable_touch);
    assert!(!c.enable_mouse);
}

#[test]
fn laptop_uses_the_mouse_not_touch() {
    let c = parse_laptop();
    assert!(c.enable_mouse);
    assert!(!c.enable_touch);
}

mod resolution {
    use chasm_core::config::{self, Resolution};

    fn res(line: &str) -> Option<Resolution> {
        config::parse(line, &mut |_| None).resolution
    }

    #[test]
    fn width_and_height() {
        assert_eq!(
            res("resolution 1920 1080"),
            Some(Resolution::Size(1920, 1080))
        );
    }

    #[test]
    fn a_single_number_is_a_gop_mode() {
        assert_eq!(res("resolution 3"), Some(Resolution::Mode(3)));
    }

    #[test]
    fn max_and_unset() {
        assert_eq!(res("resolution max"), Some(Resolution::Max));
        assert_eq!(res(""), None);
    }
}

#[test]
fn make_default_is_a_tool_with_the_boot_order_icon() {
    let config = config::parse("showtools about, make_default\n", &mut |_| None);
    assert_eq!(config.showtools, [Tool::About, Tool::MakeDefault]);
    assert_eq!(Tool::MakeDefault.icon_name(), "func_bootorder");
    assert_eq!(Tool::MakeDefault.title(), "Make Chasm the Default");
    assert_eq!(
        chasm_core::tools::action(Tool::MakeDefault),
        chasm_core::tools::Action::MakeDefault
    );
}

#[test]
fn row_offsets_are_read_under_both_of_their_names() {
    let rows = |text: &str| {
        let c = config::parse(text, &mut |_| None);
        assert!(c.ignored.is_empty(), "{:?}", c.ignored);
        (c.rows.icons_move, c.rows.icons_tune, c.rows.tools_tune)
    };
    assert_eq!(rows(""), (0, 0, 0));
    assert_eq!(
        rows("row_icons_move -1\nrow_icons_tune 5\nrow_tools_tune -40"),
        (-1, 5, -40)
    );
    assert_eq!(rows("icon_row_move 1\nicon_row_tune -5"), (1, -5, 0));
    // A slip keeps what was set before.
    assert_eq!(rows("row_tools_tune -40\nrow_tools_tune low"), (0, 0, -40));
}
