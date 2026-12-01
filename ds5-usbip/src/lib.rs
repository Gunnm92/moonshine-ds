// SPDX-License-Identifier: MIT
// USB/IP support for an emulated Sony DualSense: descriptors, USB device
// model and vhci-hcd helpers. Rust port of the C++ sources of ds5-usbip.
//
// The `protocol` and `session` modules come later and are not part of this
// crate yet.

pub mod descriptors;
pub mod device;
pub mod log;
pub mod vhci;

pub use device::{Callbacks, ControlResult, DeviceConfig, DualSenseDevice, Report, SetupPacket};
pub use log::LogFn;
