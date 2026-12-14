//! Main menu geometry, following RefindPlus: a centred row of big entry
//! tiles with a centred row of small tool tiles below it.

use alloc::vec::Vec;

use crate::menu::{Item, Rect};

const BIG_ICON: u32 = 128;
const SMALL_ICON: u32 = 48;
const POINTER: u32 = 16;
const TILE_XSPACING: i32 = 8;
const TILE_YSPACING: i32 = 16;

/// Where everything goes on one screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Entry tiles, left to right.
    pub entries: Vec<Rect>,
    /// Tool tiles, left to right.
    pub tools: Vec<Rect>,
    /// Icon sizes in pixels after HiDPI scaling.
    pub big_icon: u32,
    pub small_icon: u32,
    pub pointer: u32,
    /// Top of the text line (selected title, countdown).
    pub text_y: i32,
}

impl Layout {
    /// Clickable areas for the menu.
    #[must_use]
    pub fn targets(&self) -> Vec<(Rect, Item)> {
        let entries = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, r)| (*r, Item::Entry(i)));
        let tools = self
            .tools
            .iter()
            .enumerate()
            .map(|(i, r)| (*r, Item::Tool(i)));
        entries.chain(tools).collect()
    }
}

/// Lay out `entries` and `tools` on a `screen` of (width, height) pixels.
/// `mouse_size` is the configured pointer size before scaling.
#[must_use]
pub fn layout(screen: (i32, i32), entries: usize, tools: usize, mouse_size: Option<u32>) -> Layout {
    let scale = |size: u32| scaled(size, screen);
    let (big_icon, small_icon) = (scale(BIG_ICON), scale(SMALL_ICON));
    let big_tile = to_i32(big_icon * 9 / 8);
    let small_tile = to_i32(small_icon * 4 / 3);
    let row0_y = screen.1 / 2 - big_tile / 2;
    let row1_y = row0_y + big_tile + TILE_YSPACING;
    Layout {
        entries: row(screen.0, row0_y, big_tile, entries),
        tools: row(screen.0, row1_y, small_tile, tools),
        big_icon,
        small_icon,
        pointer: scale(mouse_size.unwrap_or(POINTER)),
        text_y: if tools == 0 {
            row1_y
        } else {
            row1_y + small_tile + TILE_YSPACING
        },
    }
}

/// `count` square tiles of `tile` pixels, centred across `width`, at `y`.
fn row(width: i32, y: i32, tile: i32, count: usize) -> Vec<Rect> {
    let step = tile + TILE_XSPACING;
    let x0 = (width + TILE_XSPACING - step * to_i32(count)) / 2;
    (0..count)
        .map(|i| Rect {
            x: x0 + step * to_i32(i),
            y,
            w: tile,
            h: tile,
        })
        .collect()
}

/// RefindPlus `FixIconScale` with default settings (`scale_ui` 0, help size on).
fn scaled(size: u32, (w, h): (i32, i32)) -> u32 {
    let (long, short) = (w.max(h), w.min(h));
    if long >= 6400 && short >= 4000 {
        size * 4
    } else if long >= 2560 && short >= 1600 {
        size * 2
    } else if long < 1024 || short < 1024 {
        if long > 600 && short > 600 {
            size / 2
        } else {
            size / 4
        }
    } else {
        size
    }
}

fn to_i32(n: impl TryInto<i32>) -> i32 {
    n.try_into().unwrap_or(i32::MAX)
}
