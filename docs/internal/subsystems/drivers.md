# Drivers

## COM1 serial (`console.rs`)

- Port `0x3F8`, 115200 baud, 8N1, FIFO enabled, polled transmitter.
- `\n` is translated to `\r\n`.
- Only output is used today; there is no serial input path.

## Interrupt controller and timer (`arch/interrupts.rs`)

- 8259 PIC remapped to vectors `0x20..0x2F`.
- IRQ0: PIT at 100 Hz increments `interrupts::TICKS`; used for
  `NtDelayExecution`, `NtQueryPerformanceCounter` and scheduler quanta.
- IRQ1: keyboard (see below).
- All other IRQs stay masked.

## Console input (`input.rs`, `syscalls/io.rs`)

- PS/2 keyboard: IRQ1 reads port `0x60`, translates set-1 make codes into bytes
  in a 256-byte ring buffer. US layout with Shift/Caps Lock. Implemented but
  not verified end-to-end via QEMU monitor `sendkey` (see verification gap
  below).
- COM2 serial input (`read_com2_byte` at port 0x2F8): polled line status
  register and receive data register. Used by `NtReadFile` on stdin
  (`HANDLE_STDIN`). The automated QEMU test feeds bytes through a TCP chardev
  socket attached to COM2 (`-chardev
  socket,host=127.0.0.1,port=45458,server=on,wait=off,id=charstdin` plus
  `-serial chardev:charstdin`, identical on the native and WSL paths; see
  `xtask/src/qemu/stdin.rs`), which is more reliable than monitor `sendkey`
  under `-display none`.
- `NtReadFile` on stdin blocks until the requested bytes are available,
  halting with interrupts enabled so the PIT tick keeps running; the wait loop
  calls `usb_poll()` before each `hlt`, so xHCI HID interrupt-IN completions
  are serviced while stdin blocks.
- xHCI HID keyboard: QEMU `sendkey h` is sent over the HMP monitor TCP socket
  (default port `45459`, `SHAKILLA_MONITOR_PORT`) after `STDIN_READY`. The
  guest configures the HID interrupt-IN endpoint (Configure Endpoint, DCI 3 on
  QEMU), polls its TRB ring from `usb_poll()`, decodes the 8-byte boot
  keyboard report and prints `XHCI_HID_INPUT_OK len=8` only on a non-empty
  report. The injector waits for that marker before sending the COM2 byte.

**Verification gap:** PS/2 keyboard IRQ delivery via QEMU monitor `sendkey`
has not been isolated from the xHCI HID path. COM2 input via TCP socket is
verified end-to-end (`STDIN_OK` marker) under both BIOS and UEFI after COM2
UART initialization was added to `input::init()`. The xHCI HID path is
verified on QEMU under BIOS and UEFI (`XHCI_HID_INPUT_OK`); no physical xHCI
controller or USB mouse has been tested.

## VGA text mode (`drivers/vga.rs`)

- 80x25 text buffer at physical `0xB8000`, accessed through the kernel direct
  map; `init` clears the screen and resets the cursor to `(0, 0)`.
- `draw_rgb_preview` downscales any RGB24 frame (upscaling small frames) into an
  80x25 mosaic of space cells whose background is the nearest CGA 16-colour
  palette entry to the source region's average colour.
- `cell_attribute` reads a cell's attribute byte for the boot self-test. There
  is no graphics framebuffer driver and preview does not move the text cursor.

## UVC streaming negotiation (`usb/uvc_negotiate.rs`, `usb/uvc_stream.rs`)

- `uvc_start_stream()` proposes the first advertised format/frame/default
  interval via `VS_PROBE_CONTROL` (`SET_CUR` then `GET_CUR`), then commits the
  device's exact probe answer via `SET_CUR` to `VS_COMMIT_CONTROL`.
- The control payload is 26 bytes for UVC 1.0, 34 bytes for UVC 1.1-1.4 and
  48 bytes for UVC 1.5+ (`bcdUVC` thresholds `0x0110` and `0x0150`). UVC 1.5
  extension bytes 34..48 are zeroed on SET_CUR and ignored on GET_CUR. Requests
  are class interface transfers (`0xA1` GET, `0x21` SET) with the control
  selector in `wValue[15:8]`.
- Probe/commit runs before entering the streaming alternate setting. The
  answer is validated against advertised format/frame indices and nonzero
  interval, max video frame size and max payload transfer size; failure aborts
  stream start. Negotiated sizes bound the frame assembler and isochronous
  packet size.
