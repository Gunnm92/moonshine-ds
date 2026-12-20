use std::sync::Arc;

use serde::{Deserialize, Serialize};
use strum_macros::FromRepr;

use super::touch::PointerEventKind;
use super::usbip_pad::UsbipPad;
use super::virtual_pad::{self, PadState, ProfileKind, TouchPoint, VirtualPad};
use crate::session::stream::control::feedback::{
	EnableMotionEventCommand, Feedback, RumbleCommand, RumbleTriggersCommand, SetLedCommand, TriggerEffectCommand,
};

/// Configuration for the hold-to-Home gamepad button remap.
///
/// When enabled, holding the Back/Select button for `hold_ms` emits the
/// Home/Guide button instead. A short tap (released early) still sends Back.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeButtonConfig {
	/// How long (in milliseconds) the Back button must be held before the
	/// Home/Guide button is emitted instead. While held, the Back button is
	/// withheld; a short tap (released before this duration) still emits Back.
	/// Set to 0 to disable the remap entirely (the default).
	pub hold_ms: u64,

	/// Duration (in milliseconds) of the tactile rumble pulse fired when
	/// hold-to-Home activates. Set to 0 to disable the rumble pulse.
	pub rumble_duration_ms: u64,

	/// Rumble intensity for the hold-to-Home activation pulse (0.0-1.0).
	/// 0.0 means no rumble; 1.0 is maximum intensity.
	pub rumble_intensity: f64,

	/// Suppress the physical Home/Guide button from the client gamepad.
	/// When enabled, an actual Home press from the client is dropped so it
	/// doesn't trigger the host's overlay (Steam, desktop, etc.). The
	/// hold-to-Home remap-generated Home is unaffected.
	pub suppress_home: bool,
}

impl Default for HomeButtonConfig {
	fn default() -> Self {
		Self {
			hold_ms: 0,
			rumble_duration_ms: 50,
			rumble_intensity: 0.5,
			suppress_home: false,
		}
	}
}

/// The virtual pad for a client pad of unknown kind that has motion sensors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionProfile {
	/// Such pads get an Xbox pad, and lose their motion sensors.
	Off,
	/// A DualSense (PS5) pad.
	#[default]
	Dualsense,
	/// A DualShock 4 (PS4) pad.
	Dualshock4,
	/// A Switch Pro Controller.
	SwitchPro,
	/// A Steam Controller (the 2026 model). Only Steam and SDL see it: it has no kernel driver.
	SteamController,
}

/// How a virtual DualSense is made on the host (moonshine-ds).
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DualSenseBackend {
	/// A uhid DualSense: no sound card, so no HD haptics or speaker.
	#[default]
	Uhid,
	/// A USB DualSense on vhci-hcd (USB/IP, crate `ds5-usbip`): HID and sound card under one USB
	/// parent, as a real wired DualSense. Falls back to uhid when vhci-hcd is not usable.
	Usbip,
}

/// Configuration for gamepad input handling.
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GamepadConfig {
	/// Configuration for the hold-to-Home button remap.
	pub home_button: HomeButtonConfig,

	/// The virtual pad for a pad of unknown kind that has a gyroscope or an accelerometer:
	/// `"dualsense"` (the default), `"dualshock4"`, `"switch_pro"`, `"steam_controller"` (Steam
	/// and SDL only: no kernel driver binds it) or `"off"` (an Xbox pad without motion). The other
	/// kinds decide their own virtual pad: Xbox pads get an Xbox pad (with no motion sensors, as on
	/// a real Xbox pad), PlayStation pads a DualSense, Nintendo pads a Switch Pro Controller and
	/// Steam pads a Steam Controller (Moonlight 6.2 and later report a Steam Deck's own controller as
	/// a Steam pad, but not Steam's virtual Xbox pad, which Moonlight gets in the Deck's Game Mode).
	pub motion_profile: MotionProfile,

	/// How the virtual DualSense pads are made: "uhid" (default) or "usbip".
	pub dualsense: DualSenseBackend,

	/// The sysfs folder of vhci-hcd for "usbip" (default /sys/devices/platform/vhci_hcd.0).
	#[serde(skip_serializing_if = "Option::is_none")]
	pub vhci_sysfs: Option<String>,
}

