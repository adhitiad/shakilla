/*
 * Simple child process sample for CreateProcess testing.
 * Built by xtask with MinGW-w64 gcc (no CRT) and placed in the initramfs as
 * Apps/child.exe.
 */
typedef unsigned int DWORD;
typedef void *HANDLE;
typedef void *LPVOID;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) void __stdcall ExitProcess(DWORD);

#define GENERIC_READ 0x80000000u
#define INVALID_HANDLE_VALUE ((HANDLE)-1)

static void print(HANDLE out, const char *s) {
    DWORD n = 0, len = 0;
    while (s[len]) len++;
    WriteFile(out, s, len, &n, 0);
}

void entry(void) {
    HANDLE out = GetStdHandle((DWORD)-11); /* STD_OUTPUT_HANDLE */
    print(out, "CHILD_OK\r\n");
    ExitProcess(0);
}