- Boot self-test (`usb/uvc_negotiate_selftest.rs`) exercises both control
  layouts and the full SET_CUR/GET_CUR/SET_CUR sequence through a mock
  transfer, including commit-payload equality and rejection paths. QEMU has
  no physical UVC camera, so hardware negotiation is not yet verified.

## Baseline JPEG / MJPEG decode (`usb/jpeg/`)

- MJPEG frames are decoded by a baseline JPEG decoder: SOI/DQT/DHT/SOF0/DRI/SOS
  parsing, canonical Huffman decode with `0xFF00` byte unstuffing and restart
  markers, dequantization, a 2^16-scaled fixed-point 8x8 integer IDCT,
  nearest-neighbour chroma upsampling (4:4:4, 4:2:2, 4:2:0) and BT.601
  YCbCr-to-RGB24 conversion matching the YUY2 path.
- The ITU T.81 Annex K default Huffman tables are preloaded so frames without
  DHT decode. 8-bit precision, grayscale and 3-component images are supported;
  progressive (SOF2), arithmetic, 12-bit, CMYK and multi-scan streams are
  rejected. Output is capped by a 4-megapixel pixel limit.
- Boot self-test (`usb/jpeg_selftest.rs`) feeds real libjpeg/Pillow output:
  colour quadrants at 4:4:4, 4:2:2 and 4:2:0, a grayscale gradient, and
  rejection of progressive, dimension-mismatched, truncated and non-JPEG input.
  A pass prints `UVC_MJPEG_OK`. No real camera MJPEG stream has been verified.

## UVC frame consumer (`usb/uvc_consumer.rs`, `usb/uvc_bmp.rs`)

- `syscalls::dispatch` polls USB and then calls
  `uvc_consumer::consume_pending(&mut process.state.writable_fs)`, which drains
  assembled frames through `uvc_take_decoded_frame()`.
- Decoded frames (YUY2 and MJPEG) are encoded as uncompressed bottom-up 24-bit
  BMP files and stored at `C:\Shakilla\UVC\frame_NNNN.bmp` in the running
  process's writable filesystem. Formats without a decoder are stored verbatim
  as `frame_NNNN.raw`.
- The capture ring uses 8 slots (`UVC_CAPTURE_SLOTS`). Reusing a slot with a
  different extension leaves the earlier file in place, so storage is bounded
  by one file per slot and extension (`2 * slots` files).
- Every decoded frame is also drawn to the VGA text-mode preview. Boot
  self-test (`usb/uvc_selftest.rs`) exercises descriptors, assembly, decoding,
  the bounded frame buffer, BMP encoding/readback and VGA cells; success prints
  `UVC_SELFTEST_OK`, `UVC_NEGOTIATE_OK`, `UVC_CONSUMER_OK` and `UVC_MJPEG_OK`.

## Driver framework (`drivers/framework/`)

Version 1 (2026-12-23). Contract: this section. Code: `device.rs`,
`driver.rs`, `registry.rs`, `irq.rs`, `dma.rs`, `pci_scan.rs`, `legacy.rs`,
`selftest.rs`.

**Support-status rule (TASK-15 / Fase 4):** printer/scanner, smart-card/token, fingerprint/biometric, and speech/voice I/O are **Planned / Out of scope** until a named device model or physical device has a reproducible test path and end-to-end evidence. No stub marks them supported. Speech/voice I/O is a software layer on top of audio, not a USB device class. VRAM/multi-GPU discovery remains blocked on TASK-15/TASK-14 contract maturity.

### Object model

- A `Device` carries an immutable `DeviceId` (bus, PCI location or platform
  name, vendor/device IDs, class/subclass/prog-if) and up to 8 `Resource`s
  (MMIO window, I/O port window, IRQ line, DMA address limit).
- A `Driver` is a `Sync` object with `name`, `matches`, and the lifecycle
  callbacks `probe`, `start`, `suspend`, `resume`, `stop`, `remove`. Drivers are
  registered as `&'static dyn Driver`; per-device state lives in the driver.
- The registry is keyed by `DeviceKey` (`pci:BB:DD.F` or `platform:NAME`). A
  device is bound to at most one driver, which is what makes resource ownership
  exclusive.

### Lifecycle

| State | Entered by | Legal next states |
| --- | --- | --- |
| Discovered | bus scan / platform registration | Matched, Removed |
| Matched | driver matched | Probed, Failed, Removed |
| Probed | `probe` succeeded | Started, Failed, Removed |
| Started | `start` succeeded | Suspended, Stopped, Failed, Removed |
| Suspended | `suspend` succeeded | Started, Failed, Removed |
| Stopped | `stop` succeeded | Matched (rebind), Removed |
| Failed | probe/start/suspend/resume error | Matched (`recover_device`), Removed |
| Removed | removal | — |

