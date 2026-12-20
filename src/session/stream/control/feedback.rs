use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::session::stream::control::ControlMessageType;

/// Controllers that the store has a slot for.
pub(crate) const MAX_CONTROLLERS: usize = 16;
/// Rumble changes kept per controller between two drains: a short pulse survives, and a long run
/// of changes drops the oldest.
const RUMBLE_QUEUE: usize = 4;

/// Feedback for the client that is not sent yet, per controller. The input and USB/IP threads
/// write it without waiting for the control loop, which takes it with [`Feedback::take`].
#[derive(Default)]
pub(crate) struct Feedback(Mutex<[Option<PendingFeedback>; MAX_CONTROLLERS]>);

impl Feedback {
	fn lock(&self) -> MutexGuard<'_, [Option<PendingFeedback>; MAX_CONTROLLERS]> {
		self.0.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn update(&self, id: u16, update: impl FnOnce(&mut PendingFeedback)) {
		let mut slots = self.lock();
		if let Some(slot) = slots.get_mut(usize::from(id)) {
			update(slot.get_or_insert_with(|| PendingFeedback {
				id,
				..Default::default()
			}));
		}
	}

	pub(crate) fn rumble(&self, command: RumbleCommand) {
		self.update(command.id, |pending| {
			if pending.rumble.len() == RUMBLE_QUEUE {
				pending.rumble.remove(0);
			}
			pending.rumble.push(command);
		});
	}

	pub(crate) fn rumble_triggers(&self, command: RumbleTriggersCommand) {
		self.update(command.id, |pending| {
			if pending.rumble_triggers.len() == RUMBLE_QUEUE {
				pending.rumble_triggers.remove(0);
			}
			pending.rumble_triggers.push(command);
		});
	}

	pub(crate) fn led(&self, command: SetLedCommand) {
		self.update(command.id, |pending| pending.led = Some(command));
	}

	pub(crate) fn motion(&self, command: EnableMotionEventCommand) {
		self.update(command.id, |pending| {
			pending.motion.retain(|m| m.motion_type != command.motion_type);
			pending.motion.push(command);
		});
	}

	pub(crate) fn trigger_effect(&self, mut command: TriggerEffectCommand) {
		self.update(command.id, |pending| {
			if let Some(old) = pending.trigger.take() {
				command.keep_unchanged_triggers(old);
			}
			pending.trigger = Some(command);
		});
	}

	/// The controller was connected or removed: the client's state for it is new, so the last
	/// feedback sent for it no longer counts as a repeat.
	pub(crate) fn forget(&self, id: u16) {
		self.update(id, |pending| pending.reset = true);
	}

	/// The feedback written since the last take, one entry per controller.
	pub(crate) fn take(&self) -> Vec<PendingFeedback> {
		self.lock().iter_mut().filter_map(Option::take).collect()
	}
}

/// The feedback of one controller that is not sent yet.
#[derive(Debug, Default)]
pub(crate) struct PendingFeedback {
	id: u16,
	reset: bool,
	rumble: Vec<RumbleCommand>,
	rumble_triggers: Vec<RumbleTriggersCommand>,
	led: Option<SetLedCommand>,
	motion: Vec<EnableMotionEventCommand>,
	trigger: Option<TriggerEffectCommand>,
}

impl PendingFeedback {
	/// Gives each packet to `send`, in order, unless the client already has it: `dedupe` keeps the
	/// last packet sent per kind of state of the controller.
	pub(crate) fn send(self, dedupe: &mut FeedbackDedupe, mut send: impl FnMut(&[u8])) {
		if self.reset {
			dedupe.forget(self.id);
		}
		for command in self.rumble {
			let payload = command.as_packet();
			if dedupe.should_send((ControlMessageType::RumbleData as u16, self.id), &payload) {
				send(&payload);
			}
		}
		for command in self.rumble_triggers {
			let payload = command.as_packet();
			if dedupe.should_send((ControlMessageType::RumbleTriggers as u16, self.id), &payload) {
				send(&payload);
			}
		}
		if let Some(command) = self.led {
			let payload = command.as_packet();
			if dedupe.should_send((ControlMessageType::SetRgbLed as u16, self.id), &payload) {
				send(&payload);
			}
		}
		// Motion settings are not repeated in practice: they are always sent.
		for command in &self.motion {
			send(&command.as_packet());
		}
		if let Some(command) = self.trigger {
			let payload = command.as_packet();
			if dedupe.should_send((ControlMessageType::SetTriggerEffect as u16, self.id), &payload) {
				send(&payload);
			}
		}
	}
}

/// The last packet sent to the client for each kind of state of each controller. A repeat is not
/// sent again. One per control stream: a new session starts with none.
#[derive(Debug, Default)]
pub(crate) struct FeedbackDedupe {
	/// Keyed by (packet type, controller).
	last: std::collections::HashMap<(u16, u16), Vec<u8>>,
}

