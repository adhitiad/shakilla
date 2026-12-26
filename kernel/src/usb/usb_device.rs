//! USB device enumeration support.
//!
//! Implements USB control transfers and device descriptor parsing for
//! enumerating USB devices connected to UHCI controllers.

#![allow(dead_code)] // Constants and structs for TASK-15 driver framework

use crate::usb::uhci::{PORTSC0, PORTSC1, PORTSC_CCS, uhci_controller};
use crate::usb::uhci_interrupt::uhci_interrupt_poll;
use crate::usb::uhci_transfer::uhci_control_transfer;
use crate::usb::usb_descriptor::{
    parse_configuration_descriptor, parse_device_descriptor,
    DeviceDescriptor, USB_DESCRIPTOR_CONFIGURATION, USB_DESCRIPTOR_DEVICE,
};

/// USB standard request types (bmRequestType).
const USB_REQ_TYPE_DEVICE_TO_HOST: u8 = 0x80;
const USB_REQ_TYPE_HOST_TO_DEVICE: u8 = 0x00;
const USB_REQ_TYPE_STANDARD: u8 = 0x00;
const USB_REQ_TYPE_CLASS: u8 = 0x20;
const USB_REQ_TYPE_VENDOR: u8 = 0x40;
const USB_REQ_TYPE_DEVICE: u8 = 0x00;
const USB_REQ_TYPE_INTERFACE: u8 = 0x01;
const USB_REQ_TYPE_ENDPOINT: u8 = 0x02;

/// USB standard requests.
const USB_REQ_GET_STATUS: u8 = 0x00;
const USB_REQ_CLEAR_FEATURE: u8 = 0x01;
const USB_REQ_SET_FEATURE: u8 = 0x03;
const USB_REQ_SET_ADDRESS: u8 = 0x05;
const USB_REQ_GET_DESCRIPTOR: u8 = 0x06;
const USB_REQ_SET_DESCRIPTOR: u8 = 0x07;
const USB_REQ_GET_CONFIGURATION: u8 = 0x08;
const USB_REQ_SET_CONFIGURATION: u8 = 0x09;
const USB_REQ_GET_INTERFACE: u8 = 0x0A;
const USB_REQ_SET_INTERFACE: u8 = 0x0A;
const USB_REQ_SYNCH_FRAME: u8 = 0x0C;

// USB endpoint addresses.
const USB_ENDPOINT_ADDRESS_MASK: u8 = 0x0F;
const USB_ENDPOINT_DIR_MASK: u8 = 0x80;
const USB_ENDPOINT_IN: u8 = 0x80;
const USB_ENDPOINT_OUT: u8 = 0x00;

// Default endpoint number for control transfers (endpoint 0).
const EP0: u8 = 0;

// Maximum packet size for endpoint 0 (used during enumeration before
// reading the device descriptor).
const EP0_MAX_PACKET_SIZE: u16 = 8;

/// One USB device attached to the system.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)] // Used by TASK-15 driver framework
pub struct UsbDevice {
    /// Port number where device is attached.
    pub port: u8,
    /// Assigned USB device address.
    pub address: u8,
    /// Device speed.
    pub low_speed: bool,
    /// Device descriptor (parsed from device).
    pub descriptor: Option<DeviceDescriptor>,
}

/// USB endpoint transfer types.
#[allow(dead_code)] // Used by TASK-15 driver framework
pub const USB_ENDPOINT_XFER_CONTROL: u8 = 0x00;
#[allow(dead_code)] // Used by TASK-15 driver framework
pub const USB_ENDPOINT_XFER_ISOC: u8 = 0x01;
#[allow(dead_code)] // Used by TASK-15 driver framework
pub const USB_ENDPOINT_XFER_BULK: u8 = 0x02;
#[allow(dead_code)] // Used by TASK-15 driver framework
pub const USB_ENDPOINT_XFER_INT: u8 = 0x03;

/// USB control transfer setup packet.
#[repr(C, packed)]
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)] // Used by TASK-15 driver framework
pub struct UsbSetupPacket {
    pub bm_request_type: u8,
    pub b_request: u8,
    pub w_value: u16,
    pub w_index: u16,
    pub w_length: u16,
}

