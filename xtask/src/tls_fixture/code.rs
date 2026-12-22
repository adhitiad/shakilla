// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Hand-assembled x86_64 machine code for the TLS fixture image
//! (TASK-04 phase 3). Microsoft x64 calling convention throughout.
//!
//! The image has two TLS callbacks and an entry point:
//!
//! - callback 1 records the invoke registers (RCX = DllHandle, RDX = reason,
//!   R8 = Reserved) into `.data` globals and sets a "ran first" flag;
//! - callback 2 verifies that flag (proving the chain ran callback 1 before
//!   callback 2), records its own reason and sets a second flag;
//! - the entry point verifies every recorded value, prints `TLS_CALLBACK_OK`
//!   or `TLS_CALLBACK_FAIL` to the console handle and exits. A broken chain
//!   makes callback 2 print `TLS_CALLBACK_BAD_ORDER`.
//!
//! RIP-relative displacements and forward jumps are emitted as placeholders
//! and resolved by `TextBuilder::finish` from the layout constants. RIP
//! addressing resolves against the end of the whole instruction, so every
//! displacement fixup carries the size of any immediate bytes that follow
//! the disp32 field.

use super::{
    BAD_MSG_LEN, BAD_MSG_RVA, EXPECTED_BASE_RVA, FAIL_MSG_LEN, FAIL_MSG_RVA, G_FLAG, G_FLAG2,
    G_R8, G_RDX, G_RDX2, G_RCX, G_WRITTEN, IAT_EXITPROCESS, IAT_WRITEFILE, LEA_BAD_MSG_LEN,
    LEA_BAD_MSG_RVA, LEA_TRUNC_MSG_LEN, LEA_TRUNC_MSG_RVA, OK_MSG_LEN, OK_MSG_RVA, TEXT_VA,
};

/// RVA of TLS callback 1 inside `.text`.
pub const CB1_RVA: u64 = 0x1000;
/// RVA of TLS callback 2 inside `.text`.
pub const CB2_RVA: u64 = 0x1020;
/// RVA of the entry point inside `.text`.
pub const ENTRY_RVA: u64 = 0x1080;

/// Console output handle (the kernel's `HANDLE_STDOUT` constant).
const STDOUT_HANDLE: u32 = 0x101;
/// `DLL_PROCESS_ATTACH` (shakilla_abi): the reason callbacks receive.
const REASON_PROCESS_ATTACH: u32 = 1;
/// Exit code printed with the failure marker.
const EXIT_FAILURE: u32 = 1;
/// Exit code of the broken-chain diagnostic.
const EXIT_BAD_ORDER: u32 = 2;

/// Forward-jump label ids.
const LABEL_FAIL: usize = 0;
const LABEL_BAD_ORDER: usize = 1;
const LABEL_LEA_BAD: usize = 2;
const LABEL_LEA_TRUNC: usize = 3;

/// `.data` offset of `G_WRITTEN` from the image base; the entry point
/// self-checks that a RIP-relative `lea` resolves to base + this offset.
/// Derived from the layout constant in the parent module so the two can
/// never diverge.
const G_WRITTEN_OFFSET: u32 = G_WRITTEN as u32;

/// Exit code of the broken-lea diagnostic.
const EXIT_LEA_BAD: u32 = 3;
/// Exit code of the truncated-lea diagnostic.
const EXIT_LEA_TRUNC: u32 = 4;

/// A fixup target: an absolute VA or a labelled instruction.
#[derive(Clone, Copy)]
enum Target {
    Va(u64),
    Label(usize),
}

/// One unresolved disp32 field: its byte position, target and the number of
/// immediate bytes that follow the field inside the same instruction.
struct Fixup {
    pos: usize,
    trailing: usize,
    target: Target,
}

/// Collects `.text` bytes and resolves disp32/jump placeholders once every
/// label position is known.
struct TextBuilder {
    bytes: Vec<u8>,
    fixups: Vec<Fixup>,
    labels: [u64; 4],
}

