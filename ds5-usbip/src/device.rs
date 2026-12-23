// SPDX-License-Identifier: MIT
// USB device model of a DualSense: standard, HID and UAC1 control requests,
// interface state, input reports. Independent of the transport (USB/IP here).
// Rust port of the C++ port of module/vds_usb_core.c from vds, Copyright (C)
// 2026 Jihong Min, MIT License.
// Differences: the feature reports come from fixed values (libvirtualhid)
// instead of the real controller, and the volume starts at 0 dB.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::descriptors as ds;

// Standard requests (USB 2.0, chapter 9).
const REQ_GET_STATUS: u8 = 0x00;
const REQ_CLEAR_FEATURE: u8 = 0x01;
const REQ_SET_FEATURE: u8 = 0x03;
const REQ_SET_ADDRESS: u8 = 0x05;
const REQ_GET_DESCRIPTOR: u8 = 0x06;
const REQ_GET_CONFIGURATION: u8 = 0x08;
const REQ_SET_CONFIGURATION: u8 = 0x09;
const REQ_GET_INTERFACE: u8 = 0x0a;
const REQ_SET_INTERFACE: u8 = 0x0b;

const DT_DEVICE: u8 = 0x01;
const DT_CONFIG: u8 = 0x02;
const DT_STRING: u8 = 0x03;
const DT_DEVICE_QUALIFIER: u8 = 0x06;
const DT_HID: u8 = 0x21;
const DT_HID_REPORT: u8 = 0x22;

const DIR_IN: u8 = 0x80;
const TYPE_MASK: u8 = 0x60;
const TYPE_STANDARD: u8 = 0x00;
const TYPE_CLASS: u8 = 0x20;
const RECIP_MASK: u8 = 0x1f;
const RECIP_INTERFACE: u8 = 0x01;

// HID class requests.
const HID_REQ_GET_REPORT: u8 = 0x01;
const HID_REQ_GET_IDLE: u8 = 0x02;
const HID_REQ_GET_PROTOCOL: u8 = 0x03;
const HID_REQ_SET_REPORT: u8 = 0x09;
const HID_REQ_SET_IDLE: u8 = 0x0a;
const HID_REQ_SET_PROTOCOL: u8 = 0x0b;
const HID_REPORT_INPUT: u8 = 0x01;
const HID_REPORT_OUTPUT: u8 = 0x02;
const HID_REPORT_FEATURE: u8 = 0x03;

// UAC1 class requests (Feature Unit).
const UAC_SET_CUR: u8 = 0x01;
const UAC_GET_CUR: u8 = 0x81;
const UAC_GET_MIN: u8 = 0x82;
const UAC_GET_MAX: u8 = 0x83;
const UAC_GET_RES: u8 = 0x84;
const UAC_FU_MUTE: u8 = 0x01;
const UAC_FU_VOLUME: u8 = 0x02;

// UAC1 volume: signed 8.8 dB, from -100 dB to 0 dB in 1 dB steps.
const VOLUME_MIN: i16 = -100 * 256;
const VOLUME_MAX: i16 = 0;
const VOLUME_RES: i16 = 0x0100;

const LANGIDS: [u8; 4] = [0x04, DT_STRING, 0x09, 0x04];
const STATUS_ZERO: [u8; 2] = [0, 0];

/// Parsed 8-byte USB SETUP packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupPacket {
	pub request_type: u8,
	pub request: u8,
	pub value: u16,
	pub index: u16,
	pub length: u16,
}

impl SetupPacket {
	/// Parses the 8 raw SETUP bytes (little-endian fields, USB format).
	pub fn parse(raw: &[u8; 8]) -> Self {
		Self {
			request_type: raw[0],
			request: raw[1],
			value: u16::from_le_bytes([raw[2], raw[3]]),
			index: u16::from_le_bytes([raw[4], raw[5]]),
			length: u16::from_le_bytes([raw[6], raw[7]]),
		}
	}
}

/// Outcome of a control request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlResult {
	/// 0, or -errno (`-libc::EPIPE` = STALL).
	pub status: i32,
	/// Reply of an IN request.
	pub data: Vec<u8>,
}

/// Provider of feature reports: `None` falls back to the built-in tables.
pub type FeatureProvider = Box<dyn Fn(u8) -> Option<Vec<u8>> + Send + Sync>;

/// Provider of input reports, called on each HID IN tick.
pub type InputProvider = Box<dyn Fn() -> Report + Send + Sync>;

/// Callback receiving a report or a feature payload.
pub type DataCallback = Box<dyn Fn(&[u8]) + Send + Sync>;

/// Callback receiving (interface, alternate setting).
pub type InterfaceCallback = Box<dyn Fn(u8, u8) + Send + Sync>;