/// One USB device in the system.
static mut USB_DEVICES: [Option<UsbDevice>; 16] = [None; 16];
static mut USB_DEVICE_COUNT: u8 = 0;

/// Enumerate all USB devices found on all controllers.
pub fn usb_enumerate_devices() {
    crate::kprintln!("[USB] Enumerating USB devices...");

    for port in 0..2 {
        let port_connected = if let Some(ref mut ctrl) = uhci_controller() {
            ctrl.poll_ports();
            // Check if device is present on this port
            let port_reg = if port == 0 { PORTSC0 } else { PORTSC1 };
            let val = ctrl.read_reg(port_reg);
            val & PORTSC_CCS != 0
        } else {
            false
        };

        if port_connected {
            // A UHCI port must be reset before the attached device can be
            // addressed; the reset also enables the port.
            let reset_result = match uhci_controller() {
                Some(ctrl) => ctrl.reset_port(port),
                None => Err("no UHCI controller"),
            };
            match reset_result {
                Ok(()) => enumerate_device(port),
                Err(e) => crate::kprintln!("[USB] Port {} reset failed: {}", port, e),
            }
        }
    }

    // xHCI (USB 3.x) root hub ports are enumerated after the UHCI ports so
    // UHCI keeps the low USB address space (1..=N) and xHCI devices use the
    // 0x80|slot logical addresses.
    crate::usb::xhci::xhci_enumerate_ports();

    crate::kprintln!(
        "[USB] Enumeration complete: {} device(s) found.",
        unsafe { USB_DEVICE_COUNT }
    );
    if unsafe { USB_DEVICE_COUNT } > 0 {
        crate::kprintln!("USB_ENUMERATION_OK");
    }
}

/// Register a fully enumerated device in the global table.
///
/// Shared by the UHCI and xHCI enumeration paths; `address` is the logical
/// USB address (UHCI: 1..=N, xHCI: 0x80|slot).
pub(crate) fn usb_register_device(port: u8, address: u8, descriptor: DeviceDescriptor) {
    let device = UsbDevice {
        port,
        address,
        low_speed: false,
        descriptor: Some(descriptor),
    };
    unsafe {
        for i in 0..USB_DEVICES.len() {
            if USB_DEVICES[i].is_none() {
                USB_DEVICES[i] = Some(device);
                USB_DEVICE_COUNT += 1;
                return;
            }
        }
    }
    crate::kprintln!("[USB] No free device slot for address {}", address);
}

