#![cfg_attr(windows, windows_subsystem = "windows")]
//! `chasm-flash [chasm.efi]`: the Chasm Flash window.

use std::path::PathBuf;

use chasm_flash::helper::ThisPc;
use chasm_flash::view::{Flasher, bind_keys, load_fonts};
use chasm_install::session::Build;
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};

/// The build to offer: one next to this program (the user's own, perhaps
/// signed), else the one built in.
fn offered() -> Option<Build> {
    beside().map(Build::File).or_else(included)
}

#[cfg(chasm_included)]
#[allow(clippy::unnecessary_wraps, reason = "without a build there is none")]
fn included() -> Option<Build> {
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/chasm.efi"));
    Some(Build::Included(bytes.to_vec()))
}

#[cfg(not(chasm_included))]
fn included() -> Option<Build> {
    None
}

fn beside() -> Option<PathBuf> {
    let folder = std::env::current_exe().ok()?.parent()?.to_path_buf();
    ["chasm_x64.efi", "chasm.efi"]
        .iter()
        .map(|name| folder.join(name))
        .find(|p| p.is_file())
}

fn main() {
    let mut build = None;
    let mut elevated = false;
    for arg in std::env::args_os().skip(1) {
        if arg == "--elevated" {
            elevated = true;
        } else {
            build = std::path::absolute(PathBuf::from(arg)).ok();
        }
    }
    if !elevated && chasm_flash::helper::restart_elevated(build.as_deref()) {
        return;
    }
    let build = build.map(Build::File).or_else(offered);
    gpui_platform::application().run(move |cx: &mut App| {
        bind_keys(cx);
        if let Err(e) = load_fonts(cx) {
            eprintln!("chasm-flash: {e}");
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(760.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(560.), px(480.))),
            app_id: Some("chasm-flash".into()),
            titlebar: Some(TitlebarOptions {
                title: Some("Chasm Flash".into()),
                ..TitlebarOptions::default()
            }),
            ..WindowOptions::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| Flasher::new(Box::new(ThisPc::default()), build, window, cx))
        });
        opened.detach_and_log_err(cx);
        cx.activate(true);
    });
}
