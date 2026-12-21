# TASK-03 — Windows Compatibility Contract and Conformance Matrix

- Priority: P1
- Status: Not started
- Audit: A-03, A-12
- Depends on: TASK-02

## Objective
Define exactly which Windows binary and API behaviors Shakilla supports, and prove each “Working” entry with executable tests. Maintain a workload register that records which third-party applications have actually been inspected, loaded, executed, or conformance-tested on Shakilla.

## Scope
- Separate Implemented, Tested, Partial, Stub, Unsupported, and Planned.
- For each API, record ABI/signature, supported flags, parameter constraints, error behavior, and test evidence.
- Distinguish Shakilla's private syscall numbering from Windows NT syscall compatibility.
- Add a small representative PE test suite; do not claim broad app compatibility from one hello program.
- Maintain the [application compatibility workload register](../application-compatibility-workloads.md).
- Document unsupported DLLs and PE features.

## Checklist
- [ ] Define status vocabulary and evidence requirements.
- [ ] Audit every row in `docs/public/api-reference.md` against implementation.
- [ ] Add a sample test for every API marked Tested/Working.
- [ ] Test success and failure paths for each API.
- [ ] Document unsupported DLL imports and binary formats.
- [ ] For each proposed external PE workload, inventory imports, subsystem, runtime dependencies, and required OS facilities before attempting execution.
- [ ] Record binary SHA-256, upstream version/commit, target architecture, execution environment, test scenario, exit status, and captured evidence for every executed workload.
- [ ] Distinguish Reference only, Candidate, Inspected, Loaded, Executed, Conformance-tested, and Blocked; successful mapping is not execution.
- [ ] Treat WinRust as an API/import study source; do not use its complete shell or installer as a compatibility gate.
- [ ] Align README wording with the actual compatibility boundary.
- [ ] Link test artifacts or source markers from the matrix.

## External reference
See [External Reference Review](../audit/2026-12-21-external-reference-review.md). The-Rustceeans/WinRust is a Windows desktop-shell application, not an operating system. Its source may help identify real Windows API usage, but only small, independently runnable binaries should be considered after static dependency analysis. The full shell and system-changing installer are outside this task's current test scope.

## Acceptance criteria
Every claimed working API has a repeatable test and documented constraints. Every third-party application described as running on Shakilla has evidence that the guest entered and executed that exact binary and completed a defined scenario. A compatibility claim additionally requires repeatable conformance results for its documented scope. No text implies general Windows application compatibility.

## Out of scope
Implementing all Win32 APIs or using an unmodified Windows kernel syscall ABI.
