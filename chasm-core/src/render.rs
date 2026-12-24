//! Drawing the menu into an RGBA framebuffer.

use alloc::vec;
use alloc::vec::Vec;

use crate::layout::Layout;
use crate::menu::{Item, Rect};

/// An RGBA image, 8 bits per channel, straight (not premultiplied) alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<[u8; 4]>,
}

impl Image {
    /// An image filled with one colour.
    #[must_use]
    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        Self {
            width,
            height,
            pixels: vec![rgba; (width * height) as usize],
        }
    }

    /// An image from row-by-row RGBA pixels; `None` unless there are
    /// exactly `width` x `height` of them.
    #[must_use]
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<[u8; 4]>) -> Option<Self> {
        (pixels.len() == (width as usize) * (height as usize)).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Decode a PNG of any colour type into RGBA; `None` if it is not a valid PNG.
    #[must_use]
    pub fn decode_png(bytes: &[u8]) -> Option<Self> {
        use zune_core::bytestream::ZCursor;
        use zune_core::options::DecoderOptions;
        let options = DecoderOptions::default()
            .png_set_strip_to_8bit(true)
            .png_set_add_alpha_channel(true);
        let mut decoder = zune_png::PngDecoder::new_with_options(ZCursor::new(bytes), options);
        let raw = decoder.decode_raw().ok()?;
        let (w, h) = decoder.dimensions()?;
        let channels = decoder.colorspace()?.num_components();
        let pixels: Vec<[u8; 4]> = raw
            .chunks_exact(channels)
            .map(|p| match *p {
                [g] => [g, g, g, 255],
                [g, a] => [g, g, g, a],
                [r, g, b] => [r, g, b, 255],
                [r, g, b, a] => [r, g, b, a],
                _ => [0; 4],
            })
            .collect();
        let (width, height) = (u32::try_from(w).ok()?, u32::try_from(h).ok()?);
        (pixels.len() == w * h).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixel at (`x`, `y`).
    ///
    /// # Panics
    /// If (`x`, `y`) is outside the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(x < self.width && y < self.height, "pixel out of bounds");
        self.pixels[(y * self.width + x) as usize]
    }

    /// Set the pixel at (`x`, `y`); outside the image does nothing.
    pub fn set_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) as usize] = rgba;
        }
    }

    /// Pixels row by row, top to bottom.
    #[must_use]
    pub fn pixels(&self) -> &[[u8; 4]] {
        &self.pixels
    }

    /// This image resized to `width` x `height` with bilinear filtering.
    #[must_use]
    pub fn scaled(&self, width: u32, height: u32) -> Self {
        if (width, height) == (self.width, self.height) || self.width == 0 || self.height == 0 {
            return self.clone();
        }
        self.scaled_part((width, height), (0, 0), (width, height))
    }

    /// The `w` x `h` part at (`left`, `top`) of what [`Self::scaled`] makes
    /// of this image at `width` x `height`.
    #[must_use]
    pub fn scaled_part(
        &self,
        (width, height): (u32, u32),
        (left, top): (u32, u32),
        (w, h): (u32, u32),
    ) -> Self {
        let mut out = Self::solid(w, h, [0; 4]);
        if self.width == 0 || self.height == 0 {
            return out;
        }
        // Source coordinate of each destination pixel centre, in 1/256ths.
        let src = |d: u32, dn: u32, sn: u32| -> (u32, u32, u32) {
            let pos = ((2 * i64::from(d) + 1) * i64::from(sn) * 256 / (2 * i64::from(dn)) - 128)
                .clamp(0, i64::from(sn - 1) * 256);
            let pos = u32::try_from(pos).unwrap_or(0);
            let i = pos / 256;
            (i, (i + 1).min(sn - 1), pos % 256)
        };
        for y in 0..h {
            let (y0, y1, fy) = src(top + y, height, self.height);
            for x in 0..w {
                let (x0, x1, fx) = src(left + x, width, self.width);
                let mix = |a: [u8; 4], b: [u8; 4], f: u32| -> [u8; 4] {
                    core::array::from_fn(|c| {
                        let v = (u32::from(a[c]) * (256 - f) + u32::from(b[c]) * f) / 256;
                        u8::try_from(v).unwrap_or(u8::MAX)
                    })
                };
                let top = mix(self.pixel(x0, y0), self.pixel(x1, y0), fx);
                let bottom = mix(self.pixel(x0, y1), self.pixel(x1, y1), fx);
                out.set_pixel(x, y, mix(top, bottom, fy));
            }
        }
        out
    }

    /// This image with every pixel `times` as wide and as high.
    #[must_use]
    pub fn repeated(self, times: u32) -> Self {
        if times == 1 || self.width == 0 {
            return self;
        }
        let n = times as usize;
        let mut pixels = Vec::with_capacity(self.pixels.len() * n * n);
        for row in self.pixels.chunks(self.width as usize) {
            for _ in 0..n {
                pixels.extend(row.iter().flat_map(|&p| core::iter::repeat_n(p, n)));
            }
        }
        Self {
            width: self.width * times,
            height: self.height * times,
            pixels,
        }
    }

    /// A copy of the `w` x `h` area at (`x`, `y`), clipped to the image;
    /// `None` if nothing of it is inside.
    #[must_use]
    pub fn region(&self, x: i32, y: i32, w: u32, h: u32) -> Option<Self> {
        let x0 = u32::try_from(x).ok().filter(|&x| x < self.width)?;
        let y0 = u32::try_from(y).ok().filter(|&y| y < self.height)?;
        let (w, h) = (w.min(self.width - x0), h.min(self.height - y0));
        if w == 0 || h == 0 {
            return None;
        }
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for row in y0..y0 + h {
            let start = (row * self.width + x0) as usize;
            pixels.extend_from_slice(&self.pixels[start..start + w as usize]);
        }
        Some(Self {
            width: w,
            height: h,
            pixels,
        })
    }

    /// The whole image as a rectangle.
    fn bounds(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: to_i32(self.width),
            h: to_i32(self.height),
        }
    }

    /// Draw `src` stretched to `w` x `h`; no copy when it already has that size
    /// (callers scale assets once per screen size, not every frame).
    pub fn draw_fit(&mut self, src: &Self, x: i32, y: i32, w: u32, h: u32) {
        let all = self.bounds();
        self.draw_fit_in(src, x, y, (w, h), all);
    }

    fn draw_fit_in(&mut self, src: &Self, x: i32, y: i32, (w, h): (u32, u32), clip: Rect) {
        if (src.width, src.height) == (w, h) {
            self.draw_in(src, x, y, clip);
        } else {
            self.draw_in(&src.scaled(w, h), x, y, clip);
        }
    }

    /// Draw `src` with its top-left corner at (`x`, `y`), blending by its alpha.
    pub fn draw(&mut self, src: &Self, x: i32, y: i32) {
        let all = self.bounds();
        self.draw_in(src, x, y, all);
    }

    /// Draw only the part of `src` (top-left at (`x`, `y`)) inside `clip`.
    fn draw_in(&mut self, src: &Self, x: i32, y: i32, clip: Rect) {
        let placed = Rect {
            x,
            y,
            w: to_i32(src.width),
            h: to_i32(src.height),
        };
        let Some(r) = placed
            .intersect(clip)
            .and_then(|r| r.intersect(self.bounds()))
        else {
            return;
        };
        for dy in r.y..r.y + r.h {
            let srow = (dy - y).unsigned_abs() * src.width;
            let drow = dy.unsigned_abs() * self.width;
            for dx in r.x..r.x + r.w {
                let s = src.pixels[(srow + (dx - x).unsigned_abs()) as usize];
                let d = &mut self.pixels[(drow + dx.unsigned_abs()) as usize];
                *d = over(s, *d);
            }
        }
    }

    /// Fill the part of `rect` inside the image with `rgba`.
    fn fill(&mut self, rect: Rect, rgba: [u8; 4]) {
        let Some(r) = rect.intersect(self.bounds()) else {
            return;
        };
        for y in r.y..r.y + r.h {
            let row = (y.unsigned_abs() * self.width) as usize;
            let (a, b) = (
                row + r.x.unsigned_abs() as usize,
                r.w.unsigned_abs() as usize,
            );
            self.pixels[a..a + b].fill(rgba);
        }
    }

    /// Blend one straight-alpha pixel over (`x`, `y`) if it is inside `clip`.
    fn blend_in(&mut self, x: i32, y: i32, s: [u8; 4], clip: Rect) {
        if clip.contains(x, y)
            && let (Ok(ux), Ok(uy)) = (u32::try_from(x), u32::try_from(y))
            && ux < self.width
            && uy < self.height
        {
            let d = &mut self.pixels[(uy * self.width + ux) as usize];
            *d = over(s, *d);
        }
    }
}