impl TextBuilder {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            fixups: Vec::new(),
            labels: [0; 4],
        }
    }

    fn mark_label(&mut self, id: usize) {
        self.labels[id] = TEXT_VA + self.bytes.len() as u64;
    }

    fn emit(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// Emits `prefix` plus a disp32 placeholder fixed up to absolute `va`.
    /// `trailing` is the number of immediate bytes the caller emits after
    /// the placeholder as part of the same instruction.
    fn emit_rip(&mut self, prefix: &[u8], va: u64, trailing: usize) {
        let pos = self.bytes.len() + prefix.len();
        self.emit(prefix);
        self.emit(&[0; 4]);
        self.fixups.push(Fixup {
            pos,
            trailing,
            target: Target::Va(va),
        });
    }

    /// Emits `opcode` plus a disp32 jump placeholder fixed up to a label.
    /// A rel32 jump ends with its disp32 field, so there is no trailing
    /// immediate.
    fn emit_jump(&mut self, opcode: &[u8], label: usize) {
        let pos = self.bytes.len() + opcode.len();
        self.emit(opcode);
        self.emit(&[0; 4]);
        self.fixups.push(Fixup {
            pos,
            trailing: 0,
            target: Target::Label(label),
        });
    }

    /// Resolves every disp32 placeholder. The displacement is relative to
    /// the end of the whole instruction (RIP-relative and rel32 convention):
    /// disp = target - (field VA + 4 + trailing immediates).
    fn finish(mut self) -> anyhow::Result<Vec<u8>> {
        for fixup in &self.fixups {
            let target = match fixup.target {
                Target::Va(va) => va,
                Target::Label(id) => self.labels[id],
            };
            let instruction_end = TEXT_VA + fixup.pos as u64 + 4 + fixup.trailing as u64;
            let disp = i32::try_from(target as i64 - instruction_end as i64)
                .map_err(|_| anyhow::anyhow!("TLS fixture displacement overflow"))?;
            self.bytes[fixup.pos..fixup.pos + 4].copy_from_slice(&disp.to_le_bytes());
        }
        Ok(self.bytes)
    }
}

/// Emits `WriteFile(STDOUT_HANDLE, msg, len, &G_WRITTEN, NULL)`. The caller
/// frame must have aligned RSP, reserved shadow space and stored the NULL
/// 5th argument (see `emit_frame_prologue`).
fn emit_write_call(tb: &mut TextBuilder, msg_rva: u64, msg_len: u32) {
    tb.emit(&[0xB9]);
    tb.emit(&STDOUT_HANDLE.to_le_bytes()); // mov ecx, STDOUT_HANDLE
    tb.emit_rip(&[0x48, 0x8D, 0x15], msg_rva, 0); // lea rdx, [rip+msg]
    tb.emit(&[0x41, 0xB8]);
    tb.emit(&msg_len.to_le_bytes()); // mov r8d, len
    // REX.W + REX.R (0x4C): `lea r9` must be the 64-bit form. The 32-bit
    // encoding (REX.R only, 0x44) truncates the RIP-relative EA to 32 bits,
    // which silently corrupts the pointer once the image base exceeds 4 GiB.
    tb.emit_rip(&[0x4C, 0x8D, 0x0D], G_WRITTEN, 0); // lea r9, [rip+g_written]
    tb.emit_rip(&[0xFF, 0x15], IAT_WRITEFILE, 0); // call [rip+iat_writefile]
}

/// `and rsp, -16; sub rsp, 0x20; mov qword [rsp+0x20], 0` — aligns the
/// stack, reserves the 32-byte shadow space and stores the NULL OVERLAPPED
/// 5th argument for the calls that follow.
fn emit_frame_prologue(tb: &mut TextBuilder) {
    tb.emit(&[0x48, 0x83, 0xE4, 0xF0]); // and rsp, -16
    tb.emit(&[0x48, 0x83, 0xEC, 0x20]); // sub rsp, 0x20
    tb.emit(&[0xC7, 0x44, 0x24, 0x20]); // mov qword [rsp+0x20], 0
    tb.emit(&0u32.to_le_bytes());
}