/// Enumerate a single USB device on the given port.
fn enumerate_device(port: u8) {
    crate::kprintln!(
        "[USB] Enumerating device on port {}...",
        port
    );

    // Step 1: Read device descriptor (first 8 bytes to get max packet size).
    // The device still answers on address 0 before SET_ADDRESS. Only
    // bMaxPacketSize0 is valid in this partial read, so it is not parsed as a
    // full descriptor.
    let mut descriptor_buf = [0u8; 8];
    if let Err(e) = usb_control_transfer(
        0,
        USB_REQ_TYPE_DEVICE_TO_HOST | USB_REQ_TYPE_STANDARD | USB_REQ_TYPE_DEVICE,
        USB_REQ_GET_DESCRIPTOR,
        (USB_DESCRIPTOR_DEVICE as u16) << 8,
        0,
        &mut descriptor_buf,
    ) {
        crate::kprintln!(
            "[USB] Failed to read device descriptor: {}",
            e
        );
        return;
    }

    crate::kprintln!(
        "[USB] EP0 max packet size: {}",
        descriptor_buf[7]
    );

    // Step 2: Assign device address. The address is reserved for this device
    // until enumeration succeeds; USB_DEVICE_COUNT is incremented only when
    // the fully parsed device is stored below.
    let device_address = unsafe { USB_DEVICE_COUNT + 1 };

    if let Err(e) = usb_set_address(device_address) {
        crate::kprintln!(
            "[USB] Failed to set device address: {}",
            e
        );
        return;
    }
    usb_address_settle();

    crate::kprintln!(
        "[USB] Assigned address {} to device.",
        device_address
    );

    // Step 3: Get full device descriptor.
    let mut full_desc_buf = [0u8; 18];
    if let Err(e) = usb_control_transfer(
        device_address,
        USB_REQ_TYPE_DEVICE_TO_HOST | USB_REQ_TYPE_STANDARD | USB_REQ_TYPE_DEVICE,
        USB_REQ_GET_DESCRIPTOR,
        (USB_DESCRIPTOR_DEVICE as u16) << 8,
        0,
        &mut full_desc_buf,
    ) {
        crate::kprintln!(
            "[USB] Failed to read full device descriptor: {}",
            e
        );
        return;
    }

    let full_desc = match parse_device_descriptor(&full_desc_buf) {
        Ok(d) => d,
        Err(e) => {
            crate::kprintln!(
                "[USB] Failed to parse full device descriptor: {}",
                e
            );
            return;
        }
    };

    crate::kprintln!(
        "[USB] Full device: vendor={:#06x} product={:#06x} \
         configurations={}",
        full_desc.id_vendor, full_desc.id_product,
        full_desc.b_num_configurations
    );

    // Step 4: Get configuration descriptor.
    let mut config_buf = [0u8; 9];
    if let Err(e) = usb_control_transfer(
        device_address,
        USB_REQ_TYPE_DEVICE_TO_HOST | USB_REQ_TYPE_STANDARD | USB_REQ_TYPE_DEVICE,
        USB_REQ_GET_DESCRIPTOR,
        ((USB_DESCRIPTOR_CONFIGURATION as u16) << 8) | 0,
        0,
        &mut config_buf,
    ) {
        crate::kprintln!(
            "[USB] Failed to read configuration descriptor header: {}",
            e
        );
        return;
    }

    let config_desc_len = u16::from_le_bytes([config_buf[2], config_buf[3]]) as usize;
    crate::kprintln!(
        "[USB] Configuration descriptor total length: {} bytes",
        config_desc_len
    );

    // One control-transfer data page holds at most 4 KiB.
    if config_desc_len > 4096 {
        crate::kprintln!(
            "[USB] Configuration descriptor too large for one transfer: {} bytes",
            config_desc_len
        );
        return;
    }
    // A configuration descriptor header is 9 bytes; anything smaller cannot
    // hold bConfigurationValue at byte 5 (finding 12).
    if config_desc_len < 9 {
        crate::kprintln!(
            "[USB] Configuration descriptor too small: {} bytes",
            config_desc_len
        );
        return;
    }

    // Read full configuration descriptor.
    let mut full_config_buf = alloc::vec![0u8; config_desc_len];
    if let Err(e) = usb_control_transfer(
        device_address,
        USB_REQ_TYPE_DEVICE_TO_HOST | USB_REQ_TYPE_STANDARD | USB_REQ_TYPE_DEVICE,
        USB_REQ_GET_DESCRIPTOR,
        ((USB_DESCRIPTOR_CONFIGURATION as u16) << 8) | 0,
        0,
        &mut full_config_buf,
    ) {
        crate::kprintln!(
            "[USB] Failed to read full configuration descriptor: {}",
            e
        );
        return;
    }

    // Select the configuration before parsing: endpoints (HID interrupt,
    // UVC isochronous) only become usable once the device is configured.
    let config_value = full_config_buf[5];
    if let Err(e) = usb_set_configuration(device_address, config_value) {
        crate::kprintln!("[USB] Failed to set configuration: {}", e);
        return;
    }

    // Parse configuration descriptor.
    if let Err(e) = parse_configuration_descriptor(&full_config_buf, port, device_address) {
        crate::kprintln!(
            "[USB] Failed to parse configuration descriptor: {}",
            e
        );
        return;
    }

    // Start UVC isochronous streaming when a UVC video configuration is present.
    if crate::usb::uvc_stream::config_contains_uvc(&full_config_buf) {
        crate::kprintln!("[UVC] UVC camera detected; starting isochronous stream...");
        if let Err(e) =
            crate::usb::uvc_stream::uvc_start_stream(device_address, &full_config_buf)
        {
            crate::kprintln!("[UVC] Failed to start stream: {}", e);
        }
    }

    // Store device.
    let device = UsbDevice {
        port,
        address: device_address,
        low_speed: false, // We don't reliably detect speed yet
        descriptor: Some(full_desc),
    };

    let mut stored = false;
    unsafe {
        for i in 0..USB_DEVICES.len() {
            if USB_DEVICES[i].is_none() {
                USB_DEVICES[i] = Some(device);
                USB_DEVICE_COUNT += 1;
                stored = true;
                break;
            }
        }
    }
    if !stored {
        crate::kprintln!(
            "[USB] No free device slot for address {}",
            device_address
        );
    }
}

