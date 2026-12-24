//! chasm boot manager logic, independent of UEFI so it can be tested on the host.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod bli;
pub mod bls;
pub mod bootnext;
pub mod builtin;
pub mod config;
pub mod layout;
pub mod linux;
pub mod menu;
pub mod mirror;
pub mod recovery;
pub mod render;
pub mod scan;
pub mod screen;
pub mod screenshot;
pub mod smbios;
pub mod textmenu;
pub mod tools;
pub mod volumes;
