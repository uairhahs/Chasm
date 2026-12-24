//! Main menu geometry, following RefindPlus: a centred row of big entry
//! tiles with a centred row of small tool tiles below it.

use alloc::vec::Vec;

use crate::menu::{Item, Rect};

const BIG_ICON: u32 = 128;
const SMALL_ICON: u32 = 48;
const POINTER: u32 = 16;
/// The biggest `mouse_size`, before scaling.
const MAX_POINTER: u32 = 512;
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

/// `row_icons_move`, `row_icons_tune` and `row_tools_tune`: where the rows go
/// instead of the middle of the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowOffsets {
    /// Above 0: the upper third. Below 0: the lower third.
    pub icons_move: i32,
    /// Pixels to move both rows up (below 0: down).
    pub icons_tune: i32,
    /// Below 0: pixels to move the tools, and the text under them, further
    /// down. Anything else is no move, as in RefindPlus.
    pub tools_tune: i32,
}

impl Layout {
    /// Move the rows (RefindPlus `ComputeRowPosYIconsEx`, `ComputeToolRowPosY`)
    /// on a screen `height` pixels high. Unlike RefindPlus, the icon rows
    /// can't be moved off the screen either: the tiles and two lines of text,
    /// each `line` pixels high, stay on it.
    #[must_use]
    pub fn moved(mut self, height: i32, line: i32, rows: RowOffsets) -> Self {
        let tile = to_i32(self.big_icon * 9 / 8);
        let top = height / 2 - tile / 2;
        let third = match rows.icons_move {
            0 => 0,
            1.. => tile / 2 - height / 4,
            _ => height / 4,
        };
        let room = |text_y: i32| (height - text_y - 2 * line).max(0);
        let by = third
            .saturating_sub(rows.icons_tune)
            .clamp(-top.max(0), room(self.text_y));
        for r in self.entries.iter_mut().chain(&mut self.tools) {
            r.y += by;
        }
        self.text_y += by;
        if !self.tools.is_empty() && rows.tools_tune < 0 {
            let by = rows.tools_tune.saturating_neg().min(room(self.text_y));
            for r in &mut self.tools {
                r.y += by;
            }
            self.text_y += by;
        }
        self
    }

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
        pointer: scale(mouse_size.unwrap_or(POINTER).min(MAX_POINTER)),
        text_y: if tools == 0 {
            row1_y
        } else {
            row1_y + small_tile + TILE_YSPACING
        },
    }
}

/// Where a submenu screen's parts go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubLayout {
    /// The window, filled with the background colour.
    pub window: Rect,
    /// The entry's icon, left of the rows.
    pub icon: Rect,
    /// Top-left of the title text.
    pub title: (i32, i32),
    /// One row per item, a text line high.
    pub rows: Vec<Rect>,
    /// Top of the first of the two hint lines, centred on the screen.
    pub hints_y: i32,
}

/// RefindPlus `TITLEICON_SPACING`.
const TITLEICON_SPACING: i32 = 16;

/// Lay out a submenu screen (RefindPlus `ComputeSubScreenWindowSize` and
/// `GraphicsMenuStyle`) on a `screen`, with font cells of `cell` (width,
/// height) pixels, a title `title_chars` long, rows of `row_chars`
/// characters and an icon `icon` pixels square (0 for none).
#[must_use]
pub fn submenu(
    screen: (i32, i32),
    cell: (u32, u32),
    title_chars: usize,
    row_chars: &[usize],
    icon: u32,
) -> SubLayout {
    let (cw, ch) = (to_i32(cell.0), to_i32(cell.1));
    let line = ch + 4;
    let icon = to_i32(icon);
    let chars = row_chars.iter().copied().max().unwrap_or(0).max(20);
    let line_width = (to_i32(chars) + 2) * cw;
    let mut width = line_width
        + if icon > 0 {
            icon + TITLEICON_SPACING * 2 + cw
        } else {
            cw
        };
    let title_width = to_i32(title_chars) * cw;
    if width < title_width {
        width = title_width + 2 * cw;
    }
    let width = width.min(screen.0);
    let x = (screen.0 - width) / 2;
    let hint_top = screen.1 - ch * 3;
    let mut height = (5 + to_i32(row_chars.len())) * line;
    if icon > 0 {
        height = height.max(icon + line * 4);
    }
    let height = height.min(hint_top - ch * 2);
    let y = (screen.1 - height) / 2;
    let rows_x = x + if icon > 0 {
        icon + TITLEICON_SPACING * 2
    } else {
        0
    };
    let rows_y = y + line * 3;
    SubLayout {
        window: Rect {
            x,
            y,
            w: width,
            h: height,
        },
        icon: Rect {
            x: x + TITLEICON_SPACING,
            y: y + line * 2,
            w: icon,
            h: icon,
        },
        title: (x + cw, y + 2),
        rows: (0..row_chars.len())
            .map(|i| Rect {
                x: rows_x,
                y: rows_y + line * to_i32(i),
                w: line_width,
                h: line,
            })
            .collect(),
        hints_y: hint_top,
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
