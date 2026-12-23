//! FAT12/16 filesystem with VFAT Long File Name (LFN) support.
//!
//! Allocation-free parser that works directly on block device sectors
//! (slice-on-demand, does not load the whole volume into memory).
//!
//! This milestone covers: root directory read, subdirectory traversal, file
//! read, file create (new cluster chain + directory entry), and file size
//! update on close. Delete/rename/multi-level subdirectories are deferred to
//! TASK-28.

pub mod bpb;
pub mod dir;
pub mod file;
pub mod lfn;
pub mod table;

pub use bpb::{cluster_to_sector, FatGeometry, parse_bpb, FAT_EOC};
pub use dir::{DirEntry, DirEntryLocation, find_dir_slot, find_entry_location, read_directory};
pub use file::read_file;
pub use lfn::{lfn_checksum, needs_lfn, to_83, write_dir_entry_83, write_lfn_entry};
#[allow(unused_imports)]
pub use table::{find_free_cluster, read_fat_entry, write_fat_entry};
