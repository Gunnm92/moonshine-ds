// SPDX-License-Identifier: MIT
// DualSense pad over USB/IP: the input report (0x01) built from a pad state,
// the output reports (0x02 USB, 0x31 Bluetooth layout) parsed into events,
// and `UsbipDualSense`, the attached pad with an API like inputtino's
// PS5Joypad as Moonshine uses it.
//
// Port of the USB code path of inputtino's PS5Joypad (MIT, Games on Whales):
// src/uhid/joypad_ps5.cpp, src/uhid/include/uhid/ps5.hpp and
// src/uhid/include/uhid/protected_types.hpp. Deviations are documented where
// they are made.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::descriptors as ds;
use crate::device::{Callbacks, DeviceConfig, DualSenseDevice};
use crate::local::LocalAttachment;
use crate::log::LogFn;
use crate::session::SessionCallbacks;
use crate::vhci;

/// Moonlight controller button flags (inputtino `Joypad::CONTROLLER_BTN`).
pub mod buttons {
	pub const DPAD_UP: u32 = 0x0001;
	pub const DPAD_DOWN: u32 = 0x0002;
	pub const DPAD_LEFT: u32 = 0x0004;
	pub const DPAD_RIGHT: u32 = 0x0008;
	pub const START: u32 = 0x0010;
	pub const BACK: u32 = 0x0020;
	pub const LEFT_STICK: u32 = 0x0040;
	pub const RIGHT_STICK: u32 = 0x0080;
	pub const LEFT_BUTTON: u32 = 0x0100;
	pub const RIGHT_BUTTON: u32 = 0x0200;
	pub const HOME: u32 = 0x0400;
	pub const A: u32 = 0x1000;
	pub const B: u32 = 0x2000;
	pub const X: u32 = 0x4000;
	pub const Y: u32 = 0x8000;
	pub const TOUCHPAD_FLAG: u32 = 0x10_0000;
	pub const MISC_FLAG: u32 = 0x20_0000;
}

/// Callback receiving audio packets (S16_LE, 4 channels).
type AudioFn = Box<dyn Fn(&[u8]) + Send + Sync>;

/// Touchpad size used by inputtino (`PS5Joypad::touchpad_width/height`).
pub const TOUCHPAD_WIDTH: u32 = 1920;
pub const TOUCHPAD_HEIGHT: u32 = 1080;

/// Stick of the pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stick {
	Left,
	Right,
}

/// Motion sensor, as inputtino's `PS5Joypad::MOTION_TYPE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionKind {
	/// m/s^2, gravity included.
	Acceleration,
	/// rad/s (Moonshine converts from deg/s before calling).
	Gyroscope,
}

/// Battery state, as inputtino's `PS5Joypad::BATTERY_STATE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Battery {
	Discharging,
	Charging,
	Full,
}

impl Battery {
	/// Value of the 4-bit `battery_status` field.
	fn bits(self) -> u8 {
		match self {
			Battery::Discharging => 0x0,
			Battery::Charging => 0x1,
			Battery::Full => 0x2,
		}
	}
}

/// Output event sent by the host (inputtino `on_rumble`, `on_trigger_effect`, `on_led`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputEvent {
	/// Motor values scaled from 0-255 to 0-0xFFFF.
	Rumble {
		low: u16,
		high: u16,
	},
	Led {
		r: u8,
		g: u8,
		b: u8,
	},
	TriggerEffect {
		/// 0x04 right trigger, 0x08 left trigger.
		flags: u8,
		type_left: u8,
		type_right: u8,
		left: [u8; 10],
		right: [u8; 10],
	},
}

// DualSense hardware constants (ps5.hpp).
const AXIS_NEUTRAL: u8 = 0x80;
const STANDARD_GRAVITY: f32 = 9.806_65;
/// Raw counts per m/s^2. The built-in calibration (report 0x05) gives +1 g = +10000 and
/// -1 g = -10000, and hid-playstation turns a raw value into 1/8192 g with
/// `raw * 2 * 8192 / (plus - minus)`, so 1 g = 10000 raw.
const ACCEL_RAW_PER_MS2: f32 = 10000.0 / STANDARD_GRAVITY;
/// Raw counts per rad/s. The calibration gives 10000 raw for 500 deg/s, so 20 raw per deg/s.
const GYRO_RAW_PER_RAD_S: f32 = 20.0 * 180.0 / std::f32::consts::PI;

// Hat values (HAT_STATES) and button bits (DS_BUTTONS0..2).
const HAT_N: u8 = 0x0;
const HAT_NE: u8 = 0x1;
const HAT_E: u8 = 0x2;
const HAT_SE: u8 = 0x3;
const HAT_S: u8 = 0x4;
const HAT_SW: u8 = 0x5;
const HAT_W: u8 = 0x6;
const HAT_NW: u8 = 0x7;
const HAT_NEUTRAL: u8 = 0x8;
const SQUARE: u8 = 0x10;
const CROSS: u8 = 0x20;
const CIRCLE: u8 = 0x40;
const TRIANGLE: u8 = 0x80;
const L1: u8 = 0x01;
const R1: u8 = 0x02;
const L2: u8 = 0x04;
const R2: u8 = 0x08;
const CREATE: u8 = 0x10;
const OPTIONS: u8 = 0x20;
const L3: u8 = 0x40;
const R3: u8 = 0x80;
const PS_HOME: u8 = 0x01;
const TOUCHPAD: u8 = 0x02;
const MIC_MUTE: u8 = 0x04;

/// Byte 54 of the input report (`battery2`).
const BATTERY2: u8 = 0x0C;
/// Length of the output report common block (`dualsense_output_report_common`).
const COMMON_LEN: usize = 47;

/// One touch point (`dualsense_touch_point`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TouchPoint {
	/// Contact id, 7 bits.
	id: u8,
	/// True while the finger is down (inputtino: `contact == 0`).
	active: bool,
	/// 12-bit position.
	x: u16,
	y: u16,
}

/// Pad state, the input report 0x01 is built from it. Pure: no clock, no I/O.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadState {
	lx: u8,
	ly: u8,
	rx: u8,
	ry: u8,
	l2: u8,
	r2: u8,
	/// `buttons[0..4]`: hat and face buttons, shoulders and sticks, system buttons, unused.
	buttons: [u8; 4],
	gyro: [i16; 3],
	accel: [i16; 3],
	sensor_timestamp: u32,
	points: [TouchPoint; 2],
	last_touch_id: u8,
	battery_charge: u8,
	battery_status: u8,
}

impl Default for PadState {
	fn default() -> Self {
		Self::new()
	}
}