/// Perform a USB control transfer on the control endpoint of `device_address`.
///
/// Routes by the logical address: `0x80|slot` addresses go to the xHCI EP0
/// ring, everything else to the UHCI QTD/QH chain (SETUP -> DATA -> STATUS).
/// Blocks until the transfer completes or an error occurs.
pub(crate) fn usb_control_transfer(
    device_address: u8,
    bm_request_type: u8,
    b_request: u8,
    w_value: u16,
    w_index: u16,
    data: &mut [u8],
) -> Result<(), &'static str> {
    if crate::usb::xhci::is_xhci_address(device_address) {
        let slot = crate::usb::xhci::xhci_slot_from_address(device_address);
        return match crate::usb::xhci::xhci_controller() {
            Some(ctrl) => crate::usb::xhci::xhci_control_transfer(
                ctrl,
                slot,
                bm_request_type,
                b_request,
                w_value,
                w_index,
                data,
            ),
            None => Err("no xHCI controller"),
        };
    }
    uhci_control_transfer(device_address, bm_request_type, b_request, w_value, w_index, data)
}

/// Send a USB device address assignment. The request itself is addressed to
/// device address 0, which every device listens to before assignment.
fn usb_set_address(new_address: u8) -> Result<(), &'static str> {
    let mut data = [0u8; 0];
    usb_control_transfer(
        0,
        USB_REQ_TYPE_HOST_TO_DEVICE | USB_REQ_TYPE_STANDARD | USB_REQ_TYPE_DEVICE,
        USB_REQ_SET_ADDRESS,
        new_address as u16,
        0,
        &mut data,
    )
}

/// Wait for the 2 ms recovery interval the device needs after SET_ADDRESS
/// before it responds on its new address (USB 2.0 §9.2.6.3).
fn usb_address_settle() {
    crate::usb::uhci::usb_delay_ms(2);
}

/// Select a USB configuration for an enumerated device.
pub(crate) fn usb_set_configuration(
    device_address: u8,
    configuration: u8,
) -> Result<(), &'static str> {
    let mut data = [0u8; 0];
    usb_control_transfer(
        device_address,
        USB_REQ_TYPE_HOST_TO_DEVICE | USB_REQ_TYPE_STANDARD | USB_REQ_TYPE_DEVICE,
        USB_REQ_SET_CONFIGURATION,
        configuration as u16,
        0,
        &mut data,
    )
}

/// Select an interface alternate setting.
pub(crate) fn usb_set_interface(
    device_address: u8,
    interface: u8,
    alternate_setting: u8,
) -> Result<(), &'static str> {
    let mut data = [0u8; 0];
    usb_control_transfer(
        device_address,
        USB_REQ_TYPE_HOST_TO_DEVICE | USB_REQ_TYPE_STANDARD | USB_REQ_TYPE_INTERFACE,
        USB_REQ_SET_INTERFACE,
        alternate_setting as u16,
        interface as u16,
        &mut data,
    )
}

/// Enumerate all USB devices (called periodically).
#[allow(dead_code)] // Used by TASK-15 driver framework
pub fn usb_enumerate_all() {
    usb_enumerate_devices();
}

/// Poll USB subsystem for port events and interrupt transfer completions.
///
/// Should be called periodically (e.g., on each syscall dispatch) to keep
/// USB device enumeration and HID input polling alive.
#[allow(dead_code)] // Used by TASK-15 driver framework
pub fn usb_poll() {
    if let Some(ref mut ctrl) = uhci_controller() {
        ctrl.poll_ports();
    }
    uhci_interrupt_poll();
    crate::usb::xhci::xhci_interrupt_poll();
    crate::usb::uvc_stream::uvc_poll();
}
