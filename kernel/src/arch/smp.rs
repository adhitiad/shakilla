// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Application-processor startup and per-CPU idle handling.
//!
//! The BSP starts every other processor listed in the MADT through the
//! real-mode trampoline in [`trampoline`]. Each AP enters long mode on the
//! BSP's page tables, switches to its own 64-bit stack and calls [`ap_entry`],
//! which initializes per-CPU state (GDT/TSS, IDT, GS base, syscall stack,
//! local APIC) and then idles.
//!
//! The BSP timer broadcasts a fixed IPI every tick because APs have no timer
//! of their own. A ring-3 interrupt rotates the AP's thread when the quantum
//! expired; an idle CPU uses the wakeup to look for ready work and enter it.
//!
//! Constraints: the active PML4 root must live below 4 GiB (CR3 is 32-bit
//! until long mode), and A20 must already be enabled (firmware does this).

mod trampoline;

use super::acpi::Topology;
use super::interrupts::InterruptFrame;
use super::syscall::SyscallFrame;
use super::MAX_CPUS;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use trampoline::{identity_map_trampoline, prepare_trampoline, TRAMPOLINE_VECTOR};

/// How long to wait for an AP to report online, in 100 Hz ticks.
const AP_START_TIMEOUT_TICKS: u64 = 3;

/// APs that entered long mode and finished per-CPU initialization.
static AP_ONLINE: AtomicUsize = AtomicUsize::new(0);

/// Set by `halt_other_cpus` to tell every AP to halt forever after its next
/// IPI. Used by `exit_process` to stop all APs before triggering QEMU exit.
static HALT_ALL: AtomicBool = AtomicBool::new(false);

/// Fixed IPI vector used for cross-CPU wakeups and the startup self-test.
const AP_IPI_VECTOR: u8 = 0x40;

/// APIC IDs of started CPUs by logical index (0 = BSP), used to address IPIs.
/// `u32::MAX` marks a slot that never started.
static CPU_APIC_IDS: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(u32::MAX) }; MAX_CPUS];
/// Fixed IPIs handled per CPU; proves application processors execute code.
static IPI_COUNT: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];

/// Stack each AP runs on before it idles. `UnsafeCell` keeps the array
/// writable (a plain immutable static may be placed in `.rodata`).
#[repr(align(16))]
struct ApStack(core::cell::UnsafeCell<[u8; 64 * 1024]>);
// SAFETY: each AP uses only its own slot through its stack pointer.
unsafe impl Sync for ApStack {}
static AP_STACKS: [ApStack; MAX_CPUS] =
    [const { ApStack(core::cell::UnsafeCell::new([0; 64 * 1024])) }; MAX_CPUS];

/// Wait up to `timeout` ticks for `done` to become true with interrupts
/// enabled so IRQ0 keeps advancing the tick counter; mask them again on
/// return. Returns whether `done` became true.
fn wait_for(timeout: u64, mut done: impl FnMut() -> bool) -> bool {
    let deadline = crate::arch::interrupts::TICKS.load(Ordering::Relaxed) + timeout;
    // SAFETY: the IDT/PIC are initialized; IRQ0 only counts ticks during boot
    // (the timer-preemption callback is registered later).
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack));
    }
    let mut result = done();
    while !result && crate::arch::interrupts::TICKS.load(Ordering::Relaxed) < deadline {
        crate::arch::hlt();
        result = done();
    }
    crate::arch::cli();
    result
}

/// Busy-wait for `ticks` 100 Hz timer ticks.
fn wait_ticks(ticks: u64) {
    wait_for(ticks, || false);
}