#[derive(Debug, FromRepr)]
#[repr(u8)]
pub(crate) enum GamepadKind {
	Unknown = 0x00,
	Xbox = 0x01,
	PlayStation = 0x02,
	Nintendo = 0x03,
	/// A Steam Controller or Steam Deck: an Xbox layout with touchpads and motion sensors.
	Steam = 0x04,
}

#[derive(Copy, Clone, Debug)]
#[repr(u16)]
enum GamepadCapability {
	/// Reports values between 0x00 and 0xFF for trigger axes.
	_AnalogTriggers = 0x01,

	/// Can rumble.
	_Rumble = 0x02,

	/// Can rumble triggers.
	TriggerRumble = 0x04,

	/// Reports touchpad events.
	_Touchpad = 0x08,

	/// Can report accelerometer events.
	Acceleration = 0x10,

	/// Can report gyroscope events.
	Gyro = 0x20,

	/// Reports battery state.
	_BatteryState = 0x40,

	// Can set RGB LED state.
	_RgbLed = 0x80,

	/// Has two touchpads (left and right, such as a Steam Deck); touch events name the touchpad.
	DualTouchpad = 0x100,
}

#[derive(Debug)]
pub(crate) struct GamepadInfo {
	pub index: u8,
	kind: GamepadKind,
	capabilities: u16,
	_supported_buttons: u32,
}

impl GamepadInfo {
	pub fn from_bytes(buffer: &[u8]) -> Result<Self, ()> {
		const EXPECTED_SIZE: usize =
			std::mem::size_of::<u8>()    // index
			+ std::mem::size_of::<u8>()  // kind
			+ std::mem::size_of::<u16>() // capabilities
			+ std::mem::size_of::<u32>() // supported_buttons
		;

		if buffer.len() < EXPECTED_SIZE {
			tracing::warn!(
				"Expected at least {EXPECTED_SIZE} bytes for GamepadInfo, got {} bytes.",
				buffer.len()
			);
			return Err(());
		}

		Ok(Self {
			index: buffer[0],
			kind: GamepadKind::from_repr(buffer[1])
				.ok_or_else(|| tracing::warn!("Unknown gamepad kind: {}", buffer[1]))?,
			capabilities: u16::from_le_bytes(buffer[2..4].try_into().unwrap()),
			_supported_buttons: u32::from_le_bytes(buffer[4..8].try_into().unwrap()),
		})
	}

	pub fn default_for_index(index: u8) -> Self {
		Self {
			index,
			kind: GamepadKind::Unknown,
			capabilities: 0,
			_supported_buttons: 0,
		}
	}

	fn has_capability(&self, capability: GamepadCapability) -> bool {
		(self.capabilities & capability as u16) != 0
	}

	/// The virtual pad for this pad.
	fn profile(&self, motion_profile: MotionProfile) -> ProfileKind {
		match self.kind {
			GamepadKind::Xbox => return ProfileKind::XboxOne,
			GamepadKind::PlayStation => return ProfileKind::DualSense,
			GamepadKind::Nintendo => return ProfileKind::SwitchPro,
			GamepadKind::Steam => return ProfileKind::SteamController,
			GamepadKind::Unknown => {},
		}
		let has_motion =
			self.has_capability(GamepadCapability::Gyro) || self.has_capability(GamepadCapability::Acceleration);
		if !has_motion {
			return ProfileKind::XboxOne;
		}
		match motion_profile {
			MotionProfile::Off => ProfileKind::XboxOne,
			MotionProfile::Dualsense => ProfileKind::DualSense,
			MotionProfile::Dualshock4 => ProfileKind::DualShock4,
			MotionProfile::SwitchPro => ProfileKind::SwitchPro,
			MotionProfile::SteamController => ProfileKind::SteamController,
		}
	}
}

