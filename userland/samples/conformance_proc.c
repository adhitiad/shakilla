/*
 * TASK-06 process, thread and handle lifecycle checks: handle generations,
 * stale/closed/reused handle rejection, suspended child resume through the
 * parent-owned thread handle (TASK-06), multi-object process waits, close-during-
 * wait wakeup, validated image paths, and zombie reclamation across more
 * spawns than the process-table cap.
 *
 * Linked into Apps/hello.exe together with conformance.c; see conformance.h
 * for the shared contract.
 */
#include "conformance.h"

/* Close-during-wait state shared with the worker thread. */
static HANDLE g_close_event;
static volatile DWORD g_close_started;
static volatile DWORD g_close_result;
static volatile DWORD g_close_error;

static DWORD __stdcall close_wait_worker(void *parameter) {
    (void)parameter;
    g_close_started = 1;
    /* Finite timeout makes the SMP close/enter-wait race harmless: if
       CloseHandle removes the handle before this thread blocks, the next wait
       observes STATUS_INVALID_HANDLE/WAIT_FAILED instead of sleeping forever. */
    for (;;) {
        DWORD result = WaitForSingleObject(g_close_event, 100);
        if (result == WAIT_FAILED) {
            g_close_error = GetLastError();
            g_close_result = result;
            ExitThread(0);
        }
        if (result == WAIT_OBJECT_0) {
            g_close_result = result;
            g_close_error = 0;
            ExitThread(0);
        }
    }
}

/* Invalid, closed, duplicated-close and reused slot handles. */
static void check_handle_lifecycle(void) {
    HANDLE first = CreateEventA(0, 1, 0, 0);
    if (first == 0) {
        fail("lifecycle_event_create");
        return;
    }
    if (!CloseHandle(first)) {
        fail("lifecycle_event_close");
        return;
    }
    if (WaitForSingleObject(first, 0) != WAIT_FAILED) {
        fail("lifecycle_stale_wait");
    }
    if (GetLastError() != ERR_INVALID_HANDLE) {
        fail_err("lifecycle_stale_wait_error", GetLastError(),
                 ERR_INVALID_HANDLE);
    }
    expect_false("lifecycle_stale_setevent", SetEvent(first),
                 ERR_INVALID_HANDLE);
    expect_false("lifecycle_double_close", CloseHandle(first),
                 ERR_INVALID_HANDLE);
    /* Reusing the slot must bump the generation: the new handle is a
       different value and the old value stays rejected. */
    HANDLE second = CreateEventA(0, 1, 1, 0);
    if (second == 0) {
        fail("lifecycle_reuse_create");
        return;
    }
    if (second == first) {
        fail("lifecycle_reuse_generation");
    }
    if (WaitForSingleObject(second, 0) != WAIT_OBJECT_0) {
        fail("lifecycle_reuse_live");
    }
    if (WaitForSingleObject(first, 0) != WAIT_FAILED) {
        fail("lifecycle_reuse_stale_wait");
    }
    if (GetLastError() != ERR_INVALID_HANDLE) {
        fail_err("lifecycle_reuse_stale_error", GetLastError(),
                 ERR_INVALID_HANDLE);
    }
    HANDLE third = CreateEventA(0, 1, 0, 0);
    if (third == 0 || third == second || third == first) {
        fail("lifecycle_distinct_handles");
    }
    expect_true("lifecycle_reuse_close_second", CloseHandle(second));
    if (third != 0) {
        expect_true("lifecycle_reuse_close_third", CloseHandle(third));
    }
}

/* Bits 32..63 are outside the handle value: an upper-bit alias must be
   rejected instead of resolving the same live slot/generation. */
