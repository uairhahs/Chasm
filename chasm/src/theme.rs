//! Loading the theme's images, scaled once to the sizes the layout needs.
//! Whatever the theme doesn't provide comes from Chasm's built-in theme
//! (`chasm_core::builtin`), as rEFInd falls back to its own icons and font.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use chasm_core::builtin;
use chasm_core::config::{BannerScale, Config, MenuEntry, Tool};
use chasm_core::layout::Layout;
use chasm_core::render::{Image, Theme};

/// Everything the menu draws, ready for `render`.
pub struct Assets {
    pub theme: Theme,
    pub icons: Vec<Option<Image>>,
    pub tool_icons: Vec<Option<Image>>,
    /// Chasm's emblem at the big icon size, for the About screen.
    pub emblem: Option<Image>,
}

/// Load and pre-scale the theme for `screen`. `read` returns a file's bytes
/// by its path as written in the config (relative to chasm's directory or
/// absolute on its volume).
pub fn load(
    config: &Config,
    tools: &[Tool],
    layout: &Layout,
    screen: (u32, u32),
    read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Assets {
    let mut png = |path: &str| read(path).and_then(|bytes| Image::decode_png(&bytes));
    let icon_path = |name: &str| {
        config
            .icons_dir
            .as_deref()
            .map(|dir| format!("{dir}\\{name}.png"))
    };
    let fit = |image: Option<Image>, w: u32, h: u32| image.map(|i| i.scaled(w, h));
    let tile = |rects: &[chasm_core::menu::Rect]| {
        rects.first().map_or((0, 0), |r| {
            (
                u32::try_from(r.w).unwrap_or(0),
                u32::try_from(r.h).unwrap_or(0),
            )
        })
    };
    let (big_w, big_h) = tile(&layout.entries);
    let (small_w, small_h) = tile(&layout.tools);
    let fill = config.banner_scale == BannerScale::FillScreen;
    let banner = config.banner.as_deref().and_then(&mut png);
    let builtin = |bytes: &[u8]| Image::decode_png(bytes);
    let (font, font_advances) = font(config.font.as_deref().and_then(&mut png), screen.1);
    let screen_rgb = config.screen_rgb.unwrap_or(if banner.is_some() {
        [0, 0, 0]
    } else {
        builtin::SCREEN_RGB
    });
    let theme = Theme {
        screen_rgb,
        banner: if fill {
            fit(banner, screen.0, screen.1)
        } else {
            banner
        },
        banner_fill: fill,
        selection_big: fit(
            config
                .selection_big
                .as_deref()
                .and_then(&mut png)
                .or_else(|| builtin(builtin::SELECTION_BIG)),
            big_w,
            big_h,
        ),
        selection_small: fit(
            config
                .selection_small
                .as_deref()
                .and_then(&mut png)
                .or_else(|| builtin(builtin::SELECTION_SMALL)),
            small_w,
            small_h,
        ),
        font,
        font_advances,
        pointer: fit(
            icon_path("mouse")
                .as_deref()
                .and_then(&mut png)
                .or_else(|| builtin(builtin::POINTER)),
            layout.pointer,
            layout.pointer,
        ),
    };
    let icons = config
        .entries
        .iter()
        .map(|e| {
            let image = match e.icon.as_deref() {
                Some(path) => png(path),
                None => e
                    .icon_names
                    .iter()
                    .find_map(|name| icon_path(name).as_deref().and_then(&mut png)),
            }
            .or_else(|| builtin_icon(e));
            fit(image, layout.big_icon, layout.big_icon)
        })
        .collect();
    let tool_icons = tools
        .iter()
        .map(|t| {
            let path: Option<String> = icon_path(t.icon_name());
            let image = path
                .as_deref()
                .and_then(&mut png)
                .or_else(|| builtin::icon(t.icon_name()).and_then(builtin));
            fit(image, layout.small_icon, layout.small_icon)
        })
        .collect();
    let about = layout.big_icon * 2; // the About screen's emblem
    let emblem = fit(builtin(builtin::EMBLEM), about, about);
    Assets {
        theme,
        icons,
        tool_icons,
        emblem,
    }
}

/// The theme's font, or the built-in one (with its glyph advances) for a
/// screen `height` pixels tall.
fn font(theme: Option<Image>, height: u32) -> (Option<Image>, Option<Vec<u32>>) {
    if theme.is_some() {
        return (theme, None);
    }
    let font = builtin::font(height);
    let advances = font.as_ref().map(builtin::font_advances);
    (font, advances)
}

/// The built-in icon for `entry`: by its icon names, else by a guess from
/// its `ostype` or loader, else `os_unknown`.
fn builtin_icon(entry: &MenuEntry) -> Option<Image> {
    let guess = builtin::guess_icon(entry.ostype, entry.loader.as_deref());
    let names: Vec<&str> = entry
        .icon_names
        .iter()
        .map(String::as_str)
        .chain(guess)
        .collect();
    Image::decode_png(builtin::entry_icon(&names))
}