#[derive(Debug)]
pub(crate) struct GamepadTouch {
	pub index: u8,
	event_kind: PointerEventKind,
	// zero: u8, // Alignment/reserved
	/// The touchpad, for pads with two touchpads: 0 is the left one, 1 the right one.
	touchpad: u8,
	pointer_id: u32,
	pub x: f32,
	pub y: f32,
}

impl GamepadTouch {
	pub fn from_bytes(buffer: &[u8]) -> Result<Self, ()> {
		const EXPECTED_SIZE: usize =
			std::mem::size_of::<u8>()    // index
			+ std::mem::size_of::<u8>()  // event_type
			+ std::mem::size_of::<u8>()  // zero
			+ std::mem::size_of::<u8>()  // touchpad
			+ std::mem::size_of::<u32>() // pointer_id
			+ std::mem::size_of::<f32>() // x
			+ std::mem::size_of::<f32>() // y
			+ std::mem::size_of::<f32>() // pressure (on the wire; unused by the pads)
		;

		if buffer.len() < EXPECTED_SIZE {
			tracing::warn!(
				"Expected at least {EXPECTED_SIZE} bytes for GamepadTouch, got {} bytes.",
				buffer.len()
			);
			return Err(());
		}

		let event_kind = PointerEventKind::from_repr(buffer[1])
			.ok_or_else(|| tracing::warn!(event_type = buffer[1], "Unknown gamepad touch event type"))?;

		Ok(Self {
			index: buffer[0],
			event_kind,
			// zero: buffer[2],
			touchpad: buffer[3],
			pointer_id: u32::from_le_bytes(buffer[4..8].try_into().unwrap()),
			x: f32::from_le_bytes(buffer[8..12].try_into().unwrap()).clamp(0.0, 1.0),
			y: f32::from_le_bytes(buffer[12..16].try_into().unwrap()).clamp(0.0, 1.0),
		})
	}
}

#[derive(Debug)]
pub(crate) struct GamepadUpdate {
	pub index: u16,
	pub active_gamepad_mask: u16,
	button_flags: u32,
	left_trigger: u8,
	right_trigger: u8,
	left_stick: (i16, i16),
	right_stick: (i16, i16),
}

impl GamepadUpdate {
	pub fn from_bytes(buffer: &[u8]) -> Result<Self, ()> {
		const EXPECTED_SIZE: usize =
			std::mem::size_of::<u16>()   // header
			+ std::mem::size_of::<u16>() // index
			+ std::mem::size_of::<u16>() // active gamepad mask
			+ std::mem::size_of::<u16>() // mid B
			+ std::mem::size_of::<u16>() // button flags
			+ std::mem::size_of::<u8>()  // left trigger
			+ std::mem::size_of::<u8>()  // right trigger
			+ std::mem::size_of::<i16>() // left stick x
			+ std::mem::size_of::<i16>() // left stick y
			+ std::mem::size_of::<i16>() // right stick x
			+ std::mem::size_of::<i16>() // right stick y
			+ std::mem::size_of::<i16>() // tail a
			+ std::mem::size_of::<i16>() // button flags 2
			+ std::mem::size_of::<i16>() // tail b
		;

		if buffer.len() < EXPECTED_SIZE {
			tracing::warn!(
				"Expected at least {EXPECTED_SIZE} bytes for GamepadUpdate, got {} bytes.",
				buffer.len()
			);
			return Err(());
		}

		Ok(Self {
			index: u16::from_le_bytes(buffer[2..4].try_into().unwrap()),
			active_gamepad_mask: u16::from_le_bytes(buffer[4..6].try_into().unwrap()),
			button_flags: u16::from_le_bytes(buffer[8..10].try_into().unwrap()) as u32
				| (u16::from_le_bytes(buffer[22..24].try_into().unwrap()) as u32) << 16,
			left_trigger: buffer[10],
			right_trigger: buffer[11],
			left_stick: (
				i16::from_le_bytes(buffer[12..14].try_into().unwrap()),
				i16::from_le_bytes(buffer[14..16].try_into().unwrap()),
			),
			right_stick: (
				i16::from_le_bytes(buffer[16..18].try_into().unwrap()),
				i16::from_le_bytes(buffer[18..20].try_into().unwrap()),
			),
		})
	}

