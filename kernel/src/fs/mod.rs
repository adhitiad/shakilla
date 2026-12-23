//! Filesystem layer. Milestone 0 provides the embedded initramfs only.
//! Milestone 1 adds a writable in-memory filesystem layer.
//! Milestone 2 (TASK-07) adds a persistent block-backed volume (FAT12/16 + LFN).

#![allow(unused_imports)] // Imports for future TASK milestones

pub mod initramfs;
pub mod writable;
pub mod fat;
pub mod volume;

pub use initramfs::Initramfs;
pub use writable::WritableFs;
pub use volume::Volume;
