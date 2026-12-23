/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Shakilla contributors
 *
 * Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
 * Commercial use of a Shakilla derivative requires a separate Shakilla
 * Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
 * Community Source License (LICENSE) is a draft and is not yet effective.
 */

/*
 * TASK-10 memory-management stress checks: repeated VirtualAlloc/VirtualFree
 * churn with zero-fill and content checks, thread create/wait/close cycles
 * with small stacks, and child process spawn/wait/close cycles interleaved
 * with live parent allocations.
 *
 * Linked into Apps/hello.exe together with conformance.c; see conformance.h
 * for the shared contract. Prints MEM_STRESS_OK when every stress check
 * passes; failures go through fail() and therefore also suppress
 * CONFORM_ALL_OK.
 */
#include "conformance.h"

#define CHURN_ROUNDS 24
#define CHURN_PAGES 16
#define BATCH_SLOTS 8
#define THREAD_ROUNDS 12
#define THREAD_BATCH 4
#define THREAD_BATCH_ROUNDS 2
#define THREAD_STACK_BYTES 65536
#define CHILD_ROUNDS 6

static volatile DWORD g_thread_work_failed;

/* Touch the created thread's stack and parameter; records a flag instead of
   printing so the parent remains the only serial writer per check. */
static DWORD __stdcall mem_stress_thread(void *parameter) {
    DWORD value = (DWORD)(unsigned long long)parameter;
    volatile unsigned char scratch[256];
    for (int i = 0; i < 256; i += 32) {
        scratch[i] = (unsigned char)(value + (DWORD)i);
    }
    DWORD sum = 0;
    DWORD want = 0;
    for (int i = 0; i < 256; i += 32) {
        sum += scratch[i];
        want += (unsigned char)(value + (DWORD)i);
    }
    if (value == 0 || sum != want) {
        g_thread_work_failed = 1;
    }
    ExitThread(0);
}

/* Repeated allocate/write/verify/free rounds; every fresh allocation must be
   zero-filled, including pages recycled from earlier rounds. */
static void check_memory_churn(void) {
    for (int round = 0; round < CHURN_ROUNDS; round++) {
        unsigned char *p =
            (unsigned char *)VirtualAlloc(0, CHURN_PAGES * 4096, 0x3000, 0x04);
        if (p == 0) {
            fail("mem_churn_alloc");
            return;
        }
        for (int page = 0; page < CHURN_PAGES; page++) {
            if (p[page * 4096] != 0 || p[page * 4096 + 4095] != 0) {
                fail("mem_churn_zero_fill");
                VirtualFree(p, 0, 0x8000);
                return;
            }
        }
        for (int page = 0; page < CHURN_PAGES; page++) {
            p[page * 4096] = (unsigned char)(round + page);
            p[page * 4096 + 4095] = (unsigned char)(round ^ page);
        }
        for (int page = 0; page < CHURN_PAGES; page++) {
            if (p[page * 4096] != (unsigned char)(round + page) ||
                p[page * 4096 + 4095] != (unsigned char)(round ^ page)) {
                fail("mem_churn_roundtrip");
                VirtualFree(p, 0, 0x8000);
                return;
            }
        }
        if (!VirtualFree(p, 0, 0x8000)) {
            fail("mem_churn_free");
            return;
        }
    }

    /* Overlapping lifetime batch: all regions must be distinct and keep
       their contents until released in reverse order. */
    LPVOID slots[BATCH_SLOTS];
    for (int i = 0; i < BATCH_SLOTS; i++) {
        slots[i] = VirtualAlloc(0, 8192, 0x3000, 0x04);
        if (slots[i] == 0) {
            fail("mem_batch_alloc");
            for (int j = 0; j < i; j++) VirtualFree(slots[j], 0, 0x8000);
            return;
        }
        unsigned char *q = (unsigned char *)slots[i];
        q[0] = (unsigned char)i;
        q[8191] = (unsigned char)(i + 0x80);
    }
    for (int i = 0; i < BATCH_SLOTS; i++) {
        for (int j = i + 1; j < BATCH_SLOTS; j++) {
            if (slots[i] == slots[j]) fail("mem_batch_overlap");
        }
        unsigned char *q = (unsigned char *)slots[i];
        if (q[0] != (unsigned char)i || q[8191] != (unsigned char)(i + 0x80)) {
            fail("mem_batch_content");
        }
    }
    for (int i = BATCH_SLOTS - 1; i >= 0; i--) {
        if (!VirtualFree(slots[i], 0, 0x8000)) fail("mem_batch_free");
    }
}