	pub fn button_flags(&self) -> u32 {
		self.button_flags
	}
}

/// Moonlight's motion types (`LI_MOTION_TYPE_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum MotionType {
	/// m/s², gravity included.
	Acceleration = 0x01,
	/// Degrees per second.
	Gyroscope = 0x02,
}

#[derive(Debug)]
pub(crate) struct GamepadMotion {
	pub index: u8,
	motion_type: MotionType,
	// zero: [u8; 2], // Alignment/reserved
	x: f32,
	y: f32,
	z: f32,
}

impl GamepadMotion {
	pub fn from_bytes(buffer: &[u8]) -> Result<Self, ()> {
		const EXPECTED_SIZE: usize =
			std::mem::size_of::<u8>() // index
			+ std::mem::size_of::<u8>() // motion type
			+ std::mem::size_of::<u16>() // alignment/reserved
			+ std::mem::size_of::<f32>() // x
			+ std::mem::size_of::<f32>() // y
			+ std::mem::size_of::<f32>() // z
		;

		if buffer.len() < EXPECTED_SIZE {
			tracing::warn!(
				"Expected at least {EXPECTED_SIZE} bytes for GamepadMotion, got {} bytes.",
				buffer.len()
			);
			return Err(());
		}

		Ok(Self {
			index: buffer[0],
			motion_type: match buffer[1] {
				1 => MotionType::Acceleration,
				2 => MotionType::Gyroscope,
				_ => {
					tracing::warn!("Unknown gamepad motion type: {}", buffer[1]);
					return Err(());
				},
			},
			// zero: u16::from_le_bytes(buffer[2..4].try_into().unwrap()),
			x: f32::from_le_bytes(buffer[4..8].try_into().unwrap()),
			y: f32::from_le_bytes(buffer[8..12].try_into().unwrap()),
			z: f32::from_le_bytes(buffer[12..16].try_into().unwrap()),
		})
	}
}

#[derive(Debug, FromRepr)]
#[repr(u8)]
enum BatteryState {
	Unknown = 0x00,
	NotPresent = 0x01,
	Discharging = 0x02,
	Charging = 0x03,
	NotCharging = 0x04,
	Full = 0x05,
	PercentageUnknown = 0xFF,
}

#[derive(Debug)]
pub(crate) struct GamepadBattery {
	pub index: u8,
	battery_state: BatteryState,
	battery_percentage: u8,
}

impl GamepadBattery {
	pub fn from_bytes(buffer: &[u8]) -> Result<Self, ()> {
		const EXPECTED_SIZE: usize =
			std::mem::size_of::<u8>() // index
			+ std::mem::size_of::<u8>() // battery state
			+ std::mem::size_of::<u8>() // battery percentage
			+ std::mem::size_of::<u8>() // padding
		;

		if buffer.len() < EXPECTED_SIZE {
			tracing::warn!(
				"Expected at least {EXPECTED_SIZE} bytes for GamepadBattery, got {} bytes.",
				buffer.len()
			);
			return Err(());
		}

		Ok(Self {
			index: buffer[0],
			battery_state: BatteryState::from_repr(buffer[1])
				.ok_or_else(|| tracing::warn!("Unknown battery state: {}", buffer[1]))?,
			battery_percentage: buffer[2],
		})
	}
}

pub(crate) struct Gamepad {
	/// The virtual pad that buttons, sticks, triggers, touchpad and motion go to.
	pad: Pad,
	/// The next touch contact number (7 bits).
	next_touch_id: u8,
	/// Where the client's touches go on the virtual pad.
	touch_layout: TouchLayout,
	/// The client pointers on the touchpad's two fingers ([`TouchLayout::Fingers`]).
	touch_slots: TouchSlots,
}

