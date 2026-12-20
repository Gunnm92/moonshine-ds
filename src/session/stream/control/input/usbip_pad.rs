//! A USB DualSense on vhci-hcd (USB/IP, crate `ds5-usbip`): its HID and sound card lie under one USB
//! parent, as on a real wired DualSense, so games get HD haptics and the speaker.
//!
//! [`UsbipPad`] takes the same [`PadState`] as the uhid pads of [`super::virtual_pad`].

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ds5_usbip::pad::{Battery, MotionKind, OutputEvent, Stick, TOUCHPAD_HEIGHT, TOUCHPAD_WIDTH, UsbipDualSense};

use super::virtual_pad::{BatteryState, Feedback, PadState};
use crate::session::stream::dualsense_audio;

/// A USB/IP DualSense. Dropping it unplugs the pad.
pub(crate) struct UsbipPad {
	pad: UsbipDualSense,
	state: Mutex<PadState>,
	/// The pad's DualSense sink: its controller, and the token of its card's registration.
	card: Option<(u16, u64)>,
	nodes: Vec<String>,
}

impl Drop for UsbipPad {
	fn drop(&mut self) {
		if let Some((controller, token)) = self.card.take() {
			dualsense_audio::remove_card(controller, token);
		}
	}
}

impl UsbipPad {
	/// Plug a pad in for `controller`, and wait for its nodes and its sound card. `vhci_sysfs` is
	/// the sysfs folder of vhci-hcd. `on_feedback` runs on the USB/IP session's thread: it must not
	/// block.
	pub async fn new(
		controller: u16,
		vhci_sysfs: Option<&str>,
		on_feedback: impl Fn(Feedback) + Send + Sync + 'static,
	) -> Result<Self, String> {
		let sysfs = vhci_sysfs.unwrap_or(ds5_usbip::vhci::DEFAULT_SYSFS).to_string();
		let on_output = Box::new(move |event| on_feedback(feedback(event)));
		let log: ds5_usbip::LogFn = Some(Box::new(|line: &str| tracing::debug!("ds5-usbip: {line}")));

		let (pad, nodes, card) = tokio::task::spawn_blocking(move || {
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
			// The pad's sound card comes with its audio interface: look under the pad's own USB device.
			let card = pad_card(Path::new(&sysfs), pad.port(), Duration::from_secs(5));
			Ok::<_, String>((pad, nodes, card))
		})
		.await
		.map_err(|e| e.to_string())??;

		if nodes.is_empty() {
			return Err("the kernel made no node for the pad".into());
		}
		let nodes: Vec<String> = nodes.iter().map(|n| n.to_string_lossy().into_owned()).collect();
		tracing::info!(port = pad.port(), ?nodes, "USB/IP DualSense created.");

		// The pad's DualSense sink appears for its controller while the pad is up (see `Drop`).
		let card = match card {
			Some(card) => dualsense_audio::set_card(controller, card).map(|token| (controller, token)),
			None => {
				tracing::warn!("USB/IP DualSense {controller}: no sound card found; it gets no DualSense sink.");
				None
			},
		};

		let state = PadState::default();
		apply(&pad, &state, &state);
		Ok(Self {
			pad,
			state: Mutex::new(state),
			card,
			nodes,
		})
	}

	/// The pad's `hidraw`, event and joystick nodes. They carry no `phys` tag.
	pub fn nodes(&self) -> &[String] {
		&self.nodes
	}

	/// Change the state. The pad sends it at its next USB interval.
	pub fn update(&self, change: impl FnOnce(&mut PadState)) {
		let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
		let before = state.clone();
		change(&mut state);
		if *state != before {
			apply(&self.pad, &before, &state);
		}
	}
}

/// Give the pad `state`, which follows `before`.
fn apply(pad: &UsbipDualSense, before: &PadState, state: &PadState) {
	pad.set_pressed(state.buttons as i32);
	pad.set_stick(Stick::Left, state.left_stick.0, state.left_stick.1);
	pad.set_stick(Stick::Right, state.right_stick.0, state.right_stick.1);
	pad.set_triggers(i16::from(state.left_trigger), i16::from(state.right_trigger));
	// The state has degrees per second, the pad takes radians per second.
	let [x, y, z] = state.gyro.map(f32::to_radians);
	pad.set_motion(MotionKind::Gyroscope, x, y, z);
	let [x, y, z] = state.accel;
	pad.set_motion(MotionKind::Acceleration, x, y, z);
	for (finger, (before, point)) in (0..).zip(before.touch.iter().zip(&state.touch)) {
		if point.active {
			let (x, y) = touch_position(point.x, point.y);
			pad.place_finger(finger, x, y);
		} else if before.active {
			pad.release_finger(finger);
		}
	}
	let battery = match state.battery_state {
		BatteryState::Discharging => Battery::Discharging,
		BatteryState::Charging => Battery::Charging,
		BatteryState::Full => Battery::Full,
	};
	pad.set_battery(battery, state.battery_percent);
}

