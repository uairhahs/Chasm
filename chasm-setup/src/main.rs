#![cfg_attr(windows, windows_subsystem = "windows")]
//! `chasm-setup [chasm.efi]`: the setup window.

use std::path::PathBuf;

use chasm_setup::helper::Program;
use chasm_setup::view::{Setup, bind_keys};
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};

/// A build of Chasm that came with this program.
fn bundled() -> Option<PathBuf> {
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
    let build = build.or_else(bundled);
    if !elevated && chasm_setup::helper::restart_elevated(build.as_deref()) {
        return;
    }
    gpui_platform::application().run(move |cx: &mut App| {
        bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(640.), px(620.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(520.), px(480.))),
            app_id: Some("chasm-setup".into()),
            titlebar: Some(TitlebarOptions {
                title: Some("Chasm setup".into()),
                ..TitlebarOptions::default()
            }),
            ..WindowOptions::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| Setup::new(Box::new(Program::default()), build, window, cx))
        });
        opened.detach_and_log_err(cx);
        cx.activate(true);
    });
}