Illegal transitions are rejected by the registry, not by driver convention.
Driver callbacks run without the registry lock held, so a driver may call back
into the registry.

### Resource ownership

- Resources are declared once at discovery and handed only to the bound
  driver through `&Device`. No second driver can bind while one is bound.
- `Resource::Mmio`/`IoPort` carry the PCI BAR index, so a driver asks for the
  exact BAR it owns (`mmio_bar(5)` for AHCI, `io_port_bar(0)` for legacy
  virtio) instead of guessing by enumeration order.
- `Resource::MappedMemory` is the exception to physical addressing: firmware
  (the bootloader) already mapped the window, so the address is a kernel
  virtual address. The boot framebuffer uses it.
- PCI BARs are decoded and sized at discovery: the BAR is written with all
  ones while the command register's I/O and memory decoding are disabled, the
  read-back mask gives the length, then the original BAR and command word are
  restored. 64-bit memory BARs consume two BAR slots, and only header type 0
  functions are decoded.
- An IRQ line is owned from `irq::register` until the matching
  `irq::unregister` in `stop`.

### DMA

- `DmaBuffer::new(len, max_addr)` allocates physically contiguous frames below
  the device's address limit (`Device::dma_limit` when the device declares a
  `Dma` resource), zeroes them, and frees them on drop. The buffer is
  exclusively owned until then.
- x86_64 DMA is cache-coherent for the devices in this kernel, so no explicit
  flush is required. A non-coherent device or architecture needs a flush hook
  before this contract can cover it.

### Interrupts and deferred work

- Legacy PIC lines 0..15 are registered through the framework (2 handlers per
  line). Handlers report whether they handled the interrupt; `dispatch` copies
  them out under the lock, calls them after releasing it, and returns the
  handled count. A line nobody claims is still EOIed (the PIC must be
  released) but counted and masked to stop a storm from an unclaimed level
  source. IRQ0 (PIT) and the exception vectors stay arch-owned.
- `defer` queues work from IRQ context; `drain_deferred` runs at the syscall
  boundary, where FMASK guarantees interrupts are disabled on the local CPU.
  Registration and draining therefore never deadlock against a handler on the
  same CPU.
- MSI/MSI-X and IOAPIC routing are not part of this version; TASK-13 owns the
  APIC/SMP interrupt infrastructure.

### Registry behaviour and self-test

- Unsupported devices stay `Discovered`; a driver failure marks only that
  device `Failed` and the boot continues (the ATA adapter does exactly that
  when no disk is attached).
- `DRIVER_MODEL_OK` is a required boot marker. The self-test runs on an empty
  registry before real discovery and covers: class and PCI-ID matching,
  duplicate device rejection, no-driver rejection, probe failure
  (`NoDevice`, `Unsupported`), start failure (`Timeout`, `DmaFailure`),
  recovery to Started, suspend/resume/stop/remove hooks, illegal transitions,
  exclusive binding, IRQ registration/dispatch/unregistration, deferred-queue
  overflow and DMA address-limit plus frame reclamation.

### Virtio (legacy PCI transport)

`drivers/virtio/` implements the virtio 0.9.5 legacy PCI transport and
virtio-blk on top of the framework:

- Transport (`pci.rs`): I/O BAR0 header (device/guest features, queue select,
  address, notify, status, ISR, device configuration). The handshake is
  reset -> ACK -> DRIVER -> feature negotiation -> queue PFN -> DRIVER_OK; a
  required feature the device does not offer marks it Failed.
- Queue (`queue.rs`): split virtqueue in one contiguous DMA region -
  descriptor table, available ring and a 4096-byte-aligned used ring. It
  supports synchronous wait and non-blocking `poll_used()` for async slots.
- Block driver (`blk.rs` + `blk/async_io.rs`): synchronous three-descriptor
  request chain (header, one 512-byte sector, status) inside one DMA page,
  plus bounded async slots (per-slot DMA buffers, fixed descriptor chains,
  non-blocking submit/poll/reset) exposed through the `block_io` contract.
  Flush (`VIRTIO_BLK_T_FLUSH`) is supported when the device advertises
  `VIRTIO_BLK_F_FLUSH`; the boot self-test issues a flush after write/read-back
  when supported. Bounds/invalid/read-only checks reject bad requests. The boot
  self-test writes a pattern to the last sector, reads it back, checks the range
  guard and prints `VIRTIO_BLK_OK`; a timeout resets and re-arms the device before returning.
- Single instance, matched by PCI ID `1AF4:1001` (transitional virtio-blk).
  Modern virtio 1.x transport and multiqueue are follow-ups.