impl PadState {
	/// Neutral pad: sticks centred, triggers released, no button, no touch, battery full.
	///
	/// Deviation: inputtino starts with LS-X at 0 and R2 at 0x80 (a value-initialised
	/// aggregate, joypad_ps5.cpp:24-37 and protected_types.hpp:24). Neutral is used here.
	pub fn new() -> Self {
		Self {
			lx: AXIS_NEUTRAL,
			ly: AXIS_NEUTRAL,
			rx: AXIS_NEUTRAL,
			ry: AXIS_NEUTRAL,
			l2: 0,
			r2: 0,
			buttons: [HAT_NEUTRAL, 0, 0, 0],
			gyro: [0; 3],
			accel: [0; 3],
			sensor_timestamp: 0,
			points: [TouchPoint::default(); 2],
			last_touch_id: 0,
			// inputtino: battery_charge 10 (100%), battery_status BATTERY_FULL.
			battery_charge: 10,
			battery_status: Battery::Full.bits(),
		}
	}

	/// Sets the digital buttons from Moonlight flags (`buttons` module).
	///
	/// Same mapping as inputtino `set_pressed_buttons` (joypad_ps5.cpp:392-466): the hat
	/// values are ORed, so UP|DOWN gives S. L2/R2 bits are kept: `set_triggers` owns them.
	pub fn set_pressed(&mut self, flags: i32) {
		let p = flags as u32;
		let has = |mask: u32| (p & mask) != 0;
		let (up, down) = (has(buttons::DPAD_UP), has(buttons::DPAD_DOWN));
		let (left, right) = (has(buttons::DPAD_LEFT), has(buttons::DPAD_RIGHT));

		let mut hat = 0u8;
		if up {
			hat |= if left {
				HAT_NW
			} else if right {
				HAT_NE
			} else {
				HAT_N
			};
		}
		if down {
			hat |= if left {
				HAT_SW
			} else if right {
				HAT_SE
			} else {
				HAT_S
			};
		}
		if left && !up && !down {
			hat |= HAT_W;
		}
		if right && !up && !down {
			hat |= HAT_E;
		}
		if !up && !down && !left && !right {
			hat |= HAT_NEUTRAL;
		}

		let face = bits(
			p,
			&[
				(buttons::X, SQUARE),
				(buttons::Y, TRIANGLE),
				(buttons::A, CROSS),
				(buttons::B, CIRCLE),
			],
		);
		let shoulders = bits(
			p,
			&[
				(buttons::LEFT_BUTTON, L1),
				(buttons::RIGHT_BUTTON, R1),
				(buttons::LEFT_STICK, L3),
				(buttons::RIGHT_STICK, R3),
				(buttons::START, OPTIONS),
				(buttons::BACK, CREATE),
			],
		);
		let system = bits(
			p,
			&[
				(buttons::TOUCHPAD_FLAG, TOUCHPAD),
				(buttons::HOME, PS_HOME),
				(buttons::MISC_FLAG, MIC_MUTE),
			],
		);

		self.buttons = [hat | face, (self.buttons[1] & (L2 | R2)) | shoulders, system, 0];
	}

	/// Sets a stick. Same conversion as inputtino `set_stick` (joypad_ps5.cpp:479-491):
	/// -32768..32767 to 0..255, Y inverted so that up (positive) is 0.
	pub fn set_stick(&mut self, stick: Stick, x: i16, y: i16) {
		let sx = scale_value(i32::from(x), -32768, 32767, 0, 255) as u8;
		let sy = scale_value(-i32::from(y), -32768, 32767, 0, 255) as u8;
		match stick {
			Stick::Left => {
				self.lx = sx;
				self.ly = sy;
			},
			Stick::Right => {
				self.rx = sx;
				self.ry = sy;
			},
		}
	}

	/// Sets the analog triggers (0..255). A zero value clears the L2/R2 button bit.
	pub fn set_triggers(&mut self, left: i16, right: i16) {
		self.l2 = scale_value(i32::from(left), 0, 255, 0, 255) as u8;
		self.r2 = scale_value(i32::from(right), 0, 255, 0, 255) as u8;
		set_bit(&mut self.buttons[1], L2, left != 0);
		set_bit(&mut self.buttons[1], R2, right != 0);
	}

	/// Puts finger `id` (0 or 1) on the touchpad. Ids above 1 are ignored, as in inputtino.
	/// A finger that was up gets a new contact id.
	pub fn place_finger(&mut self, id: u32, x: u16, y: u16) {
		let Some(n) = finger_index(id) else { return };
		if !self.points[n].active {
			self.last_touch_id = self.last_touch_id.wrapping_add(1);
			self.points[n].id = self.last_touch_id & 0x7F;
		}
		self.points[n].active = true;
		self.points[n].x = x & 0x0FFF;
		self.points[n].y = y & 0x0FFF;
	}

	/// Lifts finger `id`. The contact id counter restarts at 0 once it reaches 0x7E,
	/// as in inputtino `release_finger`.
	pub fn release_finger(&mut self, id: u32) {
		let Some(n) = finger_index(id) else { return };
		if self.last_touch_id >= 0x7E {
			self.last_touch_id = 0;
		}
		self.points[n].active = false;
	}

	/// Sets one motion sensor. Values are scaled to raw counts, clamped to i16 and
	/// truncated (inputtino `set_motion`, joypad_ps5.cpp:507-531).
	///
	/// Deviation: inputtino scales acceleration by `9.80665 * 100` (about 980 counts per
	/// m/s^2). With the built-in calibration (10000 counts per g) the physical value is then
	/// about 3.8% low, so the factor is `10000 / 9.80665` here. The gyroscope factor is the
	/// exact 20 counts per deg/s, 1145.9 per rad/s (inputtino uses 1145).
	pub fn set_motion(&mut self, kind: MotionKind, x: f32, y: f32, z: f32) {
		let scale = match kind {
			MotionKind::Acceleration => ACCEL_RAW_PER_MS2,
			MotionKind::Gyroscope => GYRO_RAW_PER_RAD_S,
		};
		let values = [x, y, z].map(|v| to_raw_i16(v * scale));
		match kind {
			MotionKind::Acceleration => self.accel = values,
			MotionKind::Gyroscope => self.gyro = values,
		}
	}

	/// Sets the battery: charge in 10% steps (4 bits), then the state (4 bits).
	pub fn set_battery(&mut self, state: Battery, percent: u8) {
		self.battery_charge = (percent / 10) & 0x0F;
		self.battery_status = state.bits();
	}

