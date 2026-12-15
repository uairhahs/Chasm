//! chasm boot manager logic, independent of UEFI so it can be tested on the host.
#![no_std]

extern crate alloc;

pub mod config;
pub mod layout;
pub mod menu;
pub mod render;
pub mod screen;
pub mod screenshot;
pub mod tools;
pub mod volumes;