/// Straight-alpha `s` over opaque `d`.
fn over(s: [u8; 4], d: [u8; 4]) -> [u8; 4] {
    match s[3] {
        255 => [s[0], s[1], s[2], 255],
        0 => [d[0], d[1], d[2], 255],
        a => {
            let a = u32::from(a);
            core::array::from_fn(|c| {
                if c == 3 {
                    255
                } else {
                    let v = (u32::from(s[c]) * a + u32::from(d[c]) * (255 - a) + 127) / 255;
                    u8::try_from(v).unwrap_or(u8::MAX)
                }
            })
        }
    }
}

/// How the menu looks.
#[derive(Debug, Clone, Default)]
pub struct Theme {
    /// Background colour.
    pub screen_rgb: [u8; 3],
    /// Background image.
    pub banner: Option<Image>,
    /// Stretch the banner over the whole screen (`banner_scale fillscreen`).
    pub banner_fill: bool,
    /// Drawn behind the selected entry, stretched to its tile.
    pub selection_big: Option<Image>,
    /// Drawn behind the selected tool, stretched to its tile.
    pub selection_small: Option<Image>,
    /// Font strip: 96 equal cells for ASCII 32..=126 plus one for anything else.
    /// Only its alpha is used, as ink coverage.
    pub font: Option<Image>,
    /// How far each glyph of `font` advances, in pixels, for a proportional
    /// font (the built-in one, whose glyphs sit against the left edge of
    /// their cells); `None` for a rEFInd strip, whose glyphs each advance
    /// one cell.
    pub font_advances: Option<Vec<u32>>,
    /// Mouse pointer, drawn at pointer size with its top-left at the cursor.
    pub pointer: Option<Image>,
    /// A line above the entries that says what kind of menu this is, such
    /// as [`crate::recovery::SAFE_TITLE`].
    pub title: Option<&'static str>,
}

