//! Loading the theme's images, scaled once to the sizes the layout needs.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use chasm_core::config::{BannerScale, Config, Tool};
use chasm_core::layout::Layout;
use chasm_core::render::{Image, Theme};

/// Everything the menu draws, ready for `render`.
pub struct Assets {
    pub theme: Theme,
    pub icons: Vec<Option<Image>>,
    pub tool_icons: Vec<Option<Image>>,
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
    let theme = Theme {
        screen_rgb: config.screen_rgb.unwrap_or([0, 0, 0]),
        banner: if fill {
            fit(banner, screen.0, screen.1)
        } else {
            banner
        },
        banner_fill: fill,
        selection_big: fit(
            config.selection_big.as_deref().and_then(&mut png),
            big_w,
            big_h,
        ),
        selection_small: fit(
            config.selection_small.as_deref().and_then(&mut png),
            small_w,
            small_h,
        ),
        font: config.font.as_deref().and_then(&mut png),
        pointer: fit(
            icon_path("mouse").as_deref().and_then(&mut png),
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
            };
            fit(image, layout.big_icon, layout.big_icon)
        })
        .collect();
    let tool_icons = tools
        .iter()
        .map(|t| {
            let path: Option<String> = icon_path(t.icon_name());
            fit(
                path.as_deref().and_then(&mut png),
                layout.small_icon,
                layout.small_icon,
            )
        })
        .collect();
    Assets {
        theme,
        icons,
        tool_icons,
    }
}