	/// Sets the sensor timestamp from a nanosecond clock, in units of 1/3 us
	/// (joypad_ps5.cpp:23-40). Little-endian in the report, truncated to 32 bits.
	pub fn stamp(&mut self, now_ns: u64) {
		self.sensor_timestamp = (now_ns / 333) as u32;
	}

	/// The USB input report 0x01 (64 bytes) for this state.
	///
	/// Byte 7, the sequence number, is 0 here: `DualSenseDevice` writes it when the
	/// report is sent. Deviation: inputtino keeps its own counter (joypad_ps5.cpp:23-30).
	pub fn input_report(&self) -> [u8; ds::HID_REPORT_SIZE] {
		let mut r = [0u8; ds::HID_REPORT_SIZE];
		r[0] = ds::INPUT_REPORT_ID;
		r[1] = self.lx;
		r[2] = self.ly;
		r[3] = self.rx;
		r[4] = self.ry;
		r[5] = self.l2;
		r[6] = self.r2;
		r[8..12].copy_from_slice(&self.buttons);
		put_i16s(&mut r[16..22], &self.gyro);
		put_i16s(&mut r[22..28], &self.accel);
		r[28..32].copy_from_slice(&self.sensor_timestamp.to_le_bytes());
		for (i, p) in self.points.iter().enumerate() {
			let b = 33 + 4 * i;
			r[b] = (p.id & 0x7F) | (if p.active { 0 } else { 0x80 });
			r[b + 1] = p.x as u8;
			r[b + 2] = (((p.x >> 8) & 0x0F) as u8) | (((p.y & 0x0F) as u8) << 4);
			r[b + 3] = ((p.y >> 4) & 0xFF) as u8;
		}
		r[53] = (self.battery_charge & 0x0F) | ((self.battery_status & 0x0F) << 4);
		r[54] = BATTERY2;
		r
	}
}

/// Parser of output reports. Keeps the last trigger effect of each side, so that an
/// unchanged effect (the kernel repeats the flags while it is active) is reported once.
#[derive(Debug, Default)]
pub struct OutputParser {
	last_left: u32,
	last_right: u32,
}

impl OutputParser {
	/// Events of one report, in the order rumble, trigger effect, LED.
	///
	/// Port of inputtino `on_uhid_event` / `UHID_OUTPUT` (joypad_ps5.cpp:188-262).
	/// Reports too short for their layout give no events (inputtino reads them unchecked).
	pub fn parse(&mut self, report: &[u8]) -> Vec<OutputEvent> {
		let Some(c) = common_block(report) else {
			return Vec::new();
		};
		let (flag0, flag1, flag2) = (c[0], c[1], c[38]);
		let (motor_right, motor_left) = (c[2], c[3]);
		let mut events = Vec::new();

		// Rumble: motors 0-255 scaled to 0-0xFFFF, truncated as inputtino's float-to-int.
		if (flag0 & 0x01) != 0 || (flag2 & 0x04) != 0 {
			events.push(OutputEvent::Rumble {
				low: scale_motor(motor_left),
				high: scale_motor(motor_right),
			});
		} else if flag0 == 0 && flag1 == 0 && flag2 == 0 {
			// A report with no valid flag stops the rumble.
			events.push(OutputEvent::Rumble { low: 0, high: 0 });
		}

		// Trigger effects, reported when a side's effect bytes change.
		let right_on = (flag0 & 0x04) != 0;
		let left_on = (flag0 & 0x08) != 0;
		if right_on || left_on {
			let right_effect = array10(&c[11..21]);
			let left_effect = array10(&c[22..32]);
			let left_hash = sum10(&left_effect);
			let right_hash = sum10(&right_effect);
			if (left_on && self.last_left != left_hash) || (right_on && self.last_right != right_hash) {
				if left_on {
					self.last_left = left_hash;
				}
				if right_on {
					self.last_right = right_hash;
				}
				events.push(OutputEvent::TriggerEffect {
					flags: (flag0 & 0x08) | (flag0 & 0x04),
					type_left: c[21],
					type_right: c[10],
					left: left_effect,
					right: right_effect,
				});
			}
		}

		// LED, when the lightbar is enabled.
		if (flag1 & 0x04) != 0 {
			events.push(OutputEvent::Led {
				r: c[44],
				g: c[45],
				b: c[46],
			});
		}
		events
	}
}

/// Events of one output report, with a fresh trigger cache (the first effect is
/// reported if its bytes do not sum to 0). See [`OutputParser`] for repeated reports.
pub fn parse_output_report(report: &[u8]) -> Vec<OutputEvent> {
	OutputParser::default().parse(report)
}

/// Pad attached to the local vhci-hcd, with an API like inputtino's PS5Joypad.
///
/// Every setter updates the [`PadState`], stamps it, and stores the new input report
/// in the device, which sends it on each HID IN tick. Dropping the pad detaches it.
pub struct UsbipDualSense {
	state: Arc<Mutex<PadState>>,
	/// Kept for the pad's lifetime (the attachment holds it too).
	#[cfg_attr(not(test), allow(dead_code))]
	device: Arc<DualSenseDevice>,
	sysfs: String,
	attachment: LocalAttachment,
}

impl UsbipDualSense {
	/// Creates the device and attaches it to the first free high-speed port of the
	/// vhci-hcd at `sysfs`. Output reports go to `on_output`, audio to `on_audio`. `before` gets
	/// the pad's future sysfs folder before it is attached (see [`LocalAttachment::attach_with`]).
	pub fn new(
		sysfs: &str,
		on_output: Box<dyn Fn(OutputEvent) + Send + Sync>,
		on_audio: Option<AudioFn>,
		log: LogFn,
		before: &mut dyn FnMut(&Path),
	) -> io::Result<Self> {
		let state = PadState::new();
		let parser = Mutex::new(OutputParser::default());
		let callbacks = Callbacks {
			output_report: Some(Box::new(move |report: &[u8]| {
				let events = parser.lock().unwrap_or_else(PoisonError::into_inner).parse(report);
				for event in events {
					on_output(event);
				}
			})),
			..Default::default()
		};
		// The report is rebuilt on every HID IN tick (4 ms), so the sensor timestamp
		// advances like a real DualSense's, between state changes too. The provider owns
		// byte 7 (sequence number).
		let state = Arc::new(Mutex::new(state));
		let config = DeviceConfig {
			input_provider: Some(Box::new({
				let state = Arc::clone(&state);
				let sequence = std::sync::atomic::AtomicU8::new(0);
				move || {
					let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
					state.stamp(now_ns());
					let mut report = state.input_report();
					report[7] = sequence.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
					report
				}
			})),
			..Default::default()
		};
		let device = Arc::new(DualSenseDevice::new(config, callbacks));
		let session = SessionCallbacks {
			audio_out: on_audio,
			closed: None,
		};
		let attachment = LocalAttachment::attach_with(Arc::clone(&device), session, log, sysfs, None, before)?;
		Ok(Self {
			state,
			device,
			sysfs: sysfs.to_string(),
			attachment,
		})
	}