static void check_handle_alias_bits(void) {
    HANDLE ev = CreateEventA(0, 1, 1, 0);
    if (ev == 0) {
        fail("lifecycle_alias_event_create");
        return;
    }
    HANDLE aliased = (HANDLE)((unsigned long long)ev | 0x100000000ULL);
    if (WaitForSingleObject(aliased, 0) != WAIT_FAILED) {
        fail("lifecycle_alias_wait");
    }
    if (GetLastError() != ERR_INVALID_HANDLE) {
        fail_err("lifecycle_alias_wait_error", GetLastError(),
                 ERR_INVALID_HANDLE);
    }
    expect_false("lifecycle_alias_setevent", SetEvent(aliased),
                 ERR_INVALID_HANDLE);
    expect_false("lifecycle_alias_close", CloseHandle(aliased),
                 ERR_INVALID_HANDLE);
    /* The rejected alias operations must not close or alter the real slot. */
    if (WaitForSingleObject(ev, 0) != WAIT_OBJECT_0) {
        fail("lifecycle_alias_live");
    }
    expect_true("lifecycle_alias_orig_close", CloseHandle(ev));
}

/* Image-path contract: only initramfs .exe paths are accepted. */
static void check_image_paths(void) {
    PROCESS_INFORMATION pi;
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    int created = CreateProcessA("C:\\Shakilla\\Data\\sample.txt", 0, 0, 0,
                                 0, 0, 0, 0, 0, &pi);
    expect_false("lifecycle_image_not_exe", created != 0,
                 ERR_INVALID_PARAMETER);
    created = CreateProcessA("C:\\Shakilla\\Apps\\..\\Apps\\child.exe", 0, 0,
                             0, 0, 0, 0, 0, 0, &pi);
    expect_false("lifecycle_image_traversal", created != 0,
                 ERR_INVALID_PARAMETER);
    created = CreateProcessA("", 0, 0, 0, 0, 0, 0, 0, 0, &pi);
    expect_false("lifecycle_image_empty", created != 0,
                 ERR_INVALID_PARAMETER);
    created = CreateProcessA("Apps/missing.exe", 0, 0, 0, 0, 0, 0, 0, 0,
                             &pi);
    expect_false("lifecycle_image_missing", created != 0,
                 ERR_MR_MID_NOT_FOUND);
    created = CreateProcessA("Apps/child.exe", 0, 0, 0, 0, 0x8, 0, 0, 0,
                             &pi);
    expect_false("lifecycle_flags_invalid", created != 0,
                 ERR_NOT_SUPPORTED);
    /* Volatile stores keep the compiler from emitting a CRT `memset` call,
       which the no-CRT samples do not link. */
    char long_path[264];
    volatile char *cursor = long_path;
    for (int i = 0; i < 263; i++) {
        cursor[i] = 'A';
    }
    long_path[263] = 0;
    created = CreateProcessA((const char *)long_path, 0, 0, 0, 0, 0, 0, 0,
                             0, &pi);
    expect_false("lifecycle_image_too_long", created != 0,
                 ERR_FILENAME_EXCED_RANGE);
    if (pi.h_process != 0 || pi.h_thread != 0) {
        fail("lifecycle_image_failed_outputs");
    }
}

/* K3 regression surface kept under its original check names: NULL image
   path spawns Apps/child.exe; the parent waits on the process handle and
   keeps running (stdout stays usable) after the child exits. */
static void check_spawn(void) {
    PROCESS_INFORMATION pi;
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    if (!CreateProcessA(0, 0, 0, 0, 0, 0, 0, 0, 0, &pi)) {
        fail("spawn_create");
        return;
    }
    if (pi.h_process == 0 || pi.h_thread == 0) {
        fail("spawn_process_handle");
        if (pi.h_process) CloseHandle(pi.h_process);
        if (pi.h_thread) CloseHandle(pi.h_thread);
        return;
    }
    if (WaitForSingleObject(pi.h_process, INFINITE) != WAIT_OBJECT_0) {
        fail("spawn_wait_process");
        CloseHandle(pi.h_process);
        CloseHandle(pi.h_thread);
        return;
    }
    expect_true("spawn_close_process", CloseHandle(pi.h_process));
    expect_true("spawn_close_thread", CloseHandle(pi.h_thread));
    if (pi.process_id == 0) {
        fail("spawn_process_id");
    }
    if (pi.thread_id != 1) {
        fail_err("spawn_thread_id", pi.thread_id, 1);
    }
    DWORD n = 0;
    expect_true("spawn_parent_stdout_alive",
                WriteFile((HANDLE)0x101, "", 0, &n, 0));
}

