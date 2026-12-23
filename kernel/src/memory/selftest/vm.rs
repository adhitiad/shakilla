// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! VMA reserve/commit/decommit/release/protect semantics, guard policy and
//! fixed-region rules (TASK-14 Phase A).

use super::super::frame;
use super::super::paging::{
    self, demand_zero_pending, query, resolve_demand_zero, AddressSpace, PAGE_NX, PAGE_USER,
    PAGE_WRITABLE,
};
use super::super::teardown;
use super::super::vm::{
    fault::{FaultClass, PageFaultError},
    StackBounds, StackFault, VmError, VmKind, VmList, VmState, ALLOC_GRANULARITY,
    STACK_GUARD_SIZE,
};
use shakilla_abi::{PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE};

/// Address used for explicit reservations; far away from the kernel's shared
/// regions (16, 24 and 40 TiB) and from the image/stack layout below 6 GiB.
const EXPLICIT: u64 = 0x0000_0500_0000_0000;
/// Address used for the fixed stack/guard registration checks.
const FIXED: u64 = 0x0000_0A00_0000_0000;

/// Run every VMA check in a private address space and verify that teardown
/// restores the exact frame baseline.
pub fn region_semantics() -> Result<(), &'static str> {
    fault_classification()?;
    protection_policy()?;
    let baseline = frame::free_frames();
    let kernel_root = crate::arch::read_cr3();
    let space = AddressSpace::new(kernel_root).ok_or("vm: address space allocation failed")?;
    {
        let mut list = VmList::new();
        reservation_lifecycle(&space, &mut list)?;
        rejections(&space, &mut list)?;
        overlapping_reservations(&space, &mut list)?;
        fixed_regions(&space, &mut list)?;
        stack_policy(&space, &mut list)?;
        super::vm_property::run(&space)?;
    }
    teardown::destroy_space(&space);
    if frame::free_frames() != baseline {
        return Err("vm: teardown did not restore the frame baseline");
    }
    Ok(())
}

/// Error-code decoding: not-present versus protection versus reserved-bit.
fn fault_classification() -> Result<(), &'static str> {
    let cases: [(u64, FaultClass); 8] = [
        (0x0, FaultClass::NotPresent),  // kernel read, absent
        (0x2, FaultClass::NotPresent),  // kernel write, absent
        (0x4, FaultClass::NotPresent),  // user read, absent
        (0x6, FaultClass::NotPresent),  // user write, absent
        (0x1, FaultClass::Protection),  // kernel read, present
        (0x3, FaultClass::Protection),  // kernel write, present
        (0x5, FaultClass::Protection),  // user read, present
        (0x9, FaultClass::ReservedBit), // present + reserved bit
    ];
    for (raw, expected) in cases {
        if PageFaultError::new(raw).class() != expected {
            return Err("vm: fault classification wrong");
        }
    }
    let user_write_fetch = PageFaultError::new(0x16);
    if !user_write_fetch.user()
        || !user_write_fetch.write()
        || !user_write_fetch.instruction_fetch()
    {
        return Err("vm: fault error bits wrong");
    }
    if PageFaultError::new(0x40).class() != FaultClass::ShadowStack {
        return Err("vm: shadow-stack fault not classified");
    }
    Ok(())
}

/// W^X: writable and executable user mappings are rejected; RX and RW are not.
fn protection_policy() -> Result<(), &'static str> {
    use super::super::vm::protection_flags;
    use shakilla_abi::{
        PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READONLY, PAGE_READWRITE,
    };
    if protection_flags(PAGE_EXECUTE_READWRITE).is_some() {
        return Err("vm: RWX user mapping accepted");
    }
    if protection_flags(PAGE_EXECUTE_READ).is_none()
        || protection_flags(PAGE_READWRITE).is_none()
        || protection_flags(PAGE_READONLY).is_none()
    {
        return Err("vm: valid protection rejected");
    }
    Ok(())
}

