/*
 * Shared declarations for the TASK-03 Windows-compatibility conformance
 * suite. conformance.c (framework + non-file checks) and conformance_fs.c
 * (initramfs + writable-file checks) are linked into Apps/hello.exe
 * together with hello.c. The symbols here are suite-internal; nothing else
 * in the image uses them.
 *
 * Every check asserts the behavior documented in
 * docs/public/api-reference.md, including the deviations from real Windows
 * that the matrix flags. K1/K2/K3 fixed the wait/lifecycle defects; TASK-06
 * added cross-process thread handles, suspended-child resume, process-handle
 * multi-object waits, close-during-wait and zombie reclamation (see
 * conformance_proc.c).
 */
#ifndef SHAKILLA_CONFORMANCE_H
#define SHAKILLA_CONFORMANCE_H

typedef unsigned int DWORD;
typedef void *HANDLE;
typedef void *LPVOID;
typedef long long LARGE_INTEGER;
typedef unsigned short WCHAR;
typedef int BOOL;

#define NTAPI __attribute__((stdcall))
#define TRUE 1
#define FALSE 0

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall WriteConsoleA(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) DWORD __stdcall GetLastError(void);
__declspec(dllimport) void __stdcall SetLastError(DWORD);
__declspec(dllimport) LPVOID __stdcall VirtualAlloc(LPVOID, unsigned long long, DWORD, DWORD);
__declspec(dllimport) int __stdcall VirtualFree(LPVOID, unsigned long long, DWORD);
__declspec(dllimport) HANDLE __stdcall CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
__declspec(dllimport) int __stdcall ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall GetFileSizeEx(HANDLE, LARGE_INTEGER *);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, unsigned long, DWORD(NTAPI *)(void *), void *, DWORD, DWORD *);
__declspec(dllimport) void __stdcall ExitThread(DWORD);
__declspec(dllimport) DWORD __stdcall ResumeThread(HANDLE);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) DWORD __stdcall WaitForMultipleObjects(DWORD, const HANDLE *, BOOL, DWORD);
__declspec(dllimport) int __stdcall SwitchToThread(void);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) HANDLE __stdcall CreateEventA(void *, int, int, const char *);
__declspec(dllimport) HANDLE __stdcall CreateEventW(void *, int, int, const WCHAR *);
__declspec(dllimport) int __stdcall SetEvent(HANDLE);
__declspec(dllimport) int __stdcall ResetEvent(HANDLE);
__declspec(dllimport) int __stdcall TerminateProcess(HANDLE, DWORD);

/* Win32 PROCESS_INFORMATION layout (24 bytes on x64), filled by
   CreateProcessA. Both hProcess and hThread are valid in the caller's own
   handle table (TASK-06 cross-process thread handle) and are waitable and
   resumable from the parent. */
typedef struct {
    void *h_process;
    void *h_thread;
    unsigned int process_id;
    unsigned int thread_id;
} PROCESS_INFORMATION;

__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *,
                                                   int, DWORD, void *, const char *,
                                                   void *, PROCESS_INFORMATION *);
__declspec(dllimport) HANDLE __stdcall GetCurrentProcess(void);
__declspec(dllimport) HANDLE __stdcall GetCurrentThread(void);

/* Socket surface: kernel32 pass-throughs over the NT socket syscalls. These
   return raw NTSTATUS, not Win32 errors (documented deviation), so checks
   assert status values directly instead of using expect_false. */
__declspec(dllimport) int __stdcall socket(int, int, int);
__declspec(dllimport) int __stdcall send(int, const void *, int);
__declspec(dllimport) int __stdcall recv(int, void *, int);
__declspec(dllimport) int __stdcall closesocket(int);

/* Raw NTSTATUS values the socket pass-throughs return on failure. */
#define NT_STATUS_ACCESS_VIOLATION (-1073741819) /* 0xC0000005 */
#define NT_STATUS_INVALID_PARAMETER (-1073741811) /* 0xC000000D */
__declspec(dllimport) DWORD __stdcall TlsAlloc(void);
__declspec(dllimport) int __stdcall TlsFree(DWORD);
__declspec(dllimport) int __stdcall TlsSetValue(DWORD, void *);
__declspec(dllimport) void *__stdcall TlsGetValue(DWORD);
__declspec(dllimport) int __stdcall QueryPerformanceCounter(LARGE_INTEGER *);

#define GENERIC_READ 0x80000000u
#define GENERIC_WRITE 0x40000000u
#define FILE_SHARE_READ 1u
#define CREATE_NEW 1u
#define CREATE_ALWAYS 2u
#define OPEN_EXISTING 3u
#define OPEN_ALWAYS 4u
#define FILE_ATTRIBUTE_NORMAL 0x80u
#define CREATE_SUSPENDED 0x00000004u
#define INVALID_HANDLE_VALUE ((HANDLE)-1)
#define INFINITE 0xFFFFFFFFu
#define WAIT_OBJECT_0 0u
#define WAIT_TIMEOUT 258u
#define WAIT_FAILED 0xFFFFFFFFu
/* Handle value that no kernel table can hold during the test run. */
#define BAD_HANDLE ((HANDLE)0x999)

/* Documented Win32 error codes produced by the NTSTATUS translation in
   crates/wincompat/kernel32/src/lib.rs. */
#define ERR_SUCCESS 0u
#define ERR_ACCESS_DENIED 5u
#define ERR_INVALID_HANDLE 6u
#define ERR_NOT_SUPPORTED 50u
#define ERR_INVALID_NAME 123u
#define ERR_INVALID_PARAMETER 87u
#define ERR_MR_MID_NOT_FOUND 317u
#define ERR_FILENAME_EXCED_RANGE 206u
#define ERR_NOACCESS 998u
#define ERR_INVALID_ADDRESS 487u

/* Framework state and helpers (conformance.c). */
extern HANDLE g_out;
extern DWORD g_failures;
void print(const char *s);
void print_dec(DWORD v);
void fail(const char *name);
void fail_err(const char *name, DWORD got, DWORD want);
void expect_true(const char *name, int got);
void expect_false(const char *name, int got, DWORD want_error);
void expect_alloc_fail(const char *name, LPVOID got, DWORD err, DWORD want_error);

/* Suite entry points. */
void run_conformance(HANDLE stdout_handle);
void check_conformance_files(void);
void check_conformance_net(void);
void check_conformance_vol(void);
void check_conformance_proc(void);
void check_conformance_memory(void);

#endif /* SHAKILLA_CONFORMANCE_H */