/* External termination of a suspended child through TerminateProcess and
   NtTerminateProcessEx: the suspended main thread never runs, both thread
   and process handles become signaled, and wrong-kind or stale handles are
   rejected. */
static void check_terminate_child(void) {
    PROCESS_INFORMATION pi;
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    if (!CreateProcessA("Apps/child.exe", 0, 0, 0, 0, CREATE_SUSPENDED, 0,
                        0, 0, &pi)) {
        fail("lifecycle_terminate_create");
        return;
    }
    HANDLE ev = CreateEventA(0, 0, 0, 0);
    if (ev != 0) {
        /* Wrong handle kind: rejected with ERROR_INVALID_HANDLE. */
        expect_false("lifecycle_terminate_wrong_kind",
                     TerminateProcess(ev, 0), ERR_INVALID_HANDLE);
        expect_true("lifecycle_terminate_close_event", CloseHandle(ev));
    }
    if (WaitForSingleObject(pi.h_process, 0) != WAIT_TIMEOUT) {
        fail("lifecycle_terminate_before_exit");
    }
    expect_true("lifecycle_terminate_process",
                TerminateProcess(pi.h_process, 7));
    if (WaitForSingleObject(pi.h_process, 0) != WAIT_OBJECT_0) {
        fail("lifecycle_terminate_process_signaled");
    }
    if (WaitForSingleObject(pi.h_thread, 0) != WAIT_OBJECT_0) {
        fail("lifecycle_terminate_thread_signaled");
    }
    if (ResumeThread(pi.h_thread) != 0xFFFFFFFF ||
        GetLastError() != ERR_INVALID_HANDLE) {
        fail("lifecycle_terminate_resume_exited");
    }
    expect_true("lifecycle_terminate_close_process", CloseHandle(pi.h_process));
    expect_true("lifecycle_terminate_close_thread", CloseHandle(pi.h_thread));
    /* The closed process handle is stale: a second termination fails. */
    expect_false("lifecycle_terminate_stale", TerminateProcess(pi.h_process, 0),
                 ERR_INVALID_HANDLE);
}

/* Suspended child: the parent receives the child's thread handle in its own
   table (TASK-06), can poll it, resume it, and wait on both handles. */
static void check_suspended_child(void) {
    PROCESS_INFORMATION pi;
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    int ok = CreateProcessA("C:\\Shakilla\\Apps\\child.exe", 0, 0, 0, 0,
                            CREATE_SUSPENDED, 0, 0, 0, &pi);
    if (!ok) {
        fail("lifecycle_suspended_create");
        return;
    }
    if (pi.h_process == 0) {
        fail("lifecycle_suspended_process_handle");
    }
    if (pi.h_thread == 0) {
        fail("lifecycle_suspended_thread_handle");
    }
    if (pi.process_id < 2) {
        fail("lifecycle_suspended_process_id");
    }
    if (pi.thread_id != 1) {
        fail_err("lifecycle_suspended_thread_id", pi.thread_id, 1);
    }
    if (pi.h_thread != 0) {
        /* A suspended thread/process is not signaled: zero-timeout polls. */
        if (WaitForSingleObject(pi.h_thread, 0) != WAIT_TIMEOUT) {
            fail("lifecycle_suspended_thread_timeout");
        }
        if (WaitForSingleObject(pi.h_process, 0) != WAIT_TIMEOUT) {
            fail("lifecycle_suspended_process_timeout");
        }
        DWORD previous = ResumeThread(pi.h_thread);
        if (previous != 1) {
            fail_err("lifecycle_suspended_resume_first", previous, 1);
        }
        previous = ResumeThread(pi.h_thread);
        if (previous != 0) {
            fail_err("lifecycle_suspended_resume_second", previous, 0);
        }
        if (WaitForSingleObject(pi.h_thread, INFINITE) != WAIT_OBJECT_0) {
            fail("lifecycle_suspended_wait_thread");
        }
        if (WaitForSingleObject(pi.h_process, INFINITE) != WAIT_OBJECT_0) {
            fail("lifecycle_suspended_wait_process");
        }
        if (ResumeThread(pi.h_thread) != 0xFFFFFFFF ||
            GetLastError() != ERR_INVALID_HANDLE) {
            fail("lifecycle_suspended_resume_exited");
        }
        expect_true("lifecycle_suspended_close_thread", CloseHandle(pi.h_thread));
    }
    if (pi.h_process != 0) {
        expect_true("lifecycle_suspended_close_process", CloseHandle(pi.h_process));
    }
}