	/// The vhci-hcd port the pad is attached to.
	pub fn port(&self) -> i32 {
		self.attachment.port()
	}

	/// Waits up to `timeout` (polling every 20 ms) for the kernel to create the pad's
	/// nodes, then returns the existing `/dev` paths of its hidraw and input nodes.
	/// Returns as soon as both a hidraw and an input node exist.
	pub fn sysfs_nodes(&self, timeout: Duration) -> Vec<PathBuf> {
		wait_nodes(Path::new(&self.sysfs), self.port(), Path::new("/dev"), timeout)
	}

	/// The sysfs folder of the pad's USB device, once the kernel made it.
	pub fn usb_device(&self) -> Option<PathBuf> {
		usb_device(Path::new(&self.sysfs), self.port())
	}

	pub fn set_pressed(&self, flags: i32) {
		self.update(|s| s.set_pressed(flags));
	}

	pub fn set_stick(&self, stick: Stick, x: i16, y: i16) {
		self.update(|s| s.set_stick(stick, x, y));
	}

	pub fn set_triggers(&self, left: i16, right: i16) {
		self.update(|s| s.set_triggers(left, right));
	}

	pub fn place_finger(&self, id: u32, x: u16, y: u16) {
		self.update(|s| s.place_finger(id, x, y));
	}

	pub fn release_finger(&self, id: u32) {
		self.update(|s| s.release_finger(id));
	}

	pub fn set_motion(&self, kind: MotionKind, x: f32, y: f32, z: f32) {
		self.update(|s| s.set_motion(kind, x, y, z));
	}

	pub fn set_battery(&self, state: Battery, percent: u8) {
		self.update(|s| s.set_battery(state, percent));
	}

	fn lock(&self) -> MutexGuard<'_, PadState> {
		self.state.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// Applies a change to the state; the input provider sends it at the next HID IN tick.
	fn update(&self, change: impl FnOnce(&mut PadState)) {
		change(&mut self.lock());
	}
}

fn now_ns() -> u64 {
	SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.map(|d| d.as_nanos() as u64)
		.unwrap_or(0)
}

/// Mirrors inputtino `scale_value`: linear map with round-half-away-from-zero, then
/// the output start is added. The result is truncated by the callers to 8 bits.
fn scale_value(input: i32, in_start: i32, in_end: i32, out_start: i32, out_end: i32) -> i32 {
	let slope = f64::from(out_end - out_start) / f64::from(in_end - in_start);
	out_start + (slope * f64::from(input - in_start)).round() as i32
}

/// Mirrors inputtino `to_le_signed`: clamp to i16, then truncate. NaN becomes 0, as on
/// x86 where inputtino's float conversion gives 0.
fn to_raw_i16(v: f32) -> i16 {
	v.clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
}

fn put_i16s(dst: &mut [u8], src: &[i16]) {
	for (i, v) in src.iter().enumerate() {
		dst[2 * i..2 * i + 2].copy_from_slice(&v.to_le_bytes());
	}
}

fn set_bit(byte: &mut u8, mask: u8, on: bool) {
	if on {
		*byte |= mask;
	} else {
		*byte &= !mask;
	}
}

/// OR of the bits of `map` whose Moonlight flag is set in `pressed`.
fn bits(pressed: u32, map: &[(u32, u8)]) -> u8 {
	map.iter()
		.filter(|(mask, _)| (pressed & mask) != 0)
		.fold(0, |acc, (_, bit)| acc | bit)
}

fn finger_index(id: u32) -> Option<usize> {
	(id <= 1).then_some(id as usize)
}

fn scale_motor(motor: u8) -> u16 {
	// Same float operations as inputtino: (motor / 255.0f) * 0xFFFF, truncated.
	((f32::from(motor) / 255.0) * 65535.0) as u16
}

fn array10(s: &[u8]) -> [u8; 10] {
	let mut a = [0u8; 10];
	a.copy_from_slice(s);
	a
}

fn sum10(a: &[u8; 10]) -> u32 {
	a.iter().map(|&b| u32::from(b)).sum()
}

/// The 47-byte common block of an output report.
///
/// USB 0x02: the block follows the id byte. Otherwise the report is Bluetooth (0x31 in
/// inputtino, which parses any other id the same way): byte 1 holds EnableHID (0x02).
/// Without it the kernel layout puts a tag byte first, so the block starts at 3.
fn common_block(report: &[u8]) -> Option<&[u8]> {
	let start = match *report.first()? {
		ds::OUTPUT_REPORT_ID => 1,
		_ => {
			if (report.get(1)? & 0x02) != 0 {
				2
			} else {
				3
			}
		},
	};
	report.get(start..start + COMMON_LEN)
}

/// Busid of the device on high-speed vhci port `port`, from the vhci status text
/// (columns: hub port sta spd dev sockfd local_busid). The port is in use when sta != 4.
fn busid_of_port(status: &str, port: i32) -> Option<String> {
	status.lines().find_map(|line| {
		let f: Vec<&str> = line.split_whitespace().collect();
		if f.len() < 7 || f[0] != "hs" {
			return None;
		}
		let p: i32 = f[1].parse().ok()?;
		let sta: i32 = f[2].parse().ok()?;
		(p == port && sta != vhci::STATUS_NULL).then(|| f[6].to_string())
	})
}

/// Root hub port P+1 of the vhci port P (busid `N-(P+1)`), under root hub `usbN`.
fn device_dir(sysfs: &Path, busid: &str) -> Option<PathBuf> {
	let (bus, port) = busid.split_once('-')?;
	bus.parse::<u32>().ok()?;
	port.parse::<u32>().ok()?;
	Some(sysfs.join(format!("usb{bus}")).join(busid))
}

/// The sysfs folder of the device on high-speed port `port`, if it exists.
fn usb_device(sysfs: &Path, port: i32) -> Option<PathBuf> {
	let status = fs::read_to_string(sysfs.join("status")).ok()?;
	let dir = busid_of_port(&status, port).and_then(|busid| device_dir(sysfs, &busid))?;
	dir.is_dir().then_some(dir)
}

