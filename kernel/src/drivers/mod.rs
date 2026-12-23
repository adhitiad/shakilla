//! Device drivers: VGA, storage, network, and other hardware drivers.
//!
//! Each driver is responsible for one class of hardware device and follows
//! the kernel's no_std, allocation-free guidelines.

pub mod vga;
pub mod block;
pub mod framework;
pub mod virtio;
pub mod ahci;
pub mod nvme;
pub mod display;
pub mod audio;
pub mod edu;