/// Cells in a font strip: ASCII 32..=126 plus one for anything else.
pub const FONT_CELLS: u32 = 96;

/// A font strip and its spacing: what text is drawn with.
#[derive(Clone, Copy)]
struct Text<'a> {
    strip: &'a Image,
    advances: Option<&'a [u32]>,
}

impl<'a> Text<'a> {
    fn of(theme: &'a Theme) -> Option<Self> {
        theme.font.as_ref().map(|strip| Self {
            strip,
            advances: theme.font_advances.as_deref(),
        })
    }

    fn cell(self) -> u32 {
        self.strip.width / FONT_CELLS
    }

    fn index(c: char) -> u32 {
        match u32::from(c) {
            n @ 32..=126 => n - 32,
            _ => FONT_CELLS - 1,
        }
    }

    fn advance(self, c: char) -> u32 {
        let i = usize::try_from(Self::index(c)).unwrap_or(0);
        self.advances
            .and_then(|a| a.get(i).copied())
            .unwrap_or_else(|| self.cell())
    }

    /// Width of `text` in pixels.
    fn width(self, text: &str) -> u32 {
        text.chars().map(|c| self.advance(c)).sum()
    }

    /// A smaller copy of this font (strip and advances) when `about`'s
    /// text would not fit a `screen` with a 5% margin on each side, under
    /// an emblem `emblem` pixels high; `None` when it fits as it is.
    fn fitted(
        self,
        about: &About,
        screen: (u32, u32),
        emblem: i32,
    ) -> Option<(Image, Option<Vec<u32>>)> {
        const ONE: u64 = 1024;
        let widest = about
            .lines
            .iter()
            .chain(core::iter::once(&about.hint))
            .map(|t| u64::from(self.width(t)))
            .max()
            .unwrap_or(0);
        let room_w = u64::from(screen.0) * 9 / 10;
        // Emblem, the lines with a gap above them, and the hint's two lines.
        let rows = u64::try_from(about.lines.len()).unwrap_or(0) + 3;
        let need_h = rows * u64::try_from(line_height(self.strip)).unwrap_or(0);
        let room_h =
            (u64::from(screen.1) * 9 / 10).saturating_sub(u64::try_from(emblem).unwrap_or(0));
        let by_w = if widest > room_w {
            room_w * ONE / widest
        } else {
            ONE
        };
        let by_h = if need_h > room_h {
            room_h * ONE / need_h.max(1)
        } else {
            ONE
        };
        let k = by_w.min(by_h);
        if k >= ONE {
            return None;
        }
        let scale = |n: u32| {
            u32::try_from((u64::from(n) * k).div_ceil(ONE))
                .unwrap_or(n)
                .max(1)
        };
        let strip = self
            .strip
            .scaled(scale(self.cell()) * FONT_CELLS, scale(self.strip.height));
        let advances = self.advances.map(|a| {
            a.iter()
                .map(|&n| u32::try_from(u64::from(n) * k / ONE).unwrap_or(n))
                .collect()
        });
        Some((strip, advances))
    }

