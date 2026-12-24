//! The firmware's graphics output: images blitted to screen positions.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use chasm_core::config::Resolution;
use chasm_core::menu::Rect;
use chasm_core::mirror::Fit;
use chasm_core::render::Image;
use chasm_core::screen::pick_mode;
use uefi::Handle;
use uefi::boot::{self, ScopedProtocol};
use uefi::proto::console::gop::{BltOp, BltPixel, BltRegion, GraphicsOutput};

/// Another graphics output, in the mode the firmware left it.
struct Mirror {
    gop: ScopedProtocol<GraphicsOutput>,
    cleared: bool,
}

impl Mirror {
    /// Show `areas` of `frame`, at its own size or as big as fits, in the
    /// middle.
    fn show(&mut self, frame: &Image, areas: &[Rect]) -> uefi::Result {
        let (w, h) = self.gop.current_mode_info().resolution();
        let size = |n: usize| u32::try_from(n).unwrap_or(0);
        let fit = Fit::new((frame.width(), frame.height()), (size(w), size(h)))
            .ok_or(uefi::Status::UNSUPPORTED)?;
        if !self.cleared {
            self.blank()?;
        }
        for area in areas.iter().copied().flat_map(strips) {
            let Some((x, y, part)) = fit.part(frame, area) else {
                continue;
            };
            let pixels: Vec<BltPixel> = part
                .pixels()
                .iter()
                .map(|&[r, g, b, _]| BltPixel::new(r, g, b))
                .collect();
            self.gop.blt(BltOp::BufferToVideo {
                buffer: &pixels,
                src: BltRegion::Full,
                dest: (x as usize, y as usize),
                dims: (part.width() as usize, part.height() as usize),
            })?;
        }
        Ok(())
    }

    fn blank(&mut self) -> uefi::Result {
        let dims = self.gop.current_mode_info().resolution();
        self.gop.blt(BltOp::VideoFill {
            color: BltPixel::new(0, 0, 0),
            dest: (0, 0),
            dims,
        })?;
        self.cleared = true;
        Ok(())
    }
}

/// The outputs besides `main` that are screens of their own. The console's
/// output already copies to every screen: it is none, and needs none.
fn mirrors(main: Handle) -> Vec<Mirror> {
    let screens = crate::real_devices::<GraphicsOutput>();
    if !screens.contains(&main) {
        return Vec::new();
    }
    screens
        .into_iter()
        .filter(|&handle| handle != main)
        .filter_map(|handle| boot::open_protocol_exclusive::<GraphicsOutput>(handle).ok())
        .map(|gop| Mirror {
            gop,
            cleared: false,
        })
        .collect()
}

pub struct Screen {
    handle: Handle,
    gop: ScopedProtocol<GraphicsOutput>,
    /// The other screens, which show a copy.
    mirrors: Vec<Mirror>,
    /// Graphics outputs the firmware has (chasm draws on the first).
    pub outputs: usize,
    /// Modes the one used offers.
    pub modes: usize,
    /// Their sizes, for the log.
    pub sizes: String,
    /// Blits sent, and how many the firmware refused.
    pub blits: u64,
    pub failed: u64,
    pub last_error: Option<uefi::Status>,
    /// Reused for every blit so a redraw does not allocate.
    pixels: Vec<BltPixel>,
}

