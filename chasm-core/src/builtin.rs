//! Chasm's built-in theme: the images compiled into chasm, used for
//! whatever a config's theme doesn't provide (as rEFInd falls back to its
//! built-in icons and font). Sources and the script that renders them are
//! in `chasm-core/builtin/`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::render::Image;

/// Background colour when the config sets neither `screen_rgb` nor a
/// banner ("Abyss").
pub const SCREEN_RGB: [u8; 3] = [21, 18, 23];

/// Font strip: Saira (SIL Open Font License 1.1), 64 px high, each glyph
/// against the left edge of its cell. Spaced with [`font_advances`].
pub const FONT: &[u8] = include_bytes!("../builtin/png/font.png");

/// Drawn behind the selected entry and the selected tool.
pub const SELECTION_BIG: &[u8] = include_bytes!("../builtin/png/selection_big.png");
pub const SELECTION_SMALL: &[u8] = include_bytes!("../builtin/png/selection_small.png");

/// Mouse pointer (`mouse` in a theme).
pub const POINTER: &[u8] = include_bytes!("../builtin/png/mouse.png");

/// Chasm's emblem, for the About screen and `os_chasm`.
pub const EMBLEM: &[u8] = include_bytes!("../builtin/png/os_chasm.png");

/// Every built-in icon, by its rEFInd theme name.
const ICONS: &[(&str, &[u8])] = &[
    ("os_chasm", EMBLEM),
    ("os_linux", include_bytes!("../builtin/png/os_linux.png")),
    ("os_win", include_bytes!("../builtin/png/os_win.png")),
    ("os_efi", include_bytes!("../builtin/png/os_efi.png")),
    (
        "os_unknown",
        include_bytes!("../builtin/png/os_unknown.png"),
    ),
    (
        "func_about",
        include_bytes!("../builtin/png/func_about.png"),
    ),
    ("func_exit", include_bytes!("../builtin/png/func_exit.png")),
    (
        "func_firmware",
        include_bytes!("../builtin/png/func_firmware.png"),
    ),
    (
        "func_reset",
        include_bytes!("../builtin/png/func_reset.png"),
    ),
    (
        "func_shutdown",
        include_bytes!("../builtin/png/func_shutdown.png"),
    ),
    (
        "tool_memtest",
        include_bytes!("../builtin/png/tool_memtest.png"),
    ),
    ("tool_part", include_bytes!("../builtin/png/tool_part.png")),
    (
        "tool_shell",
        include_bytes!("../builtin/png/tool_shell.png"),
    ),
];

/// The built-in icon for a theme icon name. Windows versions share one
/// icon (`os_win11` and `os_win8` are `os_win`).
#[must_use]
pub fn icon(name: &str) -> Option<&'static [u8]> {
    let name = if name.starts_with("os_win") {
        "os_win"
    } else {
        name
    };
    ICONS.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
}

/// The built-in icon for an entry with these icon names, in order;
/// `os_unknown` when none has one.
#[must_use]
pub fn entry_icon(names: &[impl AsRef<str>]) -> &'static [u8] {
    names
        .iter()
        .find_map(|n| icon(n.as_ref()))
        .or_else(|| icon("os_unknown"))
        .unwrap_or(EMBLEM)
}

/// A built-in icon name for a manual entry without an `icon`: from its
/// `ostype` (`L`inux, `W`indows), else from its loader's path.
#[must_use]
pub fn guess_icon(ostype: Option<char>, loader: Option<&str>) -> Option<&'static str> {
    match ostype {
        Some('L') => return Some("os_linux"),
        Some('W') => return Some("os_win"),
        _ => {}
    }
    let loader = loader?.to_ascii_lowercase().replace('/', "\\");
    if loader.contains("\\microsoft\\") || loader.contains("bootmgfw") {
        Some("os_win")
    } else if loader.contains("\\linux\\") || loader.contains("vmlinuz") {
        Some("os_linux")
    } else {
        None
    }
}

/// The built-in font's height for a screen `height` pixels tall: about a
/// 40th of it, between 16 and the strip's own 64.
#[must_use]
pub fn font_height(height: u32) -> u32 {
    (height / 40).clamp(16, 64)
}

/// The built-in font, scaled to [`font_height`] for a screen `height` high
/// (its cells stay whole pixels wide).
#[must_use]
pub fn font(height: u32) -> Option<Image> {
    let strip = Image::decode_png(FONT)?;
    let h = font_height(height);
    let cells = crate::render::FONT_CELLS;
    let cell = (strip.width() / cells * h).div_ceil(strip.height()).max(1);
    Some(if h == strip.height() {
        strip
    } else {
        strip.scaled(cell * cells, h)
    })
}

/// How far each glyph of a left-aligned font strip advances: its ink
/// width plus a gap of a tenth of the height. The space, which has no ink,
/// advances a quarter of the height.
#[must_use]
pub fn font_advances(font: &Image) -> Vec<u32> {
    let cells = crate::render::FONT_CELLS;
    let cell = font.width() / cells;
    let gap = (font.height() / 10).max(1);
    (0..cells)
        .map(|i| {
            let ink = (0..cell)
                .rev()
                .find(|&x| (0..font.height()).any(|y| font.pixel(i * cell + x, y)[3] > 0))
                .map_or(0, |x| x + 1);
            if ink == 0 {
                (font.height() / 4).max(1)
            } else {
                ink + gap
            }
        })
        .collect()
}

/// The About screen's lines, under the emblem: Chasm's name and version,
/// what it is, where it came from, its licence, then the machine's
/// `firmware` (vendor and revision), `uefi` version and `screen` size.
#[must_use]
pub fn about_lines(version: &str, firmware: &str, uefi: &str, screen: (u32, u32)) -> Vec<String> {
    [
        format!("Chasm {version}"),
        "A fast, memory-safe boot manager for UEFI PCs".into(),
        String::new(),
        "Based on RefindPlus by Dayo Akanji, rEFInd by Roderick W. Smith".into(),
        "and rEFIt by Christoph Pfisterer".into(),
        "Licensed under the GNU GPL, version 3 or later".into(),
        "github.com/uairhahs/chasm".into(),
        String::new(),
        format!("Firmware: {firmware}, UEFI {uefi}"),
        format!("Screen: {} x {}", screen.0, screen.1),
    ]
    .into()
}

/// The About screen's hint.
pub const ABOUT_HINT: &str = "Press any key to return to the menu";