/// Builds the `.text` contents: callback 1, callback 2 (with its
/// broken-chain diagnostic) and the entry point.
pub fn build_text() -> anyhow::Result<Vec<u8>> {
    let mut tb = TextBuilder::new();

    // --- Callback 1: record the invoke registers, mark that it ran.
    tb.emit_rip(&[0xC7, 0x05], G_FLAG, 4); // mov dword [rip+g_flag], 1
    tb.emit(&1u32.to_le_bytes());
    tb.emit_rip(&[0x48, 0x89, 0x0D], G_RCX, 0); // mov [rip+g_rcx], rcx
    tb.emit_rip(&[0x89, 0x15], G_RDX, 0); // mov [rip+g_rdx], edx
    tb.emit_rip(&[0x4C, 0x89, 0x05], G_R8, 0); // mov [rip+g_r8], r8
    tb.emit(&[0xC3]); // ret
    tb.emit(&[0x90]); // alignment padding (never executed)
    anyhow::ensure!(
        TEXT_VA + tb.bytes.len() as u64 == CB2_RVA,
        "TLS fixture callback 1 does not end at the callback 2 RVA"
    );

    // --- Callback 2: verify the chain ran callback 1 first, record reason.
    tb.emit_rip(&[0x8B, 0x05], G_FLAG, 0); // mov eax, [rip+g_flag]
    tb.emit(&[0x85, 0xC0]); // test eax, eax
    tb.emit_jump(&[0x0F, 0x84], LABEL_BAD_ORDER); // je bad_order
    tb.emit_rip(&[0x89, 0x15], G_RDX2, 0); // mov [rip+g_rdx2], edx
    tb.emit_rip(&[0xC7, 0x05], G_FLAG2, 4); // mov dword [rip+g_flag2], 1
    tb.emit(&1u32.to_le_bytes());
    tb.emit(&[0xC3]); // ret

    // Broken-chain diagnostic: callback 2 saw no "ran first" flag, so the
    // chain skipped callback 1. Print, exit, halt as an unreachable guard.
    tb.mark_label(LABEL_BAD_ORDER);
    emit_frame_prologue(&mut tb);
    emit_write_call(&mut tb, BAD_MSG_RVA, BAD_MSG_LEN);
    tb.emit(&[0xB9]);
    tb.emit(&EXIT_BAD_ORDER.to_le_bytes()); // mov ecx, EXIT_BAD_ORDER
    tb.emit_rip(&[0xFF, 0x15], IAT_EXITPROCESS, 0); // call [rip+iat_exitprocess]
    tb.emit(&[0xF4]); // hlt

    // --- Entry point: verify everything the callbacks recorded.
    let code_end = TEXT_VA + tb.bytes.len() as u64;
    anyhow::ensure!(
        code_end <= ENTRY_RVA,
        "TLS fixture code overruns the entry point"
    );
    tb.emit(&vec![0u8; (ENTRY_RVA - code_end) as usize]); // alignment padding
    emit_frame_prologue(&mut tb);

    tb.emit_rip(&[0x8B, 0x05], G_FLAG, 0); // mov eax, [rip+g_flag]
    tb.emit(&[0x85, 0xC0]); // test eax, eax
    tb.emit_jump(&[0x0F, 0x84], LABEL_FAIL); // je fail

    tb.emit_rip(&[0x8B, 0x05], G_FLAG2, 0); // mov eax, [rip+g_flag2]
    tb.emit(&[0x85, 0xC0]); // test eax, eax
    tb.emit_jump(&[0x0F, 0x84], LABEL_FAIL); // je fail

    // DllHandle (callback 1 RCX) == the relocation-patched image base.
    tb.emit_rip(&[0x48, 0x8B, 0x05], G_RCX, 0); // mov rax, [rip+g_rcx]
    tb.emit_rip(&[0x48, 0x8B, 0x0D], EXPECTED_BASE_RVA, 0); // mov rcx, [rip+expected_base]
    tb.emit(&[0x48, 0x39, 0xC1]); // cmp rcx, rax
    tb.emit_jump(&[0x0F, 0x85], LABEL_FAIL); // jne fail

    // RIP-relative self-check: the raw lea result must either equal the
    // bare offset (truncated 32-bit EA -> lea_trunc) or base + offset
    // (correct 64-bit EA -> continue). RAX holds the image base.
    tb.emit_rip(&[0x4C, 0x8D, 0x15], G_WRITTEN, 0); // lea r10, [rip+g_written]
    tb.emit(&[0x49, 0x81, 0xFA]); // cmp r10, G_WRITTEN_OFFSET
    tb.emit(&G_WRITTEN_OFFSET.to_le_bytes());
    tb.emit_jump(&[0x0F, 0x84], LABEL_LEA_TRUNC); // je lea_trunc
    tb.emit(&[0x49, 0x29, 0xC2]); // sub r10, rax
    tb.emit(&[0x49, 0x81, 0xFA]); // cmp r10, G_WRITTEN_OFFSET
    tb.emit(&G_WRITTEN_OFFSET.to_le_bytes());
    tb.emit_jump(&[0x0F, 0x85], LABEL_LEA_BAD); // jne lea_bad

    // Both callbacks received reason == DLL_PROCESS_ATTACH.
    tb.emit_rip(&[0x83, 0x3D], G_RDX, 1); // cmp dword [rip+g_rdx], imm8
    tb.emit(&[REASON_PROCESS_ATTACH as u8]);
    tb.emit_jump(&[0x0F, 0x85], LABEL_FAIL); // jne fail
    tb.emit_rip(&[0x83, 0x3D], G_RDX2, 1); // cmp dword [rip+g_rdx2], imm8
    tb.emit(&[REASON_PROCESS_ATTACH as u8]);
    tb.emit_jump(&[0x0F, 0x85], LABEL_FAIL); // jne fail

    // Reserved (callback 1 R8) == 0.
    tb.emit_rip(&[0x48, 0x83, 0x3D], G_R8, 1); // cmp qword [rip+g_r8], imm8
    tb.emit(&[0x00]);
    tb.emit_jump(&[0x0F, 0x85], LABEL_FAIL); // jne fail

    // Success: print the marker, exit with 0.
    emit_write_call(&mut tb, OK_MSG_RVA, OK_MSG_LEN);
    tb.emit(&[0x31, 0xC9]); // xor ecx, ecx
    tb.emit_rip(&[0xFF, 0x15], IAT_EXITPROCESS, 0); // call [rip+iat_exitprocess]

    // Failure: print the marker, exit with 1.
    tb.mark_label(LABEL_FAIL);
    emit_write_call(&mut tb, FAIL_MSG_RVA, FAIL_MSG_LEN);
    tb.emit(&[0xB9]);
    tb.emit(&EXIT_FAILURE.to_le_bytes()); // mov ecx, EXIT_FAILURE
    tb.emit_rip(&[0xFF, 0x15], IAT_EXITPROCESS, 0); // call [rip+iat_exitprocess]
    tb.emit(&[0xF4]); // hlt

    // Broken-RIP diagnostic: the lea resolved to neither the bare offset
    // nor base + offset.
    tb.mark_label(LABEL_LEA_BAD);
    emit_write_call(&mut tb, LEA_BAD_MSG_RVA, LEA_BAD_MSG_LEN);
    tb.emit(&[0xB9]);
    tb.emit(&EXIT_LEA_BAD.to_le_bytes()); // mov ecx, EXIT_LEA_BAD
    tb.emit_rip(&[0xFF, 0x15], IAT_EXITPROCESS, 0); // call [rip+iat_exitprocess]
    tb.emit(&[0xF4]); // hlt

    // Truncated-EA diagnostic: the lea resolved to the bare 32-bit offset.
    tb.mark_label(LABEL_LEA_TRUNC);
    emit_write_call(&mut tb, LEA_TRUNC_MSG_RVA, LEA_TRUNC_MSG_LEN);
    tb.emit(&[0xB9]);
    tb.emit(&EXIT_LEA_TRUNC.to_le_bytes()); // mov ecx, EXIT_LEA_TRUNC
    tb.emit_rip(&[0xFF, 0x15], IAT_EXITPROCESS, 0); // call [rip+iat_exitprocess]
    tb.emit(&[0xF4]); // hlt

    tb.finish()
}