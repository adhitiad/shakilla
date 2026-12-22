/*
 * K3 process-lifecycle checks: child-process spawn, the process-handle
 * wait, and the multi-object process-handle rejection. Linked into
 * Apps/hello.exe together with conformance.c; see conformance.h for the
 * shared contract.
 */
#include "conformance.h"

/* The parent spawns Apps/child.exe, waits on the returned process handle,
   and the run continues afterwards: the child's ExitProcess terminates
   only the child. The child prints CHILD_OK (a required serial marker),
   so a silent end-of-run without it fails the test contract. */
static void check_spawn(void) {
    PROCESS_INFORMATION pi;
    pi.h_process = 0;
    pi.h_thread = 0;
    pi.process_id = 0;
    pi.thread_id = 0;
    int ok = CreateProcessA(0, 0, 0, 0, 0, 0, 0, 0, 0, &pi);
    if (!ok) {
        fail("spawn_create");
        return;
    }
    if (pi.h_process == 0) {
        fail("spawn_process_handle");
        return;
    }
    /* A process handle in a multi-object set is rejected up front, not
       blocked on forever (multi-process waits stay with TASK-06). */
    HANDLE procs[1] = { pi.h_process };
    if (WaitForMultipleObjects(1, procs, TRUE, 0) != WAIT_FAILED) {
        fail("wmo_process_handle_rejected");
    }
    if (GetLastError() != ERR_NOT_SUPPORTED) {
        fail_err("wmo_process_handle_error", GetLastError(), ERR_NOT_SUPPORTED);
    }
    if (WaitForSingleObject(pi.h_process, INFINITE) != WAIT_OBJECT_0) {
        fail("spawn_wait_process");
        CloseHandle(pi.h_process);
        return;
    }
    expect_true("spawn_close_process", CloseHandle(pi.h_process));
    if (pi.process_id == 0) {
        fail("spawn_process_id");
    }
    if (pi.thread_id != 1) {
        fail_err("spawn_thread_id", pi.thread_id, 1);
    }
    /* The parent still owns its stdout: one more successful write proves
       the run continued in the parent after the child terminated. */
    DWORD n = 0;
    expect_true("spawn_parent_stdout_alive",
                WriteFile((HANDLE)0x101, "", 0, &n, 0));
}

/* Suite entry point for the process surface (called by run_conformance). */
void check_conformance_proc(void) {
    check_spawn();
}