/// Reserve-only ownership, partial commit, protect, decommit, recommit and
/// release with frame accounting at every step.
fn reservation_lifecycle(space: &AddressSpace, list: &mut VmList) -> Result<(), &'static str> {
    let base = list
        .reserve(space, 0, 0x10000, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm: reserve failed")?;
    if base % ALLOC_GRANULARITY != 0 {
        return Err("vm: reserve base not granular");
    }
    if query(space.root, base).is_some() {
        return Err("vm: reserve mapped a page");
    }
    let stats = list.stats(space);
    if stats.reserved_bytes != 0x10000
        || stats.committed_bytes != 0
        || stats.resident_bytes != 0
    {
        return Err("vm: reserve stats wrong");
    }

    // A reserved range has no page-table entry; the allocator must still not
    // hand it out again.
    let second = list
        .reserve(space, 0, 0x10000, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm: second reserve failed")?;
    if second == base || second < base + 0x10000 && base < second + 0x10000 {
        return Err("vm: reserved range handed out twice");
    }
    list.release(space, second)
        .map_err(|_| "vm: release second failed")?;

    // Partial commit records demand-zero markers instead of mapping pages.
    // The warm-up commit/decommit also proves that an emptied page-table chain
    // is reclaimed, so the baseline below is the pre-reservation count.
    list.commit(space, base, 0x1000, PAGE_READWRITE)
        .map_err(|_| "vm: warm-up commit failed")?;
    list.decommit(space, base, 0x1000)
        .map_err(|_| "vm: warm-up decommit failed")?;
    let free_before = frame::free_frames();
    list.commit(space, base, 0x2000, PAGE_READWRITE)
        .map_err(|_| "vm: commit failed")?;
    if query(space.root, base).is_some()
        || !demand_zero_pending(space, base)
        || !demand_zero_pending(space, base + 0x1000)
    {
        return Err("vm: commit did not create demand-zero markers");
    }
    let unbacked = list.stats(space);
    if unbacked.committed_bytes != 0x2000
        || unbacked.resident_bytes != 0
        || unbacked.private_bytes != 0x2000
    {
        return Err("vm: demand-zero accounting wrong before touch");
    }

    // First touch materializes exactly one zeroed page.
    let before_resolve = frame::free_frames();
    if !resolve_demand_zero(space, base, true, false) {
        return Err("vm: demand-zero resolve failed");
    }
    if resolve_demand_zero(space, base, true, false) {
        return Err("vm: present page resolved twice");
    }
    if frame::free_frames() != before_resolve - 1 {
        return Err("vm: resolve did not consume one frame");
    }
    let info = query(space.root, base).ok_or("vm: resolved page missing")?;
    if !info.user || !info.writable {
        return Err("vm: resolved page permissions wrong");
    }
    if space
        .read_u64(base)
        .map_err(|_| "vm: read demand page failed")?
        != 0
    {
        return Err("vm: demand page not zeroed");
    }
    space
        .write_u64(base, 0xDEAD_BEEF)
        .map_err(|_| "vm: write demand page failed")?;
    if space
        .read_u64(base)
        .map_err(|_| "vm: read demand page failed")?
        != 0xDEAD_BEEF
    {
        return Err("vm: demand page round-trip failed");
    }
    if list.commit(space, base, 0x1000, PAGE_READWRITE) != Err(VmError::WrongState) {
        return Err("vm: double commit accepted");
    }

    // Protection is stored in the marker and enforced when resolving.
    list.protect(space, base + 0x1000, 0x1000, PAGE_READONLY)
        .map_err(|_| "vm: protect marker failed")?;
    if !demand_zero_pending(space, base + 0x1000) {
        return Err("vm: protect materialized the marker");
    }
    if resolve_demand_zero(space, base + 0x1000, true, false) {
        return Err("vm: write resolved a read-only marker");
    }
    if !resolve_demand_zero(space, base + 0x1000, false, false) {
        return Err("vm: read did not resolve the marker");
    }
    let resident = list.stats(space);
    if resident.resident_bytes != 0x2000 || resident.committed_bytes != 0x2000 {
        return Err("vm: resident accounting wrong after touch");
    }

    // Protect transitions on a present page change the leaf.
    list.protect(space, base, 0x1000, PAGE_READONLY)
        .map_err(|_| "vm: protect readonly failed")?;
    let info = query(space.root, base).ok_or("vm: protected page missing")?;
    if !info.user || info.writable {
        return Err("vm: protect readonly did not stick");
    }
    list.protect(space, base, 0x1000, PAGE_READWRITE)
        .map_err(|_| "vm: protect rw failed")?;
    if list.protect(space, base + 0x2000, 0x1000, PAGE_READWRITE) != Err(VmError::WrongState) {
        return Err("vm: protect accepted reserved page");
    }

    // Decommit returns materialized frames, clears markers and keeps the
    // reservation.
    list.decommit(space, base, 0x2000)
        .map_err(|_| "vm: decommit failed")?;
    if query(space.root, base).is_some() || demand_zero_pending(space, base) {
        return Err("vm: decommit left page state");
    }
    if frame::free_frames() != free_before {
        return Err("vm: decommit did not return frames");
    }
    if list.stats(space).reserved_bytes != 0x10000 {
        return Err("vm: decommit dropped the reservation");
    }
    // Decommitting already reserved pages is a documented no-op.
    list.decommit(space, base + 0x2000, 0x1000)
        .map_err(|_| "vm: reserved decommit failed")?;

    // Recommit hands back zeroed pages after the first touch.
    list.commit(space, base, 0x1000, PAGE_READWRITE)
        .map_err(|_| "vm: recommit failed")?;
    if !resolve_demand_zero(space, base, false, false) {
        return Err("vm: recommit did not resolve");
    }
    if space
        .read_u64(base)
        .map_err(|_| "vm: reread recommitted page failed")?
        != 0
    {
        return Err("vm: recommitted page not zeroed");
    }

    list.release(space, base)
        .map_err(|_| "vm: release failed")?;
    if !list.is_empty() {
        return Err("vm: release left areas behind");
    }
    if frame::free_frames() != free_before {
        return Err("vm: release did not return frames");
    }
    Ok(())
}

/// Invalid ranges and operations that must be rejected without side effects.
fn rejections(space: &AddressSpace, list: &mut VmList) -> Result<(), &'static str> {
    if list.reserve(space, 0, 0, PAGE_READWRITE, VmKind::Private) != Err(VmError::InvalidRange) {
        return Err("vm: zero-size reserve accepted");
    }
    if list.reserve(space, 0, 0x800, PAGE_READWRITE, VmKind::Private) != Err(VmError::InvalidRange) {
        return Err("vm: unaligned reserve accepted");
    }
    if list.reserve(
        space,
        paging::USER_LIMIT,
        0x1000,
        PAGE_READWRITE,
        VmKind::Private,
    ) != Err(VmError::InvalidRange)
    {
        return Err("vm: reserve above the user limit accepted");
    }
    if list.reserve(
        space,
        0xFFFF_FFFF_FFFF_F000,
        0x2000,
        PAGE_READWRITE,
        VmKind::Private,
    ) != Err(VmError::InvalidRange)
    {
        return Err("vm: overflowing reserve accepted");
    }
    if list.commit(space, EXPLICIT, 0x1000, PAGE_READWRITE) != Err(VmError::NotFound) {
        return Err("vm: commit without reservation accepted");
    }
    if list.release(space, EXPLICIT) != Err(VmError::NotFound) {
        return Err("vm: release of unknown base accepted");
    }
    if list.decommit(space, EXPLICIT, 0x1000) != Err(VmError::NotFound) {
        return Err("vm: decommit of unknown base accepted");
    }
    Ok(())
}

