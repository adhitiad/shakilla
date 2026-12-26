/*
 * TASK-03 Windows-compatibility conformance suite: framework and the
 * non-file checks (environment, console, virtual memory, handles, threads,
 * waits, events, TLS, clock, termination). The file-surface checks live in
 * conformance_fs.c. Both are linked into Apps/hello.exe and run from its
 * entry point before the stdin scenario.
 *
 * A failing check prints "CONFORM_FAIL <name> ..." and a fully passing
 * suite prints "CONFORM_ALL_OK". The xtask test contract requires the
 * latter and rejects any CONFORM_FAIL line.
 */
#include "conformance.h"

HANDLE g_out;
DWORD g_failures = 0;

void print(const char *s) {
    DWORD n = 0, len = 0;
    while (s[len]) len++;
    WriteFile(g_out, s, len, &n, 0);
}

void print_dec(DWORD v) {
    char buf[11];
    int i = 10;
    buf[i] = 0;
    do {
        i--;
        buf[i] = (char)('0' + (v % 10));
        v /= 10;
    } while (v != 0 && i > 0);
    print(&buf[i]);
}

/* One failed check; the name is the stable identifier used by the
   compatibility matrix evidence links. */
void fail(const char *name) {
    g_failures++;
    print("CONFORM_FAIL ");
    print(name);
    print("\r\n");
}

/* Failed check caused by a last-error mismatch. */
void fail_err(const char *name, DWORD got, DWORD want) {
    g_failures++;
    print("CONFORM_FAIL ");
    print(name);
    print(" err=");
    print_dec(got);
    print(" want=");
    print_dec(want);
    print("\r\n");
}

/* A BOOL-returning call must succeed and leave last error at 0. */
void expect_true(const char *name, int got) {
    if (got != 1) {
        fail(name);
        return;
    }
    DWORD err = GetLastError();
    if (err != ERR_SUCCESS) {
        fail_err(name, err, ERR_SUCCESS);
    }
}

/* A BOOL-returning call must fail with the documented Win32 error. */
void expect_false(const char *name, int got, DWORD want_error) {
    if (got != 0) {
        fail(name);
        return;
    }
    DWORD err = GetLastError();
    if (err != want_error) {
        fail_err(name, err, want_error);
    }
}

/* VirtualAlloc must return 0 with the documented last error. The error is
   captured by the caller immediately after the call so no printing can
   clobber it before the check. */
void expect_alloc_fail(const char *name, LPVOID got, DWORD err,
                       DWORD want_error) {
    if (got != 0) {
        fail(name);
        return;
    }
    if (err != want_error) {
        fail_err(name, err, want_error);
    }
}

static DWORD __stdcall conform_thread(void *parameter) {
    (void)parameter;
    ExitThread(0);
}

/* K1 setters for the blocking multi-object wait checks. The events are
   created and stored before the setter thread starts; both orderings
   (setter first or waiter blocking first) resolve to the same result
   because the events are manual-reset. */
static HANDLE g_wmo_ev1;
static HANDLE g_wmo_ev2;

static DWORD __stdcall wmo_setter_both(void *parameter) {
    (void)parameter;
    SetEvent(g_wmo_ev1);
    SetEvent(g_wmo_ev2);
    ExitThread(0);
}

static DWORD __stdcall wmo_setter_second(void *parameter) {
    (void)parameter;
    SetEvent(g_wmo_ev2);
    ExitThread(0);
}

/* Process pseudo-handles, standard-handle mapping and last-error state. */
static void check_environment(void) {
    if (GetCurrentProcess() != (HANDLE)-1) fail("getcurrentprocess_pseudo");
    if (GetCurrentThread() != (HANDLE)-2) fail("getcurrentthread_pseudo");
    if (GetStdHandle((DWORD)-10) != (HANDLE)0x100) fail("getstdhandle_stdin");
    if (GetStdHandle((DWORD)-11) != (HANDLE)0x101) fail("getstdhandle_stdout");
    if (GetStdHandle((DWORD)-12) != (HANDLE)0x102) fail("getstdhandle_stderr");
    if (GetStdHandle(0) != INVALID_HANDLE_VALUE) fail("getstdhandle_invalid_value");
    if (GetLastError() != ERR_INVALID_HANDLE) {
        fail_err("getstdhandle_invalid_error", GetLastError(),
                 ERR_INVALID_HANDLE);
    }
    SetLastError(123);
    if (GetLastError() != 123) fail("setlasterror_roundtrip");
    SetLastError(0);
    if (GetLastError() != 0) fail("setlasterror_zero");
}