- Network driver (`net.rs`): matched by PCI ID `1AF4:1000` (transitional
  virtio-net). Single TX/RX queue with polled completion. Send/recv path is
  implemented. Kernel-level socket API self-test (`net::selftest()`) verifies
  TCP/UDP socket creation and binding, printing `NETWORK_TEST_OK`. Physical
  NIC validation and end-to-end packet exchange testing pending hardware
  availability.

### AHCI (SATA)

`drivers/ahci/` implements a polled AHCI 1.3 host controller driver:

- `hba.rs`: HBA and port registers (CAP, GHC, PI, PxCLB/PxFB, PxCMD, PxTFD,
  PxSSTS, PxSIG, PxCI, PxIE), engine start/stop, port discovery by SATA status
  and device signature. CAP.NP is bits 4:0 and CAP.S64A gates 64-bit DMA.
- `controller.rs`: one command slot, register H2D FIS, one PRDT entry, 1 KiB
  command list, 256-byte FIS receive area, command table page. IDENTIFY DEVICE
  reads capacity; LBA48 READ/WRITE DMA EXT transfer one 512-byte sector. A
  task-file error is logged from the D2H FIS and returned as a bus error.
- `driver.rs`: framework adapter matching PCI class 01/06/01, ABAR = BAR5,
  `AHCI_OK sectors=N` marker, quiesce on suspend/stop and re-identify on resume.
  When firmware assigns a legacy INTx line in 2..16, the driver claims it
  through the IRQ registry, unmasks it and waits for the completion interrupt
  (`sti; hlt` bounded window); otherwise it falls back to polling PxCI.

### NVMe

`drivers/nvme/` implements a polled NVMe 1.4 controller driver:

- `registers.rs`: controller registers (CAP, CC, CSTS, AQA, ASQ, ACQ), enable
  and disable with ready waits, doorbell geometry (`4 << CAP.DSTRD`).
- `queue.rs`: one queue pair with its own SQ/CQ DMA pages, tail/head tracking,
  the phase-bit completion protocol, and a spin-based timeout. The completion
  ring is cleared on re-arm after a controller reset.
- `controller.rs`: admin queue setup, Identify Namespace (CNS 0x00), one I/O
  queue pair (Create CQ then SQ with PRP1 = queue memory), 512-byte LBA read
  and write through a single PRP entry. Only 512-byte logical blocks are
  accepted.
- `driver.rs`: framework adapter matching PCI class 01/08/02, registers in
  BAR0, `NVME_OK sectors=N` marker.

### Display / framebuffer contract

`drivers/display/` defines the low-level display contract consumed by the
graphics layer (TASK-19):

- `SurfaceInfo`: width, height, pitch in bytes per scanline, bytes per pixel
  (1..=4), `PixelFormat` (`Rgb`, `Bgr`, `Gray`) and mapped byte length.
  `validate` rejects zero geometry, a pixel size outside 1..=4, a pitch
  smaller than one scanline and buffers shorter than `pitch * height`.
- `Surface`: bounds-checked exclusive view over the pixel memory.
  `put_pixel`/`get_pixel` encode the native format (padding bytes are written
  as zero), `fill_rect` rejects any rectangle crossing the surface edge, and
  an out-of-range coordinate is an `OutOfBounds` error, never a silent write.
- `DisplayDevice`: `surface_info`, `surface` (temporary exclusive pixels) and
  `present` (flush for GPUs, no-op for linear framebuffers). The driver owns
  the surface memory; consumers never receive the raw pointer.
- `SurfaceBuffer` (`buffer.rs`): owned, zeroed off-screen pixel buffer with
  bounded allocation (`MAX_SURFACE_BYTES = 64 * 1024 * 1024`, rejects oversize
  with `DisplayError::TooLarge`) and `as_surface()` for bounds-checked drawing.
  `selftest.rs` runs a deterministic off-screen-only check at display register
  time and prints `GRAPHICS_SURFACE_OK` (or `GRAPHICS_SURFACE_FAIL <reason>`).
- `compositor.rs` / `frame.rs` (Phase B): bounded software compositor
  (ordered layers, clipping, damage union, no compose heap allocation) and
  `FrameTracker`/`FrameStats` (fixed 32-sample window, monotonic `now_ns()`,
  dropped-frame counter). `register()` runs their self-tests and prints
  `GRAPHICS_COMPOSITOR_OK` (or `GRAPHICS_COMPOSITOR_FAIL <reason>`).
