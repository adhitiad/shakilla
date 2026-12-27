//! IDT stubs, exception reporting and legacy 8259 PIC / PIT IRQ handling.

use super::{inb, outb};
use super::gdt::io_wait;
use core::arch::global_asm;
use core::sync::atomic::{AtomicU64, Ordering};

// Dispatcher for user-mode exceptions, registered by the syscalls module.
// Set via `register_user_exception_dispatch` before entering user mode.
static mut USER_EXCEPTION_DISPATCH: Option<fn(&mut InterruptFrame) -> bool> = None;

/// Register the user-mode exception dispatcher (called from syscalls module).
pub fn register_user_exception_dispatch(f: fn(&mut InterruptFrame) -> bool) {
    unsafe {
        USER_EXCEPTION_DISPATCH = Some(f);
    }
}

// Timer callback, registered by the syscalls module. Invoked on every IRQ0
// tick; it rotates ring-3 execution (never a kernel-mode interrupt) and may
// rewrite the interrupt frame, and drives AP reschedule IPIs.
static mut TIMER_PREEMPT: Option<fn(&mut InterruptFrame)> = None;

/// Register the timer-preemption callback (called once before user mode).
pub fn register_timer_preempt(f: fn(&mut InterruptFrame)) {
    unsafe {
        TIMER_PREEMPT = Some(f);
    }
}

// Inter-processor interrupt handler (vector 0x40), registered by the SMP
// module. Runs on the receiving CPU in ring 0.
static mut AP_IPI: Option<fn(&mut InterruptFrame)> = None;

/// Register the inter-processor interrupt handler.
pub fn register_ap_ipi(f: fn(&mut InterruptFrame)) {
    unsafe {
        AP_IPI = Some(f);
    }
}

/// Number of timer ticks since boot (PIT runs at 100 Hz).
pub static TICKS: AtomicU64 = AtomicU64::new(0);
/// PIT channel-0 tick rate assumed by the kernel (10 ms per tick).
pub const PIT_HZ: u64 = 100;
/// PIT input clock frequency in Hz (14.31818 MHz crystal / 12, nominal).
pub const PIT_INPUT_HZ: u64 = 1_193_182;
/// Channel-0 reload divisor programmed for `PIT_HZ`; the exact ratio is used
/// by the performance clock's TSC calibration to avoid a 69 ppm bias.
pub const PIT_DIVISOR: u16 = (PIT_INPUT_HZ / PIT_HZ) as u16;
/// Last keyboard scancode read from port 0x60.
pub static LAST_SCANCODE: AtomicU64 = AtomicU64::new(0);

/// Legacy IRQs that arrived with no handler claiming them.
static UNHANDLED_IRQS: AtomicU64 = AtomicU64::new(0);

pub use super::vector::{allocate_vector, free_vector, idle_once};

/// Interrupt stack frame layout, from lowest to highest address.
/// The stub pushes vector and error code before jumping to the common handler;
/// the common handler then pushes the 15 general-purpose registers.
#[repr(C)]
#[derive(Debug)]
pub struct InterruptFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub vector: u64,
    pub error_code: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