impl FeedbackDedupe {
	/// Whether `payload` must be sent: it differs from the last packet sent for `key`. Records it when so.
	pub fn should_send(&mut self, key: (u16, u16), payload: &[u8]) -> bool {
		if self.last.get(&key).is_some_and(|last| last == payload) {
			return false;
		}
		self.last.insert(key, payload.to_vec());
		true
	}

	/// Forgets the last packets of a controller.
	pub fn forget(&mut self, controller: u16) {
		self.last.retain(|&(_, id), _| id != controller);
	}
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RumbleCommand {
	pub id: u16,
	pub low_frequency: u16,
	pub high_frequency: u16,
}

impl RumbleCommand {
	const HEADER_LENGTH: usize =
		std::mem::size_of::<u16>() // Feedback type.
		+ std::mem::size_of::<u16>() // Payload length.
	;
	const PAYLOAD_LENGTH: usize =
		std::mem::size_of::<u32>() // Padding.
		+ std::mem::size_of::<u16>() // ID of the gamepad.
		+ std::mem::size_of::<u16>() // Low frequency.
		+ std::mem::size_of::<u16>() // High frequency.
	;

	pub fn as_packet(&self) -> [u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH] {
		let mut buffer = [0u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH];

		buffer[0..2].copy_from_slice(&(ControlMessageType::RumbleData as u16).to_le_bytes());
		buffer[2..4].copy_from_slice(&(Self::PAYLOAD_LENGTH as u16).to_le_bytes());
		// buffer[4..8].copy_from_slice(&[0, 0, 0, 0]); // Padding.
		buffer[8..10].copy_from_slice(&self.id.to_le_bytes());
		buffer[10..12].copy_from_slice(&self.low_frequency.to_le_bytes());
		buffer[12..14].copy_from_slice(&self.high_frequency.to_le_bytes());

		buffer
	}
}

/// The strength of the motors in the triggers (Xbox impulse triggers).
#[derive(Debug)]
pub(crate) struct RumbleTriggersCommand {
	pub id: u16,
	pub left: u16,
	pub right: u16,
}

impl RumbleTriggersCommand {
	const HEADER_LENGTH: usize =
		std::mem::size_of::<u16>() // Feedback type.
		+ std::mem::size_of::<u16>() // Payload length.
	;
	const PAYLOAD_LENGTH: usize =
		std::mem::size_of::<u16>() // ID of the gamepad.
		+ std::mem::size_of::<u16>() // Left trigger.
		+ std::mem::size_of::<u16>() // Right trigger.
	;

	pub fn as_packet(&self) -> [u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH] {
		let mut buffer = [0u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH];

		buffer[0..2].copy_from_slice(&(ControlMessageType::RumbleTriggers as u16).to_le_bytes());
		buffer[2..4].copy_from_slice(&(Self::PAYLOAD_LENGTH as u16).to_le_bytes());
		buffer[4..6].copy_from_slice(&self.id.to_le_bytes());
		buffer[6..8].copy_from_slice(&self.left.to_le_bytes());
		buffer[8..10].copy_from_slice(&self.right.to_le_bytes());

		buffer
	}
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SetLedCommand {
	pub id: u16,
	pub rgb: (u8, u8, u8),
}

impl SetLedCommand {
	const HEADER_LENGTH: usize =
		std::mem::size_of::<u16>() // Feedback type.
		+ std::mem::size_of::<u16>() // Payload length.
	;
	const PAYLOAD_LENGTH: usize =
		std::mem::size_of::<u16>() // ID of the gamepad.
		+ 3 * std::mem::size_of::<u8>() // RGB values.
	;

	pub fn as_packet(&self) -> [u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH] {
		let mut buffer = [0u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH];

		buffer[0..2].copy_from_slice(&(ControlMessageType::SetRgbLed as u16).to_le_bytes());
		buffer[2..4].copy_from_slice(&(Self::PAYLOAD_LENGTH as u16).to_le_bytes());
		buffer[4..6].copy_from_slice(&self.id.to_le_bytes());
		buffer[6] = self.rgb.0;
		buffer[7] = self.rgb.1;
		buffer[8] = self.rgb.2;

		buffer
	}
}

#[derive(Debug)]
pub(crate) struct EnableMotionEventCommand {
	pub id: u16,
	pub report_rate: u16,
	pub motion_type: u8,
}

impl EnableMotionEventCommand {
	const HEADER_LENGTH: usize =
		std::mem::size_of::<u16>() // Feedback type.
		+ std::mem::size_of::<u16>() // Payload length.
	;
	const PAYLOAD_LENGTH: usize =
		std::mem::size_of::<u16>() // ID of the gamepad.
		+ std::mem::size_of::<u16>() // Report rate.
		+ std::mem::size_of::<u8>() // Motion type.
	;