- `presenter.rs` (Phase C): software present path composes layers into a
  `DisplayDevice` and calls `present()` only after successful compose.
  `try_present_boot_framebuffer()` returns `Ok(false)` when no boot framebuffer
  is active (explicit fallback). `register()` runs an off-screen/mock self-test
  and prints `GRAPHICS_PRESENT_OK` (or `GRAPHICS_PRESENT_FAIL <reason>`).
- `gpu_contract/` (Phase D0 prep, software-only): bounded GPU command/resource/
  fence validation contract (fixed-capacity resource table and fence queue,
  explicit `GpuError`, device-loss state/propagation) with a deterministic
  self-test. `register()` prints `GRAPHICS_GPU_CONTRACT_OK` (or
  `GRAPHICS_GPU_CONTRACT_FAIL <reason>`). No hardware submission/acceleration.
- `drivers/virtio/gpu.rs` (Phase D1/D2, QEMU virtio-gpu 2D): real controlq command
  path (`GET_DISPLAY_INFO`, `RESOURCE_CREATE_2D`, `ATTACH_BACKING`,
  `SET_SCANOUT`, `TRANSFER_TO_HOST_2D`, `RESOURCE_FLUSH`) with response
  validation; boot self-test prints `VIRTIO_GPU_2D_OK` / `VIRTIO_GPU_2D_FAIL`.
  D2 adds fixed-scanout present (`try_present_frame`) used by presenter
  fallback path; self-test marker `VIRTIO_GPU_PRESENT_OK`/`VIRTIO_GPU_PRESENT_FAIL`.
  2D only, no virgl/3D/accel.
- GPU transport (command submission, fences, VRAM objects) is the next layer
  and is not implemented yet; TASK-19 owns composition and presentation
  policy above this contract.

`bootfb.rs` adopts the bootloader-mapped firmware framebuffer
(`Resource::MappedMemory`), validates it and self-tests by drawing an 8x8
marker, reading every pixel back, restoring the originals and verifying the
restore. The marker is `FRAMEBUFFER_OK WxH`.

### Audio (AC'97)

`drivers/audio/` implements the Intel 82801AA AC'97 controller:

- Mixer (NAM, BAR0) and bus-master (NABM, BAR1) I/O register access.
- Codec reset followed by a vendor-ID ready poll, then master and PCM-out
  unmute.
- PCM out through the buffer descriptor list: one 8-byte descriptor with the
  buffer address and length in 16-bit samples plus the IOC flag. 50 ms of a
  440 Hz stereo sine at 48 kHz is generated from an integer sine table,
  completion is polled through the PO status register, then the engine is
  stopped and the status cleared. The QEMU AC'97 device feeds a WAV backend,
  so played samples are captured on the host side.
- Marker `AUDIO_OK codec=0x8384`.
- Not supported: capture (microphone), variable sample rates, multiple
  streams, interrupt-driven completion, HDA.

### Power management (ACPI)

`arch/acpi.rs` and `arch/aml.rs` discover the FADT and DSDT:

- FADT: PM1a/PM1b control blocks, SCI IRQ, reset register and value (when the
  RESET_REG flag is set).
- DSDT `\_S1_`..`\_S5_`: a minimal AML scanner (not an interpreter) matches
  `Name(_Sx_, Package(...))`, decodes the package length and the first two
  integer elements (SLP_TYP for PM1a/PM1b), and validates them as 3-bit sleep
  types. Only the DSDT is scanned; runtime-built `_Sx_` objects are not
  evaluated.
- `power::shutdown` enters S5 with the enumerated `_S5_` SLP_TYP values (the
  conventional value 5 is only a fallback when firmware defines none);
  `power::restart` uses the ACPI reset register, then the PCI reset control
  port, then the 8042 pulse, then a triple fault.
- The registry provides `suspend_all`/`resume_all`, exercised by the framework
  self-test, so the device side of a sleep path is ready.
- S1-S4 entry is not implemented: after SLP_EN the machine resumes through
  firmware wake code, and the kernel has no wake trampoline or device-restore
  path; QEMU also cannot wake a suspended guest without host interaction.
  Entering them would hang the machine, so they are refused rather than
  half-implemented.

### MSI/MSI-X

PCI capability-list discovery is implemented (`arch/pci.rs`):
`interrupt_capabilities` walks the list (bounded; the status register gates
it) and reports MSI vector count (`1 << MMC`), 64-bit capability and
per-vector masking, plus MSI-X table size, BAR indicator and table offset.

MSI-X delivery is implemented and tested (`arch/interrupts.rs`,
`arch/msi.rs`, `drivers/nvme/`):

- Vectors `0x50..0x5F` have IDT stubs and a handler table with
  `allocate_vector`/`free_vector`; the dispatcher calls the handler and sends
  the EOI to the local APIC (never the 8259 PIC).
