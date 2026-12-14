//! Choosing the screen (GOP) mode.

use crate::config::Resolution;

/// The mode number to use. `modes[n]` is mode `n`'s width and height, or
/// `None` if querying it failed. Like RefindPlus: the largest width + height
/// (earliest on a tie) unless `want` names a size or mode that exists.
#[must_use]
pub fn pick_mode(modes: &[Option<(u32, u32)>], want: Option<Resolution>) -> Option<usize> {
    let largest = modes
        .iter()
        .enumerate()
        .filter_map(|(i, m)| m.map(|(w, h)| (i, u64::from(w) + u64::from(h))))
        .fold(None, |best: Option<(usize, u64)>, (i, sum)| match best {
            Some((_, b)) if b >= sum => best,
            _ => Some((i, sum)),
        })
        .map(|(i, _)| i);
    let chosen = match want {
        Some(Resolution::Size(w, h)) => modes.iter().position(|&m| m == Some((w, h))),
        Some(Resolution::Mode(n)) => usize::try_from(n)
            .ok()
            .filter(|&n| modes.get(n).is_some_and(Option::is_some)),
        Some(Resolution::Max) | None => None,
    };
    chosen.or(largest)
}
