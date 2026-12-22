/*
 * Genuine PE32+ sample exercising the milestone 0 Win32/NT surface in ring 3.
 * Built by xtask with MinGW-w64 gcc (no CRT) and placed in the initramfs as
 * Apps/hello.exe.
 *
 * Includes a TLS callback (placed in .CRT$XLB) that runs before entry point,
 * verifying Shakilla's TLS directory processing.
 */
typedef unsigned int DWORD;
typedef void *HANDLE;
typedef void *LPVOID;
typedef long long LARGE_INTEGER;
typedef unsigned short WCHAR;
typedef int BOOL;
typedef void VOID;
typedef void *PVOID;
#define NTAPI __attribute__((stdcall))
#define TRUE 1
#define FALSE 0

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) void __stdcall ExitProcess(DWORD);
__declspec(dllimport) LPVOID __stdcall VirtualAlloc(LPVOID, unsigned long long, DWORD, DWORD);
__declspec(dllimport) int __stdcall VirtualFree(LPVOID, unsigned long long, DWORD);
__declspec(dllimport) WCHAR * __stdcall GetCommandLineW(void);
__declspec(dllimport) int __stdcall QueryPerformanceCounter(LARGE_INTEGER *);
__declspec(dllimport) DWORD __stdcall GetCurrentProcessId(void);
__declspec(dllimport) DWORD __stdcall GetCurrentThreadId(void);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, unsigned long, DWORD (__stdcall *)(void *), void *, DWORD, DWORD *);
__declspec(dllimport) DWORD __stdcall CreateProcessA(const char *, char *, int, int, int, int, int, const char *, int, int);
__declspec(dllimport) DWORD __stdcall ResumeThread(HANDLE);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) DWORD __stdcall WaitForMultipleObjects(DWORD, const HANDLE *, BOOL, DWORD);
__declspec(dllimport) void __stdcall ExitThread(DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) HANDLE __stdcall CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
__declspec(dllimport) int __stdcall ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
__declspec(dllimport) DWORD __stdcall GetLastError(void);
__declspec(dllimport) HANDLE __stdcall CreateEventA(void *, int, int, const char *);
__declspec(dllimport) int __stdcall SetEvent(HANDLE);
__declspec(dllimport) DWORD __stdcall TlsAlloc(void);
__declspec(dllimport) int __stdcall TlsFree(DWORD);
__declspec(dllimport) int __stdcall TlsSetValue(DWORD, void *);
__declspec(dllimport) void * __stdcall TlsGetValue(DWORD);

/* TASK-03 conformance suite, implemented in conformance.c and linked into
   the same image. Prints CONFORM_ALL_OK when every documented behavior
   check passes, otherwise CONFORM_FAIL lines. */
void run_conformance(void *stdout_handle);

#define GENERIC_READ 0x80000000u
#define FILE_SHARE_READ 1u
#define OPEN_EXISTING 3u
#define FILE_ATTRIBUTE_NORMAL 0x80u
#define INFINITE 0xFFFFFFFFu
#define WAIT_OBJECT_0 0u
#define INVALID_HANDLE_VALUE ((HANDLE)-1)
#define CREATE_SUSPENDED 0x00000004u
#define TRUE 1
#define FALSE 0

static void print(HANDLE out, const char *s) {
    DWORD n = 0, len = 0;
    while (s[len]) len++;
    WriteFile(out, s, len, &n, 0);
}

/* TLS callback: runs before entry point via PE TLS directory */
VOID NTAPI TlsCallback(PVOID DllHandle, DWORD Reason, PVOID Reserved) {
    HANDLE out = GetStdHandle((DWORD)-11);
    const char *msg = "TLS_CALLBACK_OK\r\n";
    DWORD len = 0;
    while (msg[len]) len++;
    WriteFile(out, msg, len, &len, 0);
}

__attribute__((section(".CRT$XLB")))
__attribute__((used))
VOID (NTAPI *p_tls_callback)(PVOID, DWORD, PVOID) = TlsCallback;

static DWORD __stdcall thread_proc(void *parameter) {
    HANDLE out = GetStdHandle((DWORD)-11);
    print(out, "THREAD_OK\r\n");
    if (parameter != (void *)0x5A) {
        print(out, "THREAD_PARAM_BAD\r\n");
    }
    ExitThread(0);
}

static DWORD __stdcall event_thread(void *parameter) {
    if (parameter) {
        SetEvent((HANDLE)parameter);
    }
    ExitThread(0);
}

