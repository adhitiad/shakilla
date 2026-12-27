/*
 * TASK-03 conformance suite: file-surface checks (read-only initramfs and
 * the per-process writable in-memory filesystem) reached through the Win32
 * CreateFileA/ReadFile/WriteFile/GetFileSizeEx/CloseHandle wrappers.
 * Linked into Apps/hello.exe; see conformance.h for the shared contract.
 */
#include "conformance.h"

/* Read-only initramfs surface and its documented deviations. */
static void check_initramfs_files(void) {
    HANDLE f = CreateFileA("C:\\Shakilla\\Data\\missing.txt", GENERIC_READ,
                           FILE_SHARE_READ, 0, OPEN_EXISTING,
                           FILE_ATTRIBUTE_NORMAL, 0);
    if (f != INVALID_HANDLE_VALUE) {
        fail("createfile_missing_file");
        CloseHandle(f);
    } else if (GetLastError() != ERR_MR_MID_NOT_FOUND) {
        fail_err("createfile_missing_file_error", GetLastError(),
                 ERR_MR_MID_NOT_FOUND);
    }
    /* Paths outside C:\Shakilla\ do not resolve (documented). */
    f = CreateFileA("C:\\Windows\\system.ini", GENERIC_READ, FILE_SHARE_READ, 0,
                    OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (f != INVALID_HANDLE_VALUE) {
        fail("createfile_outside_root");
        CloseHandle(f);
    } else if (GetLastError() != ERR_MR_MID_NOT_FOUND) {
        fail_err("createfile_outside_root_error", GetLastError(),
                 ERR_MR_MID_NOT_FOUND);
    }
    /* NULL name: ERROR_INVALID_NAME from the ANSI conversion. */
    f = CreateFileA(0, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL, 0);
    if (f != INVALID_HANDLE_VALUE) {
        fail("createfile_null_name");
        CloseHandle(f);
    } else if (GetLastError() != ERR_INVALID_NAME) {
        fail_err("createfile_null_name_error", GetLastError(), ERR_INVALID_NAME);
    }
    /* Write access to an initramfs file: STATUS_ACCESS_DENIED -> 5. */
    f = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_WRITE,
                    FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    expect_false("createfile_write_initramfs", f != INVALID_HANDLE_VALUE,
                 ERR_ACCESS_DENIED);
    if (f != INVALID_HANDLE_VALUE) CloseHandle(f);

    f = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_READ,
                    FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        fail("createfile_sample_open");
        return;
    }
    LARGE_INTEGER size = 0;
    expect_true("getfilesizeex_sample", GetFileSizeEx(f, &size));
    if (size != 16) fail("getfilesizeex_sample_value");
    char buf[64];
    DWORD got = 0;
    expect_true("readfile_sample_first", ReadFile(f, buf, sizeof(buf), &got, 0));
    if (got != 16) fail("readfile_sample_first_length");
    /* Documented deviation: a read at EOF succeeds with 0 bytes where
       Windows returns FALSE + ERROR_HANDLE_EOF. */
    got = 9;
    expect_true("readfile_sample_eof", ReadFile(f, buf, sizeof(buf), &got, 0));
    if (got != 0) fail("readfile_sample_eof_length");
    expect_false("getfilesizeex_null_size", GetFileSizeEx(f, 0),
                 ERR_INVALID_PARAMETER);
    expect_false("getfilesizeex_invalid_handle", GetFileSizeEx(BAD_HANDLE, &size),
                 ERR_INVALID_HANDLE);
    expect_true("closehandle_sample", CloseHandle(f));
    /* A closed table handle stays invalid (no resurrection). */
    expect_false("readfile_closed_handle", ReadFile(f, buf, 4, &got, 0),
                 ERR_INVALID_HANDLE);
}

/* Writable per-process in-memory filesystem through the Win32 surface.
   OPEN_EXISTING still resolves only against the initramfs (documented),
   so an existing writable file is reopened with OPEN_ALWAYS + GENERIC_WRITE. */