/// 64-byte input report (report 0x01 layout, byte 0 = report id).
pub type Report = [u8; ds::HID_REPORT_SIZE];

/// Optional customisation of the emulated device.
///
/// Every member is optional: a default `DeviceConfig` gives the built-in
/// DualSense (289-byte HID report descriptor, built-in feature reports,
/// device-generated input reports).
#[derive(Default)]
pub struct DeviceConfig {
	/// HID report descriptor to export.
	///
	/// `None` or empty: the built-in vds descriptor (289 bytes). Sizes above
	/// 65535 bytes fall back to the built-in one. The wDescriptorLength fields
	/// of the configuration and HID descriptors are recomputed from the size
	/// actually used.
	pub hid_report_descriptor: Option<Vec<u8>>,

	/// Provider of feature reports for GET_REPORT(feature).
	///
	/// Returning `None`, or leaving the function unset, uses the built-in
	/// tables (0x05, 0x09, 0x20; a zero report for other ids).
	pub get_feature: Option<FeatureProvider>,

	/// Provider of input reports (report 0x01).
	///
	/// When set, the session calls it on each HID IN tick and on
	/// GET_REPORT(input), and sends the returned 64 bytes unchanged: the
	/// provider owns byte 0 (report id) and byte 7 (sequence number). When
	/// unset, the report stored with `set_input_report()` is sent, with an
	/// incrementing sequence number.
	pub input_provider: Option<InputProvider>,
}

/// Notifications sent to the host application.
#[derive(Default)]
pub struct Callbacks {
	/// Output report (0x02: rumble, triggers, LEDs), received on the interrupt
	/// OUT endpoint or via SET_REPORT(output).
	pub output_report: Option<DataCallback>,
	/// SET_REPORT(feature): byte 0 is the report number.
	pub feature_set: Option<DataCallback>,
	/// SET_INTERFACE on an audio interface (alt 0 = stream stopped).
	pub interface_changed: Option<InterfaceCallback>,
}

/// State guarded by the device mutex (the C++ `mutex_`).
#[derive(Debug)]
struct State {
	configuration: u8,
	audio_out_alt: u8,
	audio_in_alt: u8,
	hid_idle: u8,
	hid_protocol: u8,
	audio_mute: [u8; 2],
	audio_volume: [i16; 2],
	input_report: Report,
	input_seq: u8,
}

/// Emulated DualSense: answers control requests and holds the input report
/// state. Thread-safe: the calls of a session (reader thread) and of its timer
/// thread may run concurrently.
pub struct DualSenseDevice {
	callbacks: Callbacks,
	feature_provider: Option<FeatureProvider>,
	input_provider: Option<InputProvider>,
	config_descriptor: Vec<u8>,
	hid_descriptor: [u8; 9],
	hid_report_descriptor: Vec<u8>,
	state: Mutex<State>,
}

fn low(v: u16) -> u8 {
	(v & 0xff) as u8
}

fn high(v: u16) -> u8 {
	(v >> 8) as u8
}

fn ok() -> ControlResult {
	ControlResult::default()
}

fn stall() -> ControlResult {
	ControlResult {
		status: -libc::EPIPE,
		data: Vec::new(),
	}
}

/// Reply of an IN request: at most `w_length` bytes of `data`.
fn reply(data: &[u8], w_length: u16) -> ControlResult {
	let n = data.len().min(usize::from(w_length));
	ControlResult {
		status: 0,
		data: data[..n].to_vec(),
	}
}

fn reply_u8(v: u8, w_length: u16) -> ControlResult {
	reply(&[v], w_length)
}

fn reply_le16(v: i16, w_length: u16) -> ControlResult {
	reply(&v.to_le_bytes(), w_length)
}

fn string_descriptor(s: &str, w_length: u16) -> ControlResult {
	let mut d = vec![0, DT_STRING];
	for c in s.bytes() {
		if d.len() + 2 > 255 {
			break;
		}
		d.push(c);
		d.push(0);
	}
	d[0] = d.len() as u8;
	reply(&d, w_length)
}

fn audio_feature_index(entity: u8) -> Option<usize> {
	match entity {
		ds::SPEAKER_FEATURE_UNIT => Some(0),
		ds::MIC_FEATURE_UNIT => Some(1),
		_ => None,
	}
}

fn neutral_input_report() -> Report {
	// USB report 0x01 (offsets include the report id byte):
	// 1-4 sticks, 5-6 triggers, 7 sequence, 8 d-pad (bits 0-3, 8 = released)
	// + buttons, 33 and 37 touchpad contacts (bit 7 = no contact),
	// 53 battery (bits 0-3 level, 4-7 charging state).
	let mut r: Report = [0; ds::HID_REPORT_SIZE];
	r[0] = ds::INPUT_REPORT_ID;
	r[1..=4].fill(0x80);
	r[8] = 0x08;
	r[33] = 0x80;
	r[37] = 0x80;
	r[53] = 0x0a;
	r
}