- The local APIC is enabled before drivers bind (`main` discovers the MADT
  first); `arch::smp::start` re-initializes it later, which is idempotent.
- `msix_enable` programs table entry 0 (mask, address, data, unmask) and sets
  the function enable bit. The NVMe I/O completion queue is created with
  interrupts enabled and verified at boot: the driver submits a read, waits in
  a bounded `sti; hlt; cli` window (the PIT guarantees a wakeup within 10 ms),
  and only then consumes the completion. `NVME_OK` therefore implies a real
  MSI-X interrupt was delivered and EOIed.

MSI (non-MSI-X) is implemented and tested against QEMU's `edu` test device
(`arch/msi.rs::msi_enable`, `drivers/edu.rs`): the message address targets the
local APIC, one message is enabled, the delivered vector is dispatched through
the dynamic vector table and EOIed at the LAPIC. `MSI_OK` is the marker. The
edu device is a QEMU teaching device, not hardware, but it is the one emulated
PCI function that actually calls `msi_notify`.

Not implemented: multiple table entries (only entry 0 is used). Per-vector
masking is implemented (`msix_set_entry_mask`) and verified: with entry 0
masked a command completes without delivering an interrupt, and unmasking
restores delivery. QEMU's AHCI never calls `msi_notify` (it only raises the legacy INTx
line), so MSI cannot be signalled by it; the AHCI driver is instead
interrupt-driven over that legacy INTx line when firmware assigns one.

## Hardware support matrix

Version 1 (2026-12-23). A row may only move to **Tested-QEMU** with a repeatable
marker in the automated boot test. Source presence is never support.

Evidence levels: **Tested-QEMU** (automated marker), **Boot-log**
(initialized and logged, no functional test), **Legacy-owned** (framework
tracks the device; an existing subsystem owns the hardware), **Registered**
(discovered, no driver), **Planned**, **Unsupported**.