/* Console write surface: zero-length writes prove handle acceptance without
   serial noise; real byte output is proven by every marker in hello.c. */
static void check_console(void) {
    static const char buf[1] = { 0 };
    DWORD n = 7;
    expect_true("writefile_stdout_zero_length",
                WriteFile((HANDLE)0x101, buf, 0, &n, 0));
    if (n != 0) fail("writefile_stdout_zero_length_bytes");
    expect_true("writefile_stderr_zero_length",
                WriteFile((HANDLE)0x102, buf, 0, &n, 0));
    expect_true("writeconsolea_stdout_zero_length",
                WriteConsoleA((HANDLE)0x101, buf, 0, &n, 0));
    expect_false("writefile_invalid_handle",
                 WriteFile(BAD_HANDLE, buf, 1, &n, 0), ERR_INVALID_HANDLE);
}

/* NtAllocateVirtualMemory/NtFreeVirtualMemory constraints and error paths. */
static void check_virtual_memory(void) {
    /* MEM_COMMIT without an address is not a valid request: 87. */
    LPVOID r = VirtualAlloc(0, 4096, 0x1000, 0x04);
    DWORD e = GetLastError();
    expect_alloc_fail("valloc_commit_only", r, e, ERR_INVALID_PARAMETER);
    /* Unknown protection: STATUS_INVALID_PARAMETER -> 87. */
    r = VirtualAlloc(0, 4096, 0x3000, 0x400);
    e = GetLastError();
    expect_alloc_fail("valloc_bad_protect", r, e, ERR_INVALID_PARAMETER);
    /* Zero size and >256 MiB are rejected with 87. */
    r = VirtualAlloc(0, 0, 0x3000, 0x04);
    e = GetLastError();
    expect_alloc_fail("valloc_zero_size", r, e, ERR_INVALID_PARAMETER);
    r = VirtualAlloc(0, 0x12C00000ull, 0x3000, 0x04);
    e = GetLastError();
    expect_alloc_fail("valloc_too_large", r, e, ERR_INVALID_PARAMETER);
    /* W^X: a writable+executable user mapping is rejected: 87. */
    r = VirtualAlloc(0, 4096, 0x3000, 0x40);
    e = GetLastError();
    expect_alloc_fail("valloc_rwx_rejected", r, e, ERR_INVALID_PARAMETER);
    /* Executable read-only memory stays available. */
    LPVOID rx = VirtualAlloc(0, 4096, 0x3000, 0x20);
    if (rx == 0) {
        fail("valloc_execute_read");
    } else if (!VirtualFree(rx, 0, 0x8000)) {
        fail("vfree_execute_read");
    }
    /* Success path: zeroed RW memory, last error cleared. */
    unsigned char *p = (unsigned char *)VirtualAlloc(0, 8192, 0x3000, 0x04);
    if (p == 0) {
        fail("valloc_success");
        return;
    }
    if (GetLastError() != ERR_SUCCESS) {
        fail_err("valloc_success_clears_error", GetLastError(), ERR_SUCCESS);
    }
    /* The kernel documents zeroed pages; assert the initial contents
       before any store so a regression that stops clearing frames stays
       visible. */
    if (p[0] != 0 || p[4095] != 0 || p[8191] != 0) fail("valloc_zero_fill");
    p[0] = 0x5A;
    p[8191] = 0xA5;
    if (p[0] != 0x5A || p[8191] != 0xA5) fail("valloc_roundtrip");
    /* MEM_DECOMMIT requires a non-zero size: 87. */
    expect_false("vfree_decommit_zero_size", VirtualFree(p, 0, 0x4000),
                 ERR_INVALID_PARAMETER);
    /* MEM_RELEASE with a non-zero size is rejected: 87. */
    expect_false("vfree_release_nonzero_size", VirtualFree(p, 4096, 0x8000),
                 ERR_INVALID_PARAMETER);
    expect_true("vfree_release", VirtualFree(p, 0, 0x8000));
    /* Freeing a base that was never allocated: 87. */
    expect_false("vfree_unrecorded_base", VirtualFree((LPVOID)0x1000, 0, 0x8000),
                 ERR_INVALID_PARAMETER);
    /* TASK-05: an explicit base must be page-aligned: 87. */
    r = VirtualAlloc((LPVOID)0x1234, 4096, 0x3000, 0x04);
    e = GetLastError();
    expect_alloc_fail("valloc_unaligned_base", r, e, ERR_INVALID_PARAMETER);    /* TASK-05: a size that overflows the cap is rejected before rounding. */
    r = VirtualAlloc(0, 0xFFFFFFFFFFFFFFFFull, 0x3000, 0x04);
    e = GetLastError();
    expect_alloc_fail("valloc_size_overflow", r, e, ERR_INVALID_PARAMETER);
    /* TASK-05: an explicit base overlapping a live mapping is rejected:
       STATUS_CONFLICTING_ADDRESSES -> 487. */
    LPVOID first = (LPVOID)VirtualAlloc((LPVOID)0x70000000, 4096, 0x3000, 0x04);
    if (first == 0) {
        fail("valloc_explicit_base");
    } else {
        LPVOID second = VirtualAlloc(first, 4096, 0x3000, 0x04);
        DWORD e2 = GetLastError();
        expect_alloc_fail("valloc_occupied_base", second, e2,
                          ERR_INVALID_ADDRESS);
        expect_true("valloc_explicit_release", VirtualFree(first, 0, 0x8000));
    }
}