    /// Width of `text` in whole cells, for layouts that count characters.
    fn cells(self, text: &str) -> usize {
        usize::try_from(self.width(text).div_ceil(self.cell().max(1))).unwrap_or(0)
    }
}

/// Draw `text` with `font`, centred on `centre_x`, top at `y`, in `ink`,
/// only inside `clip`.
fn draw_text(
    fb: &mut Image,
    font: Text,
    text: &str,
    (centre_x, y): (i32, i32),
    ink: [u8; 3],
    clip: Rect,
) {
    let cell = font.cell();
    let strip = font.strip;
    let mut x = centre_x - to_i32(font.width(text)) / 2;
    for c in text.chars() {
        let index = Text::index(c);
        for gy in 0..strip.height {
            for gx in 0..cell {
                let a = strip.pixel(index * cell + gx, gy)[3];
                if a > 0 {
                    fb.blend_in(
                        x + to_i32(gx),
                        y + to_i32(gy),
                        [ink[0], ink[1], ink[2], a],
                        clip,
                    );
                }
            }
        }
        x += to_i32(font.advance(c));
    }
}

/// Light ink on a dark background, dark ink on a light one.
fn ink_for([r, g, b]: [u8; 3]) -> [u8; 3] {
    let luma = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
    if luma < 128 { [255; 3] } else { [0; 3] }
}

/// What the menu shows right now.
#[derive(Debug, Clone, Copy)]
pub struct Scene<'a> {
    pub titles: &'a [&'a str],
    /// Titles of the tools, in tool-row order.
    pub tool_titles: &'a [&'a str],
    pub icons: &'a [Option<Image>],
    pub tool_icons: &'a [Option<Image>],
    pub selected: Item,
    pub countdown: Option<u32>,
    /// What the countdown leads to: "Automatic Boot", or "Shutdown" with
    /// `shutdown_after_timeout` (RefindPlus `TimeoutText`).
    pub countdown_label: &'a str,
    /// Cursor position, when the mouse is in use.
    pub pointer: Option<(i32, i32)>,
    /// The selected item was chosen and is starting: show only its icon
    /// and "Starting <title>", no highlight, other tiles, countdown or
    /// pointer.
    pub starting: bool,
    /// A screenshot was just saved: show the camera icon in the corner.
    pub notice: bool,
    /// An open submenu, drawn instead of the menu's tiles and text.
    pub submenu: Option<Submenu<'a>>,
}