global_asm!(
    r#"
.macro ISR_NOERR num
.global isr_\num
isr_\num:
    push 0
    push \num
    jmp isr_common
.endm

.macro ISR_ERR num
.global isr_\num
isr_\num:
    push \num
    jmp isr_common
.endm

ISR_NOERR 0
ISR_NOERR 1
ISR_NOERR 2
ISR_NOERR 3
ISR_NOERR 4
ISR_NOERR 5
ISR_NOERR 6
ISR_NOERR 7
ISR_ERR   8
ISR_NOERR 9
ISR_ERR   10
ISR_ERR   11
ISR_ERR   12
ISR_ERR   13
ISR_ERR   14
ISR_NOERR 15
ISR_NOERR 16
ISR_ERR   17
ISR_NOERR 18
ISR_NOERR 19
ISR_NOERR 20
ISR_ERR   21
ISR_NOERR 22
ISR_NOERR 23
ISR_NOERR 24
ISR_NOERR 25
ISR_NOERR 26
ISR_NOERR 27
ISR_NOERR 28
ISR_ERR   29
ISR_ERR   30
ISR_NOERR 31
ISR_NOERR 32
ISR_NOERR 33
ISR_NOERR 34
ISR_NOERR 35
ISR_NOERR 36
ISR_NOERR 37
ISR_NOERR 38
ISR_NOERR 39
ISR_NOERR 40
ISR_NOERR 41
ISR_NOERR 42
ISR_NOERR 43
ISR_NOERR 44
ISR_NOERR 45
ISR_NOERR 46
ISR_NOERR 47
ISR_NOERR 80
ISR_NOERR 81
ISR_NOERR 82
ISR_NOERR 83
ISR_NOERR 84
ISR_NOERR 85
ISR_NOERR 86
ISR_NOERR 87
ISR_NOERR 88
ISR_NOERR 89
ISR_NOERR 90
ISR_NOERR 91
ISR_NOERR 92
ISR_NOERR 93
ISR_NOERR 94
ISR_NOERR 95
ISR_NOERR 64
ISR_NOERR 255

isr_common:
    push rax
    push rbx
    push rcx
    push rdx
    push rsi
    push rdi
    push rbp
    push r8
    push r9
    push r10
    push r11
    push r12
    push r13
    push r14
    push r15
    # The interrupted context may have an arbitrary RSP alignment, so align a
    # scratch stack before calling Rust code (System V ABI expectations).
    mov rbp, rsp
    and rsp, -16
    mov rdi, rbp
    call interrupt_dispatch
    mov rsp, rbp
.global isr_exit_frame
isr_exit_frame:
    pop r15
    pop r14
    pop r13
    pop r12
    pop r11
    pop r10
    pop r9
    pop r8
    pop rbp
    pop rdi
    pop rsi
    pop rdx
    pop rcx
    pop rbx
    pop rax
    add rsp, 16
    iretq
"#
);

macro_rules! declare_stubs {
    ($($n:literal => $name:ident),* $(,)?) => {
        extern "C" {
            $(fn $name();)*
        }
        /// Address of the assembly stub for `vector`, or 0 if unknown.
        pub fn stub_address(vector: usize) -> u64 {
            match vector {
                $($n => $name as *const () as usize as u64,)*
                _ => 0,
            }
        }
    };
}

declare_stubs!(
    0 => isr_0, 1 => isr_1, 2 => isr_2, 3 => isr_3,
    4 => isr_4, 5 => isr_5, 6 => isr_6, 7 => isr_7,
    8 => isr_8, 9 => isr_9, 10 => isr_10, 11 => isr_11,
    12 => isr_12, 13 => isr_13, 14 => isr_14, 15 => isr_15,
    16 => isr_16, 17 => isr_17, 18 => isr_18, 19 => isr_19,
    20 => isr_20, 21 => isr_21, 22 => isr_22, 23 => isr_23,
    24 => isr_24, 25 => isr_25, 26 => isr_26, 27 => isr_27,
    28 => isr_28, 29 => isr_29, 30 => isr_30, 31 => isr_31,
    32 => isr_32, 33 => isr_33, 34 => isr_34, 35 => isr_35,
    36 => isr_36, 37 => isr_37, 38 => isr_38, 39 => isr_39,
    40 => isr_40, 41 => isr_41, 42 => isr_42, 43 => isr_43,
    44 => isr_44, 45 => isr_45, 46 => isr_46, 47 => isr_47,
    64 => isr_64, 255 => isr_255,
    80 => isr_80, 81 => isr_81, 82 => isr_82, 83 => isr_83,
    84 => isr_84, 85 => isr_85, 86 => isr_86, 87 => isr_87,
    88 => isr_88, 89 => isr_89, 90 => isr_90, 91 => isr_91,
    92 => isr_92, 93 => isr_93, 94 => isr_94, 95 => isr_95,
);

