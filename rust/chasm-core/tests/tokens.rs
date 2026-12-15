//! Seam: config parsing, every RefindPlus token. The token lists come from
//! RefindPlus's own parser (`Main/config.c`), so they can't drift from it:
//! `ReadConfig` for the main file, `InitializeStanza`, `AddSubmenu`,
//! `GetStanzaVolume` and `GetIsDisabled` for `menuentry` bodies.

use chasm_core::config::{self, Config, Ignored};

const C_PARSER: &str = include_str!("../../../Main/config.c");

/// Tokens compared with `MyStriCmp (TokenList[0], L"...")` between the
/// lines that open and close the C function `name`.
fn c_tokens(start: &str, end: &str) -> Vec<&'static str> {
    let from = C_PARSER.find(start).expect(start);
    let to = from + C_PARSER[from..].find(end).expect(end);
    let mut tokens = Vec::new();
    for part in C_PARSER[from..to]
        .split("MyStriCmp (TokenList[0], L\"")
        .skip(1)
    {
        let token = &part[..part.find('"').unwrap()];
        if !tokens.contains(&token) {
            tokens.push(token);
        }
    }
    tokens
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
fn the_c_parser_lists_are_found() {
    let top = c_tokens("VOID ReadConfig (", "} // VOID ReadConfig()");
    assert!(top.len() > 100, "{top:?}");
    assert!(top.contains(&"timeout") && top.contains(&"menuentry"));
}

#[test]
fn every_refindplus_token_in_the_main_file_is_recognised() {
    for token in c_tokens("VOID ReadConfig (", "} // VOID ReadConfig()") {
        let config = parse(&format!("{token} 1\n"));
        assert!(unknown(&config).is_empty(), "{token}: {:?}", config.ignored);
    }
}

#[test]
fn every_refindplus_token_in_a_stanza_is_recognised() {
    let mut tokens = c_tokens(
        "LOADER_ENTRY * InitializeStanza (",
        "} // static LOADER_ENTRY",
    );
    tokens.extend(c_tokens(
        "BOOLEAN AddSubmenu (",
        "} // static BOOLEAN AddSubmenu()",
    ));
    tokens.extend(c_tokens(
        "BOOLEAN GetIsDisabled (",
        "REFIT_VOLUME * GetStanzaVolume (",
    ));
    tokens.extend(c_tokens(
        "REFIT_VOLUME * GetStanzaVolume (",
        "BOOLEAN AddSubmenu (",
    ));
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
            "config: scan_delay is not supported by chasm yet",
            "config: frobnicate is not a RefindPlus setting",
        ]
    );
}

/// `sync_trust` reboots into a loader through the firmware (`BootNext`);
/// RefindPlus offers it for Windows and Linux too, so it is not Mac-only.
#[test]
fn sync_trust_is_a_pc_feature_still_to_port() {
    let config = parse("sync_trust windows\n");
    assert_eq!(config.ignored, [("sync_trust".to_owned(), Ignored::NotYet)]);
}