/// A submenu screen's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Submenu<'a> {
    /// "Boot Options for <entry>".
    pub title: &'a str,
    pub rows: &'a [&'a str],
    pub selected: usize,
    /// The entry's icon.
    pub icon: Option<&'a Image>,
    /// Show the key hints under the window (not with `hideui hints`).
    pub hints: bool,
}

/// RefindPlus `SUBSCREEN_HINT1` and `SUBSCREEN_HINT2_NO_EDITOR` (Chasm has
/// no options editor).
const SUB_HINTS: [&str; 2] = [
    "Use arrow keys to move selection and press 'Enter' to run selected item",
    "Press 'Esc' to return to the main screen",
];

/// Where `sub` goes on a screen of `size` with `theme`'s font, or `None`
/// without a font (nothing to draw rows with).
#[must_use]
pub fn submenu_layout(
    size: (u32, u32),
    layout: &Layout,
    theme: &Theme,
    sub: &Submenu,
) -> Option<crate::layout::SubLayout> {
    let font = Text::of(theme)?;
    let cell = (font.cell(), font.strip.height);
    let rows: Vec<usize> = sub.rows.iter().map(|r| font.cells(r)).collect();
    let icon = if sub.icon.is_some() {
        layout.big_icon
    } else {
        0
    };
    Some(crate::layout::submenu(
        (to_i32(size.0), to_i32(size.1)),
        cell,
        font.cells(sub.title),
        &rows,
        icon,
    ))
}

/// Draw the open submenu inside `clip`.
fn render_submenu(fb: &mut Image, layout: &Layout, theme: &Theme, sub: &Submenu, clip: Rect) {
    let Some(font) = Text::of(theme) else {
        return;
    };
    let Some(l) = submenu_layout((fb.width, fb.height), layout, theme, sub) else {
        return;
    };
    let [r, g, b] = theme.screen_rgb;
    if let Some(window) = l.window.intersect(clip) {
        fb.fill(window, [r, g, b, 255]);
    }
    let ink = ink_for(theme.screen_rgb);
    let cell = font.cell();
    let left = |x: i32, text: &str| x + to_i32(font.width(text)) / 2;
    draw_text(
        fb,
        font,
        sub.title,
        (left(l.title.0, sub.title), l.title.1),
        ink,
        clip,
    );
    if let Some(icon) = sub.icon {
        let wh = (l.icon.w.unsigned_abs(), l.icon.h.unsigned_abs());
        fb.draw_fit_in(icon, l.icon.x, l.icon.y, wh, clip);
    }
    for (i, (row, text)) in l.rows.iter().zip(sub.rows).enumerate() {
        let selected = i == sub.selected;
        if selected && let Some(bar) = row.intersect(clip) {
            fb.fill(bar, [255, 255, 255, 255]);
        }
        let ink = if selected { [0; 3] } else { ink };
        let x = left(row.x + to_i32(cell), text);
        draw_text(fb, font, text, (x, row.y + 2), ink, clip);
    }
    if sub.hints {
        let centre = to_i32(fb.width) / 2;
        for (i, hint) in SUB_HINTS.iter().enumerate() {
            let y = l.hints_y + line_height(font.strip) * i32::try_from(i).unwrap_or(0);
            draw_text(fb, font, hint, (centre, y), ink, clip);
        }
    }
}

/// The theme's background colour and banner, inside `clip`.
fn background(fb: &mut Image, theme: &Theme, clip: Rect) {
    let [r, g, b] = theme.screen_rgb;
    fb.fill(clip, [r, g, b, 255]);
    if let Some(banner) = &theme.banner {
        if theme.banner_fill {
            let size = (fb.width, fb.height);
            fb.draw_fit_in(banner, 0, 0, size, clip);
        } else {
            let x = (to_i32(fb.width) - to_i32(banner.width)) / 2;
            let y = (to_i32(fb.height) - to_i32(banner.height)) / 2;
            fb.draw_in(banner, x, y, clip);
        }
    }
}