fn is_numbered(name: &str, prefix: &str) -> bool {
	name.strip_prefix(prefix)
		.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Depth below the USB device directory: interface, HID device, input, input device, node.
const MAX_DEPTH: u32 = 8;

/// Collects `hidrawN` and `input*/eventN` / `input*/jsN` directories under `dir`, as paths
/// relative to /dev. Symlinks are not followed (driver, subsystem, power links).
fn collect_nodes(dir: &Path, parent: &str, depth: u32, out: &mut BTreeSet<String>) {
	let Ok(entries) = fs::read_dir(dir) else {
		return;
	};
	for entry in entries.flatten() {
		let Ok(file_type) = entry.file_type() else {
			continue;
		};
		if !file_type.is_dir() {
			continue;
		}
		let name = entry.file_name().to_string_lossy().into_owned();
		if is_numbered(&name, "hidraw") {
			out.insert(name.clone());
		} else if parent.starts_with("input") && (is_numbered(&name, "event") || is_numbered(&name, "js")) {
			out.insert(format!("input/{name}"));
		}
		if depth < MAX_DEPTH {
			collect_nodes(&entry.path(), &name, depth + 1, out);
		}
	}
}

/// Nodes of the pad on port `port`, as `dev_root` paths that exist now.
fn find_nodes(sysfs: &Path, port: i32, dev_root: &Path) -> Vec<PathBuf> {
	let Some(dir) = usb_device(sysfs, port) else {
		return Vec::new();
	};
	let mut relative = BTreeSet::new();
	collect_nodes(&dir, "", 0, &mut relative);
	relative
		.into_iter()
		.map(|rel| dev_root.join(rel))
		.filter(|p| p.exists())
		.collect()
}

fn has_node(nodes: &[PathBuf], prefix: &str) -> bool {
	nodes
		.iter()
		.any(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(prefix)))
}

