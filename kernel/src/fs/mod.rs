//! Filesystem layer. Milestone 0 provides the embedded initramfs only.
//! Milestone 1 adds a writable in-memory filesystem layer.

pub mod initramfs;
pub mod writable;

pub use initramfs::Initramfs;
pub use writable::WritableFs;