/// The About screen's content.
#[derive(Debug, Clone, Copy)]
pub struct About<'a> {
    /// Chasm's emblem, drawn at its own size.
    pub emblem: Option<&'a Image>,
    /// Centred under the emblem, one per line; an empty one leaves a gap.
    pub lines: &'a [&'a str],
    /// Near the bottom: how to go back.
    pub hint: &'a str,
}

/// Paint the About screen into `fb`: the theme's background, the emblem,
/// `lines` under it and the hint near the bottom, the block centred.
pub fn render_about(fb: &mut Image, theme: &Theme, about: &About) {
    let clip = fb.bounds();
    background(fb, theme, clip);
    let size = about.emblem.map_or(0, |e| to_i32(e.height));
    let lines = i32::try_from(about.lines.len()).unwrap_or(0);
    let fitted = Text::of(theme).and_then(|f| f.fitted(about, (fb.width, fb.height), size));
    let font = match &fitted {
        Some((strip, advances)) => Some(Text {
            strip,
            advances: advances.as_deref(),
        }),
        None => Text::of(theme),
    };
    let line = font.map_or(0, |f| line_height(f.strip));
    let top = (to_i32(fb.height) - (size + line * (lines + 1))) / 2;
    let centre = to_i32(fb.width) / 2;
    if let Some(emblem) = about.emblem {
        fb.draw_in(emblem, centre - to_i32(emblem.width) / 2, top, clip);
    }
    let Some(font) = font else {
        return;
    };
    let ink = ink_for(theme.screen_rgb);
    let mut y = top + size + line;
    for text in about.lines {
        draw_text(fb, font, text, (centre, y), ink, clip);
        y += line;
    }
    let bottom = to_i32(fb.height) - line * 2;
    draw_text(fb, font, about.hint, (centre, bottom), ink, clip);
}

/// Paint the whole menu into `fb`.
pub fn render(fb: &mut Image, layout: &Layout, theme: &Theme, scene: &Scene) {
    let all = fb.bounds();
    render_area(fb, layout, theme, scene, all);
}