/// How the virtual pad is made.
pub(crate) enum Pad {
	Uhid(VirtualPad),
	/// A USB DualSense (moonshine-ds).
	Usbip(UsbipPad),
}

impl Pad {
	/// Change the state and send it.
	pub(crate) fn update(&self, change: impl FnOnce(&mut PadState)) {
		match self {
			Self::Uhid(pad) => pad.update(change),
			Self::Usbip(pad) => pad.update(change),
		}
	}
}

/// Client pointer ids on a touchpad's two fingers (slots 0 and 1).
#[derive(Default)]
struct TouchSlots([Option<u32>; 2]);

impl TouchSlots {
	/// The slot of a pointer, taken from a free slot when it is new. `None` when both are busy.
	fn place(&mut self, pointer_id: u32) -> Option<usize> {
		let slot = self
			.slot_of(pointer_id)
			.or_else(|| self.0.iter().position(Option::is_none))?;
		self.0[slot] = Some(pointer_id);
		Some(slot)
	}

	/// Frees the slot of a pointer, returning it when the pointer had one.
	fn lift(&mut self, pointer_id: u32) -> Option<usize> {
		let slot = self.slot_of(pointer_id)?;
		self.0[slot] = None;
		Some(slot)
	}

	fn slot_of(&self, pointer_id: u32) -> Option<usize> {
		self.0.iter().position(|id| *id == Some(pointer_id))
	}
}

/// Where the client's touches go on the virtual pad's touch points ([`PadState::touch`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TouchLayout {
	/// Each finger (pointer 0 and 1) has its own point on the whole touchpad.
	Fingers,
	/// Two touchpads on a pad with one: the left one is the touchpad's left half, the right one
	/// its right half.
	Halves,
	/// The Steam Controller's trackpads: point 0 is the right one, point 1 the left one. A client
	/// with one touchpad has only the right one.
	Trackpads { dual: bool },
}

impl TouchLayout {
	fn new(profile: ProfileKind, dual_touchpad: bool) -> Self {
		match profile {
			ProfileKind::SteamController => Self::Trackpads { dual: dual_touchpad },
			_ if dual_touchpad => Self::Halves,
			_ => Self::Fingers,
		}
	}

	/// The touch point and the X position for a touch, or `None` to ignore the touch.
	fn place(self, touch: &GamepadTouch) -> Option<(usize, f32)> {
		let finger = usize::try_from(touch.pointer_id).ok()?;
		match self {
			Self::Fingers => (finger < 2).then_some((finger, touch.x)),
			Self::Halves => match touch.touchpad {
				pad @ (0 | 1) if finger == 0 => Some((usize::from(pad), (f32::from(pad) + touch.x) / 2.0)),
				_ => None,
			},
			Self::Trackpads { dual: true } => match touch.touchpad {
				0 if finger == 0 => Some((1, touch.x)),
				1 if finger == 0 => Some((0, touch.x)),
				_ => None,
			},
			Self::Trackpads { dual: false } => (finger == 0).then_some((0, touch.x)),
		}
	}
}

