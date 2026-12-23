/*
 * Multi-core scaling measurement, linked into hello.exe.
 *
 * Runs a fixed CPU-bound workload and a fixed memory-copy workload with
 * 1, 2 and 4 worker threads and prints the elapsed TSC cycles for each
 * configuration. The ratio between the 1-worker and N-worker numbers shows
 * how the scheduler scales on the current QEMU -smp configuration; it is
 * evidence, not a pass/fail threshold, because QEMU TCG timing is not
 * representative of physical hardware.
 *
 * Every worker also verifies its own result (checksum or copied bytes), so
 * SMP_SCALE_OK means the work actually ran correctly in parallel, not just
 * that the clock advanced.
 *
 * Kept in its own translation unit so hello.c stays under the 500-line limit.
 */
typedef unsigned int DWORD;
typedef void *HANDLE;

#define INVALID_HANDLE_VALUE ((HANDLE)-1)
#define INFINITE 0xFFFFFFFFu

__declspec(dllimport) HANDLE __stdcall CreateThread(void *, unsigned long,
                                                   DWORD(__stdcall *)(void *),
                                                   void *, DWORD, DWORD *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) void __stdcall ExitThread(DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD,
                                             DWORD *, void *);

#define SCALE_WORKERS 4
#define COMPUTE_ITERATIONS 2000000UL
#define COPY_BYTES 32768
#define COPY_ROUNDS 100

static volatile unsigned long scale_done[SCALE_WORKERS];
static volatile unsigned long long scale_checksum[SCALE_WORKERS];
/* Volatile so the byte loop stays a byte loop: GCC otherwise recognizes the
   copy idiom and emits a call to memcpy, which the freestanding sample does
   not link against. */
static volatile unsigned char copy_source[COPY_BYTES];
static volatile unsigned char copy_target[SCALE_WORKERS][COPY_BYTES];

static void print(HANDLE out, const char *text) {
    DWORD written = 0;
    DWORD length = 0;
    while (text[length]) {
        length++;
    }
    WriteFile(out, text, length, &written, 0);
}

static void print_u64(HANDLE out, unsigned long long value) {
    char buffer[21];
    int position = 20;
    buffer[position] = 0;
    if (value == 0) {
        buffer[--position] = '0';
    }
    while (value > 0) {
        buffer[--position] = (char)('0' + (value % 10));
        value /= 10;
    }
    print(out, &buffer[position]);
}

static void print_pair(HANDLE out, const char *label, unsigned long long value) {
    print(out, label);
    print_u64(out, value);
}

static unsigned long long read_tsc(void) {
    unsigned int low;
    unsigned int high;
    __asm__ __volatile__("lfence; rdtsc" : "=a"(low), "=d"(high) :: "memory");
    return ((unsigned long long)high << 32) | low;
}

static DWORD __stdcall compute_worker(void *parameter) {
    unsigned long long index = (unsigned long long)parameter;
    unsigned long long value = 0x9E3779B97F4A7C15ULL ^ index;
    unsigned long i;
    for (i = 0; i < COMPUTE_ITERATIONS; i++) {
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
    }
    scale_checksum[index] = value;
    scale_done[index] = 1;
    ExitThread(0);
}

static DWORD __stdcall copy_worker(void *parameter) {
    unsigned long long index = (unsigned long long)parameter;
    volatile unsigned char *target = copy_target[index];
    unsigned long round;
    unsigned long i;
    for (round = 0; round < COPY_ROUNDS; round++) {
        for (i = 0; i < COPY_BYTES; i++) {
            target[i] = copy_source[i];
        }
    }
    scale_checksum[index] = target[0] + target[COPY_BYTES - 1];
    scale_done[index] = 1;
    ExitThread(0);
}

/* Run one configuration and return elapsed cycles (0 on failure). */
static unsigned long long run_config(int workers, int copy) {
    HANDLE handles[SCALE_WORKERS];
    DWORD tids[SCALE_WORKERS];
    unsigned long long start;
    unsigned long long end;
    int failed = 0;
    int i;
    for (i = 0; i < workers; i++) {
        scale_done[i] = 0;
        scale_checksum[i] = 0;
    }
    start = read_tsc();
    for (i = 0; i < workers; i++) {
        handles[i] = CreateThread(0, 0, copy ? copy_worker : compute_worker,
                                  (void *)(unsigned long long)i, 0, &tids[i]);
    }
    /* Join whatever was created, even on a partial failure, so no worker
       from this configuration can outlive it and corrupt the next one. */
    for (i = 0; i < workers; i++) {
        if (!handles[i] || handles[i] == INVALID_HANDLE_VALUE) {
            failed = 1;
            continue;
        }
        WaitForSingleObject(handles[i], INFINITE);
        CloseHandle(handles[i]);
    }
    end = read_tsc();
    if (failed) {
        return 0;
    }
    for (i = 0; i < workers; i++) {
        if (!scale_done[i]) {
            return 0;
        }
        if (copy) {
            unsigned long j;
            for (j = 0; j < COPY_BYTES; j++) {
                if (copy_target[i][j] != copy_source[j]) {
                    return 0;
                }
            }
        } else if (scale_checksum[i] == 0) {
            return 0;
        }
    }
    return end - start;
}

void run_smp_scale_test(HANDLE out) {
    unsigned long long compute[3];
    unsigned long long copy[3];
    int i;
    int ok = 1;
    for (i = 0; i < COPY_BYTES; i++) {
        copy_source[i] = (unsigned char)(i * 31 + 7);
    }
    compute[0] = run_config(1, 0);
    compute[1] = run_config(2, 0);
    compute[2] = run_config(4, 0);
    copy[0] = run_config(1, 1);
    copy[1] = run_config(2, 1);
    copy[2] = run_config(4, 1);
    for (i = 0; i < 3; i++) {
        if (compute[i] == 0 || copy[i] == 0) {
            ok = 0;
        }
    }
    print(out, "SMP_SCALE compute");
    print_pair(out, " 1=", compute[0]);
    print_pair(out, " 2=", compute[1]);
    print_pair(out, " 4=", compute[2]);
    print(out, "\r\nSMP_SCALE copy");
    print_pair(out, " 1=", copy[0]);
    print_pair(out, " 2=", copy[1]);
    print_pair(out, " 4=", copy[2]);
    print(out, "\r\n");
    print(out, ok ? "SMP_SCALE_OK\r\n" : "SMP_SCALE_FAIL\r\n");
}