fn exception_name(vector: u64) -> &'static str {
    match vector {
        0 => "#DE divide error",
        1 => "#DB debug",
        2 => "NMI",
        3 => "#BP breakpoint",
        4 => "#OF overflow",
        5 => "#BR bound range",
        6 => "#UD invalid opcode",
        7 => "#NM device not available",
        8 => "#DF double fault",
        9 => "coprocessor segment overrun",
        10 => "#TS invalid TSS",
        11 => "#NP segment not present",
        12 => "#SS stack-segment fault",
        13 => "#GP general protection",
        14 => "#PF page fault",
        16 => "#MF x87 floating point",
        17 => "#AC alignment check",
        18 => "#MC machine check",
        19 => "#XM SIMD floating point",
        20 => "#VE virtualization",
        21 => "#CP control protection",
        _ => "unknown exception",
    }
}

/// Program the 8259 PIC (remap to vectors 0x20-0x2F) and the PIT (100 Hz).
pub fn init_pic() {
    unsafe {
        outb(0x20, 0x11);
        io_wait();
        outb(0xA0, 0x11);
        io_wait();
        outb(0x21, 0x20); // master vector offset 32
        io_wait();
        outb(0xA1, 0x28); // slave vector offset 40
        io_wait();
        outb(0x21, 0x04);
        io_wait();
        outb(0xA1, 0x02);
        io_wait();
        outb(0x21, 0x01);
        io_wait();
        outb(0xA1, 0x01);
        io_wait();
        // Unmask only IRQ0 (timer) and IRQ1 (keyboard).
        outb(0x21, 0xFC);
        outb(0xA1, 0xFF);

        // PIT channel 0, lobyte/hibyte, mode 3 (square wave), binary.
        let divisor: u32 = PIT_DIVISOR as u32;
        outb(0x43, 0x36);
        outb(0x40, divisor as u8);
        outb(0x40, (divisor >> 8) as u8);
    }
}

fn eoi(irq: u64) {
    unsafe {
        if irq >= 8 {
            outb(0xA0, 0x20);
        }
        outb(0x20, 0x20);
    }
}

/// Unmask one 8259 PIC line (0..16), unmasking the cascade when needed.
pub fn pic_unmask(irq: u8) {
    if irq >= 16 {
        return;
    }
    // SAFETY: fixed PIC I/O ports; read-modify-write of the mask register.
    unsafe {
        if irq < 8 {
            outb(0x21, inb(0x21) & !(1 << irq));
        } else {
            outb(0xA1, inb(0xA1) & !(1 << (irq - 8)));
            outb(0x21, inb(0x21) & !(1 << 2));
        }
    }
}

