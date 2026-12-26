/*
 * Socket syscall conformance checks: the kernel32 pass-throughs over
 * NtCreateSocket / NtSend / NtReceive / NtCloseSocket. These return raw
 * NTSTATUS (no Win32 translation), so the checks assert status values
 * directly.
 *
 * Fixes under test (audit 2026-12-26, findings 1-2): the syscall handlers
 * must read arguments from R10/RDX/R8/R9 — the wrong mapping made every
 * socket call fail — and must validate user buffers through check_range,
 * so an unmapped pointer returns STATUS_ACCESS_VIOLATION instead of
 * faulting in ring 0.
 */
#include "conformance.h"

void check_conformance_net(void) {
    /* AF_INET(2), SOCK_STREAM(1), protocol 0 -> a non-negative handle.
       Before the register fix the kernel read family from RDX (=1, the
       socket type) and rejected the call with STATUS_INVALID_PARAMETER. */
    int s = socket(2, 1, 0);
    if (s < 0) {
        fail("socket_create");
    }
    /* send/recv with an unmapped user buffer must fail with
       STATUS_ACCESS_VIOLATION, never fault in ring 0. The checks run even
       when creation failed so a broken handler still produces a signal. */
    int r = send(s, (void *)0x1000, 4);
    if (r != NT_STATUS_ACCESS_VIOLATION) fail("socket_send_unmapped");
    r = recv(s, (void *)0x1000, 4);
    if (r != NT_STATUS_ACCESS_VIOLATION) fail("socket_recv_unmapped");
    /* A kernel-half address is rejected by the user-range limit too. */
    r = send(s, (void *)0xFFFF800000001000ull, 4);
    if (r != NT_STATUS_ACCESS_VIOLATION) fail("socket_send_kernel_address");
    if (s >= 0) {
        if (closesocket(s) != 0) fail("socket_close");
    }
}