/* Repeated thread create/wait/close cycles, sequential and in batches. */
static void check_thread_churn(void) {
    g_thread_work_failed = 0;
    for (int round = 0; round < THREAD_ROUNDS; round++) {
        DWORD tid = 0;
        HANDLE t = CreateThread(0, THREAD_STACK_BYTES, mem_stress_thread,
                                (void *)(unsigned long long)(round + 1), 0,
                                &tid);
        if (t == 0 || t == INVALID_HANDLE_VALUE) {
            fail("mem_thread_create");
            return;
        }
        if (WaitForSingleObject(t, INFINITE) != WAIT_OBJECT_0) {
            fail("mem_thread_wait");
            CloseHandle(t);
            return;
        }
        if (!CloseHandle(t)) {
            fail("mem_thread_close");
            return;
        }
    }
    for (int round = 0; round < THREAD_BATCH_ROUNDS; round++) {
        HANDLE handles[THREAD_BATCH];
        int created = 0;
        for (int i = 0; i < THREAD_BATCH; i++) {
            HANDLE t = CreateThread(0, THREAD_STACK_BYTES, mem_stress_thread,
                                    (void *)(unsigned long long)(round * THREAD_BATCH + i + 1),
                                    0, 0);
            if (t == 0 || t == INVALID_HANDLE_VALUE) {
                fail("mem_thread_batch_create");
                break;
            }
            handles[created++] = t;
        }
        for (int i = 0; i < created; i++) {
            if (WaitForSingleObject(handles[i], INFINITE) != WAIT_OBJECT_0) {
                fail("mem_thread_batch_wait");
            }
            if (!CloseHandle(handles[i])) fail("mem_thread_batch_close");
        }
        if (created != THREAD_BATCH) return;
    }
    if (g_thread_work_failed) fail("mem_thread_stack_work");
}

/* Child create/wait/close cycles while the parent holds live memory; the
   child's address-space teardown must not disturb the parent's mappings. */
static void check_process_churn(void) {
    for (int round = 0; round < CHILD_ROUNDS; round++) {
        unsigned char *block =
            (unsigned char *)VirtualAlloc(0, 16384, 0x3000, 0x04);
        if (block == 0) {
            fail("mem_proc_alloc");
            return;
        }
        block[0] = (unsigned char)(0x40 + round);
        block[16383] = (unsigned char)(0xA0 + round);
        PROCESS_INFORMATION pi;
        pi.h_process = 0;
        pi.h_thread = 0;
        pi.process_id = 0;
        pi.thread_id = 0;
        if (!CreateProcessA("Apps/child.exe", 0, 0, 0, 0, 0, 0, 0, 0, &pi)) {
            fail("mem_proc_create");
            VirtualFree(block, 0, 0x8000);
            return;
        }
        if (pi.h_process == 0 || pi.h_thread == 0) {
            fail("mem_proc_handles");
            if (pi.h_process) CloseHandle(pi.h_process);
            if (pi.h_thread) CloseHandle(pi.h_thread);
            VirtualFree(block, 0, 0x8000);
            return;
        }
        if (WaitForSingleObject(pi.h_process, INFINITE) != WAIT_OBJECT_0) {
            fail("mem_proc_wait");
        }
        if (!CloseHandle(pi.h_process) || !CloseHandle(pi.h_thread)) {
            fail("mem_proc_close");
        }
        if (block[0] != (unsigned char)(0x40 + round) ||
            block[16383] != (unsigned char)(0xA0 + round)) {
            fail("mem_proc_parent_memory");
        }
        if (!VirtualFree(block, 0, 0x8000)) {
            fail("mem_proc_free");
            return;
        }
    }
}

/* Reserve/commit/decommit/release semantics of the VMA-backed allocator
   (TASK-14 Phase A). */
