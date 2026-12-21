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

/* Suite entry point for the file surface (called by run_conformance). */
void check_conformance_files(void) {
    check_initramfs_files();
    check_writable_files();
}
