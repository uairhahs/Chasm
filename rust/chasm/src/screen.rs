//! The firmware's graphics output: one framebuffer, blitted whole.

use alloc::vec::Vec;

use chasm_core::config::Resolution;
use chasm_core::render::Image;
use chasm_core::screen::pick_mode;
use uefi::boot::{self, ScopedProtocol};
use uefi::proto::console::gop::{BltOp, BltPixel, BltRegion, GraphicsOutput};

pub struct Screen {
    gop: ScopedProtocol<GraphicsOutput>,
    /// Reused for every blit so a redraw does not allocate.
    pixels: Vec<BltPixel>,
}

impl Screen {
    /// The first graphics output, opened exclusively (this detaches the
    /// firmware's text console from it; serial output is unaffected).
    pub fn open(resolution: Option<Resolution>) -> Option<Self> {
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
        if let Some(mode) = pick_mode(&sizes, resolution).map(|i| &modes[i])
            && mode.info().resolution() != gop.current_mode_info().resolution()
        {
            let _ = gop.set_mode(mode);
        }
        Some(Self {
            gop,
            pixels: Vec::new(),
        })
    }

    /// (width, height) in pixels.
    pub fn size(&self) -> (u32, u32) {
        let (w, h) = self.gop.current_mode_info().resolution();
        (u32::try_from(w).unwrap_or(0), u32::try_from(h).unwrap_or(0))
    }

    /// Copy `frame` (which must be the screen's size) to the display.
    pub fn show(&mut self, frame: &Image) {
        self.show_at(frame, 0, 0);
    }

    /// Copy `image` to the display with its top-left corner at (`x`, `y`).
    pub fn show_at(&mut self, image: &Image, x: i32, y: i32) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        let frame = image;
        self.pixels.clear();
        self.pixels.extend(
            frame
                .pixels()
                .iter()
                .map(|&[r, g, b, _]| BltPixel::new(r, g, b)),
        );
        let dims = (frame.width() as usize, frame.height() as usize);
        let _ = self.gop.blt(BltOp::BufferToVideo {
            buffer: &self.pixels,
            src: BltRegion::Full,
            dest: (x, y),
            dims,
        });
    }
}
