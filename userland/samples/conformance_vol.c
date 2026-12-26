/*
 * Block-backed volume conformance checks (audit 2026-12-26, findings 3 and
 * 15): the FAT12 multi-cluster write path and the volume slot lifecycle.
 * Linked into Apps/hello.exe; called from check_conformance_files in
 * conformance_fs.c before the disk-full check so the volume still has free
 * clusters. Both checks also pass through the in-memory fallback when no
 * disk is attached (content-level verification either way).
 */
#include "conformance.h"

/* Multi-cluster write through the FAT volume: a 4 KiB file spans 8 clusters
   at 512 B/cluster, so the FAT12 odd-cluster write path runs on every link.
   Before the odd-cluster mask fix the chain corruption made the write fail
   (STATUS_IO_ERROR) or the read-back return the wrong bytes. Prints
   FAT_MULTICLUSTER_OK on success. */
static void check_fat_multicluster(void) {
    const char *path = "C:\\Shakilla\\Conformance\\multicluster.bin";
    static char buf[4096];
    static char back[4096];
    for (int i = 0; i < 4096; i++) buf[i] = (char)(0x30 + (i & 0x0F));
    DWORD failures_before = g_failures;

    HANDLE f = CreateFileA(path, GENERIC_WRITE, FILE_SHARE_READ, 0,
                           CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        fail("multicluster_create");
        return;
    }
    DWORD n = 0;
    if (!WriteFile(f, buf, sizeof(buf), &n, 0) || n != sizeof(buf)) {
        fail("multicluster_write");
        CloseHandle(f);
        return;
    }
    CloseHandle(f);

    HANDLE r = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0,
                           OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (r == INVALID_HANDLE_VALUE) {
        fail("multicluster_reopen");
        return;
    }
    DWORD got = 0;
    if (!ReadFile(r, back, sizeof(back), &got, 0) || got != sizeof(back)) {
        fail("multicluster_read_length");
        CloseHandle(r);
        return;
    }
    for (int i = 0; i < 4096; i++) {
        if (back[i] != buf[i]) {
            fail("multicluster_content");
            CloseHandle(r);
            return;
        }
    }
    CloseHandle(r);
    if (g_failures == failures_before) {
        print("FAT_MULTICLUSTER_OK\r\n");
    }
}

/* Volume slot lifecycle: two files open at once, one closed, the other must
   still resolve to its own data; then a create+close churn loop must keep
   every file readable. This is the regression guard for the unbounded
   volume_files growth (audit finding 15): closing a handle must free its
   slot without shifting the slots other open handles name. */
static void check_volume_slot_reuse(void) {
    static char buf[8];
    HANDLE a = CreateFileA("C:\\Shakilla\\Conformance\\slot_a.txt",
                           GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL, 0);
    HANDLE b = CreateFileA("C:\\Shakilla\\Conformance\\slot_b.txt",
                           GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL, 0);
    if (a == INVALID_HANDLE_VALUE || b == INVALID_HANDLE_VALUE) {
        fail("slot_open");
        if (a != INVALID_HANDLE_VALUE) CloseHandle(a);
        if (b != INVALID_HANDLE_VALUE) CloseHandle(b);
        return;
    }
    DWORD n = 0;
    expect_true("slot_write_a", WriteFile(a, "SLOTA", 5, &n, 0));
    expect_true("slot_write_b", WriteFile(b, "SLOTB", 5, &n, 0));
    expect_true("slot_close_a", CloseHandle(a));
    /* b's handle must still resolve to its own file after a's close. */
    expect_true("slot_write_b_after_a_close", WriteFile(b, "!", 1, &n, 0));
    expect_true("slot_close_b", CloseHandle(b));

    HANDLE r = CreateFileA("C:\\Shakilla\\Conformance\\slot_b.txt",
                           GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING,
                           FILE_ATTRIBUTE_NORMAL, 0);
    if (r == INVALID_HANDLE_VALUE) {
        fail("slot_reopen_b");
        return;
    }
    DWORD got = 0;
    if (!ReadFile(r, buf, sizeof(buf), &got, 0) || got != 6) {
        fail("slot_read_b_length");
    } else if (buf[0] != 'S' || buf[1] != 'L' || buf[4] != 'B' || buf[5] != '!') {
        fail("slot_read_b_content");
    }
    CloseHandle(r);

    /* Churn: 64 create+close cycles on one name. With the leak this grows
       the kernel-side slot table every cycle; with slot reuse it stays
       flat. Either way the file must still resolve afterwards. */
    for (int i = 0; i < 64; i++) {
        HANDLE h = CreateFileA("C:\\Shakilla\\Conformance\\slot_loop.txt",
                               GENERIC_WRITE, FILE_SHARE_READ, 0,
                               CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
        if (h == INVALID_HANDLE_VALUE) {
            fail("slot_loop_create");
            return;
        }
        CloseHandle(h);
    }
    r = CreateFileA("C:\\Shakilla\\Conformance\\slot_loop.txt", GENERIC_READ,
                    FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (r == INVALID_HANDLE_VALUE) {
        fail("slot_loop_reopen");
        return;
    }
    got = 99;
    if (!ReadFile(r, buf, sizeof(buf), &got, 0)) {
        fail("slot_loop_read");
    } else if (got != 0) {
        fail("slot_loop_read_length");
    }
    CloseHandle(r);
}

/* Suite entry point for the volume surface. */
void check_conformance_vol(void) {
    check_fat_multicluster();
    check_volume_slot_reuse();
}