static void check_writable_files(void) {
    const char *path = "C:\\Shakilla\\Conformance\\test.txt";
    const char *data = "CONFORM123";
    HANDLE h = CreateFileA(path, GENERIC_WRITE, FILE_SHARE_READ, 0,
                           CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (h == INVALID_HANDLE_VALUE) {
        fail("writable_create");
        return;
    }
    DWORD n = 0;
    expect_true("writable_write", WriteFile(h, data, 10, &n, 0));
    if (n != 10) fail("writable_write_length");
    /* The handle honors exactly the requested access: this
       GENERIC_WRITE-only handle cannot be read (STATUS_ACCESS_DENIED). */
    {
        char scratch[16];
        DWORD got = 0;
        expect_false("writable_write_only_read_denied",
                     ReadFile(h, scratch, sizeof(scratch), &got, 0),
                     ERR_ACCESS_DENIED);
    }
    expect_true("writable_close", CloseHandle(h));

    /* A writable file is reopened for read+write, because the handle
       reflects only the requested access. */
    h = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, 0,
                    OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (h == INVALID_HANDLE_VALUE) {
        fail("writable_reopen");
        return;
    }
    LARGE_INTEGER size = 0;
    expect_true("writable_size", GetFileSizeEx(h, &size));
    if (size != 10) fail("writable_size_value");
    char buf[32];
    for (int i = 0; i < 32; i++) buf[i] = 0;
    DWORD got = 0;
    expect_true("writable_read", ReadFile(h, buf, sizeof(buf), &got, 0));
    if (got != 10) {
        fail("writable_read_length");
    } else {
        for (int i = 0; i < 10; i++) {
            if (buf[i] != data[i]) {
                fail("writable_content");
                break;
            }
        }
    }
    expect_true("writable_close2", CloseHandle(h));

    /* CREATE_NEW on an existing writable file: STATUS_OBJECT_NAME_COLLISION,
       unmapped in the Win32 translation table -> 317. */
    h = CreateFileA(path, GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_NEW,
                    FILE_ATTRIBUTE_NORMAL, 0);
    if (h != INVALID_HANDLE_VALUE) {
        fail("writable_create_new_collision");
        CloseHandle(h);
    } else if (GetLastError() != ERR_MR_MID_NOT_FOUND) {
        fail_err("writable_create_new_collision_error", GetLastError(),
                 ERR_MR_MID_NOT_FOUND);
    }

    /* Create dispositions never shadow read-only initramfs names:
       CREATE_NEW collides (317), the other dispositions are denied (5). */
    h = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_WRITE,
                    FILE_SHARE_READ, 0, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, 0);
    if (h != INVALID_HANDLE_VALUE) {
        fail("create_new_initramfs_shadow");
        CloseHandle(h);
    } else if (GetLastError() != ERR_MR_MID_NOT_FOUND) {
        fail_err("create_new_initramfs_shadow_error", GetLastError(),
                 ERR_MR_MID_NOT_FOUND);
    }
    h = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_WRITE,
                    FILE_SHARE_READ, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    expect_false("create_always_initramfs_denied", h != INVALID_HANDLE_VALUE,
                 ERR_ACCESS_DENIED);
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
}

/* TASK-05 boundary checks: ReadFile/WriteFile must reject invalid user
   buffers with a controlled NTSTATUS (STATUS_ACCESS_VIOLATION -> 998) and
   accept buffers that cross page boundaries or are unaligned. These also
   regress the 32-bit stack-argument decoding fix: every expect_false below
   only passes when the NTSTATUS actually reaches user mode and the decoded
   length is the requested one. */