impl Gamepad {
	/// `device_tag` becomes the start of the pad's `phys`, so the udev rule and the sandbox's device
	/// task can recognize the session's pads. The pad's address (its `uniq`) depends only on its
	/// index, so the pad's identity (Steam's saved settings, SDL's serial) stays the same.
	pub async fn new(
		info: &GamepadInfo,
		feedback: Arc<Feedback>,
		device_tag: &str,
		config: &GamepadConfig,
	) -> Result<Self, ()> {
		let kind = info.profile(config.motion_profile);
		let mac = [0x00, 0x11, 0x22, 0x33, info.index, 0x00];
		let phys = format!("{device_tag}{}", info.index);
		// The udev rule recognizes the sandbox's input nodes by this name or by the HID device's
		// `phys`. Games show the name that SDL or Steam give the vendor and product ID instead.
		let name = format!("{}{}", kind.name(), crate::sandbox::NAME_SUFFIX);

		let id = u16::from(info.index);
		let trigger_rumble = info.has_capability(GamepadCapability::TriggerRumble);
		// The pads' threads write to the store without waiting for the control loop.
		let on_feedback = {
			let feedback = feedback.clone();
			move |event| {
				// Only clients that say their pad has trigger motors expect trigger rumble.
				if matches!(event, virtual_pad::Feedback::TriggerRumble { .. }) && !trigger_rumble {
					return;
				}
				store_feedback(&feedback, id, event);
			}
		};
		let usbip = if kind == ProfileKind::DualSense && config.dualsense == DualSenseBackend::Usbip {
			UsbipPad::new(id, config.vhci_sysfs.as_deref(), on_feedback.clone())
				.await
				.map_err(|e| tracing::warn!("USB/IP DualSense unavailable ({e}); using a uhid DualSense."))
				.ok()
		} else {
			None
		};
		let pad = match usbip {
			Some(pad) => Pad::Usbip(pad),
			None => Pad::Uhid(
				VirtualPad::new(kind, &name, &phys, mac, on_feedback)
					.map_err(|e| tracing::warn!("Failed to create gamepad: {e}"))?,
			),
		};
		tracing::info!(
			index = info.index,
			client_kind = ?info.kind,
			capabilities = format_args!("{:#06x}", info.capabilities),
			profile = ?kind,
			"Gamepad connected."
		);

		if kind.has_motion() {
			// Ask the client for gyroscope and accelerometer events.
			for motion_type in [MotionType::Acceleration, MotionType::Gyroscope] {
				feedback.motion(EnableMotionEventCommand {
					id,
					report_rate: 100,
					motion_type: motion_type as u8,
				});
			}
		}

		match &pad {
			// The device task recognizes the pad's nodes by their HID `phys`; tell it the nodes too,
			// in case it cannot read that.
			Pad::Uhid(pad) => {
				let nodes = pad.nodes_waiter();
				let device_tag = device_tag.to_string();
				std::thread::spawn(move || {
					let nodes = nodes();
					tracing::debug!(?nodes, "Virtual gamepad nodes.");
					crate::sandbox::announce_nodes(&device_tag, &nodes);
				});
			},
			// A USB pad has no `phys` tag.
			Pad::Usbip(pad) => crate::sandbox::announce_nodes(device_tag, pad.nodes()),
		}

		Ok(Self {
			pad,
			next_touch_id: 0,
			touch_layout: TouchLayout::new(kind, info.has_capability(GamepadCapability::DualTouchpad)),
			touch_slots: TouchSlots::default(),
		})
	}

	/// Apply button flags to the gamepad.
	pub fn set_pressed(&self, button_flags: u32) {
		self.pad.update(|state| state.buttons = button_flags);
	}

	/// Apply a gamepad update (sticks, triggers) to the device.
	pub fn apply_update(&self, update: &GamepadUpdate) {
		self.pad.update(|state| {
			state.left_stick = update.left_stick;
			state.right_stick = update.right_stick;
			state.left_trigger = update.left_trigger;
			state.right_trigger = update.right_trigger;
		});
	}

	pub fn touch(&mut self, touch: &GamepadTouch) {
		// Follow the touch lifecycle rather than pressure, which clients don't reliably fill in.
		let pressed = match touch.event_kind {
			PointerEventKind::Down | PointerEventKind::Move => true,
			PointerEventKind::Up | PointerEventKind::Cancel | PointerEventKind::HoverLeave => false,
			PointerEventKind::CancelAll => {
				self.touch_slots = TouchSlots::default();
				self.pad
					.update(|state| state.touch.iter_mut().for_each(|point| point.active = false));
				return;
			},
			// Hover and button-only events do not touch the pad.
			PointerEventKind::Hover | PointerEventKind::ButtonOnly => return,
		};
		let place = if self.touch_layout == TouchLayout::Fingers {
			// Clients number their pointers as they like: each one gets a free finger.
			let finger = if pressed {
				self.touch_slots.place(touch.pointer_id)
			} else {
				self.touch_slots.lift(touch.pointer_id)
			};
			finger.map(|finger| (finger, touch.x))
		} else {
			self.touch_layout.place(touch)
		};
		let Some((slot, x)) = place else {
			return;
		};
		let next_touch_id = &mut self.next_touch_id;
		self.pad.update(|state| {
			let point = &mut state.touch[slot];
			if !pressed {
				point.active = false;
				return;
			}
			if !point.active {
				// A new contact gets a new number.
				*next_touch_id = (*next_touch_id + 1) & 0x7F;
				point.id = *next_touch_id;
			}
			*point = TouchPoint {
				id: point.id,
				active: true,
				x,
				y: touch.y,
			};
		});
	}