| Device class | Vendor:Device / location | Bus | Driver | Supported | Not supported | Evidence | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VGA text console | 0xB8000, CRTC 0x3D4 | platform | `vga-text` | 80x25 text, cursor, RGB24 preview mosaic | graphics framebuffer, acceleration, mode setting | `[VGA] Text mode driver initialized`; lifecycle Started | Tested-QEMU |
| PS/2 keyboard | 0x60/0x64, IRQ1 | platform | `ps2-keyboard` | set-1 scancodes, Shift/Caps, 256-byte ring buffer | mouse, end-to-end key injection, hotplug | IRQ handler registered; lifecycle Started | Boot-log |
| UHCI host controller | `8086:7020`, class 0C/03/00 | PCI | `uhci` | USB 1.1, HID boot keyboard, synthetic UVC pipeline | EHCI/xHCI/OHCI, mass storage, real UVC camera, hotplug removal | `USB_ENUMERATION_OK`; lifecycle Started | Legacy-owned |
| ATA PIO disk | primary 0x1F0, IRQ14 | platform | `ata-pio` | LBA28 PIO sector read/write, FAT12/16 volume | AHCI/SATA, NVMe, DMA, hotplug | `FS_PERSIST_OK` with a disk image; Failed without one | Legacy-owned |
| Virtio block | `1AF4:1001`, QEMU `virtio-blk-pci` | PCI | `virtio-blk` | legacy I/O transport, single queue, 512-byte sector read/write, bounds check | modern virtio 1.x, multiqueue, MSI-X, hotplug, interrupt completion | `VIRTIO_BLK_OK` (write/read-back of the last sector) | Tested-QEMU |
| Virtio net | `1AF4:1000`, QEMU `virtio-net-pci` | PCI | `virtio-net` | legacy I/O transport, single TX/RX queue, polled completion, socket API (TCP/UDP create/bind) | modern virtio 1.x, multiqueue, MSI-X, interrupt completion, real packet I/O, physical NIC | `VIRTIO_NET_OK` (driver binds); `NETWORK_TEST_OK` (socket API self-test) | Tested-QEMU |
| NVMe | QEMU `nvme`, PCI class 01/08/02 | PCI | `nvme` | admin + one I/O queue pair, Identify Namespace, 512-byte LBA read/write | MSI-X, multiple queues, namespace management, non-512 LBA formats, hotplug | `NVME_OK` (write/read-back of the last block) | Tested-QEMU |
| AHCI/SATA | QEMU `ich9-ahci`, PCI class 01/06/01 | PCI | `ahci` | one ATA port, IDENTIFY, LBA48 DMA read/write, 64-bit DMA when CAP.S64A, legacy INTx interrupt-driven | MSI (QEMU AHCI cannot signal it), NCQ, hotplug, port multipliers, MSI-X, multi-port | `AHCI_OK` (write/read-back of the last sector) | Tested-QEMU |
| xHCI | QEMU `qemu-xhci`, PCI class 0C/03/30 | PCI | `xhci` | Controller bring-up, command/event rings, device slots, Address Device, EP0 control transfers, USB device enumeration (`0x80\|slot` logical addresses), Configure Endpoint for HID interrupt-IN, polled interrupt-IN TRB ring and HID boot keyboard report decode | Bulk/isochronous endpoint rings, SuperSpeed devices, hotplug removal, physical hardware, verified USB mouse input | `XHCI_OK` (enumerates QEMU `usb-kbd` into slot 1); `XHCI_HID_INPUT_OK` (monitor `sendkey h` decoded); lifecycle Started | Tested-QEMU |
| Display/GPU | firmware linear framebuffer (VBE/GOP window) | platform | `boot-framebuffer` | geometry validation, Rgb/Bgr/Gray, bounds-checked drawing, readback self-test | mode setting, double buffering, GPU acceleration | `FRAMEBUFFER_OK 1280x720` | Tested-QEMU |
| QEMU VGA adapter | `1234:1111` | PCI | — | firmware owns the mode; pixels reachable through the boot framebuffer | PCI-level mode setting | none | Registered |
| virtio-gpu (2D) | QEMU `virtio-gpu-pci` | PCI (legacy virtio) | controlq | — (polled) | 3D/virgl, fences, cursor, multi-scanout, accel | `VIRTIO_GPU_2D_OK` / `VIRTIO_GPU_2D_FAIL` (D1 2D command path) | Working (QEMU 2D path) |
| Physical GPU | — | PCI | — | — | vendor drivers, acceleration | none | Unsupported |
| Audio (AC'97) | `8086:2415`, PCI class 04/01/00 | PCI | `ac97` | codec reset/ready, unmute, 48 kHz 16-bit stereo PCM out via BDL, tone playback | capture, variable rates, HDA, multiple streams, IRQ completion | `AUDIO_OK codec=0x8384` | Tested-QEMU |
| ACPI power | FADT PM1a/PM1b, DSDT `_Sx_` | platform | arch power | reset register, S5 via `_S5_`, sleep-state enumeration (S1-S5), suspend/resume hooks | S1-S4 entry (no wake/restore path), S4 hibernation | `POWER_DISCOVERY_OK`; `[power]` S3/S4/S5 lines under BIOS and UEFI | Tested-QEMU |
| MSI-X | PCI capability 11 | PCI | `arch msi` + `nvme` | table entry programming, per-vector masking (verified), vector allocation, delivery, LAPIC EOI, interrupt-driven I/O completions | MSI (non-X), multiple table entries, interrupt-driven admin commands | `NVME_OK` after delivered interrupts, an interrupt-driven read-back and a masked-entry check | Tested-QEMU |
| MSI | PCI capability 05 | PCI | `arch msi` + `edu-msi` | message programming (32/64-bit), one vector, delivery, LAPIC EOI | real-hardware validation, multi-vector, per-vector masking | `MSI_OK` | Tested-QEMU |
| QEMU edu | `1234:11e8` | PCI | `edu-msi` | MSI delivery test fixture | compute thread, DMA engine (unused by Shakilla) | `MSI_OK` | Tested-QEMU (fixture) |
| Camera (UVC) | USB video class | USB | `uvc` (synthetic) | descriptor parsing, PROBE/COMMIT, YUY2/MJPEG decode, BMP capture | real camera streaming, UVC 1.5 real hardware | `UVC_SELFTEST_OK`, `UVC_MJPEG_OK` | Boot-log |
| Printer / scanner | USB class 7 / class 2 / vendor | USB | — | — | EPSON L3210 on the host is driven by Windows, not by Shakilla; QEMU does not emulate one and no passthrough is configured; needs bulk endpoint plumbing and a spooler (TASK-50) | none | Unsupported |
| Security token, fingerprint, smart card | USB HID/CCID/vendor | USB | — | — | — | none | Unsupported |
| Game controller | USB HID / XInput | USB | — | — | — | none | Unsupported |

Notes:

- Form factor (M.2 / U.2 / 2.5-inch) is physical-device metadata, not something
  the OS can verify: the matrix records the *controller* (NVMe over PCIe vs
  AHCI over SATA), and form factor only in physical-device test records.
- The default multi-storage configuration (one M.2 NVMe + one M.2 SATA) maps
  to QEMU `-device nvme` plus `-device ich9-ahci`; the boot-device menu belongs
  to the bootloader and is still open (see TASK-15).
- Boot-device menu: blocked on boot-chain ownership. The kernel is loaded by
  the `bootloader` crate, which does not enumerate disks or present a menu.
  Implementing it needs a custom bootloader (or a fork) with a storage stack
  before the kernel handoff; kernel-side enumeration of AHCI, NVMe and
  virtio-blk already exists after boot.
- Printer/scanner classes are evaluated on their own (not folded into UVC or
  generic USB). They cannot be marked supported without a testable device.

### Physical device matrix (version 2)

No physical hardware has been tested in this environment. The rules are the
same as for the virtual matrix: a row becomes **Supported** only after a named
physical-device test with recorded evidence. "Not tested" is neither a claim of
support nor a claim of permanent unsuitability.

| Device class | Target example | Status | Notes |
| --- | --- | --- | --- |
| PC platform (BIOS) | x86_64 with legacy CSM | Not tested | only QEMU BIOS verified |
| PC platform (UEFI) | x86_64 UEFI 2.x | Not tested | only OVMF verified |
| SATA SSD (AHCI) | AHCI-capable SATA controller | Not tested | emulated `ich9-ahci` verified with selftest |
| NVMe SSD (M.2) | PCIe NVMe 1.4 | Not tested | emulated `nvme` verified, MSI-X validated |
| Virtio-block | Virtio-blk PCI device | **Supported** | virtio-blk driver complete with benchmark tests |
| USB keyboard/mouse | UHCI companion controller | Not tested | QEMU UHCI verified |
| USB 3 controller | xHCI | Not tested | emulated `qemu-xhci` verified (EP0 enumeration `XHCI_OK`, HID interrupt-IN `XHCI_HID_INPUT_OK`); physical hardware not tested; bulk/isochronous endpoint rings not implemented |
| Audio playback | AC'97 / HDA codec | Not tested | emulated AC'97 verified; HDA unsupported |
| Audio capture | microphone via codec | Unsupported | no capture path |
| UVC camera | USB video class | Not tested | synthetic pipeline only |
| Printer | USB printer class 7 | Unsupported | EPSON L3210 exists on the development host (`USB 04B8:1188`), but host Windows drivers are not usable by Shakilla; no guest driver, no USB passthrough configured |
| Scanner | USB scanner class 2 / vendor-specific | Unsupported | same EPSON L3210; Epson scanning is vendor-specific (SANE `epson2`-style protocol), far beyond class parsing |
| Security token | YubiKey-class (HID/CCID) | Unsupported | no driver |
| Fingerprint reader | vendor USB | Unsupported | no driver |
| Smart-card reader | USB CCID | Unsupported | no driver |
| Game controller | USB HID / XInput | Unsupported | no driver |
| PS/2 keyboard/mouse | i8042 | Not tested | keyboard IRQ path unverified end to end |
| Graphics | VGA / discrete GPU | Not tested | firmware framebuffer only |
| Thermal/power sensors | ACPI | Unsupported | no driver |

## Storage Driver Benchmarking (TASK-15 / TASK-18)

Storage drivers (virtio-blk, AHCI, NVMe) include benchmark functions exposed
through the driver registry:

- `benchmark_sector_count()` - Returns device capacity in sectors
- `benchmark_read(lba)` - Reads one sector at the given LBA
- `benchmark_write(lba, data)` - Writes one sector at the given LBA

TASK-18 adds a bounded `block_io` contract and a real virtio-blk async
submit/poll path used by the storage benchmark runner (`kernel/src/bench/storage/`).
The boot/test markers are `BLOCK_IO_OK` and `STORAGE_BENCHMARK_OK` (failure:
`BLOCK_IO_FAIL`, `STORAGE_BENCHMARK_FAIL`). Virtio-blk sequential/random
read/write is measured in QEMU (sync + async depths 1/4/16); AHCI and NVMe have
self-tests verified but are not covered by the async storage benchmark.

## Planned driver work

- Native QEMU install so interactive input and the GDB stub can be exercised
  without WSL path translation.
- Verify PS/2 keyboard IRQ delivery end-to-end (monitor `sendkey` vs
  `-serial`/`-monitor` configuration, possible keycode mapping issue).
- virtio-blk/net, NVMe and AHCI drivers on top of the framework; then the
  graphics, xHCI bulk/isochronous endpoint rings (interrupt-IN HID is landed),
  audio and peripheral milestones listed in TASK-15.
- Evaluate the DSDT `\_Sx_` packages to enumerate S1/S3/S4/S5 and complete the
  sleep path (suspend/resume hooks exist; entry/wake is not implemented).

