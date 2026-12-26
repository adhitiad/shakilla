//! Load the embedded initramfs into a fresh user address space and enter the
//! main executable in ring 3.

use crate::arch::interrupts::register_user_exception_dispatch;
use crate::arch::syscall::SyscallFrame;
use crate::drivers::block::AnyBlock;
use crate::fs::volume::Volume;
use crate::fs::writable::WritableFs;
use crate::loader::{self, LoadedModule};
use crate::memory::paging::{AddressSpace, ADDR_MASK, PAGE_USER, PAGE_WRITABLE};
use crate::memory::vm::{VmKind, VmList, VmState};
use crate::sched::thread::{Thread, ThreadState};
use crate::syscalls::registry::Registry;
use crate::syscalls::{
    exceptions::EXCEPTION_TRAMPOLINE_ADDR, install_first, Process, ProcessState,
};
use crate::win::environment;
use alloc::{vec, vec::Vec};

/// Archive built by xtask and embedded by the kernel build script.
const INITRAMFS_IMAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/initramfs.img"));

const NTDLL_PATH: &str = "System32/ntdll.dll";
const KERNEL32_PATH: &str = "System32/kernel32.dll";
const EXE_PATH: &str = "Apps/hello.exe";

const PID: u64 = 1;
const TID: u64 = 1;

const EXE_COMMAND_LINE: &str = "hello.exe";
const EXE_IMAGE_PATH: &str = "C:\\Shakilla\\Apps\\hello.exe";

fn fatal(message: &str) -> ! {
    crate::kprintln!("BOOT FAILED: {}", message);
    crate::qemu::exit_qemu(crate::qemu::QEMU_EXIT_FAILURE);
}

/// Enter ring 3. Arguments follow the SysV ABI used inside the kernel:
/// `rdi = process PML4 physical address`, `rsi = entry RIP`, `rdx = user RSP`.
#[unsafe(naked)]
unsafe extern "C" fn enter_user_asm(root: u64, entry: u64, user_rsp: u64) -> ! {
    core::arch::naked_asm!(
        "mov cr3, rdi",
        "mov ax, 0x1b", // user data selector (0x18 | RPL 3)
        "mov ds, ax",
        "mov es, ax",
        "push 0x1b", // SS
        "push rdx",  // RSP
        "push 0x202", // RFLAGS: IF=1, reserved bit 1 set
        "push 0x23", // CS: 0x20 | RPL 3
        "push rsi",  // RIP
        "iretq",
    )
}