/// Paint only `area` of the menu into `fb`: exactly the pixels a full
/// [`render`] would put there, and nothing outside it.
pub fn render_area(fb: &mut Image, layout: &Layout, theme: &Theme, scene: &Scene, area: Rect) {
    let Some(clip) = area.intersect(fb.bounds()) else {
        return;
    };
    background(fb, theme, clip);
    if let (Some(font), Some(title)) = (Text::of(theme), theme.title) {
        // The built-in wordmark is centred above the entries: go halfway
        // between its middle and them.
        let row = layout.entries.first().or(layout.tools.first());
        let y = row.map_or(0, |r| r.y * 3 / 4) - line_height(font.strip) / 2;
        let at = (to_i32(fb.width) / 2, y.max(0));
        draw_text(fb, font, title, at, ink_for(theme.screen_rgb), clip);
    }
    if let Some(sub) = &scene.submenu {
        render_submenu(fb, layout, theme, sub, clip);
        if scene.notice {
            draw_camera(
                fb,
                notice_area(fb.width, layout),
                ink_for(theme.screen_rgb),
                clip,
            );
        }
        if let (Some(pointer), Some((x, y))) = (&theme.pointer, scene.pointer) {
            fb.draw_fit_in(pointer, x, y, (layout.pointer, layout.pointer), clip);
        }
        return;
    }
    let rows = [
        (
            &layout.entries,
            scene.icons,
            layout.big_icon,
            &theme.selection_big,
            true,
        ),
        (
            &layout.tools,
            scene.tool_icons,
            layout.small_icon,
            &theme.selection_small,
            false,
        ),
    ];
    for (tiles, icons, size, selection, entries) in rows {
        for (i, tile) in tiles.iter().enumerate() {
            let item = if entries {
                Item::Entry(i)
            } else {
                Item::Tool(i)
            };
            if scene.starting && item != scene.selected {
                continue;
            }
            // The start screen centres the chosen tile on its row.
            let tile = &if scene.starting {
                Rect {
                    x: (to_i32(fb.width) - tile.w) / 2,
                    ..*tile
                }
            } else {
                *tile
            };
            if tile.intersect(clip).is_none() {
                continue;
            }
            // The start screen shows the chosen icon alone, without the
            // highlight it had in the menu.
            if item == scene.selected
                && !scene.starting
                && let Some(sel) = selection
            {
                let wh = (tile.w.unsigned_abs(), tile.h.unsigned_abs());
                fb.draw_fit_in(sel, tile.x, tile.y, wh, clip);
            }
            if let Some(Some(icon)) = icons.get(i) {
                let inset = (tile.w - to_i32(size)) / 2;
                fb.draw_fit_in(icon, tile.x + inset, tile.y + inset, (size, size), clip);
            }
        }
    }
    let centre = to_i32(fb.width) / 2;
    let ink = ink_for(theme.screen_rgb);
    if let (Some(font), Some(title)) = (Text::of(theme), title(scene)) {
        if scene.starting {
            let text = alloc::format!("Starting {title}");
            draw_text(fb, font, &text, (centre, layout.text_y), ink, clip);
        } else {
            draw_text(fb, font, title, (centre, layout.text_y), ink, clip);
        }
    }
    if let (Some(font), Some(secs), false) = (Text::of(theme), scene.countdown, scene.starting) {
        let text = alloc::format!("{} in {secs} Seconds", scene.countdown_label);
        let y = layout.text_y + line_height(font.strip);
        draw_text(fb, font, &text, (centre, y), ink, clip);
    }
    if scene.notice {
        draw_camera(fb, notice_area(fb.width, layout), ink, clip);
    }
    if let (Some(pointer), Some((x, y)), false) = (&theme.pointer, scene.pointer, scene.starting) {
        fb.draw_fit_in(pointer, x, y, (layout.pointer, layout.pointer), clip);
    }
}

/// Where the screenshot notice goes on a screen `width` pixels wide: the
/// top-right corner, at tool icon size, a third of that in from the edges.
#[must_use]
pub fn notice_area(width: u32, layout: &Layout) -> Rect {
    let size = to_i32(layout.small_icon);
    let margin = size / 3;
    Rect {
        x: to_i32(width) - margin - size,
        y: margin,
        w: size,
        h: size,
    }
}

/// A camera pictogram filling `area`, in `ink`: body, viewfinder bump and
/// a lens hole showing what is behind.
fn draw_camera(fb: &mut Image, area: Rect, ink: [u8; 3], clip: Rect) {
    let s = area.w;
    let inside = |x: i32, y: i32| {
        let body = y >= s * 5 / 16 && y < s * 7 / 8;
        let bump = (s * 5 / 16..s * 11 / 16).contains(&x) && (s * 3 / 16..s * 5 / 16).contains(&y);
        let (lx, ly, r) = (x - s / 2, y - s * 19 / 32, s / 5);
        let lens = lx * lx + ly * ly < r * r;
        (body || bump) && !lens
    };
    for y in 0..area.h {
        for x in 0..s {
            if inside(x, y) {
                fb.blend_in(area.x + x, area.y + y, [ink[0], ink[1], ink[2], 255], clip);
            }
        }
    }
}

/// The selected item's title, shown on the text line.
fn title<'a>(scene: &Scene<'a>) -> Option<&'a str> {
    match scene.selected {
        Item::Entry(i) => scene.titles.get(i).copied(),
        Item::Tool(i) => scene.tool_titles.get(i).copied(),
        Item::Sub(..) => None,
    }
}

/// RefindPlus: a text line is the font height plus a 2 px margin each side.
fn line_height(font: &Image) -> i32 {
    to_i32(font.height) + 4
}

