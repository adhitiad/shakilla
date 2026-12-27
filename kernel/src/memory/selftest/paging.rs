// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Paging, permission, address-space isolation, rollback and teardown checks.

use super::super::frame::{self, phys_to_virt, PAGE_SIZE};
use super::super::paging::{
    self, query, AddressSpace, ADDR_MASK, PAGE_NX, PAGE_USER, PAGE_WRITABLE,
};
use super::super::teardown;
use alloc::vec::Vec;

const TEST_VA: u64 = 0x7000_0000;
const TEST_VA_2: u64 = 0x7000_1000;
const TEST_VA_SUPER: u64 = 0x7100_0000;
const TEST_VA_ABSENT: u64 = 0x7200_0000;

/// Read the PML4 entry at `slot` from a root frame.
///
/// # Safety
/// `root` must be a valid PML4 physical address and the direct map active.
unsafe fn pml4_entry(root: u64, slot: usize) -> u64 {
    *(phys_to_virt(root & ADDR_MASK) as *const u64).add(slot)
}

/// Address-space isolation, permission transitions and shared-kernel safety.
pub fn isolation_and_permissions() -> Result<(), &'static str> {
    let baseline = frame::stats();
    let kernel_root = crate::arch::read_cr3();
    let shared_va = frame::phys_to_virt(0);
    let shared = query(kernel_root, shared_va).ok_or("paging: kernel direct map missing")?;
    if shared.user {
        return Err("paging: kernel direct map exposed to user");
    }
    let a = AddressSpace::new(kernel_root).ok_or("paging: space A allocation failed")?;
    let b = AddressSpace::new(kernel_root).ok_or("paging: space B allocation failed")?;
    let a_shared = query(a.root, shared_va).ok_or("paging: space A lacks kernel map")?;
    if a_shared.pa != shared.pa || a_shared.user {
        return Err("paging: space A shared mapping mismatch");
    }
    let b_shared = query(b.root, shared_va).ok_or("paging: space B lacks kernel map")?;
    if b_shared.pa != shared.pa || b_shared.user {
        return Err("paging: space B shared mapping mismatch");
    }
    // Map the same VA in two spaces with different frames and permissions.
    let pa_a = a
        .map_new_page(TEST_VA, PAGE_USER | PAGE_WRITABLE | PAGE_NX)
        .ok_or("paging: map A failed")?;
    let pa_b = b
        .map_new_page(TEST_VA, PAGE_USER | PAGE_NX)
        .ok_or("paging: map B failed")?;
    if pa_a == pa_b {
        return Err("paging: spaces share a leaf frame");
    }
    let info_a = query(a.root, TEST_VA).ok_or("paging: query A failed")?;
    if !info_a.user || !info_a.writable || info_a.executable || info_a.pa != pa_a {
        return Err("paging: RW+NX permissions wrong");
    }
    let info_b = query(b.root, TEST_VA).ok_or("paging: query B failed")?;
    if !info_b.user || info_b.writable || info_b.executable || info_b.pa != pa_b {
        return Err("paging: RO+NX permissions wrong");
    }
    a.write_bytes(TEST_VA, b"AAAA")
        .map_err(|_| "paging: write A failed")?;
    b.write_bytes(TEST_VA, b"BBBB")
        .map_err(|_| "paging: write B failed")?;
    let mut buf = [0u8; 4];
    a.read_bytes(TEST_VA, &mut buf)
        .map_err(|_| "paging: read A failed")?;
    if &buf != b"AAAA" {
        return Err("paging: space A content not isolated");
    }
    b.read_bytes(TEST_VA, &mut buf)
        .map_err(|_| "paging: read B failed")?;
    if &buf != b"BBBB" {
        return Err("paging: space B content not isolated");
    }
    // Protect transitions: RX, RO+NX, then supervisor/noaccess.
    a.protect_page(TEST_VA, PAGE_USER)
        .map_err(|_| "paging: protect RX failed")?;
    let info = query(a.root, TEST_VA).ok_or("paging: query RX failed")?;
    if !info.user || info.writable || !info.executable {
        return Err("paging: RX permission transition wrong");
    }
    a.protect_page(TEST_VA, PAGE_USER | PAGE_NX)
        .map_err(|_| "paging: protect RO+NX failed")?;
    let info = query(a.root, TEST_VA).ok_or("paging: query RO+NX failed")?;
    if !info.user || info.writable || info.executable {
        return Err("paging: RO+NX permission transition wrong");
    }
    a.protect_page(TEST_VA, PAGE_NX)
        .map_err(|_| "paging: protect noaccess failed")?;
    let info = query(a.root, TEST_VA).ok_or("paging: query noaccess failed")?;
    if info.user || info.writable || info.executable {
        return Err("paging: supervisor/noaccess transition wrong");
    }
    // Unmap A: returns its frame; B remains mapped and intact.
    if a.unmap_page(TEST_VA) != Some(pa_a) {
        return Err("paging: unmap A did not return leaf frame");
    }
    if query(a.root, TEST_VA).is_some() {
        return Err("paging: A still translates after unmap");
    }
    if query(b.root, TEST_VA).map(|info| info.pa) != Some(pa_b) {
        return Err("paging: unmapping A affected B");
    }
    b.read_bytes(TEST_VA, &mut buf)
        .map_err(|_| "paging: reread B failed")?;
    if &buf != b"BBBB" {
        return Err("paging: unmapping A altered B content");
    }
    // SAFETY: pa_a was unmapped above and is owned by this test.
    unsafe {
        frame::free_frame(pa_a).map_err(|_| "paging: free A leaf rejected")?;
    }
    // Unmapping B and freeing its leaf leaves only page tables.
    if b.unmap_page(TEST_VA) != Some(pa_b) {
        return Err("paging: unmap B did not return leaf frame");
    }
    // SAFETY: pa_b was unmapped above and is owned by this test.
    unsafe {
        frame::free_frame(pa_b).map_err(|_| "paging: free B leaf rejected")?;
    }
    // A supervisor leaf (PAGE_NOACCESS) in a private table is still owned by
    // the space and must be unmappable; shared kernel entries are refused.
    let sup_pa = a
        .map_new_page(TEST_VA_SUPER, PAGE_NX)
        .ok_or("paging: supervisor leaf map failed")?;
    let sup_info = query(a.root, TEST_VA_SUPER).ok_or("paging: query supervisor leaf failed")?;
    if sup_info.user {
        return Err("paging: supervisor leaf exposed to user");
    }
    if a.unmap_page(TEST_VA_SUPER) != Some(sup_pa) {
        return Err("paging: supervisor leaf unmap failed");
    }
    // SAFETY: sup_pa was unmapped above and is owned by this test.
    unsafe {
        frame::free_frame(sup_pa).map_err(|_| "paging: free supervisor leaf rejected")?;
    }
    if a.protect_page(shared_va, PAGE_USER).is_ok() {
        return Err("paging: protect_page modified shared kernel map");
    }
    if a.unmap_page(shared_va).is_some() {
        return Err("paging: unmap_page removed shared kernel map");
    }
    if a.map_page(shared_va, PAGE_SIZE, PAGE_USER).is_ok() {
        return Err("paging: map_page walked shared kernel entry");
    }
    // Absent, unaligned and out-of-range checks.
    if a.protect_page(TEST_VA_ABSENT, PAGE_USER).is_ok() {
        return Err("paging: protect_page accepted absent page");
    }
    if a.unmap_page(TEST_VA_ABSENT).is_some() {
        return Err("paging: unmap_page accepted absent page");
    }
    if a.protect_page(TEST_VA_ABSENT + 1, PAGE_USER).is_ok()
        || a.unmap_page(TEST_VA_ABSENT + 1).is_some()
    {
        return Err("paging: unaligned unmap/protect accepted");
    }
    if a.map_page(paging::USER_LIMIT, PAGE_SIZE, PAGE_USER).is_ok() {
        return Err("paging: map_page accepted non-user address");
    }
    // Teardown A: shared kernel mappings stay intact in B and the kernel root.
    teardown::destroy_space(&a);
    if query(kernel_root, shared_va).is_none() || query(b.root, shared_va).is_none() {
        return Err("paging: teardown freed shared kernel mapping");
    }
    teardown::destroy_space(&b);
    if frame::stats().free_frames != baseline.free_frames {
        return Err("paging: isolation teardown leaked frames");
    }
    Ok(())
}

