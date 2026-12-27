/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Shakilla contributors
 *
 * Network socket API test: basic socket creation and binding.
 * Requires a QEMU environment with virtio-net device.
 *
 * This test verifies the socket syscall layer without requiring
 * an external server. It tests:
 *   - TCP socket creation
 *   - UDP socket creation
 *   - Socket binding to local ports
 *   - Socket cleanup
 *
 * Build: compile with MinGW-w64, link against kernel32
 */

typedef unsigned int DWORD;
typedef void *HANDLE;
typedef int BOOL;
#define NTAPI __attribute__((stdcall))
#define TRUE 1
#define FALSE 0

/* Socket constants */
#define AF_INET 2
#define SOCK_STREAM 1
#define SOCK_DGRAM 2
#define IPPROTO_TCP 6
#define IPPROTO_UDP 17

/* Win32 socket API from kernel32 */
__declspec(dllimport) int __stdcall socket(int af, int type, int protocol);
__declspec(dllimport) int __stdcall bind(int s, const void *name, int namelen);
__declspec(dllimport) int __stdcall closesocket(int s);

/* Win32 console output */
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) void __stdcall ExitProcess(DWORD);

/*
 * sockaddr_in structure for binding.
 */
struct sockaddr_in {
    unsigned short sin_family;
    unsigned short sin_port;
    unsigned int   sin_addr;
    unsigned char  sin_zero[8];
};

/* Simple string length implementation */
static unsigned int str_len(const char *s) {
    unsigned int len = 0;
    while (s[len]) len++;
    return len;
}

/*
 * Simple print function using WriteFile.
 */
static void print(const char *str) {
    HANDLE h = GetStdHandle((DWORD)-11); /* STD_OUTPUT_HANDLE */
    DWORD written;
    WriteFile(h, str, (DWORD)str_len(str), &written, 0);
}

/*
 * Test TCP socket creation and binding.
 */
static int test_tcp_socket(void) {
    int s;
    int result;
    struct sockaddr_in addr;

    print("[network] Testing TCP socket creation...\n");

    /* Create TCP socket */
    s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (s < 0) {
        print("[network] TCP_CREATE_FAIL\n");
        return -1;
    }

    print("[network] TCP socket created\n");

    /* Bind to localhost:9000 */
    addr.sin_family = AF_INET;
    addr.sin_port = 0x2823; /* 9000 in network byte order (htons(9000) on LE) */
    addr.sin_addr = 0x0100007F; /* 127.0.0.1 in network byte order */
    for (int i = 0; i < 8; i++) addr.sin_zero[i] = 0;

    result = bind(s, (const void *)&addr, sizeof(addr));
    if (result != 0) {
        print("[network] TCP_BIND_FAIL\n");
        closesocket(s);
        return -1;
    }

    print("[network] TCP socket bound to port 9000\n");

    /* Close socket */
    closesocket(s);
    print("[network] TCP socket closed\n");
    return 0;
}

/*
 * Test UDP socket creation.
 */
static int test_udp_socket(void) {
    int s;

    print("[network] Testing UDP socket creation...\n");

    /* Create UDP socket */
    s = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (s < 0) {
        print("[network] UDP_CREATE_FAIL\n");
        return -1;
    }

    print("[network] UDP socket created\n");

    /* Close socket */
    closesocket(s);
    print("[network] UDP socket closed\n");

    return 0;
}

/*
 * Entry point for PE executable.
 */
void entry(void) {
    int ret;

    print("NETWORK_TEST_START\n");

    ret = test_tcp_socket();
    if (ret != 0) {
        print("NETWORK_TEST_FAIL TCP\n");
        ExitProcess(1);
    }

    ret = test_udp_socket();
    if (ret != 0) {
        print("NETWORK_TEST_FAIL UDP\n");
        ExitProcess(1);
    }

    print("NETWORK_TEST_OK\n");
    ExitProcess(0);
}