/// The areas that differ between `before` and `after` on a screen of
/// `(width, height)`: the tiles whose selection changed, the text lines if
/// the title or countdown changed, and the pointer squares if it moved; the
/// whole screen when switching to or from the start screen.
/// Repainting them with [`render_area`] equals a full redraw of `after`.
#[must_use]
pub fn changed_areas(
    (width, height): (u32, u32),
    layout: &Layout,
    theme: &Theme,
    before: &Scene,
    after: &Scene,
) -> Vec<Rect> {
    let full = || {
        alloc::vec![Rect {
            x: 0,
            y: 0,
            w: to_i32(width),
            h: to_i32(height),
        }]
    };
    match (&before.submenu, &after.submenu) {
        (None, None) => {}
        (Some(a), Some(b)) if a.title == b.title && a.rows == b.rows => {
            let mut areas = Vec::new();
            if a.selected != b.selected
                && let Some(l) = submenu_layout((width, height), layout, theme, b)
            {
                areas.extend(l.rows.get(a.selected).copied());
                areas.extend(l.rows.get(b.selected).copied());
            }
            if before.notice != after.notice {
                areas.push(notice_area(width, layout));
            }
            areas.extend(pointer_areas(layout, before, after));
            return areas;
        }
        _ => return full(),
    }
    if before.starting != after.starting {
        return alloc::vec![Rect {
            x: 0,
            y: 0,
            w: to_i32(width),
            h: to_i32(height),
        }];
    }
    let tile = |item: Item| match item {
        Item::Entry(i) => layout.entries.get(i).copied(),
        Item::Tool(i) => layout.tools.get(i).copied(),
        Item::Sub(..) => None,
    };
    let mut areas = Vec::new();
    if before.selected != after.selected {
        areas.extend(tile(before.selected));
        areas.extend(tile(after.selected));
    }
    if let Some(font) = &theme.font
        && (title(before) != title(after) || before.countdown != after.countdown)
    {
        // Title line and countdown line.
        areas.push(Rect {
            x: 0,
            y: layout.text_y,
            w: to_i32(width),
            h: line_height(font) + to_i32(font.height),
        });
    }
    if before.notice != after.notice {
        areas.push(notice_area(width, layout));
    }
    areas.extend(pointer_areas(layout, before, after));
    areas
}

/// The pointer's old and new squares, if it moved.
fn pointer_areas(layout: &Layout, before: &Scene, after: &Scene) -> Vec<Rect> {
    if before.pointer == after.pointer {
        return Vec::new();
    }
    let size = to_i32(layout.pointer);
    let square = |(x, y)| Rect {
        x,
        y,
        w: size,
        h: size,
    };
    before
        .pointer
        .map(square)
        .into_iter()
        .chain(after.pointer.map(square))
        .collect()
}

/// The `area` of `frame` (rendered without the pointer) with the pointer
/// (image, position, size) drawn over it where they overlap: what to show
/// there. Returns the area's top-left corner and pixels, clipped to the
/// frame; `None` if none of it is on screen.
#[must_use]
pub fn compose(
    frame: &Image,
    area: Rect,
    pointer: Option<(&Image, (i32, i32), u32)>,
) -> Option<(i32, i32, Image)> {
    let area = area.intersect(frame.bounds())?;
    let mut shown = frame.region(area.x, area.y, area.w.unsigned_abs(), area.h.unsigned_abs())?;
    if let Some((image, (x, y), size)) = pointer {
        let all = shown.bounds();
        shown.draw_fit_in(image, x - area.x, y - area.y, (size, size), all);
    }
    Some((area.x, area.y, shown))
}

fn to_i32(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// The screen area under the pointer at `at`, as `base` (a frame rendered
/// without the pointer) plus the pointer drawn `size` square: what a full
/// redraw would show there. Returns its top-left corner and pixels; `None`
/// when the pointer is off-screen.
#[must_use]
pub fn pointer_patch(
    base: &Image,
    pointer: &Image,
    at: (i32, i32),
    size: u32,
) -> Option<(i32, i32, Image)> {
    let square = to_i32(size);
    let area = Rect {
        x: at.0,
        y: at.1,
        w: square,
        h: square,
    };
    compose(base, area, Some((pointer, at, size)))
}
