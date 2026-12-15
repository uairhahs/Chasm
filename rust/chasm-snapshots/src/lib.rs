//! Keeps the ESP in step with snapper so Chasm can boot btrfs snapshots
//! (`rust/SNAPSHOTS.md`). `plan` decides, `apply` does it.

pub mod generator;
pub mod info;
pub mod pe;
pub mod plan;
pub mod sync;
