//! Seam: systemd's Boot Loader Interface (the `Loader*` EFI variables that
//! `bootctl` and `systemctl reboot --boot-loader-entry=` use). Entries and
//! variable values in; entry IDs, choices and encoded values out.

use chasm_core::bli::{self, Timeout};
use chasm_core::config::{MenuEntry, SubEntry, Tool};
use chasm_core::menu::Item;

fn entry(title: &str, loader: &str, id: Option<&str>) -> MenuEntry {
    MenuEntry {
        title: title.into(),
        loader: Some(loader.into()),
        id: id.map(Into::into),
        ..MenuEntry::default()
    }
}

fn nixos() -> Vec<MenuEntry> {
    let mut n = entry(
        "NixOS",
        "\\EFI\\nixos\\k3.efi",
        Some("nixos-generation-3.conf"),
    );
    n.submenus = vec![
        SubEntry {
            title: "Generation 2".into(),
            id: Some("nixos-generation-2.conf".into()),
            ..SubEntry::default()
        },
        SubEntry {
            title: "Single user".into(),
            ..SubEntry::default()
        },
    ];
    vec![
        entry("Windows 11", "\\EFI\\Microsoft\\Boot\\bootmgfw.efi", None),
        n,
    ]
}

#[test]
fn ids_name_entries_submenu_entries_windows_and_tools_as_systemd_boot_does() {
    let ids = bli::ids(&nixos(), &[Tool::Shell, Tool::Firmware, Tool::Reboot]);
    assert_eq!(
        ids,
        [
            ("auto-windows".to_string(), Item::Entry(0)),
            ("nixos-generation-3.conf".to_string(), Item::Entry(1)),
            ("nixos-generation-2.conf".to_string(), Item::Sub(1, 0)),
            ("auto-efi-shell".to_string(), Item::Tool(0)),
            ("auto-reboot-to-firmware-setup".to_string(), Item::Tool(1)),
            ("auto-reboot".to_string(), Item::Tool(2)),
        ]
    );
}

#[test]
fn an_explicit_id_is_kept_and_only_the_first_windows_entry_is_auto_windows() {
    let entries = vec![
        entry(
            "Windows",
            "\\EFI\\Microsoft\\Boot\\bootmgfw.efi",
            Some("win.conf"),
        ),
        entry("Windows 2", "\\EFI\\Microsoft\\Boot\\bootmgfw.efi", None),
        entry("Windows 3", "\\EFI\\Microsoft\\Boot\\bootmgfw.efi", None),
    ];
    let ids: Vec<String> = bli::ids(&entries, &[])
        .into_iter()
        .map(|(i, _)| i)
        .collect();
    assert_eq!(ids, ["win.conf", "auto-windows"]);
}

#[test]
fn find_matches_an_id_exactly_or_by_glob() {
    let ids = bli::ids(&nixos(), &[]);
    assert_eq!(
        bli::find(&ids, "nixos-generation-2.conf"),
        Some(Item::Sub(1, 0))
    );
    assert_eq!(bli::find(&ids, "auto-windows"), Some(Item::Entry(0)));
    assert_eq!(bli::find(&ids, "nixos-*"), Some(Item::Entry(1)));
    assert_eq!(
        bli::find(&ids, "nixos-generation-?.conf"),
        Some(Item::Entry(1))
    );
    assert_eq!(bli::find(&ids, "missing"), None);
}

#[test]
fn entries_value_is_utf16_with_a_nul_after_each_id() {
    let ids = vec![
        ("ab".to_string(), Item::Entry(0)),
        ("c".to_string(), Item::Entry(1)),
    ];
    assert_eq!(
        bli::entries_value(&ids),
        [b'a', 0, b'b', 0, 0, 0, b'c', 0, 0, 0]
    );
}

#[test]
fn a_time_is_microseconds_since_reset_in_decimal_utf16() {
    // 3 GHz counter: 3000 ticks a microsecond.
    let raw = bli::time_usec(4_500_000_000, 3000).unwrap();
    assert_eq!(bli::decode(&raw).as_deref(), Some("1500000"));
    // No calibrated counter: nothing to report, as systemd-boot does.
    assert_eq!(bli::time_usec(4_500_000_000, 0), None);
}

#[test]
fn string_values_decode_from_utf16_with_or_without_a_nul() {
    let raw: Vec<u8> = "auto-windows\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(bli::decode(&raw).as_deref(), Some("auto-windows"));
    let raw: Vec<u8> = "5".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(bli::decode(&raw).as_deref(), Some("5"));
    assert_eq!(bli::encode("ab"), [b'a', 0, b'b', 0, 0, 0]);
}

#[test]
fn timeouts_parse_as_systemd_writes_them() {
    assert_eq!(Timeout::parse("5"), Some(Timeout::Seconds(5)));
    assert_eq!(Timeout::parse("0"), Some(Timeout::Hidden));
    assert_eq!(Timeout::parse("menu-hidden"), Some(Timeout::Hidden));
    assert_eq!(Timeout::parse("menu-disabled"), Some(Timeout::Hidden));
    assert_eq!(Timeout::parse("menu-force"), Some(Timeout::Wait));
    assert_eq!(Timeout::parse("soon"), None);
}