impl DualSenseDevice {
	/// Builds the device.
	///
	/// `config` and `callbacks` are taken by value; the HID report descriptor
	/// is copied.
	pub fn new(config: DeviceConfig, callbacks: Callbacks) -> Self {
		// Missing, empty or oversized report descriptor: the built-in one.
		let hid_report_descriptor = match config.hid_report_descriptor {
			Some(d) if !d.is_empty() && d.len() <= 0xffff => d,
			_ => ds::HID_REPORT_DESCRIPTOR.to_vec(),
		};
		// wDescriptorLength must match the report descriptor actually exported,
		// both in the standalone HID descriptor (GET_DESCRIPTOR 0x21) and in the
		// copy embedded in the configuration descriptor.
		let length = hid_report_descriptor.len() as u16;
		let [lo, hi] = length.to_le_bytes();

		let mut hid_descriptor = ds::HID_DESCRIPTOR;
		hid_descriptor[7] = lo;
		hid_descriptor[8] = hi;

		let mut config_descriptor = ds::CONFIGURATION_DESCRIPTOR.to_vec();
		const HID_PREFIX: [u8; 7] = [0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22];
		if let Some(pos) = config_descriptor
			.windows(HID_PREFIX.len())
			.position(|w| w == HID_PREFIX)
			&& pos + hid_descriptor.len() <= config_descriptor.len()
		{
			config_descriptor[pos + 7] = lo;
			config_descriptor[pos + 8] = hi;
		}

		let device = Self {
			callbacks,
			feature_provider: config.get_feature,
			input_provider: config.input_provider,
			config_descriptor,
			hid_descriptor,
			hid_report_descriptor,
			state: Mutex::new(State {
				configuration: 0,
				audio_out_alt: 0,
				audio_in_alt: 0,
				hid_idle: 0,
				hid_protocol: 1,
				audio_mute: [0; 2],
				audio_volume: [0; 2],
				input_report: neutral_input_report(),
				input_seq: 0,
			}),
		};
		device.reset();
		device
	}

	fn lock(&self) -> MutexGuard<'_, State> {
		// The C++ lock_guard has no poisoning: keep going with the stored state.
		self.state.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// Handles one control request; `out_data` is the OUT payload, if any.
	pub fn control(&self, setup: &SetupPacket, out_data: &[u8]) -> ControlResult {
		let ty = setup.request_type & TYPE_MASK;
		if ty == TYPE_STANDARD {
			return self.standard_request(setup);
		}
		if ty == TYPE_CLASS && (setup.request_type & RECIP_MASK) == RECIP_INTERFACE {
			if low(setup.index) == ds::HID_INTERFACE {
				return self.hid_request(setup, out_data);
			}
			return self.audio_request(setup, out_data);
		}
		stall()
	}

	/// Handles a report received on the interrupt OUT endpoint.
	pub fn interrupt_out(&self, report: &[u8]) {
		if let Some(cb) = &self.callbacks.output_report
			&& !report.is_empty()
		{
			cb(report);
		}
	}

	/// Stores the input report (report id 0x01 is forced in byte 0).
	pub fn set_input_report(&self, report: &Report) {
		let mut s = self.lock();
		s.input_report = *report;
		s.input_report[0] = ds::INPUT_REPORT_ID;
	}

	/// Returns the stored input report with the next sequence number.
	pub fn next_input_report(&self) -> Report {
		let mut s = self.lock();
		let seq = s.input_seq;
		s.input_seq = s.input_seq.wrapping_add(1);
		s.input_report[7] = seq;
		s.input_report
	}

	/// Input report for one HID IN tick: the `input_provider` result when set
	/// (returned unchanged), otherwise `next_input_report()`.
	pub fn current_input_report(&self) -> Report {
		// Called without holding the mutex: the provider may call set_input_report().
		if let Some(provider) = &self.input_provider {
			return provider();
		}
		self.next_input_report()
	}

	/// Returns to the unconfigured state (no configuration, alt 0, default HID state).
	pub fn reset(&self) {
		let mut s = self.lock();
		s.configuration = 0;
		s.audio_out_alt = 0;
		s.audio_in_alt = 0;
		s.hid_idle = 0;
		s.hid_protocol = 1;
		s.audio_mute = [0; 2];
		s.audio_volume = [VOLUME_MAX; 2];
	}

	/// True when the audio output interface is on alternate setting 1.
	pub fn audio_out_active(&self) -> bool {
		self.lock().audio_out_alt == 1
	}

	/// True after SET_CONFIGURATION 1 and until `reset()`.
	pub fn configured(&self) -> bool {
		self.lock().configuration != 0
	}