/// Partial-map rollback under real frame exhaustion, then a successful map
/// with permission transitions and exact teardown accounting.
///
/// Precondition: `free_frames() == 0`, `pool` holds every free-able frame
/// except the `space` root, and `space` has no user mappings.
/// Postcondition: `space` is destroyed and its root is free; the leaf frame is
/// back in `pool`. The unmap at the end reclaims the intermediate tables, so
/// teardown only releases the root.
pub fn rollback_under_pressure(
    space: &AddressSpace,
    pool: &mut Vec<u64>,
) -> Result<(), &'static str> {
    let leaf_pa = pool.pop().ok_or("rollback: pool too small")?;
    let f1 = pool.pop().ok_or("rollback: pool too small")?;
    let f2 = pool.pop().ok_or("rollback: pool too small")?;
    // SAFETY: f1 and f2 were owned by this test and are unmapped.
    unsafe {
        frame::free_frame(f1).map_err(|_| "rollback: free f1 rejected")?;
        frame::free_frame(f2).map_err(|_| "rollback: free f2 rejected")?;
    }
    if frame::free_frames() != 2 {
        return Err("rollback: expected two free frames");
    }
    let before_fail = frame::stats();
    if space.map_page(TEST_VA, leaf_pa, PAGE_USER | PAGE_NX).is_ok() {
        return Err("rollback: map_page succeeded with two free tables");
    }
    let after_fail = frame::stats();
    if frame::free_frames() != 2 {
        return Err("rollback: failed map_page leaked frames");
    }
    if after_fail.free_count != before_fail.free_count + 2 {
        return Err("rollback: intermediate tables not freed");
    }
    if space.translate(TEST_VA).is_some() {
        return Err("rollback: failed map_page left a translation");
    }
    // SAFETY: space.root is a valid PML4 root owned by this test.
    if unsafe { pml4_entry(space.root, 0) } != 0 {
        return Err("rollback: PML4 slot 0 not cleared after failure");
    }
    // map_new_page allocates a leaf frame first, then must roll back both the
    // leaf and its intermediate tables when the third table cannot be allocated.
    if space.map_new_page(TEST_VA, PAGE_USER | PAGE_NX).is_some() {
        return Err("rollback: map_new_page succeeded with two free frames");
    }
    if frame::free_frames() != 2 {
        return Err("rollback: map_new_page rollback leaked frames");
    }
    if space.translate(TEST_VA).is_some() {
        return Err("rollback: map_new_page left a translation");
    }
    // SAFETY: space.root is a valid PML4 root owned by this test.
    if unsafe { pml4_entry(space.root, 0) } != 0 {
        return Err("rollback: map_new_page left PML4 entry");
    }
    // Free the third frame: mapping now succeeds and consumes all three.
    let f3 = pool.pop().ok_or("rollback: pool too small")?;
    // SAFETY: f3 was owned by this test and is unmapped.
    unsafe {
        frame::free_frame(f3).map_err(|_| "rollback: free f3 rejected")?;
    }
    if frame::free_frames() != 3 {
        return Err("rollback: expected three free frames");
    }
    space
        .map_page(TEST_VA, leaf_pa, PAGE_USER | PAGE_NX)
        .map_err(|_| "rollback: map_page failed with three free frames")?;
    if frame::free_frames() != 0 {
        return Err("rollback: map_page did not consume three tables");
    }
    if space.translate(TEST_VA) != Some(leaf_pa) {
        return Err("rollback: map_page translation mismatch");
    }
    let info = query(space.root, TEST_VA).ok_or("rollback: query mapped page failed")?;
    if !info.user || info.writable || info.executable {
        return Err("rollback: mapped page flags mismatch");
    }
    // Permission transitions on the mapped leaf.
    space
        .protect_page(TEST_VA, PAGE_USER | PAGE_WRITABLE)
        .map_err(|_| "rollback: protect RWX failed")?;
    let info = query(space.root, TEST_VA).ok_or("rollback: query RWX failed")?;
    if !info.user || !info.writable || !info.executable {
        return Err("rollback: RWX flags mismatch");
    }
    space
        .protect_page(TEST_VA, PAGE_USER | PAGE_WRITABLE | PAGE_NX)
        .map_err(|_| "rollback: protect RW+NX failed")?;
    let info = query(space.root, TEST_VA).ok_or("rollback: query RW+NX failed")?;
    if !info.user || !info.writable || info.executable {
        return Err("rollback: RW+NX flags mismatch");
    }
    space
        .protect_page(TEST_VA, PAGE_NX)
        .map_err(|_| "rollback: protect noaccess failed")?;
    let info = query(space.root, TEST_VA).ok_or("rollback: query noaccess failed")?;
    if info.user {
        return Err("rollback: noaccess page remained user");
    }
    if space.unmap_page(TEST_VA) != Some(leaf_pa) {
        return Err("rollback: unmap did not return leaf frame");
    }
    if space.translate(TEST_VA).is_some() {
        return Err("rollback: unmap left translation");
    }
    pool.push(leaf_pa);
    let free_before_destroy = frame::free_frames();
    teardown::destroy_space(space);
    // The unmap above already reclaimed the three intermediate tables, so
    // teardown releases only the PML4 root.
    if frame::free_frames() != free_before_destroy + 1 {
        return Err("rollback: teardown frame count mismatch");
    }
    Ok(())
}