/* CloseHandle semantics for standard and table handles. */
static void check_handles(void) {
    /* Standard handles are accepted by NtClose and stay valid (documented). */
    expect_true("closehandle_stdout", CloseHandle((HANDLE)0x101));
    static const char buf[1] = { 0 };
    DWORD n = 0;
    expect_true("writefile_after_closehandle_std",
                WriteFile((HANDLE)0x101, buf, 0, &n, 0));
    expect_false("closehandle_invalid", CloseHandle(BAD_HANDLE),
                 ERR_INVALID_HANDLE);
}

/* Thread creation, resume counts and yield/sleep surfaces. */
static void check_threads(void) {
    DWORD tid = 0;
    /* NULL start address is rejected by the wrapper with 87. */
    expect_false("createthread_null_start",
                 CreateThread(0, 0, 0, 0, 0, &tid) != 0, ERR_INVALID_PARAMETER);
    /* Unsupported creation flags: STATUS_NOT_SUPPORTED -> 50. */
    expect_false("createthread_bad_flags",
                 CreateThread(0, 0, conform_thread, 0, 0x100, &tid) != 0,
                 ERR_NOT_SUPPORTED);
    /* A NULL thread-id output pointer is accepted (Win32 allows it). */
    HANDLE t = CreateThread(0, 0, conform_thread, 0, 0, 0);
    if (t == 0 || t == INVALID_HANDLE_VALUE) {
        fail("createthread_null_tid");
        return;
    }
    if (WaitForSingleObject(t, INFINITE) != WAIT_OBJECT_0) {
        fail("createthread_null_tid_exit");
    }
    expect_true("closehandle_thread", CloseHandle(t));
    /* ResumeThread on a non-thread handle: 0xFFFFFFFF + 6. */
    if (ResumeThread(BAD_HANDLE) != 0xFFFFFFFF) fail("resumethread_invalid");
    if (GetLastError() != ERR_INVALID_HANDLE) {
        fail_err("resumethread_invalid_error", GetLastError(),
                 ERR_INVALID_HANDLE);
    }
    /* ResumeThread returns the previous suspend count: 1, then 0. */
    t = CreateThread(0, 0, conform_thread, 0, CREATE_SUSPENDED, &tid);
    if (t == 0 || t == INVALID_HANDLE_VALUE) {
        fail("createthread_suspended");
        return;
    }
    if (ResumeThread(t) != 1) fail("resumethread_first_count");
    if (ResumeThread(t) != 0) fail("resumethread_second_count");
    if (WaitForSingleObject(t, INFINITE) != WAIT_OBJECT_0) {
        fail("resumethread_thread_exit");
    }
    expect_true("closehandle_suspended", CloseHandle(t));
    expect_true("switchtothread", SwitchToThread());
    Sleep(0);
    Sleep(10);
}

/* Wait surfaces. Timeout semantics follow the NT convention (K2): the
   wrapper sends a negative relative value, zero polls, INFINITE waits
   forever. Blocking multi-object waits are covered (K1). */