	fn standard_request(&self, setup: &SetupPacket) -> ControlResult {
		let desc_type = high(setup.value);
		let desc_index = low(setup.value);
		let intf = low(setup.index);
		let value = low(setup.value);
		let w_length = setup.length;

		match setup.request {
			REQ_GET_DESCRIPTOR => match desc_type {
				DT_DEVICE => reply(&ds::DEVICE_DESCRIPTOR, w_length),
				DT_CONFIG => reply(&self.config_descriptor, w_length),
				DT_DEVICE_QUALIFIER => reply(&ds::DEVICE_QUALIFIER_DESCRIPTOR, w_length),
				DT_STRING => match desc_index {
					0 => reply(&LANGIDS, w_length),
					1 => string_descriptor(ds::MANUFACTURER, w_length),
					2 => string_descriptor(ds::PRODUCT, w_length),
					_ => stall(),
				},
				DT_HID_REPORT => {
					if intf != ds::HID_INTERFACE {
						return stall();
					}
					reply(&self.hid_report_descriptor, w_length)
				},
				DT_HID => {
					if intf != ds::HID_INTERFACE {
						return stall();
					}
					reply(&self.hid_descriptor, w_length)
				},
				_ => stall(),
			},

			REQ_SET_ADDRESS => ok(),

			REQ_SET_CONFIGURATION => {
				if value != 0 && value != ds::CONFIGURATION_VALUE {
					return stall();
				}
				let mut s = self.lock();
				s.configuration = value;
				s.audio_out_alt = 0;
				s.audio_in_alt = 0;
				ok()
			},

			REQ_GET_CONFIGURATION => reply_u8(self.lock().configuration, w_length),

			REQ_SET_INTERFACE => {
				let alt = low(setup.value);
				if intf == ds::HID_INTERFACE || intf == ds::AUDIO_CONTROL_INTERFACE {
					return if alt != 0 { stall() } else { ok() };
				}
				if alt > 1 || (intf != ds::AUDIO_OUT_INTERFACE && intf != ds::AUDIO_IN_INTERFACE) {
					return stall();
				}
				{
					let mut s = self.lock();
					if intf == ds::AUDIO_OUT_INTERFACE {
						s.audio_out_alt = alt;
					} else {
						s.audio_in_alt = alt;
					}
				}
				// Called without holding the mutex.
				if let Some(cb) = &self.callbacks.interface_changed {
					cb(intf, alt);
				}
				ok()
			},

			REQ_GET_INTERFACE => {
				let s = self.lock();
				match intf {
					ds::AUDIO_OUT_INTERFACE => reply_u8(s.audio_out_alt, w_length),
					ds::AUDIO_IN_INTERFACE => reply_u8(s.audio_in_alt, w_length),
					ds::HID_INTERFACE | ds::AUDIO_CONTROL_INTERFACE => reply_u8(0, w_length),
					_ => stall(),
				}
			},

			REQ_GET_STATUS => reply(&STATUS_ZERO, w_length),

			REQ_CLEAR_FEATURE | REQ_SET_FEATURE => ok(),

			_ => stall(),
		}
	}

	fn hid_request(&self, setup: &SetupPacket, out_data: &[u8]) -> ControlResult {
		let report_type = high(setup.value);
		let report_id = low(setup.value);
		let w_length = setup.length;

		match setup.request {
			HID_REQ_GET_REPORT => {
				if report_type == HID_REPORT_FEATURE {
					if let Some(provider) = &self.feature_provider
						&& let Some(custom) = provider(report_id)
					{
						return reply(&custom, w_length);
					}
					return match report_id {
						0x05 => reply(&ds::FEATURE_CALIBRATION, w_length),
						0x09 => reply(&ds::FEATURE_PAIRING, w_length),
						0x20 => reply(&ds::FEATURE_FIRMWARE, w_length),
						_ => {
							// Unknown report: a zero report rather than a STALL, as vds
							// does for reports that are not features.
							let mut zero = vec![0u8; usize::from(w_length.max(1))];
							zero[0] = report_id;
							reply(&zero, w_length)
						},
					};
				}
				if report_type == HID_REPORT_INPUT && report_id == ds::INPUT_REPORT_ID {
					let r = self.current_input_report();
					return reply(&r, w_length);
				}
				let mut zero = vec![0u8; ds::HID_REPORT_SIZE];
				zero[0] = report_id;
				reply(&zero, w_length)
			},

			HID_REQ_SET_REPORT => {
				if report_type == HID_REPORT_OUTPUT {
					if let Some(cb) = &self.callbacks.output_report {
						cb(out_data);
					}
					return ok();
				}
				if report_type != HID_REPORT_FEATURE {
					return stall();
				}
				if out_data.len() > ds::HID_REPORT_SIZE {
					return stall();
				}
				if !out_data.is_empty()
					&& let Some(cb) = &self.callbacks.feature_set
				{
					cb(out_data);
				}
				ok()
			},

			HID_REQ_GET_IDLE => reply_u8(self.lock().hid_idle, w_length),

			HID_REQ_GET_PROTOCOL => reply_u8(self.lock().hid_protocol, w_length),

			HID_REQ_SET_IDLE => {
				self.lock().hid_idle = high(setup.value);
				ok()
			},

			HID_REQ_SET_PROTOCOL => {
				self.lock().hid_protocol = low(setup.value);
				ok()
			},

			_ => stall(),
		}
	}

