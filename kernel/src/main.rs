//! Shakilla kernel entry point: initialize architecture state, memory
//! management, the syscall interface, and start the first user process.

#![no_std]
#![no_main]

extern crate alloc;

mod arch;
mod console;
mod drivers;
mod fs;
mod input;
mod loader;
mod memory;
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

    let physical_memory_offset = match boot_info.physical_memory_offset.into_option() {
        Some(offset) => offset,
        None => init_failed("bootloader did not map physical memory"),
    };

    arch::gdt::init(0);
    arch::idt::init();
    arch::interrupts::init_pic();
    input::init();

    memory::frame::set_phys_offset(physical_memory_offset);
    memory::frame::init(&boot_info.memory_regions);
    if let Err(error) = memory::heap::init() {
        init_failed(error);
    }
    arch::syscall::init(0);
    arch::enable_sse();
    arch::pci::pci_init();
    usb::usb_init();
    usb::usb_enumerate_devices();
    drivers::vga::init();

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

    // Discover the interrupt-controller topology before user mode starts.
    // Absent or malformed firmware tables keep the system on the single-CPU
    // PIC fallback instead of failing the boot.
    match arch::acpi::discover(boot_info.rsdp_addr.into_option()) {
        Some(topology) => {
            kprintln!(
                "[smp] MADT: {} cpu(s), bsp apic id={}, lapic={:#x}, ioapic={:#x} gsi_base={}",
                topology.processor_count,
                arch::acpi::bsp_apic_id(),
                topology.local_apic_addr,
                topology.ioapic_addr,
                topology.ioapic_gsi_base
            );
            arch::smp::start(&topology);
        }
        None => kprintln!("[smp] no usable ACPI MADT; single-CPU PIC fallback"),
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