/// One reservation split by commits still releases as a unit; ranges spanning
/// two reservations are rejected.
fn overlapping_reservations(
    space: &AddressSpace,
    list: &mut VmList,
) -> Result<(), &'static str> {
    list.reserve(space, EXPLICIT, 0x2000, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm: explicit reserve failed")?;
    if list.reserve(
        space,
        EXPLICIT + 0x1000,
        0x1000,
        PAGE_READWRITE,
        VmKind::Private,
    ) != Err(VmError::Conflict)
    {
        return Err("vm: overlapping reserve accepted");
    }
    if list.reserve(
        space,
        EXPLICIT - 0x1000,
        0x2000,
        PAGE_READWRITE,
        VmKind::Private,
    ) != Err(VmError::Conflict)
    {
        return Err("vm: preceding overlap accepted");
    }
    let neighbour = EXPLICIT + 0x2000;
    list.reserve(space, neighbour, 0x1000, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm: neighbour reserve failed")?;
    // A commit spanning two reservations is rejected by the single-owner rule.
    if list.commit(space, EXPLICIT, 0x3000, PAGE_READWRITE) != Err(VmError::WrongState) {
        return Err("vm: cross-reservation commit accepted");
    }
    list.commit(space, EXPLICIT, 0x1000, PAGE_READWRITE)
        .map_err(|_| "vm: partial commit failed")?;
    // Release still acts on the whole reservation from its base.
    list.release(space, EXPLICIT)
        .map_err(|_| "vm: composite release failed")?;
    list.release(space, neighbour)
        .map_err(|_| "vm: neighbour release failed")?;
    if !list.is_empty() {
        return Err("vm: reservations not fully released");
    }
    Ok(())
}

/// Kernel-created regions are owned but not modifiable through the allocator
/// API, and registration verifies page-table consistency.
fn fixed_regions(space: &AddressSpace, list: &mut VmList) -> Result<(), &'static str> {
    space
        .map_new_page(FIXED, PAGE_USER | PAGE_WRITABLE | PAGE_NX)
        .ok_or("vm: fixed page map failed")?;
    // Committed registration over an unmapped range is inconsistent.
    if list.register_fixed(
        space,
        FIXED + 0x1000,
        0x1000,
        PAGE_READWRITE,
        VmKind::Stack,
        VmState::Committed,
    ) != Err(VmError::Conflict)
    {
        return Err("vm: committed registration accepted unmapped page");
    }
    list.register_fixed(
        space,
        FIXED,
        0x1000,
        PAGE_READWRITE,
        VmKind::Stack,
        VmState::Committed,
    )
    .map_err(|_| "vm: fixed registration failed")?;
    if list.register_fixed(
        space,
        FIXED,
        0x1000,
        PAGE_READWRITE,
        VmKind::Stack,
        VmState::Committed,
    ) != Err(VmError::Conflict)
    {
        return Err("vm: duplicate fixed registration accepted");
    }
    if list.release(space, FIXED) != Err(VmError::WrongOrigin) {
        return Err("vm: fixed region released through allocator");
    }
    if list.decommit(space, FIXED, 0x1000) != Err(VmError::WrongOrigin) {
        return Err("vm: fixed region decommitted through allocator");
    }
    list.remove_fixed(FIXED);
    if !list.is_empty() {
        return Err("vm: fixed removal left areas");
    }
    Ok(())
}