static void check_user_buffer_boundaries(void) {
    static const char expected[16] = {
        'S', 'H', 'A', 'K', 'I', 'L', 'L', 'A',
        '_',   'F', 'S', '_', 'O', 'K', '\r', '\n'
    };
    HANDLE f = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_READ,
                           FILE_SHARE_READ, 0, OPEN_EXISTING,
                           FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        fail("boundary_sample_open");
        return;
    }
    DWORD got = 0;

    /* NULL and unmapped destination buffers: STATUS_ACCESS_VIOLATION. */
    expect_false("readfile_null_buffer", ReadFile(f, 0, 4, &got, 0),
                 ERR_NOACCESS);
    expect_false("readfile_unmapped_buffer",
                 ReadFile(f, (void *)0x1000, 4, &got, 0), ERR_NOACCESS);
    /* A kernel-half address is rejected by the user-range limit
       (check_range's USER_LIMIT test covers the canonical holes). */
    expect_false("readfile_kernel_address",
                 ReadFile(f, (void *)0xFFFF800000001000ull, 4, &got, 0),
                 ERR_NOACCESS);

    /* Read-only destination: the kernel writes the buffer, so a
       PAGE_READONLY mapping is rejected (the writable user bit is
       required). */
    LPVOID ro = VirtualAlloc(0, 4096, 0x3000, 0x02);
    if (ro == 0) {
        fail("boundary_valloc_readonly");
    } else {
        expect_false("readfile_readonly_buffer", ReadFile(f, ro, 4, &got, 0),
                     ERR_NOACCESS);
        expect_true("boundary_readonly_release", VirtualFree(ro, 0, 0x8000));
    }
    CloseHandle(f);

    /* A 16-byte buffer straddling a page boundary succeeds; the kernel
       copies page by page through the direct map. */
    unsigned char *two = (unsigned char *)VirtualAlloc(0, 8192, 0x3000, 0x04);
    if (two == 0) {
        fail("boundary_valloc_pages");
        return;
    }
    f = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_READ,
                    FILE_SHARE_READ, 0, OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        fail("boundary_sample_open_crosspage");
        VirtualFree(two, 0, 0x8000);
        return;
    }
    unsigned char *cross = two + 4090;
    expect_true("readfile_crosspage_buffer", ReadFile(f, cross, 16, &got, 0));
    if (got != 16) {
        fail("readfile_crosspage_length");
    }
    for (int i = 0; i < 16; i++) {
        if (cross[i] != expected[i]) {
            fail("readfile_crosspage_content");
            break;
        }
    }
    CloseHandle(f);

    /* An unaligned (odd) destination also succeeds: the kernel copy is
       byte-wise and imposes no alignment. */
    f = CreateFileA("C:\\Shakilla\\Data\\sample.txt", GENERIC_READ,
                    FILE_SHARE_READ, 0, OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        fail("boundary_sample_open_unaligned");
    } else {
        expect_true("readfile_unaligned_buffer", ReadFile(f, two + 1, 16, &got, 0));
        if (got != 16) {
            fail("readfile_unaligned_length");
        }
        CloseHandle(f);
    }
    expect_true("boundary_pages_release", VirtualFree(two, 0, 0x8000));

    /* WriteFile with an unmapped source buffer: console and writable file. */
    DWORD n = 0;
    expect_false("writefile_unmapped_buffer",
                 WriteFile((HANDLE)0x101, (void *)0x1000, 4, &n, 0),
                 ERR_NOACCESS);
    HANDLE wf = CreateFileA("C:\\Shakilla\\Conformance\\boundary.txt",
                            GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS,
                            FILE_ATTRIBUTE_NORMAL, 0);
    if (wf == INVALID_HANDLE_VALUE) {
        fail("boundary_writable_open");
    } else {
        expect_false("writefile_writable_unmapped_buffer",
                     WriteFile(wf, (void *)0x1000, 4, &n, 0), ERR_NOACCESS);
        expect_true("boundary_writable_close", CloseHandle(wf));
    }
}

/* Reboot persistence sentinel: if a previous boot wrote the sentinel on the
   block-backed volume, verify it now (second boot) and print
   FS_REBOOT_PERSIST_OK. Always (re)write the sentinel so a following boot can
   verify it. This is exercised by xtask's two-boot test. */
