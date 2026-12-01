// SPDX-License-Identifier: MIT
// USB/IP support for an emulated Sony DualSense: descriptors, USB device
// model, USB/IP wire protocol, session over a socket, vhci-hcd helpers and a
// local attachment. Rust port of the C++ sources of ds5-usbip.

pub mod descriptors;
pub mod device;
pub mod local;
pub mod log;
pub mod pad;
pub mod protocol;
pub mod session;
pub mod vhci;

pub use device::{Callbacks, ControlResult, DeviceConfig, DualSenseDevice, Report, SetupPacket};
pub use local::LocalAttachment;
pub use log::LogFn;
pub use session::{SessionCallbacks, UsbipSession};
