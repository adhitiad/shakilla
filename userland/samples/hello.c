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
__declspec(dllimport) int __stdcall SwitchToThread(void);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) int __stdcall SetThreadPriority(HANDLE, int);
__declspec(dllimport) HANDLE __stdcall GetCurrentThread(void);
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
#define THREAD_PRIORITY_LOWEST (-2)
#define THREAD_PRIORITY_NORMAL 0
#define THREAD_PRIORITY_HIGHEST 2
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

/* Timer preemption: the worker spins in pure user-mode code until the main
   thread publishes preempt_go, and the main thread spins in pure user-mode
   code until the worker publishes preempt_done. Neither loop makes a syscall,
   so only a timer-driven context switch lets one observe the other.
   Bounded spins keep a failure finite instead of hanging the boot test. */
static volatile unsigned long preempt_go;
static volatile unsigned long preempt_done;

#define PREEMPT_SPIN_LIMIT 100000000UL

static DWORD __stdcall preempt_worker(void *parameter) {
    unsigned long spins = 0;
    (void)parameter;
    while (!preempt_go && spins < PREEMPT_SPIN_LIMIT) {
        spins++;
    }
    if (preempt_go) {
        preempt_done = 1;
    }
    ExitThread(0);
}

/* FPU state: every thread owns its MXCSR rounding mode. The main thread
   re-asserts its mode before every yield, so without per-thread
   FXSAVE/FXRSTOR the worker would observe the main thread's mode when it
   finishes its loop. */
static volatile unsigned long fpu_started;
static volatile unsigned long fpu_stop;
static volatile unsigned long fpu_worker_mode;

#define MXCSR_ROUND_DOWN 0x3F80u /* default 0x1F80 with RC = round down */
#define MXCSR_ROUND_UP 0x5F80u   /* default 0x1F80 with RC = round up */

static unsigned int read_mxcsr(void) {
    unsigned int value;
    __asm__ __volatile__("stmxcsr %0" : "=m"(value));
    return value;
}

static void write_mxcsr(unsigned int value) {
    __asm__ __volatile__("ldmxcsr %0" : : "m"(value));
}

static DWORD __stdcall fpu_worker(void *parameter) {
    unsigned long work = 0;
    (void)parameter;
    write_mxcsr(MXCSR_ROUND_DOWN);
    fpu_started = 1;
    while (!fpu_stop && work < 1000000000UL) {
        work++;
    }
    fpu_worker_mode = read_mxcsr();
    ExitThread(0);
}

static void run_fpu_test(HANDLE out) {
    DWORD tid = 0;
    int i;
    fpu_started = 0;
    fpu_stop = 0;
    fpu_worker_mode = 0;
    HANDLE worker = CreateThread(0, 0, fpu_worker, 0, 0, &tid);
    if (!worker || worker == INVALID_HANDLE_VALUE) {
        print(out, "FPU_FAIL\r\n");
        return;
    }
    for (i = 0; i < 1000 && !fpu_started; i++) {
        SwitchToThread();
    }
    for (i = 0; i < 3; i++) {
        write_mxcsr(MXCSR_ROUND_UP);
        SwitchToThread();
    }
    fpu_stop = 1;
    WaitForSingleObject(worker, INFINITE);
    print(out, fpu_worker_mode == MXCSR_ROUND_DOWN ? "FPU_OK\r\n" : "FPU_FAIL\r\n");
    CloseHandle(worker);
}

/* Concurrent thread stress: create many threads at once, let them run and
   exit across CPUs, wait for all of them, and verify every one completed.
   The elapsed PIT tick count is printed as coarse throughput evidence
   (sub-tick latency measurement belongs to TASK-17). */
#define STRESS_THREADS 16
static volatile unsigned long stress_done[STRESS_THREADS];

static DWORD __stdcall stress_worker(void *parameter) {
    unsigned long long index = (unsigned long long)parameter;
    unsigned long work = 0;
    unsigned long i;
    for (i = 0; i < 200000; i++) {
        work += i ^ (work >> 3);
    }
    stress_done[index] = work ? 1 : 0;
    ExitThread(0);
}

