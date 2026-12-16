//! Seam: config parsing, every RefindPlus token. The token lists are
//! RefindPlus's own parser's (`Main/config.c`: `ReadConfig` for the main
//! file; `InitializeStanza`, `AddSubmenu`, `GetStanzaVolume` and
//! `GetIsDisabled` for `menuentry` bodies), extracted from v0.14.2.AF into
//! `fixtures/refindplus-tokens.txt` by `fixtures/refindplus-tokens.sh`.

use chasm_core::config::{self, Config, Ignored};

const REFINDPLUS_TOKENS: &str = include_str!("fixtures/refindplus-tokens.txt");

/// The tokens listed under `[section]` in the fixture.
fn refindplus_tokens(section: &str) -> Vec<&'static str> {
    let header = format!("[{section}]");
    REFINDPLUS_TOKENS
        .lines()
        .filter(|l| !l.starts_with('#'))
        .skip_while(|l| *l != header)
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .collect()
}

fn parse(text: &str) -> Config {
    config::parse(text, &mut |_| None)
}

fn unknown(config: &Config) -> Vec<&str> {
    config
        .ignored
        .iter()
        .filter(|(_, why)| *why == Ignored::Unknown)
        .map(|(t, _)| t.as_str())
        .collect()
}

#[test]
fn the_refindplus_token_lists_are_found() {
    let top = refindplus_tokens("main");
    assert!(top.len() > 100, "{top:?}");
    assert!(top.contains(&"timeout") && top.contains(&"menuentry"));
}

/// Every name in an alias group (RefindPlus compares them in one
/// condition) has the same effect as the others, whatever its value: the
/// same settings, and the same log reason when Chasm doesn't act on it.
#[test]
fn every_refindplus_alias_works_like_its_main_name() {
    let groups = refindplus_tokens("aliases");
    assert!(groups.len() > 20, "{groups:?}");
    for group in groups {
        let names: Vec<&str> = group.split(' ').collect();
        assert!(names.len() > 1, "{group}");
        for value in ["", " 1", " false", " foo,bar", " \\EFI\\x 2"] {
            let outcome = |name: &str| {
                let mut config = parse(&format!("{name}{value}\n"));
                let why: Vec<Ignored> = config.ignored.drain(..).map(|(_, w)| w).collect();
                (config, why)
            };
            let main = outcome(names[0]);
            for alias in &names[1..] {
                assert_eq!(
                    outcome(alias),
                    main,
                    "{alias}{value} vs {}{value}",
                    names[0]
                );
            }
        }
    }
}

#[test]
fn every_refindplus_token_in_the_main_file_is_recognised() {
    for token in refindplus_tokens("main") {
        let config = parse(&format!("{token} 1\n"));
        assert!(unknown(&config).is_empty(), "{token}: {:?}", config.ignored);
    }
}

#[test]
fn every_refindplus_token_in_a_stanza_is_recognised() {
    let tokens = refindplus_tokens("stanza");
    assert!(tokens.contains(&"loader") && tokens.contains(&"add_options"));
    // `}` closes the stanza; it is structure, not a setting.
    for token in tokens.into_iter().filter(|t| *t != "}") {
        // submenuentry opens a nested block that needs its own `}`.
        let body = if token == "submenuentry" {
            "submenuentry \"s\" {\n loader \\x.efi\n }\n".to_owned()
        } else {
            format!(" {token} 1\n")
        };
        let config = parse(&format!("menuentry \"m\" {{\n{body}}}\n"));
        assert!(unknown(&config).is_empty(), "{token}: {:?}", config.ignored);
        // `disabled` drops the entry; every other token keeps it.
        assert_eq!(
            config.entries.len(),
            usize::from(token != "disabled"),
            "{token}"
        );
    }
}

#[test]
fn a_token_refindplus_does_not_know_is_reported_unknown() {
    let config = parse("frobnicate 3\n");
    assert_eq!(
        config.ignored,
        [("frobnicate".to_owned(), Ignored::Unknown)]
    );
}

#[test]
fn an_unknown_token_inside_a_stanza_is_reported_too() {
    let config = parse("menuentry \"m\" {\n loader \\a.efi\n wibble 2\n}\n");
    assert_eq!(config.ignored, [("wibble".to_owned(), Ignored::Unknown)]);
}

#[test]
fn mac_only_tokens_are_accepted_with_no_effect() {
    for token in [
        "csr_values 10,77",
        "spoof_osx_version 10.15",
        "disable_check_amfi",
    ] {
        let config = parse(&format!("{token}\n"));
        let name = token.split(' ').next().unwrap().to_owned();
        assert_eq!(config.ignored, [(name, Ignored::NoEffect)], "{token}");
    }
}

#[test]
fn legacy_bios_tokens_are_accepted_with_no_effect() {
    let config = parse("uefi_deep_legacy_scan\ndisable_legacy_sync\n");
    assert_eq!(
        config.ignored,
        [
            ("uefi_deep_legacy_scan".to_owned(), Ignored::NoEffect),
            ("disable_legacy_sync".to_owned(), Ignored::NoEffect),
        ]
    );
}

#[test]
fn tokens_chasm_applies_are_not_reported() {
    let config =
        parse("timeout 5\nenable_mouse\nshowtools reboot\nmenuentry \"m\" {\n loader \\a.efi\n}\n");
    assert!(config.ignored.is_empty(), "{:?}", config.ignored);
}

#[test]
fn each_ignored_token_is_reported_once_and_case_folded() {
    let config = parse("Frobnicate 1\nfrobnicate 2\n");
    assert_eq!(
        config.ignored,
        [("frobnicate".to_owned(), Ignored::Unknown)]
    );
}

#[test]
fn tokens_still_to_be_ported_are_reported_as_not_yet() {
    let config = parse("scan_delay 2\n");
    assert_eq!(config.ignored, [("scan_delay".to_owned(), Ignored::NotYet)]);
}

#[test]
fn ignored_tokens_read_as_log_lines() {
    let config = parse("csr_values 1\nscan_delay 2\nfrobnicate\n");
    let lines: Vec<String> = config.ignored_lines().collect();
    assert_eq!(
        lines,
        [
            "config: csr_values has no effect on a UEFI PC (Mac or legacy BIOS only)",
            "config: scan_delay is not supported by Chasm yet",
            "config: frobnicate is not a RefindPlus setting",
        ]
    );
}

#[test]
fn a_submenuentry_is_supported_so_the_log_does_not_list_it() {
    let config = parse(
        "menuentry \"m\" {\n loader \\a.efi\n submenuentry \"s\" {\n  loader \\b.efi\n }\n}\n",
    );
    assert_eq!(config.entries[0].submenus.len(), 1);
    assert!(config.ignored.is_empty(), "{:?}", config.ignored);
}