static void check_waits(void) {
    /* Invalid handle: checked before blocking, so no hang is possible. */
    if (WaitForSingleObject(BAD_HANDLE, 0) != WAIT_FAILED) {
        fail("wait_single_invalid_handle");
    }
    if (GetLastError() != ERR_INVALID_HANDLE) {
        fail_err("wait_single_invalid_handle_error", GetLastError(),
                 ERR_INVALID_HANDLE);
    }
    /* File handles are not waitable (documented): STATUS_INVALID_HANDLE. */
    HANDLE f = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_READ,
                           FILE_SHARE_READ, 0, OPEN_EXISTING,
                           FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        fail("wait_single_file_open");
    } else {
        if (WaitForSingleObject(f, INFINITE) != WAIT_FAILED) {
            fail("wait_single_file_handle");
        }
        if (GetLastError() != ERR_INVALID_HANDLE) {
            fail_err("wait_single_file_handle_error", GetLastError(),
                     ERR_INVALID_HANDLE);
        }
        CloseHandle(f);
    }
    /* A finite timeout on an unsignaled event returns WAIT_TIMEOUT after
       the relative interval elapses (K2: relative, not absolute ticks). */
    HANDLE ev = CreateEventA(0, 1, 0, 0);
    if (ev == 0) {
        fail("wait_single_event_create");
        return;
    }
    if (WaitForSingleObject(ev, 1000) != WAIT_TIMEOUT) {
        fail("wait_single_timeout");
    }
    /* Zero timeout polls (K2): unsignaled -> WAIT_TIMEOUT immediately,
       signaled -> WAIT_OBJECT_0. */
    if (WaitForSingleObject(ev, 0) != WAIT_TIMEOUT) {
        fail("wait_single_poll_unsignaled");
    }
    SetEvent(ev);
    if (WaitForSingleObject(ev, 0) != WAIT_OBJECT_0) {
        fail("wait_single_poll_signaled");
    }
    expect_true("wait_single_event_close", CloseHandle(ev));
    /* K1: a blocking WaitAll multi-object wait wakes when the setter
       signals both events; the resume value is WAIT_OBJECT_0. */
    HANDLE mev1 = CreateEventA(0, 1, 0, 0);
    HANDLE mev2 = CreateEventA(0, 1, 0, 0);
    if (mev1 == 0 || mev2 == 0) {
        fail("wmo_event_create");
        if (mev1) CloseHandle(mev1);
        if (mev2) CloseHandle(mev2);
        return;
    }
    g_wmo_ev1 = mev1;
    g_wmo_ev2 = mev2;
    HANDLE wt = CreateThread(0, 0, wmo_setter_both, 0, 0, 0);
    if (wt == 0) {
        fail("wmo_setter_create");
    } else {
        HANDLE mhandles[2] = { mev1, mev2 };
        if (WaitForMultipleObjects(2, mhandles, TRUE, INFINITE) != WAIT_OBJECT_0) {
            fail("wmo_waitall_blocking");
        }
        CloseHandle(wt);
    }
    /* K1: a blocking WaitAny wait wakes with WAIT_OBJECT_0 + index of the
       first signaled handle (mev2 is index 1). */
    ResetEvent(mev1);
    ResetEvent(mev2);
    HANDLE wt2 = CreateThread(0, 0, wmo_setter_second, 0, 0, 0);
    if (wt2 == 0) {
        fail("wmo_setter2_create");
    } else {
        HANDLE mhandles2[2] = { mev1, mev2 };
        DWORD r = WaitForMultipleObjects(2, mhandles2, FALSE, INFINITE);
        if (r != WAIT_OBJECT_0 + 1) {
            fail_err("wmo_waitany_blocking", r, WAIT_OBJECT_0 + 1);
        }
        CloseHandle(wt2);
    }
    CloseHandle(mev1);
    CloseHandle(mev2);
    /* WaitForMultipleObjects with count 0: STATUS_INVALID_PARAMETER -> 87. */
    HANDLE dummy[1] = { (HANDLE)0x200 };
    if (WaitForMultipleObjects(0, dummy, TRUE, 0) != WAIT_FAILED) {
        fail("wait_multiple_zero_count");
    }
    if (GetLastError() != ERR_INVALID_PARAMETER) {
        fail_err("wait_multiple_zero_count_error", GetLastError(),
                 ERR_INVALID_PARAMETER);
    }
}

/* Event object surface, including the observable effect of Set/Reset on
   waits. The finite timeouts resolve to WAIT_OBJECT_0 (signaled) or
   WAIT_TIMEOUT (not signaled); with the K2 fix the timeout is a relative
   interval, so the returned value is the same either way. */
