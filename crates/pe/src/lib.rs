//! Bounds-checked PE32/PE32+ parser for `no_std` environments.
//!
//! The crate never allocates: section headers are read on demand from the
//! original byte slice. Enable the `alloc` or `std` feature only when the
//! caller needs the optional helpers; the parser itself has no mandatory
//! dependency on `std`.

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "alloc")]
extern crate alloc;

pub mod error;
pub mod headers;
pub mod loader;

pub use error::PeError;
pub use loader::PeImage;
