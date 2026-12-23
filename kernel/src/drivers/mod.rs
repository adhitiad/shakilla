//! Device drivers: VGA, storage, network, and other hardware drivers.
//!
//! Each driver is responsible for one class of hardware device and follows
//! the kernel's no_std, allocation-free guidelines.

#![allow(unused)] // Imports and static mut refs for future drivers
#![allow(static_mut_refs)] // Rust warns for static mut, needed for kernel globals like VGA_BUFFER

pub mod vga;
pub mod block;