	pub fn as_packet(&self) -> [u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH] {
		let mut buffer = [0u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH];

		buffer[0..2].copy_from_slice(&(ControlMessageType::SetMotionEvent as u16).to_le_bytes());
		buffer[2..4].copy_from_slice(&(Self::PAYLOAD_LENGTH as u16).to_le_bytes());
		buffer[4..6].copy_from_slice(&self.id.to_le_bytes());
		buffer[6..8].copy_from_slice(&self.report_rate.to_le_bytes());
		buffer[8] = self.motion_type;

		buffer
	}
}

#[derive(Debug)]
pub(crate) struct TriggerEffectCommand {
	pub id: u16,
	pub trigger_event_flags: u8,
	pub type_left: u8,
	pub type_right: u8,
	pub left: [u8; 10],
	pub right: [u8; 10],
}

impl TriggerEffectCommand {
	const HEADER_LENGTH: usize = std::mem::size_of::<u16>() // Feedback type.
		+ std::mem::size_of::<u16>(); // Payload length.

	const PAYLOAD_LENGTH: usize = std::mem::size_of::<u16>() // ID of the gamepad.
		+ std::mem::size_of::<u8>() // Trigger event flags.
		+ std::mem::size_of::<u8>() // Type left.
		+ std::mem::size_of::<u8>() // Type right.
		+ 10 * std::mem::size_of::<u8>() // Left trigger effect (10 bytes).
		+ 10 * std::mem::size_of::<u8>(); // Right trigger effect (10 bytes).

	fn keep_unchanged_triggers(&mut self, old: Self) {
		// DualSense valid_flag0 bits.
		const RIGHT: u8 = 0x04;
		const LEFT: u8 = 0x08;
		let unchanged = old.trigger_event_flags & !self.trigger_event_flags;
		if unchanged & LEFT != 0 {
			self.type_left = old.type_left;
			self.left = old.left;
		}
		if unchanged & RIGHT != 0 {
			self.type_right = old.type_right;
			self.right = old.right;
		}
		self.trigger_event_flags |= unchanged;
	}

	pub fn as_packet(&self) -> [u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH] {
		let mut buffer = [0u8; Self::HEADER_LENGTH + Self::PAYLOAD_LENGTH];

		// Write the header.
		buffer[0..2].copy_from_slice(&(ControlMessageType::SetTriggerEffect as u16).to_le_bytes());
		buffer[2..4].copy_from_slice(&(Self::PAYLOAD_LENGTH as u16).to_le_bytes());

		// Write the payload.
		buffer[4..6].copy_from_slice(&self.id.to_le_bytes());
		buffer[6] = self.trigger_event_flags;
		buffer[7] = self.type_left;
		buffer[8] = self.type_right;
		buffer[9..19].copy_from_slice(&self.left);
		buffer[19..29].copy_from_slice(&self.right);

		buffer
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn rumble(id: u16, low: u16, high: u16) -> RumbleCommand {
		RumbleCommand {
			id,
			low_frequency: low,
			high_frequency: high,
		}
	}

	fn led(id: u16, rgb: (u8, u8, u8)) -> SetLedCommand {
		SetLedCommand { id, rgb }
	}

	fn trigger(id: u16, flags: u8, left: u8, right: u8) -> TriggerEffectCommand {
		TriggerEffectCommand {
			id,
			trigger_event_flags: flags,
			type_left: left,
			type_right: right,
			left: [left; 10],
			right: [right; 10],
		}
	}

	/// Sends everything pending, the way the control loop does, and returns the packets.
	fn drain(feedback: &Feedback, dedupe: &mut FeedbackDedupe) -> Vec<Vec<u8>> {
		let mut packets = Vec::new();
		for pending in feedback.take() {
			pending.send(dedupe, |packet| packets.push(packet.to_vec()));
		}
		packets
	}

	#[test]
	fn rumble_overflow_keeps_the_latest_updates_per_controller() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		for value in 1..=500 {
			feedback.rumble(rumble(0, value, value));
			feedback.rumble(rumble(1, 0, value));
		}
		feedback.rumble(rumble(0, 0, 0));

		let expected: Vec<Vec<u8>> = [
			rumble(0, 498, 498),
			rumble(0, 499, 499),
			rumble(0, 500, 500),
			rumble(0, 0, 0),
			rumble(1, 0, 497),
			rumble(1, 0, 498),
			rumble(1, 0, 499),
			rumble(1, 0, 500),
		]
		.iter()
		.map(|c| c.as_packet().to_vec())
		.collect();
		assert_eq!(drain(&feedback, &mut dedupe), expected);
		assert!(drain(&feedback, &mut dedupe).is_empty());
	}