	fn audio_request(&self, setup: &SetupPacket, out_data: &[u8]) -> ControlResult {
		let entity = high(setup.index);
		let intf = low(setup.index);
		let selector = high(setup.value);
		let w_length = setup.length;

		if intf != ds::AUDIO_CONTROL_INTERFACE {
			return stall();
		}
		let Some(fi) = audio_feature_index(entity) else {
			return stall();
		};

		if (setup.request_type & DIR_IN) != 0 {
			let s = self.lock();
			return match selector {
				UAC_FU_MUTE => {
					if setup.request != UAC_GET_CUR {
						return stall();
					}
					reply_u8(s.audio_mute[fi], w_length)
				},
				UAC_FU_VOLUME => match setup.request {
					UAC_GET_CUR => reply_le16(s.audio_volume[fi], w_length),
					UAC_GET_MIN => reply_le16(VOLUME_MIN, w_length),
					UAC_GET_MAX => reply_le16(VOLUME_MAX, w_length),
					UAC_GET_RES => reply_le16(VOLUME_RES, w_length),
					_ => stall(),
				},
				_ => stall(),
			};
		}

		if setup.request != UAC_SET_CUR {
			return stall();
		}
		let mut s = self.lock();
		if selector == UAC_FU_MUTE && !out_data.is_empty() {
			s.audio_mute[fi] = out_data[0];
			return ok();
		}
		if selector == UAC_FU_VOLUME && out_data.len() >= 2 {
			s.audio_volume[fi] = i16::from_le_bytes([out_data[0], out_data[1]]);
			return ok();
		}
		stall()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::Arc;

	type Shared<T> = Arc<Mutex<Vec<T>>>;

	/// Device whose callbacks append what they receive to shared vectors.
	#[derive(Default)]
	struct Recorder {
		outputs: Shared<Vec<u8>>,
		features: Shared<Vec<u8>>,
		ifaces: Shared<(u8, u8)>,
	}

	impl Recorder {
		fn device(&self) -> DualSenseDevice {
			let (o, f, i) = (self.outputs.clone(), self.features.clone(), self.ifaces.clone());
			DualSenseDevice::new(
				DeviceConfig::default(),
				Callbacks {
					output_report: Some(Box::new(move |r| o.lock().unwrap().push(r.to_vec()))),
					feature_set: Some(Box::new(move |r| f.lock().unwrap().push(r.to_vec()))),
					interface_changed: Some(Box::new(move |intf, alt| i.lock().unwrap().push((intf, alt)))),
				},
			)
		}
	}

	fn device() -> DualSenseDevice {
		DualSenseDevice::new(DeviceConfig::default(), Callbacks::default())
	}

	fn setup(request_type: u8, request: u8, value: u16, index: u16, length: u16) -> SetupPacket {
		SetupPacket {
			request_type,
			request,
			value,
			index,
			length,
		}
	}

	#[test]
	fn setup_packet_parse_little_endian() {
		let raw = [0x80, 0x06, 0x00, 0x01, 0x09, 0x04, 0x12, 0x00];
		assert_eq!(
			SetupPacket::parse(&raw),
			SetupPacket {
				request_type: 0x80,
				request: 0x06,
				value: 0x0100,
				index: 0x0409,
				length: 0x0012,
			}
		);
		let raw = [0x21, 0x09, 0x34, 0x12, 0x03, 0x00, 0xff, 0x01];
		let s = SetupPacket::parse(&raw);
		assert_eq!((s.value, s.index, s.length), (0x1234, 3, 0x01ff));
	}

	#[test]
	fn get_descriptor_device_and_truncation() {
		let dev = device();
		let r = dev.control(&setup(0x80, 0x06, 0x0100, 0, 0xff), &[]);
		assert_eq!(r.status, 0);
		assert_eq!(r.data.len(), ds::DEVICE_DESCRIPTOR.len());
		assert_eq!(r.data, ds::DEVICE_DESCRIPTOR);

		let r = dev.control(&setup(0x80, 0x06, 0x0100, 0, 8), &[]);
		assert_eq!(r.data, &ds::DEVICE_DESCRIPTOR[..8]);
	}

	#[test]
	fn get_descriptor_configuration_and_qualifier() {
		let dev = device();
		let r = dev.control(&setup(0x80, 0x06, 0x0200, 0, 0xffff), &[]);
		assert_eq!(r.status, 0);
		assert_eq!(r.data.len(), 227);
		assert_eq!(r.data, ds::CONFIGURATION_DESCRIPTOR);

		let r = dev.control(&setup(0x80, 0x06, 0x0600, 0, 0xffff), &[]);
		assert_eq!(r.data, ds::DEVICE_QUALIFIER_DESCRIPTOR);
	}

	#[test]
	fn get_descriptor_hid_report_and_hid() {
		let dev = device();
		let r = dev.control(&setup(0x81, 0x06, 0x2200, 3, 0xffff), &[]);
		assert_eq!(r.status, 0);
		assert_eq!(r.data.len(), 289);
		assert_eq!(r.data, ds::HID_REPORT_DESCRIPTOR);

		let r = dev.control(&setup(0x81, 0x06, 0x2100, 3, 0xffff), &[]);
		assert_eq!(r.data, ds::HID_DESCRIPTOR);

		// The HID and report descriptors belong to interface 3 only.
		assert_eq!(
			dev.control(&setup(0x81, 0x06, 0x2200, 0, 0xffff), &[]).status,
			-libc::EPIPE
		);
		assert_eq!(
			dev.control(&setup(0x81, 0x06, 0x2100, 0, 0xffff), &[]).status,
			-libc::EPIPE
		);
	}

	#[test]
	fn get_descriptor_strings() {
		let dev = device();
		let r = dev.control(&setup(0x80, 0x06, 0x0300, 0, 0xff), &[]);
		assert_eq!(r.data, [0x04, 0x03, 0x09, 0x04]);

		let r = dev.control(&setup(0x80, 0x06, 0x0301, 0x0409, 0xff), &[]);
		assert_eq!(r.data[0] as usize, r.data.len());
		assert_eq!(r.data[1], 0x03);
		assert_eq!(r.data[2], b'S');
	}

	#[test]
	fn custom_hid_report_descriptor_lengths() {
		let config = DeviceConfig {
			hid_report_descriptor: Some(vec![0x06; 300]),
			..Default::default()
		};
		let dev = DualSenseDevice::new(config, Callbacks::default());
		let r = dev.control(&setup(0x81, 0x06, 0x2200, 3, 0xffff), &[]);
		assert_eq!(r.data, vec![0x06; 300]);
		let r = dev.control(&setup(0x81, 0x06, 0x2100, 3, 0xffff), &[]);
		assert_eq!(&r.data[7..9], &[0x2c, 0x01]);
		let r = dev.control(&setup(0x80, 0x06, 0x0200, 0, 0xffff), &[]);
		assert_eq!(&r.data[..9], &[0x09, 0x02, 0xe3, 0x00, 0x04, 0x01, 0x00, 0xc0, 0xfa]);
		let embedded = r
			.data
			.windows(7)
			.position(|w| w == [0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22])
			.unwrap();
		assert_eq!(&r.data[embedded + 7..embedded + 9], &[0x2c, 0x01]);

		// Empty means the built-in descriptor.
		let config = DeviceConfig {
			hid_report_descriptor: Some(Vec::new()),
			..Default::default()
		};
		let dev = DualSenseDevice::new(config, Callbacks::default());
		let r = dev.control(&setup(0x81, 0x06, 0x2200, 3, 0xffff), &[]);
		assert_eq!(r.data, ds::HID_REPORT_DESCRIPTOR);
	}

	#[test]
	fn set_configuration_then_configured() {
		let dev = device();
		assert!(!dev.configured());

		let r = dev.control(&setup(0x00, 0x09, 1, 0, 0), &[]);
		assert_eq!(r.status, 0);
		assert!(dev.configured());

		let r = dev.control(&setup(0x80, 0x08, 0, 0, 1), &[]);
		assert_eq!(r.data, [1]);

		assert_eq!(dev.control(&setup(0x00, 0x09, 2, 0, 0), &[]).status, -libc::EPIPE);
		assert!(dev.configured());

		dev.control(&setup(0x00, 0x09, 0, 0, 0), &[]);
		assert!(!dev.configured());
	}

	#[test]
	fn set_interface_audio_out_toggles_and_notifies() {
		let rec = Recorder::default();
		let dev = rec.device();
		assert!(!dev.audio_out_active());

		let r = dev.control(&setup(0x01, 0x0b, 1, 1, 0), &[]);
		assert_eq!(r.status, 0);
		assert!(dev.audio_out_active());
		assert_eq!(*rec.ifaces.lock().unwrap(), vec![(1, 1)]);

		let r = dev.control(&setup(0x80, 0x0a, 0, 1, 1), &[]);
		assert_eq!(r.data, [1]);

		dev.control(&setup(0x01, 0x0b, 0, 1, 0), &[]);
		assert!(!dev.audio_out_active());
		assert_eq!(*rec.ifaces.lock().unwrap(), vec![(1, 1), (1, 0)]);

		assert_eq!(dev.control(&setup(0x01, 0x0b, 2, 1, 0), &[]).status, -libc::EPIPE);
		assert_eq!(rec.ifaces.lock().unwrap().len(), 2);
	}

	#[test]
	fn set_interface_hid_and_control_only_accept_alt_zero() {
		let rec = Recorder::default();
		let dev = rec.device();
		assert_eq!(dev.control(&setup(0x01, 0x0b, 0, 3, 0), &[]).status, 0);
		assert_eq!(dev.control(&setup(0x01, 0x0b, 1, 3, 0), &[]).status, -libc::EPIPE);
		assert_eq!(dev.control(&setup(0x01, 0x0b, 1, 0, 0), &[]).status, -libc::EPIPE);
		assert!(rec.ifaces.lock().unwrap().is_empty());
	}

	#[test]
	fn get_report_feature_builtin_tables() {
		let dev = device();
		let cases: [(u8, &[u8]); 3] = [
			(0x05, &ds::FEATURE_CALIBRATION),
			(0x09, &ds::FEATURE_PAIRING),
			(0x20, &ds::FEATURE_FIRMWARE),
		];
		for (id, expected) in cases {
			let r = dev.control(&setup(0xa1, 0x01, 0x0300 | u16::from(id), 3, 0xff), &[]);
			assert_eq!(r.status, 0);
			assert_eq!(r.data, expected);
		}

		// Unknown feature id: a zero report starting with the id.
		let r = dev.control(&setup(0xa1, 0x01, 0x0377, 3, 4), &[]);
		assert_eq!(r.data, [0x77, 0, 0, 0]);
	}

	#[test]
	fn get_report_input_uses_next_report() {
		let dev = device();
		let r = dev.control(&setup(0xa1, 0x01, 0x0101, 3, 64), &[]);
		assert_eq!(r.data.len(), 64);
		assert_eq!(r.data[0], 0x01);
		assert_eq!(r.data[7], 0);
		assert_eq!(r.data[1], 0x80);
		assert_eq!(r.data[8], 0x08);
		assert_eq!(r.data[53], 0x0a);
	}

	#[test]
	fn set_report_output_and_interrupt_out() {
		let rec = Recorder::default();
		let dev = rec.device();

		let r = dev.control(&setup(0x21, 0x09, 0x0202, 3, 4), &[2, 1, 2, 3]);
		assert_eq!(r.status, 0);
		assert_eq!(*rec.outputs.lock().unwrap(), vec![vec![2, 1, 2, 3]]);

		dev.interrupt_out(&[2, 9, 9]);
		dev.interrupt_out(&[]);
		assert_eq!(*rec.outputs.lock().unwrap(), vec![vec![2, 1, 2, 3], vec![2, 9, 9]]);
	}

	#[test]
	fn set_report_feature_checks_size_and_forwards() {
		let rec = Recorder::default();
		let dev = rec.device();

		let r = dev.control(&setup(0x21, 0x09, 0x0305, 3, 2), &[5, 0x42]);
		assert_eq!(r.status, 0);
		assert_eq!(*rec.features.lock().unwrap(), vec![vec![5, 0x42]]);

		let too_long = [0u8; 65];
		assert_eq!(
			dev.control(&setup(0x21, 0x09, 0x0305, 3, 65), &too_long).status,
			-libc::EPIPE
		);
		// Report type 1 (input) cannot be set.
		assert_eq!(
			dev.control(&setup(0x21, 0x09, 0x0105, 3, 2), &[5, 1]).status,
			-libc::EPIPE
		);
		assert_eq!(rec.features.lock().unwrap().len(), 1);
	}

	#[test]
	fn next_input_report_sequence_and_forced_id() {
		let dev = device();
		let mut report = [0u8; 64];
		report[0] = 0x55;
		report[7] = 0xaa;
		report[10] = 7;
		dev.set_input_report(&report);

		let a = dev.next_input_report();
		assert_eq!(a[0], 0x01);
		assert_eq!(a[7], 0);
		assert_eq!(a[10], 7);
		let b = dev.next_input_report();
		assert_eq!(b[7], 1);

		for _ in 0..253 {
			dev.next_input_report();
		}
		assert_eq!(dev.next_input_report()[7], 255);
		assert_eq!(dev.next_input_report()[7], 0);
	}

	#[test]
	fn input_provider_result_is_returned_unchanged() {
		let config = DeviceConfig {
			input_provider: Some(Box::new(|| {
				let mut r = [0u8; 64];
				r[0] = 0x01;
				r[7] = 0x42;
				r
			})),
			..Default::default()
		};
		let dev = DualSenseDevice::new(config, Callbacks::default());
		assert_eq!(dev.current_input_report()[7], 0x42);
		let r = dev.control(&setup(0xa1, 0x01, 0x0101, 3, 64), &[]);
		assert_eq!(r.data[7], 0x42);
	}

	#[test]
	fn current_input_report_without_provider_increments() {
		let dev = device();
		assert_eq!(dev.current_input_report()[7], 0);
		assert_eq!(dev.current_input_report()[7], 1);
	}

	#[test]
	fn feature_provider_overrides_builtin_tables() {
		let config = DeviceConfig {
			get_feature: Some(Box::new(|id| (id == 0x09).then(|| vec![0xde, 0xad]))),
			..Default::default()
		};
		let dev = DualSenseDevice::new(config, Callbacks::default());
		assert_eq!(dev.control(&setup(0xa1, 0x01, 0x0309, 3, 64), &[]).data, [0xde, 0xad]);
		assert_eq!(
			dev.control(&setup(0xa1, 0x01, 0x0305, 3, 64), &[]).data,
			ds::FEATURE_CALIBRATION
		);
	}

	#[test]
	fn audio_volume_and_mute_requests() {
		let dev = device();
		// Speaker feature unit (entity 2), volume selector.
		let r = dev.control(&setup(0xa1, 0x81, 0x0200, 0x0200, 2), &[]);
		assert_eq!(r.data, [0x00, 0x00]);
		let r = dev.control(&setup(0xa1, 0x82, 0x0200, 0x0200, 2), &[]);
		assert_eq!(r.data, VOLUME_MIN.to_le_bytes());
		let r = dev.control(&setup(0xa1, 0x84, 0x0200, 0x0200, 2), &[]);
		assert_eq!(r.data, [0x00, 0x01]);

		assert_eq!(
			dev.control(&setup(0x21, 0x01, 0x0200, 0x0200, 2), &[0x00, 0xff]).status,
			0
		);
		let r = dev.control(&setup(0xa1, 0x81, 0x0200, 0x0200, 2), &[]);
		assert_eq!(r.data, [0x00, 0xff]);

		// Mute on the microphone feature unit (entity 5).
		dev.control(&setup(0x21, 0x01, 0x0100, 0x0500, 1), &[1]);
		let r = dev.control(&setup(0xa1, 0x81, 0x0100, 0x0500, 1), &[]);
		assert_eq!(r.data, [1]);
		// Unknown entity stalls.
		assert_eq!(
			dev.control(&setup(0xa1, 0x81, 0x0100, 0x0700, 1), &[]).status,
			-libc::EPIPE
		);
	}

	#[test]
	fn unknown_requests_stall_with_epipe() {
		let dev = device();
		// Vendor request type.
		assert_eq!(dev.control(&setup(0x40, 0x01, 0, 0, 0), &[]).status, -libc::EPIPE);
		// Unknown standard request.
		assert_eq!(dev.control(&setup(0x80, 0x55, 0, 0, 0), &[]).status, -libc::EPIPE);
		// Unknown HID class request.
		assert_eq!(dev.control(&setup(0xa1, 0x77, 0, 3, 0), &[]).status, -libc::EPIPE);
		// Unknown descriptor type.
		assert_eq!(dev.control(&setup(0x80, 0x06, 0x0500, 0, 8), &[]).status, -libc::EPIPE);
		// Unknown string index.
		assert_eq!(
			dev.control(&setup(0x80, 0x06, 0x0307, 0x0409, 8), &[]).status,
			-libc::EPIPE
		);
	}

	#[test]
	fn reset_restores_defaults() {
		let rec = Recorder::default();
		let dev = rec.device();
		dev.control(&setup(0x00, 0x09, 1, 0, 0), &[]);
		dev.control(&setup(0x01, 0x0b, 1, 1, 0), &[]);
		dev.control(&setup(0x21, 0x0a, 0x0500, 3, 0), &[]);
		dev.reset();
		assert!(!dev.configured());
		assert!(!dev.audio_out_active());
		assert_eq!(dev.control(&setup(0xa1, 0x02, 0, 3, 1), &[]).data, [0]);
		assert_eq!(dev.control(&setup(0xa1, 0x03, 0, 3, 1), &[]).data, [1]);
		assert_eq!(
			dev.control(&setup(0xa1, 0x81, 0x0200, 0x0200, 2), &[]).data,
			[0x00, 0x00]
		);
	}
}