/// A touch (`0..=1`) in the touchpad's units.
fn touch_position(x: f32, y: f32) -> (u16, u16) {
	let scale = |value: f32, size: u32| ((value * size as f32) as u32).min(size - 1) as u16;
	(scale(x, TOUCHPAD_WIDTH), scale(y, TOUCHPAD_HEIGHT))
}

fn feedback(event: OutputEvent) -> Feedback {
	match event {
		OutputEvent::Rumble { low, high } => Feedback::Rumble {
			low_frequency: low,
			high_frequency: high,
		},
		OutputEvent::Led { r, g, b } => Feedback::Led {
			red: r,
			green: g,
			blue: b,
		},
		OutputEvent::TriggerEffect {
			flags,
			type_left,
			type_right,
			left,
			right,
		} => Feedback::TriggerEffect {
			flags,
			type_left,
			type_right,
			left,
			right,
		},
	}
}

/// The sysfs folder of the USB device of the pad on vhci port `port`: `usbN/N-(port+1)` under the
/// vhci-hcd, as the kernel names the root hub's port (ds5-usbip makes its nodes the same way).
fn usb_device_dir(sysfs: &Path, port: i32) -> Option<PathBuf> {
	for entry in fs::read_dir(sysfs).ok()?.flatten() {
		let name = entry.file_name();
		let Some(bus) = name
			.to_str()
			.and_then(|name| name.strip_prefix("usb")?.parse::<u32>().ok())
		else {
			continue;
		};
		let dir = entry.path().join(format!("{bus}-{}", port + 1));
		if dir.is_dir() {
			return Some(dir);
		}
	}
	None
}

/// The sysfs path (without `/sys`) of the sound card under the pad's USB device `port`, waiting up to
/// `timeout` for the kernel to make it.
fn pad_card(sysfs: &Path, port: i32, timeout: Duration) -> Option<String> {
	let deadline = Instant::now() + timeout;
	loop {
		if let Some(card) = usb_device_dir(sysfs, port).and_then(|dir| card_under(&dir)) {
			return Some(card);
		}
		if Instant::now() >= deadline {
			return None;
		}
		std::thread::sleep(Duration::from_millis(50));
	}
}

/// The sound card of `device` (a USB device), as a sysfs path without `/sys`. The card is a
/// `/sys/class/sound/cardN` link whose real path lies under the device.
fn card_under(device: &Path) -> Option<String> {
	let device = fs::canonicalize(device).ok()?;
	for entry in fs::read_dir("/sys/class/sound").ok()?.flatten() {
		if !entry.file_name().to_string_lossy().starts_with("card") {
			continue;
		}
		let Ok(card) = fs::canonicalize(entry.path()) else {
			continue;
		};
		if card.starts_with(&device) {
			return Some(card.to_string_lossy().trim_start_matches("/sys").to_string());
		}
	}
	None
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn touches_stay_on_the_touchpad() {
		assert_eq!(touch_position(0.0, 0.0), (0, 0));
		assert_eq!(touch_position(0.5, 0.5), (960, 540));
		assert_eq!(touch_position(1.0, 1.0), (1919, 1079));
	}

	#[test]
	fn usb_device_is_the_root_hub_port_under_its_bus() {
		let root = std::env::temp_dir().join(format!("moonshine-usb-device-{}", std::process::id()));
		let device = root.join("usb3").join("3-2");
		std::fs::create_dir_all(&device).unwrap();
		// Vhci port 1 is root hub port 2 (busid 3-2); port 0 has no device here.
		assert_eq!(usb_device_dir(&root, 1), Some(device));
		assert_eq!(usb_device_dir(&root, 0), None);
		std::fs::remove_dir_all(&root).unwrap();
	}
}