	#[test]
	fn rumble_preserves_a_short_pulse_between_drains() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		feedback.rumble(rumble(0, 500, 500));
		feedback.rumble(rumble(0, 0, 0));
		assert_eq!(
			drain(&feedback, &mut dedupe),
			[
				rumble(0, 500, 500).as_packet().to_vec(),
				rumble(0, 0, 0).as_packet().to_vec()
			]
		);
	}

	#[test]
	fn led_keeps_the_latest_state() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		feedback.led(led(0, (1, 1, 1)));
		feedback.led(led(0, (2, 2, 2)));
		assert_eq!(drain(&feedback, &mut dedupe), [led(0, (2, 2, 2)).as_packet().to_vec()]);
	}

	#[test]
	fn partial_trigger_updates_keep_both_latest_effects() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		feedback.trigger_effect(trigger(0, 0x0c, 1, 2));
		feedback.trigger_effect(trigger(0, 0x08, 3, 0));
		feedback.trigger_effect(trigger(0, 0x04, 0, 4));
		let expected = TriggerEffectCommand {
			trigger_event_flags: 0x0c,
			type_left: 3,
			type_right: 4,
			left: [3; 10],
			right: [4; 10],
			..trigger(0, 0, 0, 0)
		};
		assert_eq!(drain(&feedback, &mut dedupe), [expected.as_packet().to_vec()]);
	}

	#[test]
	fn motion_settings_are_kept_per_sensor() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		for motion_type in [1u8, 2u8] {
			feedback.motion(EnableMotionEventCommand {
				id: 0,
				report_rate: 100,
				motion_type,
			});
		}
		let packets = drain(&feedback, &mut dedupe);
		assert_eq!(packets.iter().map(|packet| packet[8]).collect::<Vec<_>>(), [1, 2]);
	}

	#[test]
	fn a_repeat_is_not_sent_again_until_it_changes() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		feedback.rumble(rumble(0, 0, 0));
		assert_eq!(drain(&feedback, &mut dedupe).len(), 1);
		feedback.rumble(rumble(0, 0, 0));
		assert!(drain(&feedback, &mut dedupe).is_empty());
		feedback.rumble(rumble(0, 100, 0));
		assert_eq!(drain(&feedback, &mut dedupe).len(), 1);
	}

	#[test]
	fn controllers_and_kinds_are_tracked_apart() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		feedback.led(led(0, (1, 2, 3)));
		feedback.led(led(1, (1, 2, 3)));
		feedback.rumble(rumble(0, 1, 2));
		assert_eq!(drain(&feedback, &mut dedupe).len(), 3);
		feedback.led(led(0, (1, 2, 3)));
		feedback.led(led(1, (1, 2, 3)));
		assert!(drain(&feedback, &mut dedupe).is_empty());
	}

	#[test]
	fn forgetting_a_controller_sends_its_state_again() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		feedback.led(led(0, (9, 9, 9)));
		feedback.led(led(1, (9, 9, 9)));
		drain(&feedback, &mut dedupe);
		feedback.forget(0);
		feedback.led(led(0, (9, 9, 9)));
		feedback.led(led(1, (9, 9, 9)));
		assert_eq!(drain(&feedback, &mut dedupe), [led(0, (9, 9, 9)).as_packet().to_vec()]);
	}

	#[test]
	fn a_new_dedupe_starts_empty() {
		let feedback = Feedback::default();
		feedback.rumble(rumble(0, 5, 5));
		assert_eq!(drain(&feedback, &mut FeedbackDedupe::default()).len(), 1);
		feedback.rumble(rumble(0, 5, 5));
		assert_eq!(drain(&feedback, &mut FeedbackDedupe::default()).len(), 1);
	}

	#[test]
	fn rumble_triggers_packet() {
		let command = RumbleTriggersCommand {
			id: 2,
			left: 0x1234,
			right: 0xFFFF,
		};
		assert_eq!(
			command.as_packet(),
			[0x00, 0x55, 0x06, 0x00, 0x02, 0x00, 0x34, 0x12, 0xFF, 0xFF]
		);
	}

	#[test]
	fn trigger_rumble_keeps_a_short_pulse_and_drops_repeats() {
		let feedback = Feedback::default();
		let mut dedupe = FeedbackDedupe::default();
		let pulse = |left| RumbleTriggersCommand { id: 0, left, right: 0 };
		for left in [500, 500, 0] {
			feedback.rumble_triggers(pulse(left));
		}
		assert_eq!(
			drain(&feedback, &mut dedupe),
			[pulse(500).as_packet().to_vec(), pulse(0).as_packet().to_vec()]
		);
	}
}