/// Bring up every non-BSP processor listed in the MADT.
///
/// Prints one line per started CPU and a final summary. Failures leave the
/// system on the BSP; they never abort the boot.
pub fn start(topology: &Topology) {
    let bsp_id = super::acpi::bsp_apic_id() as u32;
    super::apic::register_cpu(bsp_id, 0);
    let others = topology
        .processors
        .iter()
        .take(topology.processor_count)
        .filter(|p| p.apic_id as u32 != bsp_id)
        .count();
    if others == 0 {
        return;
    }
    if !super::apic::init(topology.local_apic_addr) {
        crate::kprintln!("[smp] local APIC unavailable; staying single-CPU");
        return;
    }
    if super::read_cr3() >= 0x1_0000_0000 {
        crate::kprintln!("[smp] PML4 root above 4 GiB; AP startup unsupported");
        return;
    }
    let Some(cr3) = identity_map_trampoline() else {
        crate::kprintln!("[smp] cannot identity-map the trampoline; staying single-CPU");
        return;
    };
    if !prepare_trampoline(cr3) {
        crate::kprintln!("[smp] trampoline does not fit its page; staying single-CPU");
        return;
    }
    set_boot_root(cr3);
    CPU_APIC_IDS[0].store(bsp_id, Ordering::SeqCst);
    super::interrupts::register_ap_ipi(ap_ipi);

    let mut cpu_index = 1usize;
    for processor in topology.processors[..topology.processor_count].iter() {
        if processor.apic_id as u32 == bsp_id {
            continue;
        }
        if cpu_index >= MAX_CPUS {
            crate::kprintln!("[smp] more processors than MAX_CPUS; ignoring the rest");
            break;
        }
        let stack_top = AP_STACKS[cpu_index].0.get() as u64 + 64 * 1024;
        CPU_APIC_IDS[cpu_index].store(processor.apic_id as u32, Ordering::SeqCst);
        super::apic::register_cpu(processor.apic_id as u32, cpu_index);
        trampoline::set_stack(stack_top);
        trampoline::set_cpu(cpu_index as u64);
        // Make the field writes visible to the AP before the SIPI.
        core::sync::atomic::fence(Ordering::SeqCst);

        let before = AP_ONLINE.load(Ordering::SeqCst);
        if !super::apic::send_init(processor.apic_id as u32) {
            break;
        }
        wait_ticks(1);

        let online = |before: usize| AP_ONLINE.load(Ordering::SeqCst) != before;
        super::apic::send_startup(processor.apic_id as u32, TRAMPOLINE_VECTOR);
        let mut started = wait_for(AP_START_TIMEOUT_TICKS, || online(before));
        if !started && AP_ONLINE.load(Ordering::SeqCst) == before {
            // AP hasn't entered long mode yet; some firmware needs a second SIPI.
            super::apic::send_startup(processor.apic_id as u32, TRAMPOLINE_VECTOR);
            started = wait_for(AP_START_TIMEOUT_TICKS, || online(before));
        }
        if !started {
            crate::kprintln!(
                "[smp] cpu{} failed to start (apic id {})",
                cpu_index,
                processor.apic_id
            );
        } else {
            crate::kprintln!(
                "[smp] cpu{} online (apic id {}, acpi id {})",
                cpu_index,
                processor.apic_id,
                processor.acpi_id
            );
        }
        cpu_index += 1;
    }
    let online = 1 + AP_ONLINE.load(Ordering::SeqCst);
    crate::kprintln!("[smp] {} cpu(s) online", online);
    ipi_selftest(online);
}

/// Number of CPUs that finished startup (BSP included).
pub fn online_cpus() -> usize {
    1 + AP_ONLINE.load(Ordering::SeqCst)
}

/// Fixed-IPI handler on the receiving CPU: count it, acknowledge the LAPIC and,
/// when the CPU was running ring-3 code, rotate its thread if the quantum is
/// over. `current_cpu` resolves through the APIC-ID table because a ring-3
/// interrupt carries the TEB in GS.
fn ap_ipi(frame: &mut InterruptFrame) {
    let cpu = super::apic::current_cpu();
    if cpu < MAX_CPUS {
        IPI_COUNT[cpu].fetch_add(1, Ordering::SeqCst);
    }
    super::apic::eoi();
    if frame.cs & 3 == 3 {
        crate::syscalls::preempt::rotate_interrupted(cpu, frame);
    }
}

fn send_ipi_to_aps() {
    for slot in CPU_APIC_IDS.iter() {
        let destination = slot.load(Ordering::Relaxed);
        if destination != u32::MAX {
            super::apic::send_fixed(destination, AP_IPI_VECTOR);
        }
    }
}

/// Poke every started AP once per tick. APs have no timer, so this broadcast
/// is also what keeps a halted kernel wait loop (for example the stdin read's
/// `hlt`) alive; it is deliberately not filtered by need.
pub fn broadcast_reschedule() {
    send_ipi_to_aps();
}

/// Tell every AP to halt after its next IPI wakeup. Used by `exit_process` to
/// stop all APs before triggering QEMU exit via `isa-debug-exit`.
pub fn halt_other_cpus() {
    HALT_ALL.store(true, Ordering::SeqCst);
    send_ipi_to_aps();
}

/// Idle loop: halt with interrupts enabled until the timer/IPI wakes this CPU,
/// then retry running a ready thread. Never returns.
///
/// A CPU that goes idle must leave the address space of a process behind: the
/// process may be reaped (its PML4 freed) while this CPU sleeps, so it parks
/// on the boot address space, which lives for the whole run.
pub fn idle_this_cpu(cpu: usize) -> ! {
    // SAFETY: the boot root is a live kernel address space shared by all CPUs;
    // swapping CR3 here only changes user mappings, and the idle path
    // executes kernel code.
    unsafe { super::write_cr3(boot_root()) };
    loop {
        if HALT_ALL.load(Ordering::Relaxed) {
            loop {
                crate::arch::hlt();
            }
        }
        // SAFETY: ring 0 with the shared IDT loaded; `sti; hlt` atomically
        // enables interrupts and halts, so no wakeup can be lost.
        unsafe {
            core::arch::asm!("sti", "hlt", "cli", options(nomem, nostack));
        }
        crate::syscalls::preempt::run_ready_thread(cpu);
    }
}

