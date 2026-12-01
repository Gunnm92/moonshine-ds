use inputtino::{
	BatteryState as InputtinoBatterState, DeviceDefinition, Joypad, JoypadMotionType, JoypadStickPosition, PS5Joypad,
	SwitchJoypad, XboxOneJoypad,
};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use strum_macros::FromRepr;
use tokio::sync::mpsc;

use crate::session::stream::control::{
	FeedbackCommand,
	feedback::{EnableMotionEventCommand, RumbleCommand, SetLedCommand, TriggerEffectCommand},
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

/// How a PlayStation pad of the client is made on the host (moonshine-ds).
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DualSenseBackend {
	/// A uhid DualSense (inputtino): no sound card, so no HD haptics or speaker.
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

	/// How the client's DualSense pads are made: "uhid" (default) or "usbip".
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
}

#[derive(Copy, Clone, Debug)]
#[repr(u16)]
enum GamepadCapability {
	/// Reports values between 0x00 and 0xFF for trigger axes.
	_AnalogTriggers = 0x01,

	/// Can rumble.
	_Rumble = 0x02,

	/// Can rumble triggers.
	_TriggerRumble = 0x04,

	/// Reports touchpad events.
	_Touchpad = 0x08,

	/// Can report accelerometer events.
	_Acceleration = 0x10,

	/// Can report gyroscope events.
	_Gyro = 0x20,

	/// Reports battery state.
	_BatteryState = 0x40,

	// Can set RGB LED state.
	_RgbLed = 0x80,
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

	#[allow(dead_code)]
	fn has_capability(&self, capability: &GamepadCapability) -> bool {
		(self.capabilities & *capability as u16) != 0
	}
}

#[derive(Debug)]
pub(crate) struct GamepadTouch {
	pub index: u8,
	_event_type: u8,
	// zero: [u8; 2], // Alignment/reserved
	pointer_id: u32,
	pub x: f32,
	pub y: f32,
	pub pressure: f32,
}

impl GamepadTouch {
	pub fn from_bytes(buffer: &[u8]) -> Result<Self, ()> {
		const EXPECTED_SIZE: usize =
			std::mem::size_of::<u8>()    // index
			+ std::mem::size_of::<u8>()  // event_type
			+ std::mem::size_of::<u16>() // zero
			+ std::mem::size_of::<u32>() // pointer_id
			+ std::mem::size_of::<f32>() // x
			+ std::mem::size_of::<f32>() // y
			+ std::mem::size_of::<f32>() // pressure
		;

		if buffer.len() < EXPECTED_SIZE {
			tracing::warn!(
				"Expected at least {EXPECTED_SIZE} bytes for GamepadTouch, got {} bytes.",
				buffer.len()
			);
			return Err(());
		}

		Ok(Self {
			index: buffer[0],
			_event_type: buffer[1],
			// zero: u16::from_le_bytes(buffer[2..4].try_into().unwrap()),
			pointer_id: u32::from_le_bytes(buffer[4..8].try_into().unwrap()),
			x: f32::from_le_bytes(buffer[8..12].try_into().unwrap()).clamp(0.0, 1.0),
			y: f32::from_le_bytes(buffer[12..16].try_into().unwrap()).clamp(0.0, 1.0),
			pressure: f32::from_le_bytes(buffer[16..20].try_into().unwrap()).clamp(0.0, 1.0),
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

#[derive(Debug)]
pub(crate) struct GamepadMotion {
	pub index: u8,
	motion_type: JoypadMotionType,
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
				1 => JoypadMotionType::ACCELERATION,
				2 => JoypadMotionType::GYROSCOPE,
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
	/// The underlying pad, used to inject button presses, stick positions,
	/// triggers, touchpad events, and motion data.
	gamepad: Backend,
}

enum Backend {
	/// An inputtino joypad (uinput or uhid).
	Inputtino(inputtino::Joypad),
	/// A USB/IP DualSense (moonshine-ds).
	Usbip(ds5_usbip::pad::UsbipDualSense),
}

impl Gamepad {
	/// `device_tag` becomes the start of the pad's `phys`, so the udev rule and the sandbox's device
	/// task can recognize the session's pads. `uniq` keeps the MAC-like form, so the pad's identity
	/// (Steam's saved settings, SDL's serial) stays the same.
	pub async fn new(
		info: &GamepadInfo,
		feedback_tx: mpsc::Sender<FeedbackCommand>,
		device_tag: &str,
		config: &GamepadConfig,
	) -> Result<Self, ()> {
		if matches!(info.kind, GamepadKind::PlayStation) && config.dualsense == DualSenseBackend::Usbip {
			match Self::new_usbip(info, &feedback_tx, device_tag, config).await {
				Ok(gamepad) => return Ok(gamepad),
				Err(e) => tracing::warn!("USB/IP DualSense unavailable ({e}); using a uhid DualSense."),
			}
		}

		let uniq = format!("00:11:22:33:{:02x}", info.index);
		let phys = format!("{device_tag}{}", info.index);
		// The udev rule recognizes the sandbox's input nodes by this name: inputtino does not set
		// `phys` for uinput pads (Xbox, Switch), and the DualSense driver leaves it empty on its
		// input devices. Games show the name that SDL or Steam give the vendor and product ID, so
		// they do not show it.
		let pad_name = |name: &str| format!("{name}{}", crate::sandbox::NAME_SUFFIX);
		let xbox_name = pad_name("Moonshine XOne controller");
		let playstation_name = pad_name("Moonshine PS5 controller");
		let switch_name = pad_name("Moonshine Switch controller");
		let definition = match info.kind {
			GamepadKind::Unknown | GamepadKind::Xbox => {
				DeviceDefinition::new(&xbox_name, 0x045e, 0x02dd, 0x0100, phys.as_str(), uniq.as_str())
			},
			GamepadKind::PlayStation => {
				DeviceDefinition::new(&playstation_name, 0x054C, 0x0CE6, 0x8111, phys.as_str(), uniq.as_str())
			},
			GamepadKind::Nintendo => {
				DeviceDefinition::new(&switch_name, 0x057e, 0x2009, 0x8111, phys.as_str(), uniq.as_str())
			},
		};

		let mut gamepad = match info.kind {
			GamepadKind::Unknown | GamepadKind::Xbox => Joypad::XboxOne(
				XboxOneJoypad::new(&definition).map_err(|e| tracing::warn!("Failed to create gamepad: {e}"))?,
			),
			GamepadKind::PlayStation => {
				let mut gamepad =
					PS5Joypad::new(&definition).map_err(|e| tracing::warn!("Failed to create gamepad: {e}"))?;

				gamepad.set_on_led({
					let feedback_tx = feedback_tx.clone();
					let index = info.index;
					move |r, g, b| {
						let _ = feedback_tx.blocking_send(FeedbackCommand::SetLed(SetLedCommand {
							id: index as u16,
							rgb: (r as u8, g as u8, b as u8),
						}));
					}
				});

				gamepad.set_on_trigger_effect({
					let feedback_tx = feedback_tx.clone();
					let index = info.index;
					move |trigger_event_flags, type_left, type_right, left, right| {
						let left: &[u8; 10] = if let Ok(left) = left.try_into() {
							left
						} else {
							tracing::warn!("Couldn't convert left trigger effect.");
							return;
						};

						let right: &[u8; 10] = if let Ok(right) = right.try_into() {
							right
						} else {
							tracing::warn!("Couldn't convert right trigger effect.");
							return;
						};

						// tracing::info!("Trigger effect: {:?} {:?} {:?} {:?}", type_left, type_right, left, right);

						let _ = feedback_tx.blocking_send(FeedbackCommand::TriggerEffect(TriggerEffectCommand {
							id: index as u16,
							trigger_event_flags,
							type_left,
							type_right,
							left: left.to_owned(),
							right: right.to_owned(),
						}));
					}
				});

				// Enable gyro and accelerometer events.
				let _ = feedback_tx
					.send(FeedbackCommand::EnableMotionEvent(EnableMotionEventCommand {
						id: info.index as u16,
						report_rate: 100,
						motion_type: JoypadMotionType::ACCELERATION as u8,
					}))
					.await;
				let _ = feedback_tx
					.send(FeedbackCommand::EnableMotionEvent(EnableMotionEventCommand {
						id: info.index as u16,
						report_rate: 100,
						motion_type: JoypadMotionType::GYROSCOPE as u8,
					}))
					.await;

				Joypad::PS5(gamepad)
			},
			GamepadKind::Nintendo => Joypad::Switch(
				SwitchJoypad::new(&definition).map_err(|e| tracing::warn!("Failed to create gamepad: {e}"))?,
			),
		};

		let feedback_tx_for_rumble = feedback_tx.clone();
		gamepad.set_on_rumble({
			let index = info.index;
			move |low_frequency, high_frequency| {
				let _ = feedback_tx_for_rumble.blocking_send(FeedbackCommand::Rumble(RumbleCommand {
					id: index as u16,
					low_frequency: low_frequency as u16,
					high_frequency: high_frequency as u16,
				}));
			}
		});

		// The sandbox cannot recognize uinput pads by `phys`: tell it their nodes.
		let nodes = match &gamepad {
			Joypad::XboxOne(pad) => pad.get_nodes().ok(),
			Joypad::Switch(pad) => pad.get_nodes().ok(),
			_ => None,
		};
		if let Some(nodes) = nodes {
			let nodes: Vec<String> = nodes.iter().map(|n| n.to_string_lossy().into_owned()).collect();
			crate::sandbox::announce_nodes(device_tag, &nodes);
		}

		Ok(Self {
			gamepad: Backend::Inputtino(gamepad),
		})
	}

	/// A USB/IP DualSense (moonshine-ds): its output reports go to the client as feedback, and its
	/// nodes are announced to the sandbox (they carry no `phys` tag).
	async fn new_usbip(
		info: &GamepadInfo,
		feedback_tx: &mpsc::Sender<FeedbackCommand>,
		device_tag: &str,
		config: &GamepadConfig,
	) -> Result<Self, String> {
		use ds5_usbip::pad::{OutputEvent, UsbipDualSense};

		let id = info.index as u16;
		let tx = feedback_tx.clone();
		let on_output = Box::new(move |event: OutputEvent| {
			let command = match event {
				OutputEvent::Rumble { low, high } => FeedbackCommand::Rumble(RumbleCommand {
					id,
					low_frequency: low,
					high_frequency: high,
				}),
				OutputEvent::Led { r, g, b } => FeedbackCommand::SetLed(SetLedCommand { id, rgb: (r, g, b) }),
				OutputEvent::TriggerEffect {
					flags,
					type_left,
					type_right,
					left,
					right,
				} => FeedbackCommand::TriggerEffect(TriggerEffectCommand {
					id,
					trigger_event_flags: flags,
					type_left,
					type_right,
					left,
					right,
				}),
			};
			// Called from the USB/IP session's thread, outside the runtime.
			let _ = tx.blocking_send(command);
		});
		let sysfs = config
			.vhci_sysfs
			.clone()
			.unwrap_or_else(|| ds5_usbip::vhci::DEFAULT_SYSFS.to_string());
		let log: ds5_usbip::LogFn = Some(Box::new(|line: &str| tracing::debug!("ds5-usbip: {line}")));

		let (pad, nodes) = tokio::task::spawn_blocking(move || {
			let pad = UsbipDualSense::new(&sysfs, on_output, None, log).map_err(|e| e.to_string())?;
			// The kernel makes the HID, input and sound nodes after the USB enumeration; the
			// motion and touchpad input devices come a little after the first ones.
			let mut nodes = pad.sysfs_nodes(Duration::from_secs(3));
			std::thread::sleep(Duration::from_millis(500));
			for node in pad.sysfs_nodes(Duration::ZERO) {
				if !nodes.contains(&node) {
					nodes.push(node);
				}
			}
			Ok::<_, String>((pad, nodes))
		})
		.await
		.map_err(|e| e.to_string())??;

		if nodes.is_empty() {
			return Err("the kernel made no node for the pad".into());
		}
		let nodes: Vec<String> = nodes.iter().map(|n| n.to_string_lossy().into_owned()).collect();
		tracing::info!(port = pad.port(), ?nodes, "USB/IP DualSense created.");
		crate::sandbox::announce_nodes(device_tag, &nodes);

		for motion_type in [JoypadMotionType::ACCELERATION, JoypadMotionType::GYROSCOPE] {
			let _ = feedback_tx
				.send(FeedbackCommand::EnableMotionEvent(EnableMotionEventCommand {
					id,
					report_rate: 100,
					motion_type: motion_type as u8,
				}))
				.await;
		}

		Ok(Self {
			gamepad: Backend::Usbip(pad),
		})
	}

	/// Apply button flags to the gamepad.
	pub fn set_pressed(&self, button_flags: u32) {
		match &self.gamepad {
			Backend::Inputtino(gamepad) => gamepad.set_pressed(button_flags as i32),
			Backend::Usbip(pad) => pad.set_pressed(button_flags as i32),
		}
	}

	/// Apply a gamepad update (sticks, triggers) to the device.
	pub fn apply_update(&self, update: &GamepadUpdate) {
		match &self.gamepad {
			Backend::Inputtino(gamepad) => {
				gamepad.set_stick(JoypadStickPosition::LS, update.left_stick.0, update.left_stick.1);
				gamepad.set_stick(JoypadStickPosition::RS, update.right_stick.0, update.right_stick.1);
				gamepad.set_triggers(update.left_trigger as i16, update.right_trigger as i16);
			},
			Backend::Usbip(pad) => {
				use ds5_usbip::pad::Stick;
				pad.set_stick(Stick::Left, update.left_stick.0, update.left_stick.1);
				pad.set_stick(Stick::Right, update.right_stick.0, update.right_stick.1);
				pad.set_triggers(update.left_trigger as i16, update.right_trigger as i16);
			},
		}
	}

	pub fn touch(&mut self, touch: &GamepadTouch) {
		let x = (touch.x * PS5Joypad::TOUCHPAD_WIDTH as f32) as u16;
		let y = (touch.y * PS5Joypad::TOUCHPAD_HEIGHT as f32) as u16;
		match &self.gamepad {
			Backend::Inputtino(Joypad::PS5(gamepad)) => {
				if touch.pressure > 0.5 {
					gamepad.place_finger(touch.pointer_id, x, y);
				} else {
					gamepad.release_finger(touch.pointer_id);
				}
			},
			Backend::Usbip(pad) => {
				if touch.pressure > 0.5 {
					pad.place_finger(touch.pointer_id, x, y);
				} else {
					pad.release_finger(touch.pointer_id);
				}
			},
			Backend::Inputtino(_) => {},
		}
	}

	pub fn set_motion(&self, motion: &GamepadMotion) {
		match &self.gamepad {
			Backend::Inputtino(Joypad::PS5(gamepad)) => {
				gamepad.set_motion(
					motion.motion_type,
					motion.x.to_radians(),
					motion.y.to_radians(),
					motion.z.to_radians(),
				);
			},
			Backend::Usbip(pad) => {
				use ds5_usbip::pad::MotionKind;
				// Moonlight sends the gyroscope in deg/s and the accelerometer in m/s^2: only the
				// gyroscope is converted (to rad/s).
				match motion.motion_type {
					JoypadMotionType::GYROSCOPE => pad.set_motion(
						MotionKind::Gyroscope,
						motion.x.to_radians(),
						motion.y.to_radians(),
						motion.z.to_radians(),
					),
					_ => pad.set_motion(MotionKind::Acceleration, motion.x, motion.y, motion.z),
				}
			},
			Backend::Inputtino(_) => {},
		}
	}

	pub fn set_battery(&self, gamepad_battery: &GamepadBattery) {
		match &self.gamepad {
			Backend::Inputtino(Joypad::PS5(gamepad)) => {
				let state = match gamepad_battery.battery_state {
					BatteryState::Discharging => InputtinoBatterState::BATTERY_DISCHARGING,
					BatteryState::Charging => InputtinoBatterState::BATTERY_CHARGHING,
					BatteryState::Full => InputtinoBatterState::BATTERY_FULL,
					BatteryState::NotPresent => return,
					BatteryState::NotCharging => return,
					BatteryState::Unknown => return,
					_ => {
						tracing::warn!("Unknown battery state: {:?}", gamepad_battery.battery_state);
						return;
					},
				};
				gamepad.set_battery(state, gamepad_battery.battery_percentage);
			},
			Backend::Usbip(pad) => {
				use ds5_usbip::pad::Battery;
				let state = match gamepad_battery.battery_state {
					BatteryState::Discharging => Battery::Discharging,
					BatteryState::Charging => Battery::Charging,
					BatteryState::Full => Battery::Full,
					_ => return,
				};
				pad.set_battery(state, gamepad_battery.battery_percentage);
			},
			Backend::Inputtino(_) => {},
		}
	}
}
