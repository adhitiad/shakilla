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
                    if let Err(status) = user::copy_from_user(&state.space, source, &mut chunk[..count]) {
                        return Outcome::Status(status);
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
        if let Err(status) = user::copy_from_user(&state.space, source, &mut chunk[..count]) {
            return Outcome::Status(status);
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
        return Outcome::Status(STATUS_INVALID_PARAMETER);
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

/// Blocking read from COM2 serial input.
///
/// The process table lock is released while waiting so other CPUs can still
/// dispatch syscalls. This process stays owned by the current CPU, so it is
/// not reaped or scheduled elsewhere during the wait. COM2 polling is
/// serialized with a small lock so CPUs do not race on the same byte.
static STDIN_POLL_LOCK: spin::Mutex<()> = spin::Mutex::new(());

pub fn read_stdin_blocking(
    processes: spin::MutexGuard<'static, alloc::vec::Vec<super::Process>>,
    current_idx: usize,
    frame: &SyscallFrame,
) -> (Outcome, spin::MutexGuard<'static, alloc::vec::Vec<super::Process>>, usize) {
    let (buffer_va, iosb_va, length, pid) = {
        let process = &processes[current_idx];
        let state = &process.state;
        let iosb_va = match user::stack_arg(&state.space, frame, 5) {
            Ok(value) => value,
            Err(status) => return (Outcome::Status(status), processes, current_idx),
        };
        let buffer_va = match user::stack_arg(&state.space, frame, 6) {
            Ok(value) => value,
            Err(status) => return (Outcome::Status(status), processes, current_idx),
        };
        // `Length` is a 32-bit parameter; mask the slot (TASK-05).
        let length = match user::stack_arg_u32(&state.space, frame, 7) {
            Ok(value) => value as u64,
            Err(status) => return (Outcome::Status(status), processes, current_idx),
        };
        if length > MAX_WRITE {
            return (Outcome::Status(STATUS_INVALID_PARAMETER), processes, current_idx);
        }
        if let Err(status) = user::check_range(&state.space, buffer_va, length as usize, true) {
            return (Outcome::Status(status), processes, current_idx);
        }
        if let Err(status) =
            user::check_range(&state.space, iosb_va, IO_STATUS_BLOCK_SIZE, true)
        {
            return (Outcome::Status(status), processes, current_idx);
        }
        (buffer_va, iosb_va, length, process.pid)
    };

    let mut buffer = alloc::vec![0u8; length as usize];
    let mut read = 0usize;
    let start_tick = crate::arch::interrupts::TICKS.load(Ordering::Relaxed);

    // Release the process table lock while waiting for input. The process is
    // owned by this CPU, so it cannot be scheduled away or reaped.
    drop(processes);

    // Wait for input without holding PROCESSES. The stdin poll lock prevents
    // two CPUs from consuming the same COM2 byte.
    let poll_guard = STDIN_POLL_LOCK.lock();
    let mut timeout = false;
    // SAFETY: COM2 is a fixed legacy port; reading LSR/RDR is safe. IRQs
    // stay enabled so PIT ticks advance while we halt.
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack));
        while read < buffer.len() {
            if let Some(byte) = crate::input::read_com2_byte() {
                buffer[read] = byte;
                read += 1;
            } else {
                let now = crate::arch::interrupts::TICKS.load(Ordering::Relaxed);
                if now.wrapping_sub(start_tick) >= STDIN_READ_TIMEOUT_TICKS {
                    timeout = true;
                    break;
                }
                crate::usb::usb_poll();
                crate::arch::hlt();
            }
        }
        core::arch::asm!("cli", options(nomem, nostack));
    }
    drop(poll_guard);

    // Reacquire process table lock and re-resolve the process index.
    let mut processes = super::lock_processes();
    let idx = super::find_process_index(&processes, pid).unwrap_or(current_idx);
    if timeout {
        crate::kprintln!(
            "[stdin] read timeout after {} ticks, {} of {} bytes read",
            STDIN_READ_TIMEOUT_TICKS,
            read,
            buffer.len()
        );
        return (Outcome::Status(STATUS_IO_ERROR), processes, idx);
    }
    let state = &mut processes[idx].state;
    if let Err(status) = user::write_bytes(&state.space, buffer_va, &buffer[..read]) {
        return (Outcome::Status(status), processes, idx);
    }
    let mut iosb = [0u8; IO_STATUS_BLOCK_SIZE];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    iosb[8..16].copy_from_slice(&(read as u64).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, iosb_va, &iosb) {
        return (Outcome::Status(status), processes, idx);
    }
    (Outcome::Status(STATUS_SUCCESS), processes, idx)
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
    if let Some(ht::Handle::File(ht::FileObject {
        backing: ht::FileBacking::Volume(index),
        ..
    })) = &removed
    {
        state.volume_files[*index] = None;
    }
    if let Some(ht::Handle::Socket(id)) = &removed {
        let _ = crate::net::socket::close(*id);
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