/// Kernel-only address space root captured at SMP startup.
static BOOT_ROOT: AtomicU64 = AtomicU64::new(0);

/// Remember the boot PML4 root so idle CPUs can park on a space whose
/// lifetime spans the whole run.
pub fn set_boot_root(root: u64) {
    BOOT_ROOT.store(root, Ordering::SeqCst);
}

fn boot_root() -> u64 {
    BOOT_ROOT.load(Ordering::SeqCst)
}

/// Resume a thread that a syscall switched to through the interrupt return
/// path.
///
/// `SYSRET` takes the return RIP from RCX and RFLAGS from R11, so it cannot
/// restore a thread that was preempted asynchronously: its live RCX/R11 would
/// be replaced by the resume point's RIP/RFLAGS. `iretq` restores the full
/// saved register context instead.
pub fn resume_user_frame(root: u64, user: &SyscallFrame, cpu: usize, teb: u64) -> ! {
    super::syscall::set_irq_return_state(cpu, teb);
    enter_user_frame(root, user)
}

/// Enter ring 3 with a saved thread context from a kernel context that has no
/// interrupt frame to reuse (the idle loop). Never returns.
///
/// The interrupt return path of `isr_common` is reused: a complete ring-3
/// `InterruptFrame` is placed on the stack and the exit sequence pops it and
/// executes `iretq`. GS must already hold the thread's TEB (the scheduler's
/// `ReturnPath::Interrupt` installs it).
pub fn enter_user_frame(root: u64, user: &SyscallFrame) -> ! {
    let frame = InterruptFrame {
        r15: user.r15,
        r14: user.r14,
        r13: user.r13,
        r12: user.r12,
        r11: user.r11,
        r10: user.r10,
        r9: user.r9,
        r8: user.r8,
        rbp: user.rbp,
        rdi: user.rdi,
        rsi: user.rsi,
        rdx: user.rdx,
        rcx: user.rcx,
        rbx: user.rbx,
        rax: user.rax,
        vector: 0,
        error_code: 0,
        rip: user.rip,
        cs: 0x23,
        rflags: user.rflags,
        rsp: user.user_rsp,
        ss: 0x1B,
    };
    // SAFETY: `frame` is a complete ring-3 interrupt frame on this stack; the
    // exit path pops it and executes iretq, so this call never returns.
    unsafe { switch_to_user(root, &frame) }
}

#[unsafe(naked)]
unsafe extern "C" fn switch_to_user(root: u64, frame: *const InterruptFrame) -> ! {
    core::arch::naked_asm!(
        // SysV arguments: rdi = PML4 root, rsi = frame.
        "mov cr3, rdi",
        "mov rsp, rsi",
        "jmp isr_exit_frame",
    )
}

/// Deliver one fixed IPI to every started AP and verify it was handled, which
/// exercises per-CPU IDT, GS base, stack and LAPIC state.
fn ipi_selftest(online: usize) {
    for cpu in 1..online {
        let destination = CPU_APIC_IDS[cpu].load(Ordering::SeqCst);
        let before = IPI_COUNT[cpu].load(Ordering::SeqCst);
        if !super::apic::send_fixed(destination, AP_IPI_VECTOR) {
            crate::kprintln!("[smp] cpu{} ipi failed (no local APIC)", cpu);
            continue;
        }
        if wait_for(2, || IPI_COUNT[cpu].load(Ordering::SeqCst) > before) {
            crate::kprintln!("[smp] cpu{} ipi ok", cpu);
        } else {
            crate::kprintln!("[smp] cpu{} ipi timeout", cpu);
        }
    }
}

/// Long-mode entry of an application processor.
///
/// Runs on the AP's own stack with interrupts disabled and the BSP's page
/// tables loaded. Initializes everything that is per-CPU, then idles.
pub extern "C" fn ap_entry(cpu: u64) -> ! {
    let cpu = cpu as usize;
    // Publish this AP's capabilities before any per-CPU code runs; the BSP
    // prints the table after every started AP has reported.
    super::cpu::init_this_cpu(cpu);
    // Clear CR0.CD/NW inherited from real mode and enable write protection,
    // matching the BSP's bootloader-configured state closely enough to run
    // the same kernel code with caching enabled.
    // SAFETY: CR0 flags are architectural configuration bits.
    unsafe {
        let mut cr0: u64;
        core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 &= !((1 << 29) | (1 << 30)); // clear CD, NW
        cr0 |= 1 << 16; // WP
        core::arch::asm!("mov cr0, {}", in(reg) cr0, options(nostack, preserves_flags));
    }
    super::enable_sse();
    super::gdt::init(cpu);
    super::idt::load();
    super::syscall::init(cpu);
    super::apic::init_ap(cpu, 0);
    AP_ONLINE.fetch_add(1, Ordering::SeqCst);
    idle_this_cpu(cpu)
}
