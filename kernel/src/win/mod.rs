//! Windows ABI structures and conventions implemented by the kernel.
//!
//! These modules mirror the layout of Windows x64 user-mode structures (TEB,
//! PEB, RTL_USER_PROCESS_PARAMETERS) so real Windows DLLs and executables find
//! data where they expect it.

pub mod environment;
pub mod handles;
