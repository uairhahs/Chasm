//! The firmware's graphics output: images blitted to screen positions.

use alloc::vec::Vec;

use chasm_core::config::Resolution;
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
    /// Show all of `frame`, as big as fits, in the middle.
    fn show(&mut self, frame: &Image) -> uefi::Result {
        let (w, h) = self.gop.current_mode_info().resolution();
        let (fw, fh) = (frame.width() as usize, frame.height() as usize);
        if w == 0 || h == 0 || fw == 0 || fh == 0 {
            return Err(uefi::Status::UNSUPPORTED.into());
        }
        let (dw, dh) = if w * fh <= h * fw {
            (w, (w * fh / fw).max(1))
        } else {
            ((h * fw / fh).max(1), h)
        };
        if !self.cleared {
            self.gop.blt(BltOp::VideoFill {
                color: BltPixel::new(0, 0, 0),
                dest: (0, 0),
                dims: (w, h),
            })?;
            self.cleared = true;
        }
        let size = |n: usize| u32::try_from(n).unwrap_or(1);
        let pixels: Vec<BltPixel> = frame
            .scaled(size(dw), size(dh))
            .pixels()
            .iter()
            .map(|&[r, g, b, _]| BltPixel::new(r, g, b))
            .collect();
        self.gop.blt(BltOp::BufferToVideo {
            buffer: &pixels,
            src: BltRegion::Full,
            dest: ((w - dw) / 2, (h - dh) / 2),
            dims: (dw, dh),
        })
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
    pub fn open(resolution: Option<Resolution>) -> Option<Self> {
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
        if let Some(mode) = pick_mode(&sizes, resolution).map(|i| &modes[i])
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
            blits: 0,
            failed: 0,
            last_error: None,
            pixels: Vec::new(),
        })
    }

    /// Copy the whole `frame` to the other screens; one that fails is left
    /// alone from then on.
    pub fn mirror(&mut self, frame: &Image) {
        self.mirrors.retain_mut(|m| m.show(frame).is_ok());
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
        let sent = self.gop.blt(BltOp::BufferToVideo {
            buffer: &self.pixels,
            src: BltRegion::Full,
            dest: (x, y),
            dims,
        });
        self.blits += 1;
        if let Err(e) = sent {
            self.failed += 1;
            self.last_error = Some(e.status());
        }
    }
}
