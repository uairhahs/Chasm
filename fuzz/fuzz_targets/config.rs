//! config.conf, with a second half that every `include` gets, and what the
//! menu does with the result.
#![no_main]

use chasm_core::config::{self, Tool};
use chasm_core::layout::layout;
use chasm_core::{bli, menu};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (&str, &str, i32, i32)| {
    let (text, included, width, height) = input;
    let config = config::parse(text, &mut |_| Some(included.to_owned()));
    let titles: Vec<&str> = config.entries.iter().map(|e| e.title.as_str()).collect();
    let default = menu::pick_default(&titles, &config.default_selection, Some(included));
    assert!(default < titles.len().max(1));
    for entry in &config.entries {
        let _ = entry.boot();
        for i in 0..entry.submenus.len() {
            let _ = entry.submenu_boot(i);
        }
    }
    let tools: Vec<Tool> = config.showtools.clone();
    let _ = menu::shortcuts(config.entries.len(), &tools);
    for (id, item) in bli::ids(&config.entries, &tools) {
        assert!(bli::find(&[(id.clone(), item)], &id).is_some());
    }
    // Any screen firmware may claim to have.
    let screen = (width.clamp(1, 16384), height.clamp(1, 16384));
    let _ = layout(screen, config.entries.len(), tools.len(), config.mouse_size);
});