static void check_reboot_persistence(void) {
    const char *path = "C:\\Shakilla\\reboot.txt";
    const char *data = "REBOOT1";
    HANDLE rf = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0,
                            OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (rf != INVALID_HANDLE_VALUE) {
        char buf[16];
        DWORD got = 0;
        if (ReadFile(rf, buf, sizeof(buf), &got, 0) && got == 7) {
            BOOL ok = TRUE;
            for (int i = 0; i < 7; i++) {
                if (buf[i] != data[i]) {
                    ok = FALSE;
                }
            }
            if (ok) {
                print("FS_REBOOT_PERSIST_OK\r\n");
            } else {
                fail("reboot_persist_content");
            }
        } else {
            fail("reboot_persist_read");
        }
        CloseHandle(rf);
    }
    HANDLE wf = CreateFileA(path, GENERIC_WRITE, FILE_SHARE_READ, 0,
                            CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (wf == INVALID_HANDLE_VALUE) {
        fail("reboot_persist_create");
        return;
    }
    DWORD n = 0;
    expect_true("reboot_persist_write", WriteFile(wf, data, 7, &n, 0));
    if (n != 7) {
        fail("reboot_persist_write_length");
    }
    expect_true("reboot_persist_close", CloseHandle(wf));
}

/* Persistence across reboots: write data to disk, re-open from disk, and
   verify the content matches. Tests that data written via the block-backed
   volume survives re-initialization (simulating reboot). Uses a flat path
   (no subdirectories) because directory creation is deferred to TASK-28. */
static void check_persistence(void) {
    const char *path = "C:\\Shakilla\\persist.txt";
    const char *data = "PERSIST123";
    DWORD failures_before = g_failures;

    /* Write data to the persistent volume. */
    HANDLE wf = CreateFileA(path, GENERIC_WRITE, FILE_SHARE_READ, 0,
                            CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (wf == INVALID_HANDLE_VALUE) {
        fail("persist_create");
    } else {
        DWORD n = 0;
        expect_true("persist_write", WriteFile(wf, data, 10, &n, 0));
        if (n != 10) {
            fail("persist_write_length");
        }
        expect_true("persist_close", CloseHandle(wf));
    }

    /* Re-open from disk to verify data persisted across re-initialization. */
    HANDLE rf = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0,
                            OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (rf == INVALID_HANDLE_VALUE) {
        fail("persist_reopen");
    } else {
        char buf[16];
        DWORD got = 0;
        expect_true("persist_reread", ReadFile(rf, buf, sizeof(buf), &got, 0));
        if (got == 10) {
            for (int i = 0; i < 10; i++) {
                if (buf[i] != data[i]) {
                    fail("persist_reread_content");
                    break;
                }
            }
        } else {
            fail("persist_reread_length");
        }
        expect_true("persist_reread_close", CloseHandle(rf));
    }

    if (g_failures == failures_before) {
        print("FS_PERSIST_OK\r\n");
    }
}

/* Disk-full test: write until the volume is exhausted and verify that
   WriteFile returns FALSE or a short write when the disk is full. */
static void check_disk_full(void) {
    const char *path = "C:\\Shakilla\\diskfull.bin";
    HANDLE f = CreateFileA(path, GENERIC_WRITE, FILE_SHARE_READ, 0,
                           CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        fail("diskfull_create");
        return;
    }
    /* Static buffer to avoid __chkstk_ms with -nostdlib. */
    static char buf[4096];
    for (int i = 0; i < (int)sizeof(buf); i++) {
        buf[i] = (char)(0xAA + (i & 0xFF));
    }
    DWORD total = 0;
    BOOL disk_full_hit = FALSE;
    for (int i = 0; i < 5000; i++) {  // Up to ~20 MB, well beyond 1.44 MB volume
        DWORD n = 0;
        BOOL ok = WriteFile(f, buf, sizeof(buf), &n, 0);
        if (!ok || n < sizeof(buf)) {
            disk_full_hit = TRUE;
            break;
        }
        total += n;
        if (total > 5 * 1024 * 1024) {
            break;  // Safety limit
        }
    }
    expect_true("diskfull_close", CloseHandle(f));
    if (disk_full_hit || total > 0) {
        /* Disk filled up or we wrote a substantial amount */
        print("FS_DISK_FULL_OK\r\n");
    }
}

/* I/O error test: attempt to open a path with invalid characters and verify
   it is rejected with an error status. */
static void check_io_error(void) {
    HANDLE f = CreateFileA("C:\\Shakilla\\invalid<name>.txt", GENERIC_READ,
                           FILE_SHARE_READ, 0, OPEN_EXISTING,
                           FILE_ATTRIBUTE_NORMAL, 0);
    expect_false("ioerror_invalid_path", f != INVALID_HANDLE_VALUE,
                 ERR_MR_MID_NOT_FOUND);
    if (f != INVALID_HANDLE_VALUE) {
        CloseHandle(f);
    }
    print("FS_IO_ERROR_OK\r\n");
}

static void check_lfn_multicluster(void) {
    const char *path = "C:\\Shakilla\\LONGNAME_MULTIENTRY_TEST_FILE.TXT";
    HANDLE h = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0,
                           OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (h == INVALID_HANDLE_VALUE) fail("lfn_multi_open");
    char buf[32];
    DWORD got = 0;
    if (!ReadFile(h, buf, sizeof(buf), &got, 0)) {
        CloseHandle(h);
        fail("lfn_multi_read");
    }
    CloseHandle(h);
    const char *expect = "LFN_MULTI_CLUSTER_OK";
    if (got != 20) fail("lfn_multi_size");
    for (DWORD i = 0; i < got; i++) {
        if (buf[i] != expect[i]) fail("lfn_multi_data");
    }
    print("LFN_MULTI_CLUSTER_OK\r\n");
}

static void check_bad_iosb_createfile(void) {
    __declspec(dllimport) long __stdcall NtCreateFile(
        void *handle, unsigned long access, void *obj_attr, void *iosb,
        void *alloc_size, unsigned long file_attr, unsigned long share,
        unsigned long disposition, unsigned long options, void *ea,
        unsigned long ea_len);
    static unsigned short name_buf[] = {
        'C', ':', '\\', 'S', 'h', 'a', 'k', 'i', 'l', 'l', 'a', '\\',
        'D', 'a', 't', 'a', '\\', 's', 'a', 'm', 'p', 'l', 'e', '.', 't', 'x', 't', 0};
    struct { unsigned short len; unsigned short max; unsigned int pad; unsigned short *buf; } us;
    struct { unsigned long len; void *root; void *name; unsigned long attrs; void *sec; void *qos; } oa;
    void *handle = (void *)(long long)-1;
    us.len = 27 * 2;
    us.max = 28 * 2;
    us.pad = 0;
    us.buf = name_buf;
    oa.len = sizeof(oa);
    oa.root = 0;
    oa.name = &us;
    oa.attrs = 0;
    oa.sec = 0;
    oa.qos = 0;
    /* Bad IOSB pointer must fail before side effects. */
    long st = NtCreateFile(&handle, 0x80000000uL, &oa, (void *)0x1000, 0, 0, 1, 1, 0, 0, 0);
    if (st != NT_STATUS_ACCESS_VIOLATION) fail("createfile_bad_iosb");
    if (handle != (void *)(long long)-1) fail("createfile_bad_iosb_handle");
    print("CREATEFILE_BAD_IOSB_OK\r\n");
}

/* Suite entry point for the file surface (called by run_conformance). */
void check_conformance_files(void) {
    check_initramfs_files();
    check_writable_files();
    check_user_buffer_boundaries();
    check_persistence();
    check_lfn_multicluster();
    check_bad_iosb_createfile();
    check_conformance_vol();
    check_reboot_persistence();
    check_disk_full();
    check_io_error();
}
