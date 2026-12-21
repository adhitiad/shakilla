//! Simple in-memory registry: NtCreateKey, NtSetValueKey, NtQueryValueKey.
//!
//! Keys are stored as a flat map from path -> value (both UTF-16 strings).

use super::{handles as ht, user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use shakilla_abi::*;
use alloc::{string::String, vec::Vec};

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
/// MVP: creates or opens a registry key. Returns handle to key index.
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
    let name: Vec<u16> = (0..name_length / 2)
        .map(|i| {
            state
                .space
                .read_u16(name_buffer + i as u64 * 2)
                .unwrap_or(0)
        })
        .collect();

    let index = match state.registry.create_or_set(&name, &[]) {
        Ok(i) => i,
        Err(status) => return Outcome::Status(status),
    };

    let handle = ht::allocate(&mut state.handles);
    state.handles[handle - 0x200] = Some(ht::Handle::Registry(index));
    if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
        return Outcome::Status(status);
    }
    let mut iosb = [0u8; 16];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, frame.rdx, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtSetValueKey(HANDLE, PUNICODE_STRING, ULONG, ULONG, PVOID, ULONG)`
///
/// MVP: sets the value of a registry key (handle must be a registry handle).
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
    let data_length = match user::stack_arg(&state.space, frame, 6) {
        Ok(value) => value as usize,
        Err(status) => return Outcome::Status(status),
    };

    let index = match ht::get(&state.handles, handle) {
        Some(ht::Handle::Registry(index)) => *index,
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    };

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
    let value_name: Vec<u16> = (0..name_length / 2)
        .map(|i| {
            state
                .space
                .read_u16(name_buffer + i as u64 * 2)
                .unwrap_or(0)
        })
        .collect();

    // Read data.
    if data_length > MAX_KEY_LEN * 2 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, data_va, data_length, false) {
        return Outcome::Status(status);
    }
    let data: Vec<u16> = (0..data_length / 2)
        .map(|i| {
            state
                .space
                .read_u16(data_va + i as u64 * 2)
                .unwrap_or(0)
        })
        .collect();

    // Store value under key\value_name.
    // MVP: key path is empty (root), value is stored as value_name -> data.
    // We need a separate value store; for MVP, reuse registry keys with
    // path = value_name and value = data.
    if let Err(status) = state.registry.create_or_set(&value_name, &data) {
        return Outcome::Status(status);
    }

    let mut iosb = [0u8; 16];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, frame.rdx, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtQueryValueKey(HANDLE, PUNICODE_STRING, KEY_VALUE_INFORMATION_CLASS,
///                  PVOID, ULONG, PULONG)`
///
/// MVP: queries a registry value. Returns value data as bytes.
pub fn query_value_key(
    state: &mut ProcessState,
    frame: &SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    let value_name_va = frame.rdx;
    let _class = frame.r8 as u32;
    let buffer_va = frame.r9;
    let buffer_length = match user::stack_arg(&state.space, frame, 5) {
        Ok(value) => value as usize,
        Err(status) => return Outcome::Status(status),
    };
    let _result_length = match user::stack_arg(&state.space, frame, 6) {
        Ok(_) => 0,
        Err(status) => return Outcome::Status(status),
    };

    let index = match ht::get(&state.handles, handle) {
        Some(ht::Handle::Registry(index)) => *index,
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    };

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
    let value_name: Vec<u16> = (0..name_length / 2)
        .map(|i| {
            state
                .space
                .read_u16(name_buffer + i as u64 * 2)
                .unwrap_or(0)
        })
        .collect();

    let value = match state.registry.query(&value_name) {
        Some(v) => v.clone(),
        None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
    };

    if buffer_length < value.len() * 2 {
        return Outcome::Status(STATUS_BUFFER_TOO_SMALL);
    }
    if let Err(status) = user::check_range(&state.space, buffer_va, value.len() * 2, true) {
        return Outcome::Status(status);
    }
    for (i, unit) in value.iter().enumerate() {
        if let Err(_) = state
            .space
            .write_u16(buffer_va + i as u64 * 2, *unit)
        {
            return Outcome::Status(STATUS_ACCESS_VIOLATION);
        }
    }

    let mut iosb = [0u8; 16];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    iosb[8..16].copy_from_slice(&((value.len() * 2) as u64).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, frame.rdx, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}