/// Guard bounds classify faults, cap growth and keep the allocator out of the
/// reserved guard region.
fn stack_policy(space: &AddressSpace, list: &mut VmList) -> Result<(), &'static str> {
    let stack_top = FIXED + 0x10_0000;
    let stack_size = 0x2000;
    let bounds =
        StackBounds::new(stack_top, stack_size, stack_size).ok_or("vm: stack bounds failed")?;
    let stack_base = bounds.stack_base();
    for offset in (0..stack_size).step_by(4096) {
        space
            .map_new_page(stack_base + offset, PAGE_USER | PAGE_WRITABLE | PAGE_NX)
            .ok_or("vm: stack map failed")?;
    }
    if bounds.guard_base() != stack_base - STACK_GUARD_SIZE {
        return Err("vm: guard base wrong");
    }
    if bounds.classify(bounds.guard_base()) != Some(StackFault::Guard) {
        return Err("vm: guard address not classified");
    }
    if bounds.classify(bounds.stack_top() - 1) != Some(StackFault::Committed) {
        return Err("vm: stack address not classified");
    }
    if bounds.classify(stack_top).is_some() {
        return Err("vm: address above stack classified");
    }
    // No declared slack: the guard is a hard bound.
    if bounds.may_grow_to(bounds.guard_base()) {
        return Err("vm: stack grew without slack");
    }
    let growable = StackBounds::new(stack_top, stack_size, stack_size + STACK_GUARD_SIZE)
        .ok_or("vm: growable bounds failed")?;
    if !growable.may_grow_to(stack_base - 0x1000) {
        return Err("vm: stack growth inside the bound rejected");
    }
    if growable.may_grow_to(bounds.guard_base() - 0x1000) {
        return Err("vm: stack growth below the guard accepted");
    }

    list.register_fixed(
        space,
        bounds.guard_base(),
        STACK_GUARD_SIZE,
        PAGE_NOACCESS,
        VmKind::Guard,
        VmState::Reserved,
    )
    .map_err(|_| "vm: guard registration failed")?;
    if resolve_demand_zero(space, bounds.guard_base(), false, false) {
        return Err("vm: guard resolved as demand-zero");
    }
    list.register_fixed(
        space,
        stack_base,
        stack_size,
        PAGE_READWRITE,
        VmKind::Stack,
        VmState::Committed,
    )
    .map_err(|_| "vm: stack registration failed")?;
    if list.commit(space, bounds.guard_base(), 0x1000, PAGE_READWRITE)
        != Err(VmError::WrongOrigin)
    {
        return Err("vm: guard committed through allocator");
    }
    if list.reserve(
        space,
        bounds.guard_base(),
        0x1000,
        PAGE_READWRITE,
        VmKind::Private,
    ) != Err(VmError::Conflict)
    {
        return Err("vm: allocator reserved inside a guard");
    }
    Ok(())
}