static void print_u64(HANDLE out, unsigned long long value) {
    char buffer[24];
    int index = 23;
    buffer[index] = 0;
    do {
        buffer[--index] = (char)('0' + (value % 10));
        value /= 10;
    } while (value != 0);
    print(out, &buffer[index]);
}

static void run_thread_stress(HANDLE out) {
    HANDLE handles[STRESS_THREADS];
    DWORD tid = 0;
    int i;
    int created = 0;
    LARGE_INTEGER start = 0, end = 0;
    for (i = 0; i < STRESS_THREADS; i++) {
        stress_done[i] = 0;
    }
    QueryPerformanceCounter(&start);
    for (i = 0; i < STRESS_THREADS; i++) {
        handles[i] = CreateThread(0, 0, stress_worker, (void *)(unsigned long long)i, 0, &tid);
        if (!handles[i] || handles[i] == INVALID_HANDLE_VALUE) {
            handles[i] = 0;
            continue;
        }
        created++;
    }
    for (i = 0; i < STRESS_THREADS; i++) {
        if (handles[i]) {
            WaitForSingleObject(handles[i], INFINITE);
            CloseHandle(handles[i]);
        }
    }
    QueryPerformanceCounter(&end);
    int all_done = 1;
    for (i = 0; i < STRESS_THREADS; i++) {
        if (!stress_done[i]) {
            all_done = 0;
        }
    }
    print(out, all_done && created == STRESS_THREADS ? "THREAD_STRESS_OK\r\n" : "THREAD_STRESS_FAIL\r\n");
    print(out, "THREAD_STRESS_TICKS ");
    print_u64(out, (unsigned long long)((end - start) / 100000));
    print(out, "\r\n");
}

/* Priority scheduling: with strict priorities, yielding from a
   high-priority thread must re-select the same thread instead of running a
   lower-priority one. */
static volatile unsigned long prio_spins;
static volatile unsigned long prio_stop;

static DWORD __stdcall prio_worker(void *parameter) {
    (void)parameter;
    while (!prio_stop && prio_spins < 200000000UL) {
        prio_spins++;
    }
    ExitThread(0);
}

static void run_priority_test(HANDLE out) {
    DWORD tid = 0;
    prio_spins = 0;
    prio_stop = 0;
    HANDLE worker = CreateThread(0, 0, prio_worker, 0, 0, &tid);
    if (!worker || worker == INVALID_HANDLE_VALUE) {
        print(out, "PRIORITY_FAIL\r\n");
        return;
    }
    int low_ok = SetThreadPriority(worker, THREAD_PRIORITY_LOWEST);
    int high_ok = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    unsigned long before = prio_spins;
    SwitchToThread(); /* must keep running the higher-priority main thread */
    unsigned long after = prio_spins;
    prio_stop = 1;
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL);
    WaitForSingleObject(worker, INFINITE);
    CloseHandle(worker);
    if (low_ok && high_ok && after == before) {
        print(out, "PRIORITY_OK\r\n");
    } else {
        print(out, "PRIORITY_FAIL\r\n");
    }
}

static void run_preempt_test(HANDLE out) {
    DWORD tid = 0;
    preempt_go = 0;
    preempt_done = 0;
    HANDLE worker = CreateThread(0, 0, preempt_worker, 0, 0, &tid);
    if (!worker || worker == INVALID_HANDLE_VALUE) {
        print(out, "PREEMPT_FAIL\r\n");
        return;
    }
    preempt_go = 1; /* user-mode store: no syscall boundary */
    unsigned long spins = 0;
    while (!preempt_done && spins < PREEMPT_SPIN_LIMIT) {
        spins++;
    }
    print(out, preempt_done ? "PREEMPT_OK\r\n" : "PREEMPT_FAIL\r\n");
    WaitForSingleObject(worker, INFINITE);
    CloseHandle(worker);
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

    /* Same parameter as the first thread: this run only checks resume/wait,
       and a different value would print a misleading THREAD_PARAM_BAD. */
    HANDLE suspended = CreateThread(0, 0, thread_proc, (void *)0x5A, CREATE_SUSPENDED, &tid);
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

    run_preempt_test(out);
    run_fpu_test(out);
    run_priority_test(out);
    run_thread_stress(out);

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
