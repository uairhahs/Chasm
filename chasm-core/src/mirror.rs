//! A copy of the menu on another screen, whose size may differ: where each
//! part of a frame goes and what it looks like there, so that a change to
//! one tile needs only that tile drawn again.

use crate::menu::Rect;
use crate::render::Image;

/// How a frame fits on a screen: in the middle, at its own size or a whole
/// multiple of it, which costs nothing to compute and stays sharp, or
/// shrunk when it is too big.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    frame: (u32, u32),
    /// The size of the copy, and its top-left corner.
    copy: (u32, u32),
    at: (u32, u32),
    /// How many times as big the copy is; `None` when it is shrunk.
    times: Option<u32>,
}

impl Fit {
    /// `None` when either has no pixels.
    #[must_use]
    pub fn new(frame: (u32, u32), screen: (u32, u32)) -> Option<Self> {
        if frame.0 == 0 || frame.1 == 0 || screen.0 == 0 || screen.1 == 0 {
            return None;
        }
        let times = (screen.0 / frame.0).min(screen.1 / frame.1);
        let copy = if times > 0 {
            (frame.0 * times, frame.1 * times)
        } else {
            let share = |a: u32, b: u32, c: u32| {
                let n = u64::from(a) * u64::from(b) / u64::from(c);
                u32::try_from(n).unwrap_or(u32::MAX).max(1)
            };
            let height = share(frame.1, screen.0, frame.0);
            if height <= screen.1 {
                (screen.0, height)
            } else {
                (share(frame.0, screen.1, frame.1), screen.1)
            }
        };
        Some(Self {
            frame,
            copy,
            at: ((screen.0 - copy.0) / 2, (screen.1 - copy.1) / 2),
            times: (times > 0).then_some(times),
        })
    }

    /// What to draw, and where, once `area` of `frame` has changed. `None`
    /// when none of it is in the frame.
    #[must_use]
    pub fn part(&self, frame: &Image, area: Rect) -> Option<(u32, u32, Image)> {
        let clip = |from: i32, len: i32, size: u32| {
            let end = u32::try_from(from.saturating_add(len)).ok()?.min(size);
            let start = u32::try_from(from.max(0)).ok()?;
            (start < end).then_some((start, end))
        };
        if (frame.width(), frame.height()) != self.frame {
            return None;
        }
        let (x0, x1) = clip(area.x, area.w, self.frame.0)?;
        let (y0, y1) = clip(area.y, area.h, self.frame.1)?;
        let (x, y, image) = if let Some(times) = self.times {
            let part = frame.region(area.x.max(0), area.y.max(0), x1 - x0, y1 - y0)?;
            (x0 * times, y0 * times, part.repeated(times))
        } else {
            let (x, w) = affected((x0, x1), self.frame.0, self.copy.0);
            let (y, h) = affected((y0, y1), self.frame.1, self.copy.1);
            (x, y, frame.scaled_part(self.copy, (x, y), (w, h)))
        };
        Some((self.at.0 + x, self.at.1 + y, image))
    }
}

/// Where the pixels `from..to` of `size` can show once shrunk to `copy`:
/// the first and how many. Each pixel there mixes two neighbours, so this
/// reaches a little further than the pixels themselves.
fn affected((from, to): (u32, u32), size: u32, copy: u32) -> (u32, u32) {
    let place = |at: u32| {
        u32::try_from(u64::from(at) * u64::from(copy) / u64::from(size)).unwrap_or(u32::MAX)
    };
    let start = place(from.saturating_sub(1)).saturating_sub(1);
    let end = (place(to + 1) + 2).min(copy);
    (start, end - start)
}