/// Load system DLLs, then the application, initialize its Windows environment
/// and jump to its entry point. Does not return.
pub fn start() -> ! {
    let initramfs = match crate::fs::Initramfs::parse(INITRAMFS_IMAGE) {
        Ok(fs) => fs,
        Err(error) => fatal(error),
    };
    let ntdll_data = match initramfs.find(NTDLL_PATH) {
        Some(data) => data,
        None => fatal("initramfs is missing System32/ntdll.dll"),
    };
    let kernel32_data = match initramfs.find(KERNEL32_PATH) {
        Some(data) => data,
        None => fatal("initramfs is missing System32/kernel32.dll"),
    };
    let exe_data = match initramfs.find(EXE_PATH) {
        Some(data) => data,
        None => fatal("initramfs is missing Apps/hello.exe"),
    };

    let kernel_root = crate::arch::read_cr3() & ADDR_MASK;
    let space = match AddressSpace::new(kernel_root) {
        Some(space) => space,
        None => fatal("out of memory creating the process address space"),
    };
    let mut vm = VmList::new();
    let mut modules: Vec<LoadedModule> = Vec::new();

    let ntdll = match loader::load_image(&space, ntdll_data, "ntdll.dll", &mut modules) {
        Ok(image) => image,
        Err(error) => fatal(error),
    };
    if loader::register_image_region(&mut vm, &space, &ntdll).is_err() {
        fatal("failed to register the ntdll image region");
    }
    crate::kprintln!(
        "[loader] ntdll.dll base={:#x} size={:#x}",
        ntdll.base,
        ntdll.size_of_image
    );

    let kernel32 = match loader::load_image(&space, kernel32_data, "kernel32.dll", &mut modules) {
        Ok(image) => image,
        Err(error) => fatal(error),
    };
    if loader::register_image_region(&mut vm, &space, &kernel32).is_err() {
        fatal("failed to register the kernel32 image region");
    }
    crate::kprintln!(
        "[loader] kernel32.dll base={:#x} size={:#x}",
        kernel32.base,
        kernel32.size_of_image
    );

    let exe = match loader::load_image(&space, exe_data, "hello.exe", &mut modules) {
        Ok(image) => image,
        Err(error) => fatal(error),
    };
    if exe.is_dll || exe.entry == 0 {
        fatal("Apps/hello.exe is not an executable with an entry point");
    }
    if loader::register_image_region(&mut vm, &space, &exe).is_err() {
        fatal("failed to register the hello.exe image region");
    }
    crate::kprintln!(
        "[loader] hello.exe base={:#x} entry={:#x} size={:#x}",
        exe.base,
        exe.entry,
        exe.size_of_image
    );

    let env = match environment::setup_process(
        &space,
        exe.base,
        EXE_IMAGE_PATH,
        EXE_COMMAND_LINE,
        PID,
        TID,
    ) {
        Ok(env) => env,
        Err(error) => fatal(error),
    };
    if environment::register_regions(&mut vm, &space).is_err() {
        fatal("failed to register the environment regions");
    }

    // SAFETY: `SyscallFrame` is a plain register snapshot; zero is a valid
    // starting context. The main thread enters user mode through `enter_user_asm`
    // below, not through a syscall return.
    let mut main_frame: SyscallFrame = unsafe { core::mem::zeroed() };
    main_frame.rip = exe.entry;
    main_frame.user_rsp = env.initial_rsp;
    main_frame.rflags = 0x202;

    // Invoke TLS callbacks (DLL_PROCESS_ATTACH) before the entry point.
    // This rewrites main_frame.rip/user_rsp to call TLS callbacks first;
    // the last callback returns to the original entry point.
    let entry_rip = loader::tls::setup_tls_callbacks(
        &space,
        &mut main_frame,
        &modules,
        shakilla_abi::DLL_PROCESS_ATTACH,
    ).unwrap_or_else(|e| fatal(e));
    let entry_rsp = main_frame.user_rsp;

    let mut main_thread = Thread::new(
        TID as u32,
        main_frame,
        env.teb,
        environment::STACK_BASE,
        environment::STACK_TOP,
        ThreadState::Running,
    );
    main_thread.tls = Vec::new();

    // Map the exception-return trampoline page: one user page containing
    // `mov r10, rax; mov al, 0x16; syscall; ret`. VEH handlers return through this
    // page to report their disposition back to the kernel. The disposition
    // (handler return value) is in RAX; we copy it to R10 (arg2), load SSN
    // 0x16 (NtExceptionComplete) into RAX, then syscall.
    // SAFETY: `EXCEPTION_TRAMPOLINE_ADDR` is a fixed, page-aligned user address
    // reserved for the trampoline. The frame is zeroed by the allocator.
    if space.map_new_page(EXCEPTION_TRAMPOLINE_ADDR as u64, PAGE_USER | PAGE_WRITABLE).is_none() {
        fatal("failed to map exception trampoline page");
    }
    let trampoline_phys = match space.translate(EXCEPTION_TRAMPOLINE_ADDR as u64) {
        Some(pa) => pa,
        None => fatal("trampoline translate"),
    };
    let trampoline_virt = crate::memory::frame::phys_to_virt(trampoline_phys) as *mut u8;
    // SAFETY: `trampoline_virt` points to a freshly allocated, mapped page.
    unsafe {
        *trampoline_virt.add(0) = 0x48; // mov r10, rax (REX.W + MOV r/m64, r64)
        *trampoline_virt.add(1) = 0x89;
        *trampoline_virt.add(2) = 0xC2; // modrm: r10 = rax
        *trampoline_virt.add(3) = 0xB0; // mov al, imm8
        *trampoline_virt.add(4) = 0x16; // SSN = NtExceptionComplete (0x16)
        *trampoline_virt.add(5) = 0x0F; // syscall
        *trampoline_virt.add(6) = 0x05;
        *trampoline_virt.add(7) = 0xC3; // ret
    }
    // Make the page read-only + executable (no write) after publishing code.
    if space.protect_page(EXCEPTION_TRAMPOLINE_ADDR as u64, PAGE_USER).is_err() {
        fatal("failed to protect exception trampoline page");
    }
    if vm
        .register_fixed(
            &space,
            EXCEPTION_TRAMPOLINE_ADDR as u64,
            crate::memory::frame::PAGE_SIZE,
            shakilla_abi::PAGE_READONLY,
            VmKind::Trampoline,
            VmState::Committed,
        )
        .is_err()
    {
        fatal("failed to register the exception trampoline region");
    }

    // Register the user-mode exception dispatcher so the IDT can invoke VEH
    // handlers when exceptions occur in ring 3.
    register_user_exception_dispatch(crate::syscalls::exceptions::dispatch_user_exception);

    // Register timer preemption so IRQ0 can rotate ring-3 threads instead of
    // waiting for the next syscall boundary.
    crate::arch::interrupts::register_timer_preempt(crate::syscalls::preempt::timer_preempt);

    crate::kprintln!("KERNEL_OK");

    // Initialize the persistent block volume (FAT12/16 over virtio-blk or ATA PIO).
    // If no disk is present, continue without persistent storage.
    let volume = match Volume::<AnyBlock>::init() {
        Ok(v) => {
            crate::kprintln!("[boot] volume: persistent disk mounted, {} sectors", v.sector_count());
            Some(v)
        }
        Err(error) => {
            crate::kprintln!(
                "[boot] volume: no disk available ({:?}), continuing without persistent storage",
                error
            );
            None
        }
    };

    let vm_stats = vm.stats(&space);
    crate::memory::print_vm_snapshot("boot", PID as u32, vm_stats);
    install_first(Process {
        pid: PID as u32,
        exit_code: 0,
        resources_released: false,
        state: ProcessState {
            space,
            vm,
            modules,
            fs: initramfs,
            threads: vec![main_thread],
            current: 0,
            next_tid: TID as u32 + 1,
            handles: Vec::new(),
            next_teb_index: 0,
            next_stack_index: 0,
            tls_slots: 0,
            veh_handlers: Vec::new(),
            writable_fs: WritableFs::new(),
            volume,
            volume_files: Vec::new(),
            registry: Registry::new(),
            owner: None,
        },
    });

    crate::arch::cli();
    crate::arch::syscall::set_user_gs(env.teb);

    // SAFETY: `space.root` is the fully constructed user PML4; `entry_rip` is
    // mapped executable user code (possibly a TLS callback trampoline);
    // `entry_rsp` points into the mapped user stack. Interrupts are disabled
    // until IRETQ restores user RFLAGS.
    unsafe { enter_user_asm(space.root, entry_rip, entry_rsp) }
}
