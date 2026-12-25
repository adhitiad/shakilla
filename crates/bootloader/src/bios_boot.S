/*
 * Minimal BIOS boot sector for Shakilla OS.
 * 
 * This is a placeholder implementation. In production, this would:
 * 1. Enable A20 gate
 * 2. Load kernel ELF from disk
 * 3. Jump to kernel entry point at 0x00100000
 * 
 * For QEMU testing, the kernel ELF is passed separately and the
 * boot sector acts as a stub that transfers control to firmware
 * or a second stage bootloader.
 */

.section .text
.code16

start:
    cli
    xor %ax, %ax
    mov %ax, %ds
    mov %ax, %es
    mov %ax, %ss
    mov $0x7c00, %sp
    
    /* Enable A20 gate */
    inl $0x92, %dx
    or $0x02, %al
    outl %al, $0x92
    
    /* Jump to second stage or kernel (placeholder) */
    /* In QEMU: jump to 0x00100000 where kernel is pre-loaded */
    ljmp $0x0000, $kernel_entry

kernel_entry:
    /* For now, halt */
    hlt
    
    .section .sig
    .align 510
    .short 0xaa55   /* MBR signature */