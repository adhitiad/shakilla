/*
 * FPU context isolation test, linked into hello.exe.
 *
 * Every thread owns its MXCSR rounding mode and x87 control word. Workers run
 * concurrently across CPUs; the main thread re-asserts its own mode before
 * every yield, so without per-thread FXSAVE/FXRSTOR a worker would observe the
 * main thread's mode when it finishes its loop.
 *
 * Kept in its own translation unit so hello.c stays under the 500-line limit.
 */
typedef unsigned int DWORD;
typedef void *HANDLE;

#define INVALID_HANDLE_VALUE ((HANDLE)-1)

__declspec(dllimport) HANDLE __stdcall CreateThread(void *, unsigned long,
                                                   DWORD(__stdcall *)(void *),
                                                   void *, DWORD, DWORD *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall SwitchToThread(void);
__declspec(dllimport) void __stdcall ExitThread(DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD,
                                             DWORD *, void *);

#define INFINITE 0xFFFFFFFFu

#define FPU_WORKERS 4
static volatile unsigned long fpu_stop;
static volatile unsigned long fpu_ready[FPU_WORKERS];
static volatile unsigned int fpu_worker_mxcsr[FPU_WORKERS];
static volatile unsigned short fpu_worker_cw[FPU_WORKERS];

#define MXCSR_ROUND_DOWN 0x3F80u /* default 0x1F80 with RC = round down */
#define MXCSR_ROUND_UP 0x5F80u   /* default 0x1F80 with RC = round up */
#define MXCSR_RC_MASK 0x6000u
#define FPU_CW_ROUND_DOWN 0x077Fu /* default 0x037F with RC = round down */
#define FPU_CW_ROUND_UP 0x0B7Fu   /* default 0x037F with RC = round up */
#define FPU_CW_RC_MASK 0x0C00u

static void print(HANDLE out, const char *text) {
    DWORD written = 0;
    DWORD length = 0;
    while (text[length]) {
        length++;
    }
    WriteFile(out, text, length, &written, 0);
}

static unsigned int read_mxcsr(void) {
    unsigned int value;
    __asm__ __volatile__("stmxcsr %0" : "=m"(value));
    return value;
}

static void write_mxcsr(unsigned int value) {
    __asm__ __volatile__("ldmxcsr %0" : : "m"(value));
}

static unsigned short read_cw(void) {
    unsigned short value;
    __asm__ __volatile__("fnstcw %0" : "=m"(value));
    return value;
}

static void write_cw(unsigned short value) {
    __asm__ __volatile__("fldcw %0" : : "m"(value));
}

static DWORD __stdcall fpu_worker(void *parameter) {
    unsigned long work = 0;
    unsigned long long index = (unsigned long long)parameter;
    int down = (index & 1) == 0;
    write_mxcsr(down ? MXCSR_ROUND_DOWN : MXCSR_ROUND_UP);
    write_cw(down ? FPU_CW_ROUND_DOWN : FPU_CW_ROUND_UP);
    fpu_ready[index] = 1;
    while (!fpu_stop && work < 100000000UL) {
        work++;
    }
    fpu_worker_mxcsr[index] = read_mxcsr();
    fpu_worker_cw[index] = read_cw();
    ExitThread(0);
}

void run_fpu_test(HANDLE out) {
    HANDLE workers[FPU_WORKERS];
    DWORD tids[FPU_WORKERS];
    int i;
    int ok = 1;
    fpu_stop = 0;
    for (i = 0; i < FPU_WORKERS; i++) {
        fpu_ready[i] = 0;
        fpu_worker_mxcsr[i] = 0;
        fpu_worker_cw[i] = 0;
        workers[i] = CreateThread(0, 0, fpu_worker, (void *)(unsigned long long)i, 0, &tids[i]);
        if (!workers[i] || workers[i] == INVALID_HANDLE_VALUE) {
            ok = 0;
        }
    }
    for (i = 0; i < 2000; i++) {
        int started = 1;
        int j;
        for (j = 0; j < FPU_WORKERS; j++) {
            if (!fpu_ready[j]) {
                started = 0;
            }
        }
        if (started) {
            break;
        }
        SwitchToThread();
    }
    for (i = 0; i < FPU_WORKERS; i++) {
        if (!fpu_ready[i]) {
            ok = 0;
        }
    }
    for (i = 0; i < 6; i++) {
        write_mxcsr(MXCSR_ROUND_UP);
        write_cw(FPU_CW_ROUND_UP);
        SwitchToThread();
    }
    fpu_stop = 1;
    for (i = 0; i < FPU_WORKERS; i++) {
        if (workers[i] && workers[i] != INVALID_HANDLE_VALUE) {
            WaitForSingleObject(workers[i], INFINITE);
            CloseHandle(workers[i]);
        }
    }
    for (i = 0; i < FPU_WORKERS; i++) {
        unsigned int expected_mxcsr = (i & 1) ? MXCSR_ROUND_UP : MXCSR_ROUND_DOWN;
        unsigned short expected_cw = (i & 1) ? FPU_CW_ROUND_UP : FPU_CW_ROUND_DOWN;
        if ((fpu_worker_mxcsr[i] & MXCSR_RC_MASK) != (expected_mxcsr & MXCSR_RC_MASK) ||
            (fpu_worker_cw[i] & FPU_CW_RC_MASK) != (expected_cw & FPU_CW_RC_MASK)) {
            ok = 0;
        }
    }
    /* After joining every worker the main thread must still own its state. */
    if ((read_mxcsr() & MXCSR_RC_MASK) != (MXCSR_ROUND_UP & MXCSR_RC_MASK) ||
        (read_cw() & FPU_CW_RC_MASK) != (FPU_CW_ROUND_UP & FPU_CW_RC_MASK)) {
        ok = 0;
    }
    print(out, ok ? "FPU_OK\r\n" : "FPU_FAIL\r\n");
}