/// Polls every 20 ms until a hidraw and an input node exist, or `timeout` elapses.
fn wait_nodes(sysfs: &Path, port: i32, dev_root: &Path, timeout: Duration) -> Vec<PathBuf> {
	const POLL: Duration = Duration::from_millis(20);
	let deadline = Instant::now() + timeout;
	loop {
		let nodes = find_nodes(sysfs, port, dev_root);
		let complete =
			has_node(&nodes, "hidraw") && nodes.iter().any(|p| p.parent().is_some_and(|d| d.ends_with("input")));
		if complete || Instant::now() >= deadline {
			return nodes;
		}
		thread::sleep(POLL);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Temporary directory, removed on drop.
	struct TempDir(PathBuf);

	impl TempDir {
		fn new(name: &str) -> Self {
			let dir = std::env::temp_dir().join(format!("ds5-usbip-pad-{name}-{}", std::process::id()));
			let _ = fs::remove_dir_all(&dir);
			fs::create_dir_all(&dir).expect("temp dir");
			Self(dir)
		}

		fn path(&self) -> &Path {
			&self.0
		}
	}

	impl Drop for TempDir {
		fn drop(&mut self) {
			let _ = fs::remove_dir_all(&self.0);
		}
	}

	const FREE_STATUS: &str = "hub port sta spd dev      sockfd local_busid\n\
hs  0000 004 000 00000000 000000 0-0\n";

	const USED_STATUS: &str = "hub port sta spd dev      sockfd local_busid\n\
hs  0000 006 003 00010001 000003 3-1\n\
hs  0001 004 000 00000000 000000 0-0\n";

	fn report(pad: &PadState) -> [u8; 64] {
		pad.input_report()
	}

	fn le16(r: &[u8], at: usize) -> i16 {
		i16::from_le_bytes([r[at], r[at + 1]])
	}

	/// 48-byte USB output report 0x02 with `f` applied.
	fn usb_report(f: impl FnOnce(&mut [u8])) -> Vec<u8> {
		let mut r = vec![0u8; 48];
		r[0] = 0x02;
		f(&mut r);
		r
	}

	/// Output common block at `c`: flag0, flag1, motor right, motor left.
	fn set_common(r: &mut [u8], c: usize, flag0: u8, flag1: u8, right: u8, left: u8) {
		r[c] = flag0;
		r[c + 1] = flag1;
		r[c + 2] = right;
		r[c + 3] = left;
	}

	#[test]
	fn neutral_report_bytes() {
		let r = report(&PadState::new());
		assert_eq!(r[0], 0x01);
		assert_eq!(
			&r[1..7],
			&[0x80, 0x80, 0x80, 0x80, 0, 0],
			"sticks centred, triggers released"
		);
		assert_eq!(r[7], 0, "sequence number is written by the device");
		assert_eq!(&r[8..12], &[0x08, 0, 0, 0], "hat neutral, no button");
		assert!(r[12..33].iter().all(|&b| b == 0), "reserved, gyro, accel, timestamp");
		assert_eq!(&r[33..41], &[0x80, 0, 0, 0, 0x80, 0, 0, 0], "both fingers up");
		assert!(r[41..53].iter().all(|&b| b == 0));
		assert_eq!(r[53], 0x2A, "battery 100% (10) and full (2 << 4)");
		assert_eq!(r[54], 0x0C);
		assert!(r[55..].iter().all(|&b| b == 0));
	}

	#[test]
	fn each_button_flag_sets_expected_bit() {
		// (flag, byte index in the report, bit)
		let cases: [(u32, usize, u8); 17] = [
			(buttons::X, 8, 0x10),
			(buttons::A, 8, 0x20),
			(buttons::B, 8, 0x40),
			(buttons::Y, 8, 0x80),
			(buttons::LEFT_BUTTON, 9, 0x01),
			(buttons::RIGHT_BUTTON, 9, 0x02),
			(buttons::BACK, 9, 0x10),
			(buttons::START, 9, 0x20),
			(buttons::LEFT_STICK, 9, 0x40),
			(buttons::RIGHT_STICK, 9, 0x80),
			(buttons::HOME, 10, 0x01),
			(buttons::TOUCHPAD_FLAG, 10, 0x02),
			(buttons::MISC_FLAG, 10, 0x04),
			(buttons::DPAD_UP, 8, 0x00),
			(buttons::DPAD_DOWN, 8, 0x00),
			(buttons::DPAD_LEFT, 8, 0x00),
			(buttons::DPAD_RIGHT, 8, 0x00),
		];
		for (flag, idx, bit) in cases {
			let mut pad = PadState::new();
			pad.set_pressed(flag as i32);
			let r = report(&pad);
			if bit == 0 {
				// D-pad flags have no bit of their own: the hat leaves neutral.
				assert_ne!(r[8] & 0x0F, HAT_NEUTRAL, "d-pad {flag:#x} leaves neutral");
			} else {
				// Only the expected bit is set, on top of the neutral hat.
				let mut want = [0x08u8, 0, 0, 0];
				want[idx - 8] |= bit;
				assert_eq!(&r[8..12], &want, "flag {flag:#x}");
			}
		}
	}

	#[test]
	fn dpad_combinations_give_hat_values() {
		let cases: [(&[u32], u8); 9] = [
			(&[buttons::DPAD_UP], 0),
			(&[buttons::DPAD_UP, buttons::DPAD_RIGHT], 1),
			(&[buttons::DPAD_RIGHT], 2),
			(&[buttons::DPAD_DOWN, buttons::DPAD_RIGHT], 3),
			(&[buttons::DPAD_DOWN], 4),
			(&[buttons::DPAD_DOWN, buttons::DPAD_LEFT], 5),
			(&[buttons::DPAD_LEFT], 6),
			(&[buttons::DPAD_UP, buttons::DPAD_LEFT], 7),
			(&[], 8),
		];
		for (keys, hat) in cases {
			let mut pad = PadState::new();
			pad.set_pressed(keys.iter().fold(0, |a, k| a | k) as i32);
			assert_eq!(report(&pad)[8] & 0x0F, hat, "keys {keys:?}");
		}
	}

	#[test]
	fn opposite_dpad_keys_or_their_hat_values_like_inputtino() {
		// inputtino ORs the hat values: UP|DOWN gives N|S = S, LEFT|RIGHT gives W|E = W.
		let mut pad = PadState::new();
		pad.set_pressed((buttons::DPAD_UP | buttons::DPAD_DOWN) as i32);
		assert_eq!(report(&pad)[8] & 0x0F, HAT_S);
		pad.set_pressed((buttons::DPAD_LEFT | buttons::DPAD_RIGHT) as i32);
		assert_eq!(report(&pad)[8] & 0x0F, HAT_W);
	}

	#[test]
	fn set_pressed_keeps_trigger_button_bits() {
		let mut pad = PadState::new();
		pad.set_triggers(255, 255);
		pad.set_pressed(buttons::A as i32);
		let r = report(&pad);
		assert_eq!(r[9] & (L2 | R2), L2 | R2, "L2/R2 bits survive a button change");
		assert_eq!(r[8] & CROSS, CROSS);
		pad.set_pressed(0);
		assert_eq!(report(&pad)[9] & (L2 | R2), L2 | R2);
	}

	#[test]
	fn stick_extremes_and_center() {
		let mut pad = PadState::new();
		pad.set_stick(Stick::Left, 0, 0);
		pad.set_stick(Stick::Right, 0, 0);
		let r = report(&pad);
		assert_eq!(&r[1..5], &[0x80, 0x80, 0x80, 0x80], "centre is 128");

		pad.set_stick(Stick::Left, i16::MIN, 0);
		assert_eq!(report(&pad)[1], 0, "full left");
		pad.set_stick(Stick::Left, i16::MAX, 0);
		assert_eq!(report(&pad)[1], 255, "full right");

		// Y is inverted: up (positive) is 0, down (negative) is 255.
		pad.set_stick(Stick::Left, 0, i16::MAX);
		assert_eq!(report(&pad)[2], 0, "stick up");
		pad.set_stick(Stick::Left, 0, i16::MIN);
		assert_eq!(report(&pad)[2], 255, "stick down");

		pad.set_stick(Stick::Right, i16::MAX, i16::MIN);
		let r = report(&pad);
		assert_eq!((r[3], r[4]), (255, 255));
		pad.set_stick(Stick::Right, i16::MIN, i16::MAX);
		let r = report(&pad);
		assert_eq!((r[3], r[4]), (0, 0));
	}

	#[test]
	fn triggers_set_axis_and_button_bits() {
		let mut pad = PadState::new();
		pad.set_triggers(128, 255);
		let r = report(&pad);
		assert_eq!((r[5], r[6]), (128, 255));
		assert_eq!(r[9] & (L2 | R2), L2 | R2);

		pad.set_triggers(0, 7);
		let r = report(&pad);
		assert_eq!((r[5], r[6]), (0, 7));
		assert_eq!(r[9] & L2, 0, "zero clears the L2 bit");
		assert_eq!(r[9] & R2, R2);
	}

	#[test]
	fn one_and_two_fingers_then_release() {
		let mut pad = PadState::new();
		pad.place_finger(0, 0x5A3, 0x2D1);
		let r = report(&pad);
		assert_eq!(&r[33..37], &[0x01, 0xA3, 0x15, 0x2D], "finger 0: id 1, active");
		assert_eq!(&r[37..41], &[0x80, 0, 0, 0], "finger 1 still up");

		pad.place_finger(1, 0x100, 0x010);
		let r = report(&pad);
		assert_eq!(&r[37..41], &[0x02, 0x00, 0x01, 0x01], "finger 1: id 2");

		pad.release_finger(0);
		let r = report(&pad);
		assert_eq!(&r[33..37], &[0x81, 0xA3, 0x15, 0x2D], "released keeps id and position");

		pad.place_finger(0, 0x5A3, 0x2D1);
		assert_eq!(report(&pad)[33], 0x03, "a new contact gets a new id");

		pad.release_finger(1);
		assert_eq!(report(&pad)[37], 0x82);
	}

	#[test]
	fn repeated_place_keeps_contact_id_and_ignores_extra_fingers() {
		let mut pad = PadState::new();
		pad.place_finger(0, 10, 20);
		let before = pad.input_report();
		pad.place_finger(0, 30, 40);
		assert_eq!(
			pad.input_report()[33] & 0x7F,
			before[33] & 0x7F,
			"same contact id while down"
		);
		assert_eq!(pad.input_report()[34], 30);

		let before = pad.input_report();
		pad.place_finger(2, 1, 1);
		pad.release_finger(2);
		assert_eq!(pad.input_report(), before, "fingers above 1 are ignored");
	}

	#[test]
	fn touch_id_counter_restarts_after_0x7e() {
		let mut pad = PadState::new();
		for _ in 0..126 {
			pad.place_finger(0, 1, 1);
			pad.release_finger(0);
		}
		pad.place_finger(0, 1, 1);
		assert_eq!(report(&pad)[33] & 0x7F, 1, "counter reset at the release after id 0x7E");
	}

	#[test]
	fn timestamp_is_in_third_of_microsecond_units() {
		let mut pad = PadState::new();
		pad.stamp(333 * 1_000_000);
		assert_eq!(&report(&pad)[28..32], &1_000_000u32.to_le_bytes());
	}

	#[test]
	fn battery_byte_packs_charge_and_state() {
		let cases = [
			(Battery::Discharging, 55, 0x05),
			(Battery::Charging, 100, 0x1A),
			(Battery::Full, 100, 0x2A),
			(Battery::Full, 0, 0x20),
			// 255 / 10 = 25, kept in 4 bits: 9.
			(Battery::Charging, 255, 0x19),
		];
		for (state, pct, byte) in cases {
			let mut pad = PadState::new();
			pad.set_battery(state, pct);
			assert_eq!(report(&pad)[53], byte, "{state:?} {pct}%");
		}
	}

	/// What hid-playstation computes from a raw sample (zero bias): accel in m/s^2 from the
	/// accelerometer range plus-minus, gyro in rad/s from the gyro range and speed sum.
	fn kernel_accel(raw: i16, range: f32) -> f32 {
		f32::from(raw) * 2.0 / range * STANDARD_GRAVITY
	}

	fn kernel_gyro(raw: i16, speed_sum: f32, range: f32) -> f32 {
		f32::from(raw) * speed_sum / range * std::f32::consts::PI / 180.0
	}

	fn calib(t: &[u8], at: usize) -> i16 {
		i16::from_le_bytes([t[at], t[at + 1]])
	}

	#[test]
	fn motion_round_trip_matches_calibration() {
		let t = &ds::FEATURE_CALIBRATION;
		let acc_range = f32::from(calib(t, 23)) - f32::from(calib(t, 25));
		let gyro_range = f32::from(calib(t, 7)) - f32::from(calib(t, 9));
		let speed_sum = f32::from(calib(t, 19)) + f32::from(calib(t, 21));

		let mut pad = PadState::new();
		pad.set_motion(MotionKind::Acceleration, 1.5, -STANDARD_GRAVITY, 0.25);
		let r = report(&pad);
		for (axis, want) in [1.5f32, -STANDARD_GRAVITY, 0.25].into_iter().enumerate() {
			let got = kernel_accel(le16(&r, 22 + 2 * axis), acc_range);
			assert!((got - want).abs() < 0.005, "accel axis {axis}: {got} vs {want}");
		}

		pad.set_motion(MotionKind::Gyroscope, 1.0, -2.0, 0.5);
		let r = report(&pad);
		for (axis, want) in [1.0f32, -2.0, 0.5].into_iter().enumerate() {
			let got = kernel_gyro(le16(&r, 16 + 2 * axis), speed_sum, gyro_range);
			assert!((got - want).abs() < 0.002, "gyro axis {axis}: {got} vs {want}");
		}
	}

	#[test]
	fn calibration_constants_match_feature_report() {
		let t = &ds::FEATURE_CALIBRATION;
		let raw_per_g = (f32::from(calib(t, 23)) - f32::from(calib(t, 25))) / 2.0;
		assert!((ACCEL_RAW_PER_MS2 * STANDARD_GRAVITY - raw_per_g).abs() < 0.01);
		let raw_per_deg_s =
			(f32::from(calib(t, 7)) - f32::from(calib(t, 9))) / (f32::from(calib(t, 19)) + f32::from(calib(t, 21)));
		assert!((GYRO_RAW_PER_RAD_S * std::f32::consts::PI / 180.0 - raw_per_deg_s).abs() < 1e-3);
	}

	#[test]
	fn motion_is_clamped_to_i16() {
		let mut pad = PadState::new();
		pad.set_motion(MotionKind::Acceleration, 100.0, -100.0, 0.0);
		pad.set_motion(MotionKind::Gyroscope, 1000.0, -1000.0, 0.0);
		let r = report(&pad);
		assert_eq!(le16(&r, 22), i16::MAX);
		assert_eq!(le16(&r, 24), i16::MIN);
		assert_eq!(le16(&r, 16), i16::MAX);
		assert_eq!(le16(&r, 18), i16::MIN);
	}

	#[test]
	fn parse_usb_rumble() {
		// Motors 255 -> 65535; 51 -> 13107 (0.2 * 65535 truncated).
		let ev = parse_output_report(&usb_report(|r| set_common(r, 1, 0x01, 0, 51, 255)));
		assert_eq!(
			ev,
			vec![OutputEvent::Rumble {
				low: 65535,
				high: 13107
			}]
		);

		// The compatible vibration flag (flag2 0x04) also rumbles.
		let ev = parse_output_report(&usb_report(|r| {
			set_common(r, 1, 0, 0, 0, 255);
			r[39] = 0x04;
		}));
		assert_eq!(ev, vec![OutputEvent::Rumble { low: 65535, high: 0 }]);
	}

	#[test]
	fn parse_stop_rumble_when_no_flag_is_valid() {
		let ev = parse_output_report(&usb_report(|_| {}));
		assert_eq!(ev, vec![OutputEvent::Rumble { low: 0, high: 0 }]);

		// LED flag alone is not a stop: no rumble event.
		let ev = parse_output_report(&usb_report(|r| r[2] = 0x04));
		assert!(ev.iter().all(|e| !matches!(e, OutputEvent::Rumble { .. })));
	}

	#[test]
	fn parse_led() {
		let ev = parse_output_report(&usb_report(|r| {
			r[2] = 0x04; // LIGHTBAR_ENABLE
			r[45] = 10;
			r[46] = 20;
			r[47] = 30;
		}));
		assert_eq!(ev, vec![OutputEvent::Led { r: 10, g: 20, b: 30 }]);

		let ev = parse_output_report(&usb_report(|r| {
			r[45] = 10;
			r[46] = 20;
			r[47] = 30;
		}));
		assert!(
			ev.iter().all(|e| !matches!(e, OutputEvent::Led { .. })),
			"no LED event without the lightbar flag"
		);
	}

	#[test]
	fn parse_trigger_effects() {
		let report = usb_report(|r| {
			r[1] = 0x0C; // right (0x04) and left (0x08)
			r[11] = 0x21; // right trigger type
			r[22] = 0x26; // left trigger type
			for i in 0..10 {
				r[12 + i] = 1 + i as u8; // right effect
				r[23 + i] = 11 + i as u8; // left effect
			}
		});
		let ev = parse_output_report(&report);
		assert_eq!(
			ev,
			vec![OutputEvent::TriggerEffect {
				flags: 0x0C,
				type_left: 0x26,
				type_right: 0x21,
				left: [11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
				right: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
			}]
		);
	}

	#[test]
	fn trigger_effect_is_reported_once_until_it_changes() {
		let mut parser = OutputParser::default();
		let mut report = usb_report(|r| {
			r[1] = 0x08; // left only
			r[23] = 5;
		});
		assert_eq!(parser.parse(&report).len(), 1);
		assert!(parser.parse(&report).is_empty(), "same bytes, no new event");
		report[23] = 6;
		let ev = parser.parse(&report);
		assert_eq!(ev.len(), 1);
		assert!(matches!(ev[0], OutputEvent::TriggerEffect { flags: 0x08, .. }));
	}

	#[test]
	fn bluetooth_layout_with_and_without_enable_hid() {
		// EnableHID set: the common block follows the bitfield byte.
		let mut bt = vec![0u8; 77];
		bt[0] = 0x31;
		bt[1] = 0x02;
		set_common(&mut bt, 2, 0x01, 0, 0, 255);
		assert_eq!(
			parse_output_report(&bt),
			vec![OutputEvent::Rumble { low: 65535, high: 0 }]
		);

		// EnableHID clear: a tag byte comes first, the block starts at 3.
		let mut bt = vec![0u8; 77];
		bt[0] = 0x31;
		bt[1] = 0x00;
		set_common(&mut bt, 3, 0x01, 0, 0, 255);
		assert_eq!(
			parse_output_report(&bt),
			vec![OutputEvent::Rumble { low: 65535, high: 0 }]
		);
	}

	#[test]
	fn short_reports_give_no_events() {
		assert!(parse_output_report(&[0x02, 0x01]).is_empty());
		assert!(parse_output_report(&[]).is_empty());
		assert!(parse_output_report(&[0x31]).is_empty());
	}

	#[test]
	fn place_finger_masks_coordinates_to_12_bits() {
		// Touch coordinates keep 12 bits, as the report fields do.
		let mut pad = PadState::new();
		pad.place_finger(0, 0xF5A3, 0xF2D1);
		assert_eq!(&report(&pad)[33..37], &[0x01, 0xA3, 0x15, 0x2D]);
	}

	#[test]
	fn one_g_is_ten_thousand_counts() {
		let mut pad = PadState::new();
		pad.set_motion(MotionKind::Acceleration, 0.0, 0.0, STANDARD_GRAVITY);
		// f32 rounding may land just under 10000; truncation then gives 9999.
		assert!((9999..=10000).contains(&le16(&report(&pad), 26)));
	}

	/// Fake vhci-hcd directory with a status file and attach / detach records.
	fn fake_vhci(root: &TempDir, status: &str) -> String {
		fs::write(root.path().join("status"), status).expect("status file");
		root.path().to_str().expect("utf-8 path").to_string()
	}

	#[test]
	fn busid_of_port_reads_local_busid() {
		assert_eq!(busid_of_port(USED_STATUS, 0).as_deref(), Some("3-1"));
		assert_eq!(busid_of_port(USED_STATUS, 1), None, "free port has no busid");
		assert_eq!(busid_of_port(USED_STATUS, 5), None);
	}

	#[test]
	fn find_nodes_walks_the_pad_tree_and_checks_dev() {
		let root = TempDir::new("nodes");
		let sysfs = root.path().join("vhci");
		let dev = root.path().join("dev");
		let base = sysfs.join("usb3").join("3-1");
		let hid = base.join("3-1:1.3").join("0003:054C:0CE6.0001");
		fs::create_dir_all(hid.join("hidraw").join("hidraw7")).unwrap();
		fs::create_dir_all(hid.join("input").join("input9").join("event12")).unwrap();
		fs::create_dir_all(hid.join("input").join("input9").join("js0")).unwrap();
		// Audio interface: nothing to report.
		fs::create_dir_all(base.join("3-1:1.0")).unwrap();
		fs::create_dir_all(dev.join("input")).unwrap();
		fs::write(dev.join("hidraw7"), "").unwrap();
		fs::write(dev.join("input").join("event12"), "").unwrap();
		// js0 has no /dev entry yet: it is left out.
		fs::write(sysfs.join("status"), USED_STATUS).unwrap();

		let nodes = find_nodes(&sysfs, 0, &dev);
		assert_eq!(nodes, vec![dev.join("hidraw7"), dev.join("input").join("event12")]);
		assert!(find_nodes(&sysfs, 1, &dev).is_empty(), "free port");
	}

	#[test]
	fn usb_device_is_the_one_of_the_high_speed_port() {
		let root = TempDir::new("usb-device");
		let sysfs = root.path();
		// A SuperSpeed device has the same port of the other root hub.
		let status = format!("{USED_STATUS}ss  0008 006 005 00010001 000004 4-1\n");
		fs::write(sysfs.join("status"), status).unwrap();
		fs::create_dir_all(sysfs.join("usb4/4-1")).unwrap();
		assert_eq!(usb_device(sysfs, 0), None, "not made yet");
		fs::create_dir_all(sysfs.join("usb3/3-1")).unwrap();
		assert_eq!(usb_device(sysfs, 0), Some(sysfs.join("usb3/3-1")));
		assert_eq!(usb_device(sysfs, 1), None, "free port");
	}

	#[test]
	fn wait_nodes_returns_at_timeout_with_what_exists() {
		let root = TempDir::new("wait");
		let sysfs = root.path().join("vhci");
		fs::create_dir_all(&sysfs).unwrap();
		fs::write(sysfs.join("status"), USED_STATUS).unwrap();
		let start = Instant::now();
		let nodes = wait_nodes(&sysfs, 0, root.path(), Duration::from_millis(60));
		assert!(nodes.is_empty());
		assert!(start.elapsed() >= Duration::from_millis(60));
	}

	#[test]
	fn new_wires_output_reports_and_updates_the_device() {
		let root = TempDir::new("wiring");
		let sysfs = fake_vhci(&root, FREE_STATUS);
		let seen: Arc<Mutex<Vec<OutputEvent>>> = Arc::new(Mutex::new(Vec::new()));
		let sink = Arc::clone(&seen);
		let pad = UsbipDualSense::new(
			&sysfs,
			Box::new(move |e: OutputEvent| sink.lock().unwrap().push(e)),
			None,
			None,
			&mut |_| {},
		)
		.expect("attach to the fake vhci");
		assert_eq!(pad.port(), 0);

		pad.device.interrupt_out(&usb_report(|r| {
			r[2] = 0x04;
			r[45] = 1;
			r[46] = 2;
			r[47] = 3;
		}));
		assert_eq!(*seen.lock().unwrap(), vec![OutputEvent::Led { r: 1, g: 2, b: 3 }]);

		pad.set_pressed(buttons::A as i32);
		let r = pad.device.current_input_report();
		assert_eq!(r[0], 0x01);
		assert_eq!(r[8] & CROSS, CROSS);

		drop(pad);
		assert_eq!(fs::read_to_string(root.path().join("detach")).unwrap(), "0");
	}
}