#[test]
fn a_timeout_maps_onto_chasms_settings() {
    // Chasm (as RefindPlus): timeout 0 waits, -1 starts without a menu.
    assert_eq!(Timeout::Seconds(5).settings(), (Some(5), false));
    assert_eq!(Timeout::Hidden.settings(), (Some(0), true));
    assert_eq!(Timeout::Wait.settings(), (Some(0), false));
}

#[test]
fn features_are_the_ones_chasm_honours() {
    // CONFIG_TIMEOUT, CONFIG_TIMEOUT_ONE_SHOT, ENTRY_DEFAULT, ENTRY_ONESHOT,
    // BOOT_COUNTING.
    assert_eq!(bli::FEATURES, 0b1_1111);
}

#[test]
fn promoting_an_older_generation_makes_the_entry_start_it_and_keeps_every_generation() {
    let mut e = entry(
        "NixOS",
        "\\EFI\\nixos\\k3.efi",
        Some("nixos-generation-3.conf"),
    );
    e.options = Some("init=/s3/init".into());
    e.version = Some("Generation 3".into());
    e.submenus = vec![SubEntry {
        title: "Generation 2".into(),
        id: Some("nixos-generation-2.conf".into()),
        loader: Some("\\EFI\\nixos\\k2.efi".into()),
        options: Some("init=/s2/init".into()),
        ..SubEntry::default()
    }];
    bli::promote(&mut e, 0);
    assert_eq!(e.title, "NixOS");
    assert_eq!(e.loader.as_deref(), Some("\\EFI\\nixos\\k2.efi"));
    assert_eq!(e.options.as_deref(), Some("init=/s2/init"));
    assert_eq!(e.id.as_deref(), Some("nixos-generation-2.conf"));
    assert_eq!(e.version.as_deref(), Some("Generation 2"));
    let s = &e.submenus[0];
    assert_eq!(s.title, "Generation 3");
    assert_eq!(s.loader.as_deref(), Some("\\EFI\\nixos\\k3.efi"));
    assert_eq!(s.options.as_deref(), Some("init=/s3/init"));
    assert_eq!(s.id.as_deref(), Some("nixos-generation-3.conf"));
}

#[test]
fn loader_conf_gives_a_default_and_a_timeout() {
    let conf = bli::loader_conf(
        "# NixOS\ntimeout 4\ndefault nixos-generation-7.conf\nconsole-mode keep\n",
    );
    assert_eq!(conf.default.as_deref(), Some("nixos-generation-7.conf"));
    assert_eq!(conf.timeout, Some(Timeout::Seconds(4)));
    let conf = bli::loader_conf("timeout menu-force\n  default   nixos-*  \n");
    assert_eq!(conf.default.as_deref(), Some("nixos-*"));
    assert_eq!(conf.timeout, Some(Timeout::Wait));
    assert_eq!(bli::loader_conf(""), bli::LoaderConf::default());
}

#[test]
fn saved_and_unsupported_defaults_are_ignored() {
    // @saved, @current and @default need state Chasm keeps its own way.
    assert_eq!(bli::loader_conf("default @saved\n").default, None);
}

mod boot_counting {
    use super::*;
    use chasm_core::bls::Tries;

    fn tries(left: u32) -> Tries {
        Tries {
            file: "f+0.conf".into(),
            left,
            done: 0,
        }
    }

    fn with_bad_newest() -> Vec<MenuEntry> {
        let mut n = entry("NixOS", "\\k4.efi", Some("nixos-generation-4.conf"));
        n.submenus = vec![SubEntry {
            title: "Generation 5".into(),
            id: Some("nixos-generation-5.conf".into()),
            tries: Some(tries(0)),
            ..SubEntry::default()
        }];
        vec![n]
    }

    #[test]
    fn boot_counting_is_a_feature() {
        assert_eq!(bli::FEATURES & (1 << 4), 1 << 4);
    }

    #[test]
    fn a_default_with_no_tries_left_gives_way_to_its_entry() {
        let e = with_bad_newest();
        assert_eq!(bli::usable_default(&e, Item::Sub(0, 0)), Item::Entry(0));
    }

    #[test]
    fn a_default_with_tries_left_is_kept() {
        let mut e = with_bad_newest();
        e[0].submenus[0].tries = Some(tries(1));
        assert_eq!(bli::usable_default(&e, Item::Sub(0, 0)), Item::Sub(0, 0));
        assert_eq!(bli::usable_default(&e, Item::Entry(0)), Item::Entry(0));
    }

    #[test]
    fn promoting_moves_the_counter_with_the_generation() {
        let mut e = with_bad_newest();
        e[0].submenus[0].tries = Some(tries(2));
        bli::promote(&mut e[0], 0);
        assert_eq!(e[0].tries, Some(tries(2)));
        assert_eq!(e[0].submenus[0].tries, None);
    }
}

/// The OS can ask for any pattern; one with many `*` must not take forever.
#[test]
fn a_pattern_of_many_stars_is_answered_at_once() {
    let ids = [("a".repeat(200), Item::Entry(0))];
    assert_eq!(bli::find(&ids, &("*a".repeat(60) + "b")), None);
    assert_eq!(
        bli::find(&ids, &("*a".repeat(60) + "*")),
        Some(Item::Entry(0))
    );
}
