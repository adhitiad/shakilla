# TASK-03 — Windows Compatibility Contract and Conformance Matrix

- Priority: P1
- Status: Not started
- Audit: A-03, A-12
- Depends on: TASK-02

## Objective
Define exactly which Windows binary and API behaviors Shakilla supports, and prove each “Working” entry with executable tests.

## Scope
- Separate Implemented, Tested, Partial, Stub, Unsupported, and Planned.
- For each API, record ABI/signature, supported flags, parameter constraints, error behavior, and test evidence.
- Distinguish Shakilla's private syscall numbering from Windows NT syscall compatibility.
- Add a small representative PE test suite; do not claim broad app compatibility from one hello program.
- Document unsupported DLLs and PE features.

## Checklist
- [ ] Define status vocabulary and evidence requirements.
- [ ] Audit every row in `docs/public/api-reference.md` against implementation.
- [ ] Add a sample test for every API marked Tested/Working.
- [ ] Test success and failure paths for each API.
- [ ] Document unsupported DLL imports and binary formats.
- [ ] Align README wording with the actual compatibility boundary.
- [ ] Link test artifacts or source markers from the matrix.

## Acceptance criteria
Every claimed working API has a repeatable test and documented constraints. No text implies general Windows application compatibility.

## Out of scope
Implementing all Win32 APIs or using an unmodified Windows kernel syscall ABI.