static void check_events(void) {
    /* Win32 BOOL semantics: any nonzero value is TRUE. CreateEventA with
       manual_reset=2 creates a manual-reset event that stays signaled
       after SetEvent. (The kernel-level NtCreateEvent keeps the strict
       0/1 validation for direct native callers.) */
    HANDLE bool_ev = CreateEventA(0, 2, 0, 0);
    if (bool_ev == 0) {
        fail("createevent_nonzero_manual_reset");
    } else {
        expect_true("createevent_nonzero_manual_reset_set", SetEvent(bool_ev));
        if (WaitForSingleObject(bool_ev, 1000) != WAIT_OBJECT_0) {
            fail("createevent_nonzero_manual_reset_state");
        }
        expect_true("createevent_nonzero_manual_reset_close",
                    CloseHandle(bool_ev));
    }
    /* initial_state normalizes the same way: nonzero starts signaled. */
    HANDLE init_ev = CreateEventA(0, 0, 2, 0);
    if (init_ev == 0) {
        fail("createevent_nonzero_initial_state");
    } else {
        if (WaitForSingleObject(init_ev, 1000) != WAIT_OBJECT_0) {
            fail("createevent_nonzero_initial_state_state");
        }
        expect_true("createevent_nonzero_initial_state_close",
                    CloseHandle(init_ev));
    }
    /* CreateEventW behaves like CreateEventA; the name is ignored. */
    HANDLE ev = CreateEventW(0, 1, 0, 0);
    if (ev == 0) {
        fail("createeventw");
        return;
    }
    expect_true("setevent_wide_event", SetEvent(ev));
    if (WaitForSingleObject(ev, 1000) != WAIT_OBJECT_0) {
        fail("setevent_observable");
    }
    expect_true("resetevent", ResetEvent(ev));
    if (WaitForSingleObject(ev, 1000) != WAIT_TIMEOUT) {
        fail("resetevent_observable");
    }
    expect_true("closehandle_event", CloseHandle(ev));
    /* Auto-reset event: the signal is consumed by the kernel's wake path
       even when no thread is waiting (documented deviation: real Windows
       keeps an auto-reset event signaled until a waiter consumes it). */
    HANDLE auto_ev = CreateEventA(0, 0, 0, 0);
    if (auto_ev == 0) {
        fail("createevent_auto_reset");
        return;
    }
    expect_true("setevent_auto_reset", SetEvent(auto_ev));
    if (WaitForSingleObject(auto_ev, 1000) != WAIT_TIMEOUT) {
        fail("autoreset_consumed_without_waiter");
    }
    expect_true("closehandle_auto_reset", CloseHandle(auto_ev));
    /* SetEvent on a non-event handle: STATUS_INVALID_HANDLE -> 6. */
    expect_false("setevent_invalid_handle", SetEvent(BAD_HANDLE),
                 ERR_INVALID_HANDLE);
}

/* TLS slot surface, including the documented TlsGetValue deviation. */
static void check_tls(void) {
    DWORD slot = TlsAlloc();
    if (slot == 0xFFFFFFFF) {
        fail("tlsalloc");
        return;
    }
    if (TlsGetValue(slot) != 0) fail("tls_getvalue_unset");
    expect_true("tls_setvalue", TlsSetValue(slot, (void *)0x77));
    if (TlsGetValue(slot) != (void *)0x77) fail("tls_getvalue_set");
    expect_true("tlsfree", TlsFree(slot));
    /* Invalid slots are rejected with 87 for set/free. TlsGetValue on an
       invalid slot returns NULL with success (documented deviation: real
       Windows sets ERROR_INVALID_PARAMETER there). */
    expect_false("tls_setvalue_invalid_slot", TlsSetValue(9999, (void *)1),
                 ERR_INVALID_PARAMETER);
    expect_false("tlsfree_invalid_slot", TlsFree(9999), ERR_INVALID_PARAMETER);
    if (TlsGetValue(9999) != 0) fail("tls_getvalue_invalid_slot");
}

/* Performance counter and process-termination constraints. */
static void check_clock_and_termination(void) {
    LARGE_INTEGER a = 0, b = 0;
    expect_true("qpc_first", QueryPerformanceCounter(&a));
    expect_true("qpc_second", QueryPerformanceCounter(&b));
    if (b < a) fail("qpc_monotonic");
    /* A random non-handle value now goes to NtTerminateProcessEx, which
       rejects it with STATUS_INVALID_HANDLE -> error 6. */
    expect_false("terminateprocess_invalid", TerminateProcess(BAD_HANDLE, 0),
                 ERR_INVALID_HANDLE);
}

/* Suite entry point called by hello.exe before the stdin scenario. */
void run_conformance(HANDLE stdout_handle) {
    g_out = stdout_handle;
    check_environment();
    check_console();
    check_virtual_memory();
    check_conformance_files();
    check_conformance_net();
    check_handles();
    check_threads();
    check_waits();
    check_events();
    check_tls();
    check_clock_and_termination();
    check_conformance_proc();
    check_conformance_memory();
    if (g_failures == 0) {
        print("CONFORM_ALL_OK\r\n");
    }
}