impl Screen {
    /// The first graphics output, opened exclusively (this detaches the
    /// firmware's text console from it; serial output is unaffected).
    /// The mode stays as it is without `set_mode`.
    pub fn open(resolution: Option<Resolution>, set_mode: bool) -> Option<Self> {
        let outputs = boot::locate_handle_buffer(boot::SearchType::ByProtocol(
            &<GraphicsOutput as uefi::Identify>::GUID,
        ))
        .map_or(0, |handles| handles.len());
        let handle = boot::get_handle_for_protocol::<GraphicsOutput>().ok()?;
        let mut gop = boot::open_protocol_exclusive::<GraphicsOutput>(handle).ok()?;
        // The crate's mode list skips modes whose query fails, so a mode
        // number in `resolution` counts working modes only.
        let modes: Vec<_> = gop.modes().collect();
        let sizes: Vec<Option<(u32, u32)>> = modes
            .iter()
            .map(|m| {
                let (w, h) = m.info().resolution();
                Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?))
            })
            .collect();
        if set_mode
            && let Some(mode) = pick_mode(&sizes, resolution).map(|i| &modes[i])
            && mode.info().resolution() != gop.current_mode_info().resolution()
        {
            let _ = gop.set_mode(mode);
        }
        Some(Self {
            handle,
            gop,
            mirrors: mirrors(handle),
            outputs,
            modes: modes.len(),
            sizes: sizes
                .iter()
                .flatten()
                .map(|(w, h)| format!("{w}x{h}"))
                .collect::<Vec<_>>()
                .join(" "),
            blits: 0,
            failed: 0,
            last_error: None,
            pixels: Vec::new(),
        })
    }

    /// Copy `areas` of `frame`, those that changed, to the other screens;
    /// one that fails is left alone from then on.
    pub fn mirror(&mut self, frame: &Image, areas: &[Rect]) {
        self.mirrors.retain_mut(|m| m.show(frame, areas).is_ok());
    }

    /// Make the other screens black.
    pub fn blank_mirrors(&mut self) {
        self.mirrors.retain_mut(|m| m.blank().is_ok());
    }

    /// How many other screens show a copy.
    pub fn mirrored(&self) -> usize {
        self.mirrors.len()
    }

    /// Whether nothing Chasm drew got to the screen.
    pub fn rejects_everything(&self) -> bool {
        self.blits > 0 && self.failed == self.blits
    }

    /// Give the screen back to the firmware's text console.
    pub fn release(self) {
        let handle = self.handle;
        drop(self);
        let _ = boot::connect_controller(handle, &[], None, true);
    }

    /// (width, height) in pixels.
    pub fn size(&self) -> (u32, u32) {
        let (w, h) = self.gop.current_mode_info().resolution();
        (u32::try_from(w).unwrap_or(0), u32::try_from(h).unwrap_or(0))
    }

    /// What is on screen now, read back from the firmware.
    pub fn capture(&mut self) -> Option<Image> {
        let (w, h) = self.gop.current_mode_info().resolution();
        let mut buffer = alloc::vec![BltPixel::new(0, 0, 0); w * h];
        self.gop
            .blt(BltOp::VideoToBltBuffer {
                buffer: &mut buffer,
                src: (0, 0),
                dest: BltRegion::Full,
                dims: (w, h),
            })
            .ok()?;
        let pixels = buffer
            .iter()
            .map(|p| [p.red, p.green, p.blue, 255])
            .collect();
        Image::from_rgba(u32::try_from(w).ok()?, u32::try_from(h).ok()?, pixels)
    }

    /// Copy `image` to the display with its top-left corner at (`x`, `y`).
    pub fn show_at(&mut self, image: &Image, x: i32, y: i32) {
        self.show_faded(image, x, y, 256);
    }

    /// [`Self::show_at`] with every colour scaled by `level`/256. It goes in
    /// strips: a copy of a whole 4K frame takes 35 MB, which a machine with
    /// little memory may not have.
    pub fn show_faded(&mut self, image: &Image, x: i32, y: i32, level: u32) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        let width = image.width() as usize;
        if width == 0 {
            return;
        }
        let level = level.min(256);
        let fade = |c: u8| u8::try_from(u32::from(c) * level / 256).unwrap_or(u8::MAX);
        let rows = strip_rows(width);
        for (i, strip) in image.pixels().chunks(width * rows).enumerate() {
            self.pixels.clear();
            self.pixels.extend(
                strip
                    .iter()
                    .map(|&[r, g, b, _]| BltPixel::new(fade(r), fade(g), fade(b))),
            );
            let sent = self.gop.blt(BltOp::BufferToVideo {
                buffer: &self.pixels,
                src: BltRegion::Full,
                dest: (x, y + i * rows),
                dims: (width, strip.len() / width),
            });
            self.blits += 1;
            if let Err(e) = sent {
                self.failed += 1;
                self.last_error = Some(e.status());
            }
        }
    }
}

/// Rows of `width` pixels to handle at a time: about 1 MiB of them.
fn strip_rows(width: usize) -> usize {
    ((1 << 18) / width.max(1)).max(1)
}

/// `area` cut into strips small enough to copy one at a time.
pub fn strips(area: Rect) -> impl Iterator<Item = Rect> {
    let rows = i32::try_from(strip_rows(usize::try_from(area.w).unwrap_or(0))).unwrap_or(i32::MAX);
    let mut done = 0;
    core::iter::from_fn(move || {
        let h = (area.h - done).min(rows);
        let strip = Rect {
            y: area.y + done,
            h,
            ..area
        };
        done += h;
        (h > 0).then_some(strip)
    })
}
