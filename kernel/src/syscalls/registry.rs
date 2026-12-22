//! Simple in-memory registry: NtCreateKey, NtSetValueKey, NtQueryValueKey.
//!
//! Keys are stored as a flat map from path -> value (both UTF-16 strings).

use super::{handles as ht, user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use shakilla_abi::*;
use alloc::vec::Vec;

/// Maximum number of registry keys.
const MAX_KEYS: usize = 1024;
/// Maximum key/value path length in UTF-16 units.
const MAX_KEY_LEN: usize = 256;

/// One registry key-value pair.
#[derive(Debug, Clone, Default)]
pub struct RegKey {
    pub path: Vec<u16>,
    pub value: Vec<u16>,
}

/// In-memory registry.
#[derive(Debug, Default)]
pub struct Registry {
    keys: Vec<RegKey>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    fn normalize(path: &[u16]) -> Vec<u16> {
        path.iter()
            .map(|&c| {
                if c == '\\' as u16 {
                    '/' as u16
                } else if c >= 'a' as u16 && c <= 'z' as u16 {
                    c - ('a' as u16) + ('A' as u16)
                } else {
                    c
                }
            })
            .collect()
    }

    fn find_index(&self, path: &[u16]) -> Option<usize> {
        let key = Self::normalize(path);
        self.keys.iter().position(|k| k.path == key)
    }

    pub fn create_or_set(
        &mut self,
        path: &[u16],
        value: &[u16],
    ) -> Result<usize, i32> {
        if path.len() > MAX_KEY_LEN || value.len() > MAX_KEY_LEN {
            return Err(STATUS_INVALID_PARAMETER);
        }
        let key = Self::normalize(path);
        match self.find_index(&key) {
            Some(index) => {
                self.keys[index].value = value.to_vec();
                Ok(index)
            }
            None => {
                if self.keys.len() >= MAX_KEYS {
                    return Err(STATUS_NO_MEMORY);
                }
                self.keys.push(RegKey {
                    path: key,
                    value: value.to_vec(),
                });
                Ok(self.keys.len() - 1)
            }
        }
    }

    pub fn query(&self, path: &[u16]) -> Option<&Vec<u16>> {
        let key = Self::normalize(path);
        self.keys.iter().find(|k| k.path == key).map(|k| &k.value)
    }
}

/// `NtCreateKey(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, ULONG, PULONG)`
///
/// MVP: creates or opens a registry key in the per-process in-memory store
/// and returns a handle to it. The contract has no IOSB parameter; the only
/// output is the handle written through `PHANDLE`.
pub fn create_key(
    state: &mut ProcessState,
    frame: &SyscallFrame,
) -> Outcome {
    let handle_ptr = frame.r10;
    let _desired_access = frame.rdx as u32;
    let object_attributes = frame.r8;
    let _title_index = frame.r9 as u32;

    if let Err(status) = user::check_range(&state.space, handle_ptr, 8, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, object_attributes, 0x30, false) {
        return Outcome::Status(status);
    }
    let name_va = match state.space.read_u64(object_attributes + 0x10) {
        Ok(value) => value,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    if name_va == 0 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, name_va, 0x10, false) {
        return Outcome::Status(status);
    }
    let name_length = match state.space.read_u16(name_va) {
        Ok(value) => value as usize,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    let name_buffer = match state.space.read_u64(name_va + 8) {
        Ok(value) => value,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    if name_length == 0 || name_length > MAX_KEY_LEN * 2 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    // The UNICODE_STRING buffer is user memory: validate the whole range
    // before reading. Raw `space.read_u16` would only enforce page-table
    // presence and would also resolve supervisor mappings (TASK-05).
    let name = match user::read_wstr(&state.space, name_buffer, name_length / 2) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    let index = match state.registry.create_or_set(&name, &[]) {
        Ok(i) => i,
        Err(status) => return Outcome::Status(status),
    };

    let handle = match ht::allocate(&mut state.handles) {
        Some(handle) => handle,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    if !ht::set(&mut state.handles, handle, ht::Handle::Registry(index)) {
        return Outcome::Status(STATUS_NO_MEMORY);
    }
    if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
        // The caller never received the handle; release the table entry
        // (TASK-05 failure-path consistency). The registry entry stays: it
        // is bounded by MAX_KEYS.
        ht::remove(&mut state.handles, handle);
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtSetValueKey(HANDLE, PUNICODE_STRING, ULONG, ULONG, PVOID, ULONG)`
///
/// MVP: sets the value of a registry key (handle must be a registry handle).
/// The contract has no IOSB parameter; the only status is the NTSTATUS
/// return value.
pub fn set_value_key(
    state: &mut ProcessState,
    frame: &SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    let value_name_va = frame.rdx;
    let _title_index = frame.r8 as u32;
    let _type_ = frame.r9 as u32;
    let data_va = match user::stack_arg(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let data_length = match user::stack_arg_u32(&state.space, frame, 6) {
        Ok(value) => value as usize,
        Err(status) => return Outcome::Status(status),
    };

    // The handle is type-checked only; the MVP value store is keyed by
    // value name (TASK-06 owns the real key hierarchy).
    match ht::get(&state.handles, handle) {
        Some(ht::Handle::Registry(_)) => {}
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    }

    // Read value name. The UNICODE_STRING header is validated above the
    // buffer read; `read_wstr` validates the buffer range itself.
    if let Err(status) = user::check_range(&state.space, value_name_va, 0x10, false) {
        return Outcome::Status(status);
    }
    let name_length = match state.space.read_u16(value_name_va) {
        Ok(value) => value as usize,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    let name_buffer = match state.space.read_u64(value_name_va + 8) {
        Ok(value) => value,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    if name_length == 0 || name_length > MAX_KEY_LEN * 2 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    let value_name = match user::read_wstr(&state.space, name_buffer, name_length / 2) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    // Read data.
    if data_length > MAX_KEY_LEN * 2 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    let data = match user::read_wstr(&state.space, data_va, data_length / 2) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    // Store value under key\value_name.
    // MVP: key path is empty (root), value is stored as value_name -> data.
    // We need a separate value store; for MVP, reuse registry keys with
    // path = value_name and value = data.
    if let Err(status) = state.registry.create_or_set(&value_name, &data) {
        return Outcome::Status(status);
    }

    Outcome::Status(STATUS_SUCCESS)
}

/// `NtQueryValueKey(HANDLE, PUNICODE_STRING, KEY_VALUE_INFORMATION_CLASS,
///                  PVOID, ULONG, PULONG)`
///
/// MVP: queries a registry value. The value data is written as UTF-16 bytes
/// into the caller's buffer and the byte count into `PULONG ResultLength`
/// (stack argument 6). The contract has no IOSB parameter.
pub fn query_value_key(
    state: &mut ProcessState,
    frame: &SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    let value_name_va = frame.rdx;
    let _class = frame.r8 as u32;
    let buffer_va = frame.r9;
    let buffer_length = match user::stack_arg_u32(&state.space, frame, 5) {
        Ok(value) => value as usize,
        Err(status) => return Outcome::Status(status),
    };
    let result_length_ptr = match user::stack_arg(&state.space, frame, 6) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    // The handle is type-checked only; the MVP value store is keyed by
    // value name (TASK-06 owns the real key hierarchy).
    match ht::get(&state.handles, handle) {
        Some(ht::Handle::Registry(_)) => {}
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    }

    // Read value name.
    if let Err(status) = user::check_range(&state.space, value_name_va, 0x10, false) {
        return Outcome::Status(status);
    }
    let name_length = match state.space.read_u16(value_name_va) {
        Ok(value) => value as usize,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    let name_buffer = match state.space.read_u64(value_name_va + 8) {
        Ok(value) => value,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    if name_length == 0 || name_length > MAX_KEY_LEN * 2 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    let value_name = match user::read_wstr(&state.space, name_buffer, name_length / 2) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    let value = match state.registry.query(&value_name) {
        Some(v) => v.clone(),
        None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
    };

    // `value.len()` is bounded by MAX_KEY_LEN, so the doubling cannot
    // overflow.
    let value_bytes = value.len() * 2;
    if buffer_length < value_bytes {
        return Outcome::Status(STATUS_BUFFER_TOO_SMALL);
    }
    if let Err(status) = user::check_range(&state.space, buffer_va, value_bytes, true) {
        return Outcome::Status(status);
    }
    let bytes: Vec<u8> = value
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    if let Err(status) = user::write_bytes(&state.space, buffer_va, &bytes) {
        return Outcome::Status(status);
    }
    if result_length_ptr != 0 {
        if let Err(status) =
            user::write_u32(&state.space, result_length_ptr, value_bytes as u32)
        {
            return Outcome::Status(status);
        }
    }
    Outcome::Status(STATUS_SUCCESS)
}