static void check_vm_regions(void) {
    DWORD before = g_failures;
    unsigned char *reserved =
        (unsigned char *)VirtualAlloc(0, 0x10000, 0x2000 /* MEM_RESERVE */, 0x04);
    if (reserved == 0) {
        fail("vm_reserve");
    } else {
        /* A second reservation must be distinct even though the first has no
           mapped page yet: address ownership is not page-table presence. */
        unsigned char *second =
            (unsigned char *)VirtualAlloc(0, 0x10000, 0x2000, 0x04);
        if (second == 0 || second == reserved) {
            fail("vm_reserve_distinct");
        }
        unsigned char *committed = (unsigned char *)VirtualAlloc(
            reserved, 0x2000, 0x1000 /* MEM_COMMIT */, 0x04);
        if (committed != reserved) {
            fail("vm_commit_base");
        } else {
            reserved[0] = 0x5A;
            reserved[0x1FFF] = 0xA5;
            if (reserved[0] != 0x5A || reserved[0x1FFF] != 0xA5) {
                fail("vm_commit_roundtrip");
            }
            if (VirtualAlloc(reserved, 0x1000, 0x1000, 0x04) != 0) {
                fail("vm_double_commit");
            }
            if (!VirtualFree(reserved, 0x2000, 0x4000 /* MEM_DECOMMIT */)) {
                fail("vm_decommit");
            } else {
                committed = (unsigned char *)VirtualAlloc(
                    reserved, 0x2000, 0x1000, 0x04);
                if (committed != reserved || reserved[0] != 0 ||
                    reserved[0x1FFF] != 0) {
                    fail("vm_recommit_zero");
                }
            }
        }
        if (VirtualFree(reserved, 0x1000, 0x8000 /* MEM_RELEASE */)) {
            fail("vm_release_nonzero");
        }
        if (!VirtualFree(reserved, 0, 0x8000)) {
            fail("vm_release");
        }
        if (second != 0 && !VirtualFree(second, 0, 0x8000)) {
            fail("vm_release_second");
        }
    }
    /* Flags the allocator does not implement are rejected, not ignored. */
    if (VirtualAlloc(0, 0x1000, 0x2000 | 0x100000 /* MEM_TOP_DOWN */, 0x04) != 0) {
        fail("vm_unsupported_flag");
    }
    if (g_failures == before) {
        print("VM_REGION_OK\r\n");
    } else {
        print("VM_REGION_FAIL\r\n");
    }
}

/* Demand-zero materialization and protection checks (TASK-14 Phase B). */
static void check_demand_zero(void) {
    DWORD before = g_failures;
    unsigned char *p = (unsigned char *)VirtualAlloc(0, 0x4000, 0x3000, 0x04);
    if (p == 0) {
        fail("dz_alloc");
    } else {
        /* First touch faults in zeroed pages, at both ends of the region. */
        if (p[0] != 0 || p[0x3FFF] != 0) fail("dz_zero_fill");
        p[0] = 0x77;
        p[0x3FFF] = 0x88;
        if (p[0] != 0x77 || p[0x3FFF] != 0x88) fail("dz_roundtrip");
        /* A kernel-side copy prefaults untouched committed pages. */
        DWORD written = 0;
        if (!WriteFile((HANDLE)0x101, p, 32, &written, 0)) fail("dz_writefile_prefault");
        if (!VirtualFree(p, 0, 0x8000)) fail("dz_free");
    }
    /* Read-only commit: readable, never writable. */
    unsigned char *ro = (unsigned char *)VirtualAlloc(0, 0x1000, 0x3000, 0x02);
    if (ro == 0) {
        fail("dz_ro_alloc");
    } else {
        DWORD n = 0;
        if (!WriteFile((HANDLE)0x101, ro, 16, &n, 0)) fail("dz_ro_read");
        HANDLE f = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_READ,
                               FILE_SHARE_READ, 0, OPEN_EXISTING,
                               FILE_ATTRIBUTE_NORMAL, 0);
        if (f == INVALID_HANDLE_VALUE) {
            fail("dz_ro_open");
        } else {
            /* A write buffer on a read-only page is a protection error, not a
               demand-zero fault: the kernel must reject it before reading. */
            SetLastError(0);
            if (ReadFile(f, ro, 16, &n, 0) != 0 || GetLastError() != ERR_NOACCESS) {
                fail("dz_ro_write_rejected");
            }
            CloseHandle(f);
        }
        if (!VirtualFree(ro, 0, 0x8000)) fail("dz_ro_free");
    }
    if (g_failures == before) {
        print("DEMAND_ZERO_OK\r\n");
    } else {
        print("DEMAND_ZERO_FAIL\r\n");
    }
}

/* Suite entry point for TASK-10 stress checks (called by run_conformance). */
void check_conformance_memory(void) {
    DWORD before = g_failures;
    check_memory_churn();
    check_thread_churn();
    check_process_churn();
    check_vm_regions();
    check_demand_zero();
    if (g_failures == before) {
        print("MEM_STRESS_OK\r\n");
    } else {
        print("MEM_STRESS_FAIL\r\n");
    }
}
