# TASK-23 — Windowing and GUI

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-19 (software rendering/composition baseline), TASK-15 (driver framework — display)
- Execution gates: TASK-19, TASK-15, TASK-08 (deterministic input)

## Objective
Define and build Shakilla's windowing/GUI layer: the window system, compositing and input model that user-mode GUI applications need — and nothing more than that is claimed until executable evidence exists. This task is the primary gate for default apps (TASK-22) and for every later task that touches GUI, windowing, graphics or input.

## Scope
- Define the windowing/GUI contract: window creation and teardown, the compositing/present model, the event loop and message/input model, focus/activation, and the boundary between the window layer and the app (which APIs apps reach through).
- Build the software rendering/composition baseline on TASK-19's driver interface; keep GPU acceleration out of scope (TASK-19 owns that).
- Define the GUI input event model tied to TASK-08's deterministic input path (injected bytes, keyboard/mouse events in QEMU), so GUI tests are repeatable.
- Keep every GUI claim bounded: a GUI-capable sample prints a recognizable serial marker; no app is described as running until it reaches the workload register's evidence stages.
- Gate default apps (TASK-22) and the downstream Later tasks (TASK-20, TASK-21) on this task.

## Checklist
- [ ] Agree the windowing/GUI contract (window lifecycle, compositing, event loop, input model, app boundary).
- [ ] Define the window/compositing surface on top of the software rendering baseline (TASK-19).
- [ ] Define the input event model tied to deterministic QEMU input (TASK-08).
- [ ] Add a GUI-capable sample (ring-3, ring-0 evidence) that prints a recognizable serial marker.
- [x] Gate TASK-22 (default apps) and TASK-20/TASK-21 on this task.
- [x] Update roadmap.md and in-progress/README.md.

## Acceptance criteria
The windowing/GUI contract is written and bounded (window lifecycle, compositing, event loop, input model, app boundary); a defined sample runs with guest-side serial markers and QEMU exit code 33; and no task description claims a GUI or windowing capability that has not been exercised in the defined scenario.

## External reference
The four default-app candidates in TASK-22 are Windows desktop products (GUI-heavy, installer-based, some Windows-only). None of them is a first-pass compatibility target; this task is the contract they depend on.

## Out of scope
GPU acceleration and GPU-targeted composition (TASK-19), 3D APIs, a full desktop shell, multitouch, and any general Windows desktop-shell claim.
