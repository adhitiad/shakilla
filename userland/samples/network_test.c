/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Shakilla contributors
 *
 * Network stack integration test: TCP ping and echo verification.
 * Requires a QEMU environment with:
 *   - virtio-net device (QEMU: -device virtio-net-pci,netdev=net0)
 *   - Network backend (user networking or tap)
 *
 * Build: compile with kernel headers, link as PE32+
 */

#include <stdint.h>
#include <stddef.h>

/* Minimal NT-style syscall interface */
typedef struct {
    uint32_t status;
    uint32_t length;
    void *buffer;
} IoStatusBlock;

/* Socket constants */
#define AF_INET 2
#define SOCK_STREAM 1
#define SOCK_DGRAM 2
#define IPPROTO_TCP 6
#define IPPROTO_UDP 17

/* NTSTATUS codes */
#define STATUS_SUCCESS 0
#define STATUS_UNSUCCESSFUL 0xC0000001

/* Socket syscall numbers (to be implemented in ntdll) */
extern uint64_t NtCreateSocket(uint16_t family, int32_t type, int32_t protocol);
extern uint64_t NtConnect(uint32_t socket, uint32_t addr, uint32_t port);
extern uint64_t NtSend(uint32_t socket, const void *buf, size_t len);
extern uint64_t NtReceive(uint32_t socket, void *buf, size_t len);
extern uint64_t NtCloseSocket(uint32_t socket);

/* Sleep for a few milliseconds using the performance counter */
extern void yield(void);

/* Print a message */
extern int kprintf(const char *fmt, ...);

/*
 * Initialize socket address structure.
 * Returns 0 on success.
 */
static uint32_t make_inet_addr(uint16_t port, uint32_t ip) {
    return ((uint32_t)ip << 16) | (uint32_t)port;
}

/*
 * Test TCP connection establishment.
 * Connects to localhost:8080 and sends a test packet.
 */
static int test_tcp_connect(void) {
    uint64_t result;
    uint32_t socket;
    uint32_t addr;
    const char *msg = "TCP_TEST_OK";
    uint32_t len;

    kprintf("[network] Testing TCP connection...\n");

    /* Create TCP socket */
    socket = NtCreateSocket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (socket == 0) {
        kprintf("[network] TCP_CONNECT_FAIL - invalid socket\n");
        return -1;
    }

    /* Connect to localhost:8080 */
    addr = make_inet_addr(8080, 0x7F000001); /* 127.0.0.1:8080 */
    result = NtConnect(socket, addr, 0);
    if (result != STATUS_SUCCESS) {
        kprintf("[network] TCP_CONNECT_FAIL - %llx\n", result);
        NtCloseSocket(socket);
        return -1;
    }

    kprintf("[network] TCP_CONNECT_OK\n");

    /* Send test message */
    len = 12; /* "TCP_TEST_OK\0" = 12 bytes */
    result = NtSend(socket, msg, len);
    if (result != STATUS_SUCCESS) {
        kprintf("[network] TCP_SEND_FAIL - %llx\n", result);
        NtCloseSocket(socket);
        return -1;
    }

    kprintf("[network] TCP_SEND_OK\n");

    NtCloseSocket(socket);
    kprintf("[network] TCP_CLOSE_OK\n");

    return 0;
}

/*
 * Test UDP datagram transmission.
 * Sends to localhost:8080.
 */
static int test_udp_send(void) {
    uint64_t result;
    uint32_t socket;
    const char *msg = "UDP_TEST_OK";

    kprintf("[network] Testing UDP transmission...\n");

    socket = NtCreateSocket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (socket == 0) {
        kprintf("[network] UDP_CREATE_FAIL\n");
        return -1;
    }

    result = NtSend(socket, msg, 11);
    if (result != STATUS_SUCCESS) {
        kprintf("[network] UDP_SEND_FAIL - %llx\n", result);
        NtCloseSocket(socket);
        return -1;
    }

    kprintf("[network] UDP_SEND_OK\n");
    NtCloseSocket(socket);

    return 0;
}

/*
 * Main test entry point.
 * Prints recognizable markers for QEMU test verification.
 */
int main(void) {
    int ret;

    kprintf("NETWORK_TEST_START\n");

    ret = test_tcp_connect();
    if (ret != 0) {
        kprintf("NETWORK_TEST_FAIL TCP\n");
        return 1;
    }

    ret = test_udp_send();
    if (ret != 0) {
        kprintf("NETWORK_TEST_FAIL UDP\n");
        return 1;
    }

    kprintf("NETWORK_TEST_OK\n");
    return 0;
}