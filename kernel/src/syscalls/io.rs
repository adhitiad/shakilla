//! File and console syscalls: NtWriteFile, NtReadFile, NtClose.

use core::sync::atomic::Ordering;
use super::{handles as ht, user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use crate::drivers::block::BlockError;
use shakilla_abi::*;

const MAX_WRITE: u64 = 16 * 1024 * 1024;
const IO_STATUS_BLOCK_SIZE: usize = 16;
const CHUNK_SIZE: usize = 4096;

/// PIT ticks (100 Hz) to wait for stdin input before failing the read.
/// ~10 seconds. Prevents `read_stdin` from waiting forever (repeated `hlt()`)
/// when the QEMU test injector never delivers a byte, so the test stays
/// deterministic: fail fast with `STDIN_FAIL` instead of dying to the
/// uncontrolled global QEMU timeout.
const STDIN_READ_TIMEOUT_TICKS: u64 = 1000;

fn is_std_handle(handle: u64) -> bool {
    handle == HANDLE_STDIN as u64
        || handle == HANDLE_STDOUT as u64
        || handle == HANDLE_STDERR as u64
}

/// `NtWriteFile(FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
///              Buffer, Length, ByteOffset, Key)`
///
/// Console handles write to the serial console. File handles are read-only in
/// this milestone, so writes return `STATUS_ACCESS_DENIED`.
pub fn write_file(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle = frame.r10;
    if !is_std_handle(handle) {
        return match ht::get(&state.handles, handle as usize) {
            Some(ht::Handle::File(file)) => {
                if !file.writable {
                    return Outcome::Status(STATUS_ACCESS_DENIED);
                }
                // Write to writable memory file.
                let iosb_va = match user::stack_arg(&state.space, frame, 5) {
                    Ok(value) => value,
                    Err(status) => return Outcome::Status(status),
                };
                let buffer_va = match user::stack_arg(&state.space, frame, 6) {
                    Ok(value) => value,
                    Err(status) => return Outcome::Status(status),
                };
                // `Length` is a 32-bit parameter; mask the slot (TASK-05).
                let length = match user::stack_arg_u32(&state.space, frame, 7) {
                    Ok(value) => value as u64,
                    Err(status) => return Outcome::Status(status),
                };
                if length > MAX_WRITE {
                    return Outcome::Status(STATUS_INVALID_PARAMETER);
                }
                if let Err(status) = user::check_range(&state.space, buffer_va, length as usize, false) {
                    return Outcome::Status(status);
                }
                if let Err(status) = user::check_range(&state.space, iosb_va, IO_STATUS_BLOCK_SIZE, true) {
                    return Outcome::Status(status);
                }

                let mut total_written = 0u64;
                let mut offset = 0u64;
                while offset < length {
                    let count = ((length - offset) as usize).min(CHUNK_SIZE);
                    let source = buffer_va + offset;
                    let mut chunk = [0u8; CHUNK_SIZE];
                    if state.space.read_bytes(source, &mut chunk[..count]).is_err() {
                        return Outcome::Status(STATUS_ACCESS_VIOLATION);
                    }
                    let file_handle = ht::get_mut(&mut state.handles, handle as usize);
                    match file_handle {
                        Some(ht::Handle::File(f)) => match &mut f.backing {
                            ht::FileBacking::Memory(index) => {
                                let written = ht::FileObject::write_memory(
                                    &mut state.writable_fs,
                                    *index,
                                    f.offset,
                                    &chunk[..count],
                                );
                                f.offset += written as u64;
                                total_written += written as u64;
                            }
                            ht::FileBacking::Initramfs(_) => {
                                return Outcome::Status(STATUS_ACCESS_DENIED);
                            }
                            ht::FileBacking::Volume(index) => {
                                let Some(volume) = state.volume.as_mut() else {
                                    return Outcome::Status(STATUS_INVALID_HANDLE);
                                };
                                let Some(volume_file) = state.volume_files[*index].as_mut()
                                else {
                                    return Outcome::Status(STATUS_INVALID_HANDLE);
                                };
                                match volume.write(
                                    volume_file,
                                    f.offset,
                                    &chunk[..count],
                                ) {
                                    Ok(written) => {
                                        f.offset += written as u64;
                                        total_written += written as u64;
                                    }
                                    Err(BlockError::NotReady) => {
                                        return Outcome::Status(STATUS_DISK_FULL);
                                    }
                                    Err(BlockError::DeviceError)
                                    | Err(BlockError::Timeout)
                                    | Err(BlockError::OutOfRange)
                                    | Err(BlockError::DataError) => {
                                        return Outcome::Status(STATUS_IO_ERROR);
                                    }
                                }
                            }
                        },
                        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
                    }
                    offset += count as u64;
                }

                let mut iosb = [0u8; IO_STATUS_BLOCK_SIZE];
                iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
                iosb[8..16].copy_from_slice(&total_written.to_le_bytes());
                if let Err(status) = user::write_bytes(&state.space, iosb_va, &iosb) {
                    return Outcome::Status(status);
                }
                Outcome::Status(STATUS_SUCCESS)
            }
            _ => Outcome::Status(STATUS_INVALID_HANDLE),
        };
    }
    // Arguments 5..7 are the ones needed here; 8 (ByteOffset) and 9 (Key)
    // are accepted and ignored for console handles, as on Windows.
    let iosb_va = match user::stack_arg(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let buffer_va = match user::stack_arg(&state.space, frame, 6) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    // `Length` is a 32-bit parameter; mask the slot (TASK-05).
    let length = match user::stack_arg_u32(&state.space, frame, 7) {
        Ok(value) => value as u64,
        Err(status) => return Outcome::Status(status),
    };
    if length > MAX_WRITE {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    // Validate both user buffers before producing any side effect.
    if let Err(status) = user::check_range(&state.space, buffer_va, length as usize, false) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, iosb_va, IO_STATUS_BLOCK_SIZE, true) {
        return Outcome::Status(status);
    }

    let mut chunk = [0u8; CHUNK_SIZE];
    let mut offset = 0u64;
    while offset < length {
        let count = ((length - offset) as usize).min(CHUNK_SIZE);
        let source = buffer_va + offset;
        if state.space.read_bytes(source, &mut chunk[..count]).is_err() {
            return Outcome::Status(STATUS_ACCESS_VIOLATION);
        }
        crate::console::write_bytes(&chunk[..count]);
        offset += count as u64;
    }

    let mut iosb = [0u8; IO_STATUS_BLOCK_SIZE];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    iosb[8..16].copy_from_slice(&length.to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, iosb_va, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtReadFile(...)` — reads console input or an opened initramfs file.
pub fn read_file(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle = frame.r10;
    if handle == HANDLE_STDIN as u64 {
        return read_stdin(state, frame);
    }
    let readable = match ht::get(&state.handles, handle as usize) {
        Some(ht::Handle::File(file)) => file.readable,
        Some(_) => return Outcome::Status(STATUS_INVALID_HANDLE),
        None => return Outcome::Status(STATUS_INVALID_HANDLE),
    };
    if !readable {
        return Outcome::Status(STATUS_ACCESS_DENIED);
    }

    let iosb_va = match user::stack_arg(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let buffer_va = match user::stack_arg(&state.space, frame, 6) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    // `Length` is a 32-bit parameter; mask the slot (TASK-05).
    let length = match user::stack_arg_u32(&state.space, frame, 7) {
        Ok(value) => value as u64,
        Err(status) => return Outcome::Status(status),
    };
    if length > MAX_WRITE {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, buffer_va, length as usize, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, iosb_va, IO_STATUS_BLOCK_SIZE, true) {
        return Outcome::Status(status);
    }

    let mut buffer = alloc::vec![0u8; length as usize];
    let read = match ht::get_mut(&mut state.handles, handle as usize) {
        Some(ht::Handle::File(file)) => match &mut file.backing {
            ht::FileBacking::Initramfs(f) => {
                let file_offset = file.offset;
                let start = (file_offset as usize).min(f.data.len());
                let available = f.data.len() - start;
                let count = available.min(buffer.len());
                buffer[..count].copy_from_slice(&f.data[start..start + count]);
                file.offset += count as u64;
                count
            }
            ht::FileBacking::Memory(index) => {
                let file_offset = file.offset;
                let count = ht::FileObject::read_memory(
                    &state.writable_fs,
                    *index,
                    file_offset,
                    &mut buffer,
                );
                file.offset += count as u64;
                count
            }
            ht::FileBacking::Volume(index) => {
                let Some(volume) = state.volume.as_mut() else {
                    return Outcome::Status(STATUS_INVALID_HANDLE);
                };
                let Some(volume_file) = state.volume_files[*index].as_mut() else {
                    return Outcome::Status(STATUS_INVALID_HANDLE);
                };
                let file_offset = file.offset;
                let count = match volume.read(
                    volume_file,
                    file_offset,
                    &mut buffer,
                ) {
                    Ok(c) => c,
                    Err(BlockError::NotReady) => {
                        return Outcome::Status(STATUS_DISK_FULL);
                    }
                    Err(BlockError::DeviceError)
                    | Err(BlockError::Timeout)
                    | Err(BlockError::OutOfRange)
                    | Err(BlockError::DataError) => {
                        return Outcome::Status(STATUS_IO_ERROR);
                    }
                };
                file.offset += count as u64;
                count
            }
        },
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    };
    if let Err(status) = user::write_bytes(&state.space, buffer_va, &buffer[..read]) {
        return Outcome::Status(status);
    }
    let mut iosb = [0u8; IO_STATUS_BLOCK_SIZE];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    iosb[8..16].copy_from_slice(&(read as u64).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, iosb_va, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// Blocking read from COM2 serial input. QEMU feeds bytes through a chardev
/// socket attached to COM2; this function polls COM2's line status register
/// and halts while waiting. Interrupts stay enabled so IRQ0 (timer) can fire.
fn read_stdin(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let iosb_va = match user::stack_arg(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let buffer_va = match user::stack_arg(&state.space, frame, 6) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    // `Length` is a 32-bit parameter; mask the slot (TASK-05).
    let length = match user::stack_arg_u32(&state.space, frame, 7) {
        Ok(value) => value as u64,
        Err(status) => return Outcome::Status(status),
    };
    // Zero length succeeds immediately with zero bytes read, matching the
    // other read paths and the documented Win32 behaviour (TASK-05).
    if length > MAX_WRITE {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, buffer_va, length as usize, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, iosb_va, IO_STATUS_BLOCK_SIZE, true) {
        return Outcome::Status(status);
    }

    let mut buffer = alloc::vec![0u8; length as usize];
    let mut read = 0usize;
    let start_tick = crate::arch::interrupts::TICKS.load(Ordering::Relaxed);
    // SAFETY: COM2 is a fixed legacy port; reading LSR/RDR is safe. IRQ0 is
    // enabled so the PIT tick keeps running while we halt waiting for input.
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack));
        while read < buffer.len() {
            if let Some(byte) = crate::input::read_com2_byte() {
                buffer[read] = byte;
                read += 1;
            } else {
                let now = crate::arch::interrupts::TICKS.load(Ordering::Relaxed);
                if now.wrapping_sub(start_tick) >= STDIN_READ_TIMEOUT_TICKS {
                    // Input never arrived within the bound: fail the read
                    // quickly (STATUS_IO_ERROR) so `ReadFile` fails and the
                    // guest prints the detectable `STDIN_FAIL` marker instead
                    // of waiting until the global QEMU timeout kills the
                    // machine. This makes the stdin test deterministic across
                    // both QEMU execution paths.
                    core::arch::asm!("cli", options(nomem, nostack));
                    crate::kprintln!(
                        "[stdin] read timeout after {} ticks, {} of {} bytes read",
                        STDIN_READ_TIMEOUT_TICKS,
                        read,
                        buffer.len()
                    );
                    return Outcome::Status(STATUS_IO_ERROR);
                }
                // USB HID reports arrive asynchronously from the host
                // controllers; poll them while the process waits for COM2 so
                // keyboard input is delivered even while blocked here.
                crate::usb::usb_poll();
                crate::arch::hlt();
            }
        }
        core::arch::asm!("cli", options(nomem, nostack));
    }

    if let Err(status) = user::write_bytes(&state.space, buffer_va, &buffer[..read]) {
        return Outcome::Status(status);
    }
    let mut iosb = [0u8; IO_STATUS_BLOCK_SIZE];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    iosb[8..16].copy_from_slice(&(read as u64).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, iosb_va, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtClose(Handle)` — closes table handles; standard handles are accepted.
///
/// Close-during-wait semantics (TASK-06): any thread of this process blocked
/// on a wait whose target came from this handle is woken with
/// `STATUS_INVALID_HANDLE` before the object is removed. A wait therefore
/// never outlives the handle it was created from (no permanently blocked
/// waiter, no dangling wait target).
pub fn close_handle(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle = frame.r10 as usize;
    if is_std_handle(handle as u64) {
        return Outcome::Status(STATUS_SUCCESS);
    }
    let removed = ht::remove(&mut state.handles, handle);
    if removed.is_none() {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    // Free the volume_files slot so a CreateFile/CloseFile loop cannot leak
    // kernel memory (audit finding 15).
    if let Some(ht::Handle::File(ht::FileObject { backing: ht::FileBacking::Volume(index), .. })) =
        &removed
    {
        state.volume_files[*index] = None;
    }
    for thread in &mut state.threads {
        if thread.state != crate::sched::thread::ThreadState::Blocked {
            continue;
        }
        let Some(wait) = thread.wait.as_ref() else {
            continue;
        };
        let count = wait.target_count.min(64);
        if wait.sources.iter().take(count).any(|source| *source == handle) {
            thread.state = crate::sched::thread::ThreadState::Ready;
            thread.wait = None;
            thread.pending_status = Some(STATUS_INVALID_HANDLE);
        }
    }
    Outcome::Status(STATUS_SUCCESS)
}