/// Repeated address-space create/map/unmap/teardown cycles with exact frame
/// accounting after every round.
pub fn lifecycle_stress(baseline_free: usize) -> Result<(), &'static str> {
    let kernel_root = crate::arch::read_cr3();
    for round in 0..16usize {
        let space =
            AddressSpace::new(kernel_root).ok_or("lifecycle: space allocation failed")?;
        let pa1 = space
            .map_new_page(TEST_VA, PAGE_USER | PAGE_WRITABLE | PAGE_NX)
            .ok_or("lifecycle: map1 failed")?;
        let pa2 = space
            .map_new_page(TEST_VA_2, PAGE_USER | PAGE_NX)
            .ok_or("lifecycle: map2 failed")?;
        if pa1 == pa2 {
            return Err("lifecycle: duplicate leaf frame");
        }
        if space.translate(TEST_VA) != Some(pa1) || space.translate(TEST_VA_2) != Some(pa2) {
            return Err("lifecycle: translation mismatch");
        }
        space
            .write_bytes(TEST_VA, b"life")
            .map_err(|_| "lifecycle: write failed")?;
        let mut buf = [0u8; 4];
        space
            .read_bytes(TEST_VA, &mut buf)
            .map_err(|_| "lifecycle: read failed")?;
        if &buf != b"life" {
            return Err("lifecycle: round-trip mismatch");
        }
        if round % 2 == 0 {
            teardown::destroy_space(&space);
        } else {
            if space.unmap_page(TEST_VA) != Some(pa1) {
                return Err("lifecycle: unmap1 mismatch");
            }
            if space.unmap_page(TEST_VA_2) != Some(pa2) {
                return Err("lifecycle: unmap2 mismatch");
            }
            // SAFETY: Both frames were unmapped above and are owned by this test.
            unsafe {
                frame::free_frame(pa1).map_err(|_| "lifecycle: free pa1 rejected")?;
                frame::free_frame(pa2).map_err(|_| "lifecycle: free pa2 rejected")?;
            }
            teardown::destroy_space(&space);
        }
        if frame::free_frames() != baseline_free {
            return Err("lifecycle: frame leak after teardown");
        }
    }
    Ok(())
}