/// Mask one 8259 PIC line again.
pub fn pic_mask(irq: u8) {
    if irq >= 16 {
        return;
    }
    // SAFETY: as `pic_unmask`.
    unsafe {
        if irq < 8 {
            outb(0x21, inb(0x21) | (1 << irq));
        } else {
            outb(0xA1, inb(0xA1) | (1 << (irq - 8)));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn interrupt_dispatch(frame: &mut InterruptFrame) {
    let vector = frame.vector;

    if vector == 64 {
        // Inter-processor interrupt: the handler acknowledges the LAPIC and
        // may rewrite the frame to resume another thread.
        // SAFETY: registered once during boot before any IPI is sent.
        if let Some(handler) = unsafe { AP_IPI } {
            handler(frame);
        }
        return;
    }
    if vector == 255 {
        // Local APIC spurious interrupt: no EOI, nothing to acknowledge.
        return;
    }

    if super::vector::is_dynamic(vector as u8) {
        super::vector::dispatch_dynamic(vector as u8);
        return;
    }

    if (32..48).contains(&vector) {
        let irq = vector - 32;
        match irq {
            0 => {
                TICKS.fetch_add(1, Ordering::Relaxed);
                // EOI first: the callback may switch to another thread and the
                // PIC must be able to deliver the next tick.
                eoi(irq);
                // The callback rotates ring-3 execution (never a kernel-mode
                // interrupt) and drives AP reschedule IPIs.
                // SAFETY: registered once during boot before user mode.
                if let Some(tick) = unsafe { TIMER_PREEMPT } {
                    tick(frame);
                }
                return;
            }
            1 => {
                // The registered PS/2 driver reads port 0x60 and translates
                // the scancode; dispatching keeps IRQ ownership in the driver
                // framework instead of the arch stub.
                crate::drivers::framework::irq::dispatch(1);
            }
            other => {
                // Any other line is delivered to the drivers registered on it
                // (for example the AHCI legacy INTx line). A line that nobody
                // claims is still EOIed below (the PIC must be released), but
                // it is masked so an unclaimed level source cannot storm.
                let handled = crate::drivers::framework::irq::dispatch(other as u8);
                if handled == 0 {
                    let count = UNHANDLED_IRQS.fetch_add(1, Ordering::Relaxed) + 1;
                    pic_mask(other as u8);
                    crate::kprintln!(
                        "[irq] unhandled interrupt on line {} ({} total), masked",
                        other,
                        count
                    );
                }
            }
        }
        eoi(irq);
        return;
    }

    if vector < 32 {
        let from_user = (frame.cs & 3) == 3;
        if from_user && vector == 14 {
            // Demand-zero is the only fault this path resolves: a not-present
            // user fault (error bit 0 clear) on a committed anonymous page.
            // Protection violations (bit 0 set), reserved-bit faults and every
            // kernel fault fall through to the VEH path or the fatal dump.
            let error = frame.error_code;
            let address = unsafe { super::read_cr2() } & !(crate::memory::frame::PAGE_SIZE - 1);
            if error & 1 == 0
                && crate::memory::paging::resolve_demand_zero_current(
                    address,
                    error & 2 != 0,
                    error & 16 != 0,
                )
            {
                // Record page-fault telemetry for demand-zero resolution.
                crate::perf::telemetry::record_page_fault(true, address);
                return;
            }
        }
        if from_user {
            // Try the registered vectored exception handler dispatcher.
            // If it returns true, the frame was modified to enter a VEH
            // handler in user mode; return and let iretq transfer there.
            if unsafe { USER_EXCEPTION_DISPATCH.is_some_and(|f| f(frame)) } {
                return;
            }
        }
        let origin = if from_user { "USER EXCEPTION" } else { "KERNEL EXCEPTION" };
        crate::console::print_args(format_args!(
            "\n{}: vector={} ({}) error={:#x} rip={:#x} cs={:#x} rflags={:#x} rsp={:#x} ss={:#x}\n",
            origin,
            vector,
            exception_name(vector),
            frame.error_code,
            frame.rip,
            frame.cs,
            frame.rflags,
            frame.rsp,
            frame.ss
        ));
        if vector == 14 {
            let cr2 = unsafe { super::read_cr2() };
            crate::memory::vm::fault::print_report(cr2, frame.error_code, from_user);
        }
        crate::console::print_args(format_args!(
            "  rax={:#x} rbx={:#x} rcx={:#x} rdx={:#x} rsi={:#x} rdi={:#x} rbp={:#x}\n",
            frame.rax, frame.rbx, frame.rcx, frame.rdx, frame.rsi, frame.rdi, frame.rbp
        ));
        crate::console::print_args(format_args!(
            "  r8={:#x} r9={:#x} r10={:#x} r11={:#x} r12={:#x} r13={:#x} r14={:#x} r15={:#x}\n",
            frame.r8, frame.r9, frame.r10, frame.r11, frame.r12, frame.r13, frame.r14, frame.r15
        ));

        if from_user {
            // Terminate only the faulting process; other processes may continue.
            crate::syscalls::process::terminate_from_unhandled_exception(frame);
        }
        crate::qemu::exit_qemu(crate::qemu::QEMU_EXIT_FAILURE);
    }
}