void entry(void) {
    HANDLE out = GetStdHandle((DWORD)-11); /* STD_OUTPUT_HANDLE */
    print(out, "HELLO_PE_OK\r\n");

    WCHAR *cmd = GetCommandLineW();
    if (cmd && cmd[0] == 'h' && cmd[1] == 'e' && cmd[2] == 'l' &&
        cmd[3] == 'l' && cmd[4] == 'o' && cmd[5] == '.') {
        print(out, "CMDLINE_OK\r\n");
    }

    unsigned char *p = (unsigned char *)VirtualAlloc(0, 8192, 0x3000, 0x04);
    if (p) {
        p[0] = 0x5A;
        p[8191] = 0xA5;
        if (p[0] == 0x5A && p[8191] == 0xA5) {
            print(out, "VALLOC_OK\r\n");
        } else {
            print(out, "VALLOC_FAIL\r\n");
        }
        if (VirtualFree(p, 0, 0x8000)) {
            print(out, "VFREE_OK\r\n");
        } else {
            print(out, "VFREE_FAIL\r\n");
        }
    } else {
        print(out, "VALLOC_NULL\r\n");
    }

    LARGE_INTEGER li = 0;
    if (QueryPerformanceCounter(&li)) {
        print(out, "QPC_OK\r\n");
    }
    if (GetCurrentProcessId() == 1 && GetCurrentThreadId() == 1) {
        print(out, "IDS_OK\r\n");
    }

    DWORD tid = 0;
    HANDLE thread = CreateThread(0, 0, thread_proc, (void *)0x5A, 0, &tid);
    if (thread && thread != INVALID_HANDLE_VALUE) {
        if (WaitForSingleObject(thread, INFINITE) == WAIT_OBJECT_0) {
            print(out, "THREAD_WAIT_OK\r\n");
        }
        CloseHandle(thread);
    }

    HANDLE file = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_READ,
                              FILE_SHARE_READ, 0, OPEN_EXISTING,
                              FILE_ATTRIBUTE_NORMAL, 0);
    if (file && file != INVALID_HANDLE_VALUE) {
        print(out, "FS_OPEN_OK\r\n");
        char buffer[64];
        DWORD read = 0;
        if (ReadFile(file, buffer, sizeof(buffer) - 1, &read, 0)) {
            if (read == 16) {
                buffer[read] = 0;
                print(out, "FS_READ_OK\r\n");
            } else {
                print(out, "FS_READ_LEN\r\n");
            }
        } else {
            print(out, "FS_READ_FAIL\r\n");
        }
        CloseHandle(file);
    } else {
        print(out, "FS_OPEN_FAIL\r\n");
    }

    HANDLE event = CreateEventA(0, 1, 0, 0);
    if (event) {
        DWORD tid = 0;
        HANDLE waiter = CreateThread(0, 0, event_thread, (void *)event, 0, &tid);
        if (waiter && WaitForSingleObject(event, INFINITE) == WAIT_OBJECT_0) {
            print(out, "EVENT_OK\r\n");
        }
        if (waiter) CloseHandle(waiter);
        CloseHandle(event);
    }

    DWORD tls_slot = TlsAlloc();
    if (tls_slot != 0xFFFFFFFF) {
        if (TlsSetValue(tls_slot, (void *)0x1234) &&
            TlsGetValue(tls_slot) == (void *)0x1234) {
            print(out, "TLS_OK\r\n");
        }
        TlsFree(tls_slot);
    }

    HANDLE suspended = CreateThread(0, 0, thread_proc, (void *)0x5B, CREATE_SUSPENDED, &tid);
    if (suspended && suspended != INVALID_HANDLE_VALUE) {
        if (ResumeThread(suspended) != 0xFFFFFFFF) {
            if (WaitForSingleObject(suspended, INFINITE) == WAIT_OBJECT_0) {
                print(out, "RESUME_THREAD_OK\r\n");
            }
        }
        CloseHandle(suspended);
    }

    HANDLE ev1 = CreateEventA(0, 1, 0, 0);
    HANDLE ev2 = CreateEventA(0, 1, 0, 0);
    HANDLE ev_handles[2] = { ev1, ev2 };
    if (ev1 && ev2) {
        SetEvent(ev1);
        SetEvent(ev2);
        /* Already-signaled handles: the kernel must return WAIT_OBJECT_0
           without blocking. Blocking multi-object waits remain a known
           defect owned by TASK-06 and are not exercised here. */
        DWORD wmo = WaitForMultipleObjects(2, ev_handles, TRUE, INFINITE);
        if (wmo == WAIT_OBJECT_0) {
            print(out, "WAIT_MULTI_OK\r\n");
        } else {
            print(out, "WAIT_MULTI_FAIL\r\n");
        }
        CloseHandle(ev1);
        CloseHandle(ev2);
    }

    run_conformance(out);

    HANDLE in = GetStdHandle((DWORD)-10); /* STD_INPUT_HANDLE */
    print(out, "STDIN_READY\r\n");
    char key = 0;
    DWORD got = 0;
    if (ReadFile(in, &key, 1, &got, 0) && got == 1 && (key == 'h' || key == 'H')) {
        print(out, "STDIN_OK\r\n");
    } else {
        print(out, "STDIN_FAIL\r\n");
    }
    ExitProcess(0);
}