/// Per-page revalidation: a range that becomes invalid mid-way must fail at the
/// invalid page (no check-then-copy window).
pub fn user_copy_revalidates_mid_range() -> Result<(), &'static str> {
    use shakilla_abi::STATUS_ACCESS_VIOLATION;
    let kernel_root = crate::arch::read_cr3();
    let space = AddressSpace::new(kernel_root).ok_or("usercopy: space allocation failed")?;
    let va = 0x0000_0000_4100_0000u64;
    let pa0 = space
        .map_new_page(va, PAGE_USER | PAGE_WRITABLE | PAGE_NX)
        .ok_or("usercopy: map page0 failed")?;
    let pa1 = space
        .map_new_page(va + PAGE_SIZE, PAGE_USER | PAGE_WRITABLE | PAGE_NX)
        .ok_or("usercopy: map page1 failed")?;
    space
        .write_bytes(va + PAGE_SIZE - 8, &[0x11u8; 8])
        .map_err(|_| "usercopy: seed page0 failed")?;
    space
        .write_bytes(va + PAGE_SIZE, &[0x22u8; 24])
        .map_err(|_| "usercopy: seed page1 failed")?;

    let mut out = [0u8; 32];
    crate::syscalls::user::copy_from_user(&space, va + PAGE_SIZE - 8, &mut out)
        .map_err(|_| "usercopy: valid cross-page read failed")?;
    if out[..8] != [0x11u8; 8] || out[8..32] != [0x22u8; 24] {
        return Err("usercopy: cross-page read content mismatch");
    }

    // Simulate a mapping change after the first page would have been checked by
    // an old check-then-copy implementation.
    if space.unmap_page(va + PAGE_SIZE) != Some(pa1) {
        return Err("usercopy: unmap page1 mismatch");
    }
    let err = crate::syscalls::user::copy_from_user(&space, va + PAGE_SIZE - 8, &mut out)
        .err()
        .ok_or("usercopy: unmapped second page was readable")?;
    if err != STATUS_ACCESS_VIOLATION {
        return Err("usercopy: wrong error for unmapped page");
    }

    // Write path: read-only second page must fail at access time.
    let pa1b = space
        .map_new_page(va + PAGE_SIZE, PAGE_USER | PAGE_NX)
        .ok_or("usercopy: remap readonly page1 failed")?;
    let err = crate::syscalls::user::copy_to_user(&space, va + PAGE_SIZE - 8, &[0x33u8; 32])
        .err()
        .ok_or("usercopy: readonly second page was writable")?;
    if err != STATUS_ACCESS_VIOLATION {
        return Err("usercopy: wrong error for readonly page");
    }

    // Cleanup.
    if space.unmap_page(va + PAGE_SIZE) != Some(pa1b) {
        return Err("usercopy: cleanup page1 mismatch");
    }
    if space.unmap_page(va) != Some(pa0) {
        return Err("usercopy: cleanup page0 mismatch");
    }
    teardown::destroy_space(&space);
    Ok(())
}