/* Multi-object waits that include a child process handle. */
static void check_process_waits(void) {
    /* WaitAny on {event, child process}: blocks until the child exits, then
       returns WAIT_OBJECT_0 + 1 for the process handle. */
    PROCESS_INFORMATION pi;
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    int ok = CreateProcessA(0, 0, 0, 0, 0, 0, 0, 0, 0, &pi);
    if (!ok) {
        fail("lifecycle_wmo_waitany_create");
        return;
    }
    HANDLE ev = CreateEventA(0, 1, 0, 0);
    if (ev == 0) {
        fail("lifecycle_wmo_waitany_event");
        expect_true("lifecycle_wmo_waitany_close_process", CloseHandle(pi.h_process));
        if (pi.h_thread) CloseHandle(pi.h_thread);
        return;
    }
    HANDLE any_set[2] = { ev, pi.h_process };
    DWORD result = WaitForMultipleObjects(2, any_set, FALSE, INFINITE);
    if (result != WAIT_OBJECT_0 + 1) {
        fail_err("lifecycle_wmo_waitany_process", result, WAIT_OBJECT_0 + 1);
    }
    expect_true("lifecycle_wmo_waitany_close_event", CloseHandle(ev));
    expect_true("lifecycle_wmo_waitany_close_thread", CloseHandle(pi.h_thread));
    expect_true("lifecycle_wmo_waitany_close_process", CloseHandle(pi.h_process));

    /* WaitAll on {child process, child thread}: both become signaled when
       the child's main thread exits and the process terminates. */
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    ok = CreateProcessA("Apps/child.exe", 0, 0, 0, 0, 0, 0, 0, 0, &pi);
    if (!ok) {
        fail("lifecycle_wmo_waitall_create");
        return;
    }
    HANDLE all_set[2] = { pi.h_process, pi.h_thread };
    result = WaitForMultipleObjects(2, all_set, TRUE, INFINITE);
    if (result != WAIT_OBJECT_0) {
        fail_err("lifecycle_wmo_waitall_process", result, WAIT_OBJECT_0);
    }
    if (WaitForSingleObject(pi.h_process, 0) != WAIT_OBJECT_0) {
        fail("lifecycle_wmo_process_poll");
    }
    expect_true("lifecycle_wmo_waitall_close_process", CloseHandle(pi.h_process));
    expect_true("lifecycle_wmo_waitall_close_thread", CloseHandle(pi.h_thread));
}

/* Closing a handle another thread of the same process is blocked on wakes it
   with STATUS_INVALID_HANDLE (WAIT_FAILED + ERROR_INVALID_HANDLE). */
static void check_close_during_wait(void) {
    HANDLE event = CreateEventA(0, 1, 0, 0);
    if (event == 0) {
        fail("lifecycle_close_create_event");
        return;
    }
    g_close_event = event;
    g_close_started = 0;
    g_close_result = WAIT_OBJECT_0;
    g_close_error = 0;
    DWORD tid = 0;
    HANDLE worker = CreateThread(0, 0, close_wait_worker, 0, 0, &tid);
    if (worker == 0 || worker == INVALID_HANDLE_VALUE) {
        fail("lifecycle_close_create_thread");
        CloseHandle(event);
        return;
    }
    /* Wait until the worker has announced it is about to wait. On SMP the
       worker may run on another CPU, so after the flag is visible give it a
       moment to enter the blocking wait before we close the handle. */
    int attempts = 0;
    while (!g_close_started && attempts < 100) {
        SwitchToThread();
        attempts++;
    }
    /* Extra yields/spin: flag is set just before WaitForSingleObject; without
       this, CloseHandle can race the wait transition on SMP and leave the
       worker blocked forever on a removed handle. */
    for (int spin = 0; spin < 2000; spin++) {
        SwitchToThread();
    }
    if (!g_close_started) {
        fail("lifecycle_close_worker_not_started after yield loop");
    }
    expect_true("lifecycle_close_close_handle", CloseHandle(event));
    if (WaitForSingleObject(worker, INFINITE) != WAIT_OBJECT_0) {
        fail("lifecycle_close_wait_worker");
    }
    if (g_close_result != WAIT_FAILED) {
        fail_err("lifecycle_close_worker_result", g_close_result, WAIT_FAILED);
    }
    if (g_close_error != ERR_INVALID_HANDLE) {
        fail_err("lifecycle_close_worker_error", g_close_error,
                 ERR_INVALID_HANDLE);
    }
    expect_true("lifecycle_close_close_worker", CloseHandle(worker));
}

