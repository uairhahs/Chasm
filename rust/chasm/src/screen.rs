//! The firmware's graphics output: one framebuffer, blitted whole.

use alloc::vec::Vec;

use chasm_core::render::Image;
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
    pub fn open() -> Option<Self> {
        let handle = boot::get_handle_for_protocol::<GraphicsOutput>().ok()?;
        let gop = boot::open_protocol_exclusive::<GraphicsOutput>(handle).ok()?;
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
            dest: (0, 0),
            dims,
        });
    }
}