	pub fn set_motion(&self, motion: &GamepadMotion) {
		let values = [motion.x, motion.y, motion.z];
		self.pad.update(|state| match motion.motion_type {
			MotionType::Acceleration => state.accel = values,
			MotionType::Gyroscope => state.gyro = values,
		});
	}

	pub fn set_battery(&self, gamepad_battery: &GamepadBattery) {
		let battery_state = match gamepad_battery.battery_state {
			BatteryState::Discharging => virtual_pad::BatteryState::Discharging,
			BatteryState::Charging => virtual_pad::BatteryState::Charging,
			BatteryState::Full => virtual_pad::BatteryState::Full,
			BatteryState::NotPresent | BatteryState::NotCharging | BatteryState::Unknown => return,
			BatteryState::PercentageUnknown => {
				tracing::warn!("Unknown battery state: {:?}", gamepad_battery.battery_state);
				return;
			},
		};
		let percentage = gamepad_battery.battery_percentage;
		self.pad.update(|state| {
			state.battery_state = battery_state;
			if percentage != 0xFF {
				state.battery_percent = percentage.min(100);
			}
		});
	}
}

/// Keep a pad's feedback for the client.
fn store_feedback(store: &Feedback, id: u16, event: virtual_pad::Feedback) {
	use virtual_pad::Feedback as Event;

	match event {
		Event::Rumble {
			low_frequency,
			high_frequency,
		} => store.rumble(RumbleCommand {
			id,
			low_frequency,
			high_frequency,
		}),
		Event::TriggerRumble { left, right } => store.rumble_triggers(RumbleTriggersCommand { id, left, right }),
		Event::Led { red, green, blue } => store.led(SetLedCommand {
			id,
			rgb: (red, green, blue),
		}),
		Event::TriggerEffect {
			flags,
			type_left,
			type_right,
			left,
			right,
		} => store.trigger_effect(TriggerEffectCommand {
			id,
			trigger_event_flags: flags,
			type_left,
			type_right,
			left,
			right,
		}),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn info(kind: u8, capabilities: u16) -> GamepadInfo {
		let mut bytes = vec![0, kind];
		bytes.extend_from_slice(&capabilities.to_le_bytes());
		bytes.extend_from_slice(&0u32.to_le_bytes());
		GamepadInfo::from_bytes(&bytes).unwrap()
	}

	#[test]
	fn profile_follows_kind_and_motion() {
		const GYRO: u16 = GamepadCapability::Gyro as u16;
		const ACCEL: u16 = GamepadCapability::Acceleration as u16;
		let off = MotionProfile::Off;
		assert_eq!(info(0x01, GYRO).profile(off), ProfileKind::XboxOne);
		assert_eq!(info(0x02, 0).profile(off), ProfileKind::DualSense);
		assert_eq!(info(0x03, 0).profile(off), ProfileKind::SwitchPro);
		assert_eq!(info(0x04, GYRO | ACCEL).profile(off), ProfileKind::SteamController);
		assert_eq!(info(0x04, 0).profile(off), ProfileKind::SteamController);
		assert_eq!(info(0x00, GYRO | ACCEL).profile(off), ProfileKind::XboxOne);

		// Xbox pads stay Xbox pads, even with a gyroscope.
		assert_eq!(info(0x01, GYRO).profile(MotionProfile::Dualsense), ProfileKind::XboxOne);
		assert_eq!(
			info(0x00, GYRO).profile(MotionProfile::Dualshock4),
			ProfileKind::DualShock4
		);
		assert_eq!(
			info(0x00, GYRO).profile(MotionProfile::SteamController),
			ProfileKind::SteamController
		);
		assert_eq!(
			info(0x00, ACCEL).profile(MotionProfile::Dualsense),
			ProfileKind::DualSense
		);
		assert_eq!(
			info(0x00, GYRO).profile(MotionProfile::SwitchPro),
			ProfileKind::SwitchPro
		);
		// Without sensors, the kind decides; PlayStation, Nintendo and Steam pads keep their own.
		assert_eq!(info(0x01, 0).profile(MotionProfile::Dualsense), ProfileKind::XboxOne);
		assert_eq!(
			info(0x03, GYRO).profile(MotionProfile::Dualsense),
			ProfileKind::SwitchPro
		);
	}

	fn touch(touchpad: u8, pointer_id: u32, x: f32) -> GamepadTouch {
		let mut bytes = vec![0, 0x01, 0, touchpad];
		bytes.extend(pointer_id.to_le_bytes());
		for value in [x, 0.5, 1.0f32] {
			bytes.extend(value.to_le_bytes());
		}
		GamepadTouch::from_bytes(&bytes).unwrap()
	}

	#[test]
	fn touch_layouts() {
		// One touchpad: each finger has its own point.
		let fingers = TouchLayout::new(ProfileKind::DualSense, false);
		assert_eq!(fingers.place(&touch(0, 1, 0.25)), Some((1, 0.25)));
		assert_eq!(fingers.place(&touch(0, 2, 0.25)), None);
		// Two touchpads on a DualSense: the halves of its touchpad.
		let halves = TouchLayout::new(ProfileKind::DualSense, true);
		assert_eq!(halves.place(&touch(0, 0, 0.5)), Some((0, 0.25)));
		assert_eq!(halves.place(&touch(1, 0, 0.5)), Some((1, 0.75)));
		// A Steam Controller: the left touchpad is point 1, the right one point 0.
		let trackpads = TouchLayout::new(ProfileKind::SteamController, true);
		assert_eq!(trackpads.place(&touch(0, 0, 0.5)), Some((1, 0.5)));
		assert_eq!(trackpads.place(&touch(1, 0, 0.5)), Some((0, 0.5)));
		// With one touchpad, it is the right trackpad.
		let right = TouchLayout::new(ProfileKind::SteamController, false);
		assert_eq!(right.place(&touch(0, 0, 0.5)), Some((0, 0.5)));
		assert_eq!(right.place(&touch(0, 1, 0.5)), None);
	}

	#[test]
	fn motion_profile_config() {
		let config: GamepadConfig = toml::from_str("motion_profile = \"dualshock4\"").unwrap();
		assert_eq!(config.motion_profile, MotionProfile::Dualshock4);
		assert_eq!(GamepadConfig::default().motion_profile, MotionProfile::Dualsense);
		let config: GamepadConfig = toml::from_str("motion_profile = \"off\"").unwrap();
		assert_eq!(config.motion_profile, MotionProfile::Off);
	}

	#[test]
	fn touch_slots_follow_the_pointers_and_free_them_on_lift() {
		let mut slots = TouchSlots::default();
		assert_eq!(slots.place(10), Some(0));
		assert_eq!(slots.place(20), Some(1));
		assert_eq!(slots.place(30), None, "both fingers are busy");
		assert_eq!(slots.place(10), Some(0), "a move keeps the pointer's finger");
		assert_eq!(slots.lift(20), Some(1));
		assert_eq!(slots.lift(20), None, "a lifted pointer has no finger");
		assert_eq!(slots.place(30), Some(1));
	}

	#[test]
	fn dualsense_backend_config() {
		let config: GamepadConfig = toml::from_str("dualsense = \"usbip\"").unwrap();
		assert_eq!(config.dualsense, DualSenseBackend::Usbip);
		assert_eq!(GamepadConfig::default().dualsense, DualSenseBackend::Uhid);
	}
}