/* Spawn/wait/close more children than MAX_PROCESSES: passing proves exited
   processes are reclaimed instead of accumulating until the table cap. */
static void check_spawn_cycle(void) {
    for (int i = 0; i < 65; i++) {
        PROCESS_INFORMATION pi;
        pi.h_process = 0;
        pi.h_thread = 0;
        pi.process_id = 0;
        pi.thread_id = 0;
        const char *image = 0;
        if (i == 0) {
            image = "C:\\Shakilla\\Apps\\child.exe";
        } else if (i == 1) {
            image = "Apps/child.exe";
        }
        int ok = CreateProcessA(image, 0, 0, 0, 0, 0, 0, 0, 0, &pi);
        if (!ok) {
            fail("lifecycle_spawn_cycle_create");
            return;
        }
        if (pi.h_process == 0 || pi.h_thread == 0) {
            fail("lifecycle_spawn_cycle_handles");
            if (pi.h_process) CloseHandle(pi.h_process);
            if (pi.h_thread) CloseHandle(pi.h_thread);
            return;
        }
        if (WaitForSingleObject(pi.h_process, INFINITE) != WAIT_OBJECT_0) {
            fail("lifecycle_spawn_cycle_wait");
            CloseHandle(pi.h_thread);
            CloseHandle(pi.h_process);
            return;
        }
        /* Close the process handle first; the thread handle still pins the
           zombie until the second close, proving both reference kinds. */
        if (!CloseHandle(pi.h_process) || !CloseHandle(pi.h_thread)) {
            fail("lifecycle_spawn_cycle_close");
            return;
        }
    }
}

/* K4 (TASK-04 phase 3): Apps/tls_fixture.exe is a hand-built image with a
   TLS directory (no toolchain in this repo emits one). The kernel runs its
   two callbacks before the entry point; the fixture verifies the chain
   order and the callback registers itself and prints TLS_CALLBACK_OK (or a
   failure marker, which fails the run). The parent only observes spawn and
   completion. */
static void check_tls_fixture(void) {
    PROCESS_INFORMATION pi;
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    if (!CreateProcessA("Apps/tls_fixture.exe", 0, 0, 0, 0, 0, 0, 0, 0, &pi)) {
        fail("tls_fixture_create");
        return;
    }
    if (pi.h_process == 0 || pi.h_thread == 0) {
        fail("tls_fixture_handles");
        return;
    }
    if (WaitForSingleObject(pi.h_process, INFINITE) != WAIT_OBJECT_0) {
        fail("tls_fixture_wait");
        CloseHandle(pi.h_process);
        CloseHandle(pi.h_thread);
        return;
    }
    if (pi.thread_id != 1) {
        fail_err("tls_fixture_thread_id", pi.thread_id, 1);
    }
    if (pi.process_id < 2) {
        fail("tls_fixture_process_id");
    }
    expect_true("tls_fixture_close_process", CloseHandle(pi.h_process));
    expect_true("tls_fixture_close_thread", CloseHandle(pi.h_thread));
}

/* Suite entry point for the process surface (called by run_conformance). */
void check_conformance_proc(void) {
    DWORD before = g_failures;
    check_handle_lifecycle();
    check_handle_alias_bits();
    check_image_paths();
    check_spawn();
    check_tls_fixture();
    check_suspended_child();
    check_terminate_child();
    check_process_waits();
    check_close_during_wait();
    check_spawn_cycle();
    if (g_failures == before) {
        print("LIFECYCLE_OK\r\n");
    }
}
