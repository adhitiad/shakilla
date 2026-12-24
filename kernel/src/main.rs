//! Shakilla kernel entry point: initialize architecture state, memory
//! management, the syscall interface, and start the first user process.

#![no_std]
#![no_main]

extern crate alloc;

mod arch;
mod bench;
mod build_info;
mod console;
mod drivers;
mod fs;
mod input;
mod loader;
mod memory;
mod net;
mod perf;
mod power;
mod process;
mod qemu;
mod sched;
mod syscalls;
mod usb;
mod win;

use bootloader_api::{entry_point, BootInfo, BootloaderConfig};

pub const CONFIG: BootloaderConfig = {
    let mut config = BootloaderConfig::new_default();
    config.mappings.physical_memory = Some(bootloader_api::config::Mapping::Dynamic);
    config.kernel_stack_size = 256 * 1024;
    config
};

entry_point!(kernel_main, config = &CONFIG);

pub(crate) fn init_failed(message: &str) -> ! {
    kprintln!("KERNEL INIT FAILED: {}", message);
    qemu::exit_qemu(qemu::QEMU_EXIT_FAILURE);
}

fn kernel_main(boot_info: &'static mut BootInfo) -> ! {
    console::init();

    // Hand the firmware framebuffer to the display family before the driver
    // framework registers its platform device.
    if let Some(framebuffer) = boot_info.framebuffer.take() {
        if let Err(error) = drivers::display::provide_boot_framebuffer(framebuffer) {
            kprintln!("[display] framebuffer adoption failed: {:?}", error);
        }
    }

    let physical_memory_offset = match boot_info.physical_memory_offset.into_option() {
        Some(offset) => offset,
        None => init_failed("bootloader did not map physical memory"),
    };

    arch::gdt::init(0);
    arch::idt::init();
    arch::interrupts::init_pic();
    // Calibrate the monotonic clock while the PIT is the only running timer.
    // The clock init saves and restores the boot IF=0 state.
    if let Err(error) = perf::clock::init() {
        kprintln!("CLOCK_FAIL {:?}", error);
        init_failed("performance clock self-test failed");
    }

    memory::frame::set_phys_offset(physical_memory_offset);
    memory::frame::init(&boot_info.memory_regions);
    if let Err(error) = memory::heap::init() {
        init_failed(error);
    }
    arch::syscall::init(0);
    arch::enable_sse();
    // Record what this CPU can actually do before any optional instruction
    // path could be selected. AVX-family features stay off until the OS
    // enables the matching XSAVE state.
    arch::cpu::init_this_cpu(0);
    arch::pci::pci_init();
    usb::usb_init();
    usb::usb_enumerate_devices();

    // The local APIC must be enabled before drivers bind: MSI/MSI-X delivery
    // targets it. The 8259 PIC keeps delivering legacy IRQs through LINT0.
    // Absent or malformed firmware tables keep the single-CPU PIC fallback.
    let topology = arch::acpi::discover(boot_info.rsdp_addr.into_option());
    match &topology {
        Some(topology) => {
            kprintln!(
                "[smp] MADT: {} cpu(s), bsp apic id={}, lapic={:#x}, ioapic={:#x} gsi_base={}",
                topology.processor_count,
                arch::acpi::bsp_apic_id(),
                topology.local_apic_addr,
                topology.ioapic_addr,
                topology.ioapic_gsi_base
            );
            if !arch::apic::init(topology.local_apic_addr) {
                kprintln!("[smp] local APIC unavailable; MSI cannot be delivered");
            }
        }
        None => kprintln!("[smp] no usable ACPI MADT; single-CPU PIC fallback"),
    }

    drivers::framework::init();

    kprintln!(
        "[boot] Shakilla kernel: phys_offset={:#x} free_frames={}",
        physical_memory_offset,
        memory::frame::free_frames()
    );
    memory::print_snapshot("boot");
    if let Err(check) = memory::selftest::run() {
        kprintln!("MEM_SELFTEST_FAIL {}", check);
        qemu::exit_qemu(qemu::QEMU_EXIT_FAILURE);
    }
    kprintln!("MEM_SELFTEST_OK");
    memory::print_snapshot("after_selftest");

    // Phase C baselines run before SMP start so the numbers are single-CPU and
    // deterministic; context-switch/syscall latency waits for TASK-17's timer.
    bench::run();

    // Discover the interrupt-controller topology before user mode starts.
    // Absent or malformed firmware tables keep the system on the single-CPU
    // PIC fallback instead of failing the boot.
    if let Some(topology) = topology {
        arch::smp::start(&topology);
    }
    // Every started CPU has reported by now (APs publish before going
    // online); print the capability table and the logical-to-core mapping.
    arch::cpu::print_summary();

    // Run telemetry and trace selftests after SMP brings up all CPUs.
    // These run with tracing/telemetry disabled by default; they enable,
    // measure overhead, record synthetic events, and disable again.
    if let Err(error) = perf::telemetry::selftest::run() {
        kprintln!("TELEMETRY_FAIL {}", error);
        init_failed("telemetry selftest failed");
    }
    if let Err(error) = perf::trace::selftest::run() {
        kprintln!("TRACE_FAIL {}", error);
        init_failed("trace selftest failed");
    }

    // ACPI power-management registers: sleep/reset control blocks for a later
    // sleep path, and the reset register for restart.
    match power::init(boot_info.rsdp_addr.into_option()) {
        Some(tables) => {
            let reset = match tables.reset_reg {
                Some(register) => register.address,
                None => 0,
            };
            kprintln!(
                "[power] PM1a_CNT={:#x} PM1b_CNT={:#x} reset={:#x} sci_irq={}",
                tables.pm1a_cnt,
                tables.pm1b_cnt,
                reset,
                tables.sci_irq
            );
            let mut enumerated = 0;
            for (index, state) in tables.sleep.iter().enumerate() {
                if let Some(state) = state {
                    enumerated += 1;
                    kprintln!(
                        "[power] sleep S{}: PM1a={} PM1b={}",
                        index + 1,
                        state.pm1a,
                        state.pm1b
                    );
                }
            }
            kprintln!(
                "[power] {} sleep state(s) enumerated; S1-S4 entry unavailable (no wake/restore path), S5 and reset implemented",
                enumerated
            );
        }
        None => kprintln!("[power] no usable ACPI FADT; power management unavailable"),
    }

    process::start();
}

// `cargo check --all-targets` builds a test harness linked against `std`,
// which already defines the panic handler; the freestanding kernel does not.
#[cfg(not(test))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    kprintln!("KERNEL PANIC: {}", info);
    qemu::exit_qemu(qemu::QEMU_EXIT_FAILURE);
}
