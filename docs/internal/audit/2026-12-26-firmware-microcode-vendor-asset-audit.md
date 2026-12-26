# 2026-12-26 Firmware/Microcode/Vendor-Asset Redistribution Audit (TASK-15)

Scope: repository contents and build/test dependencies referenced by xtask/docs.

## Findings

- No firmware blobs, microcode blobs, or vendor driver binaries are committed in the repository source tree.
- OVMF firmware is external to the repo: WSL path /usr/share/OVMF/OVMF_CODE_4M.fd and /usr/share/OVMF/OVMF_VARS_4M.fd; native path is user-provided via SHAKILLA_OVMF_CODE/SHAKILLA_OVMF_VARS or local QEMU install. OVMF is not redistributed by this repo.
- QEMU is external test tooling; not redistributed by this repo.
- The bootloader is consumed as a Rust crate dependency (ootloader), not a vendored binary blob.
- Userland test binaries/DLLs are built from in-repo source by xtask.

## Gaps / follow-up

- Third-party crate license obligations are covered separately by dependency/license audits; this note covers firmware/microcode/vendor assets only.
- If firmware/microcode/vendor assets are added later (GPU, NIC, Wi-Fi, etc.), record source, license, redistribution permission, and checksum before commit/release.
