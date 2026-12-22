/*
 * Simple child process sample for CreateProcess testing.
 * Built by xtask with MinGW-w64 gcc (no CRT) and placed in the initramfs as
 * Apps/child.exe. Verifies that the child's main TEB carries the spawned PID
 * and TID 1, and that a worker thread created inside the child sees the same
 * PID with TID 2 on a 2 MiB stack; only then prints CHILD_OK.
 */
typedef unsigned int DWORD;
typedef void *HANDLE;
typedef void *LPVOID;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) void __stdcall ExitProcess(DWORD);
__declspec(dllimport) DWORD __stdcall GetCurrentProcessId(void);
__declspec(dllimport) DWORD __stdcall GetCurrentThreadId(void);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, unsigned long,
    DWORD (__stdcall *)(void *), void *, DWORD, DWORD *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) void __stdcall ExitThread(DWORD);

#define INVALID_HANDLE_VALUE ((HANDLE)-1)
#define INFINITE 0xFFFFFFFFu
#define WAIT_OBJECT_0 0u

static volatile DWORD g_worker_pid;
static volatile DWORD g_worker_tid;

static void print(HANDLE out, const char *s) {
    DWORD n = 0, len = 0;
    while (s[len]) len++;
    WriteFile(out, s, len, &n, 0);
}

static DWORD __stdcall worker(void *parameter) {
    (void)parameter;
    g_worker_pid = GetCurrentProcessId();
    g_worker_tid = GetCurrentThreadId();
    ExitThread(0);
    return 0;
}

void entry(void) {
    HANDLE out = GetStdHandle((DWORD)-11); /* STD_OUTPUT_HANDLE */
    DWORD pid = GetCurrentProcessId();
    if (pid < 2 || GetCurrentThreadId() != 1) {
        print(out, "CHILD_FAIL\r\n");
        ExitProcess(1);
    }
    DWORD worker_tid = 0;
    HANDLE thread = CreateThread(0, 2u * 1024u * 1024u, worker, 0, 0, &worker_tid);
    if (thread && thread != INVALID_HANDLE_VALUE) {
        DWORD wait = WaitForSingleObject(thread, INFINITE);
        CloseHandle(thread);
        if (wait == WAIT_OBJECT_0 && worker_tid == 2 && g_worker_tid == 2 &&
            g_worker_pid == pid) {
            print(out, "CHILD_OK\r\n");
            ExitProcess(0);
        }
    }
    print(out, "CHILD_FAIL\r\n");
    ExitProcess(1);
}
