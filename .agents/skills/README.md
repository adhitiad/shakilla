# Shakilla agent skills

Skills are short, repeatable procedures. Load the relevant one before doing the task;
each skill lists its inputs, steps and verification. All skills are subject to the
rules in [`.agents/rules/`](../rules/README.md).

| Skill | When to use |
| --- | --- |
| [add-syscall](add-syscall/SKILL.md) | Adding or changing a kernel syscall and its `ntdll` stub |
| [add-win32-api](add-win32-api/SKILL.md) | Implementing a Win32 API in a userland DLL |
| [kernel-module](kernel-module/SKILL.md) | Adding a new kernel source module |
| [pe-test-program](pe-test-program/SKILL.md) | Writing a new `.exe` sample for the initramfs |
| [boot-and-test](boot-and-test/SKILL.md) | Building, booting and debugging the OS in QEMU |
| [split-large-file](split-large-file/SKILL.md) | A file is near or over the 500-line limit |
| [five-coder-review](five-coder-review/SKILL.md) | Review kernel/ABI/Win-compat changes with the low-level safety and QEMU verification flow |
