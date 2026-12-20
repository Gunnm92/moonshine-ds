//! DualSense audio forwarding to the Moonlight client (moonshine-ds).
//!
//! The Pulse server turns each 1 kHz tick of the DualSense sink (48 frames) into a [`DualSenseAudioChunk`] and
//! hands it over with [`try_send`]. The control loop takes the chunks off the receiver returned by
//! [`register`], turns them into packets with a [`Forwarder`], and sends them on ENet channel 8.
//!
//! Wire formats, all little-endian:
//! - haptics, type 0x5601: version 1, format 1, controller, sequence, frames, reserved, then L/R
//!   actuator samples;
//! - controller speaker, type 0x5602: version 2, format 1, controller, generation, sequence, sample
//!   position, frames, flags, owner, then L/R speaker samples.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, TrySendError};

/// Packet type of the haptics stream (actuators, channels RL/RR).
pub(crate) const HAPTICS_PACKET_TYPE: u16 = 0x5601;
/// Packet type of the controller speaker stream (channels FL/FR).
pub(crate) const SPEAKER_PACKET_TYPE: u16 = 0x5602;
/// ENet channel both packet types use.
pub(crate) const CHANNEL: u8 = 8;
/// Session flag (`x-ml-general.featureFlags`): the client takes haptics PCM.
pub(crate) const FEATURE_HAPTICS_PCM: u32 = 0x04;
/// Session flag (`x-ml-general.featureFlags`): the client takes controller speaker PCM.
pub(crate) const FEATURE_SPEAKER_PCM: u32 = 0x08;

/// Gamepad slots of the client: one DualSense sink and one forwarder per index.
pub(crate) const MAX_CONTROLLERS: usize = 16;
const MAX_PACKET_FRAMES: usize = 240;
/// One haptics packet carries 1 ms of audio at 48 kHz.
const HAPTICS_FRAMES_PER_PACKET: usize = 48;
/// Largest speaker packet: 120 frames (2.5 ms). A 0x5602 packet of 240 frames is 1020 bytes once
/// encrypted, above what tokio-enet sends unfragmented on an unreliable channel (888 bytes with the
/// default MTU). The client accepts 1..=240 frames per packet. A tick of 48 frames is one packet.
const SPEAKER_MAX_FRAMES_PER_PACKET: usize = 120;
const HAPTICS_HEADER_LEN: usize = 12;
const SPEAKER_HEADER_LEN: usize = 32;
/// Silence this long means the speaker stream restarts with a new generation.
const GENERATION_GAP: Duration = Duration::from_millis(500);
/// Chunks queued between the audio clock and the control loop (256 ms at 1 kHz).
const CHANNEL_CAPACITY: usize = 256;

/// One clock tick of a controller's DualSense sink, already converted to S16.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DualSenseAudioChunk {
	/// The gamepad index whose DualSense sink the samples came from; the packets go to it.
	pub controller: u16,
	/// Interleaved left/right speaker samples (FL, FR), `frames` frames.
	pub speaker: Vec<i16>,
	/// Interleaved left/right actuator samples (RL, RR), `frames` frames.
	pub haptics: Vec<i16>,
	pub frames: usize,
	/// A DualSense stream was opened since the previous chunk.
	pub restart: bool,
	/// When the Pulse server took the chunk from the sink (latency probe).
	pub at: std::time::SystemTime,
}

impl DualSenseAudioChunk {
	/// Builds a chunk of `controller` from one tick of the 5.1 tap (FL FR FC LFE RL RR, f32 samples).
	pub fn from_surround51(controller: u16, tap: &[f32], restart: bool) -> Self {
		let frames = tap.len() / 6;
		let mut speaker = Vec::with_capacity(frames * 2);
		let mut haptics = Vec::with_capacity(frames * 2);
		for frame in tap.as_chunks::<6>().0 {
			speaker.extend_from_slice(&[to_s16(frame[0]), to_s16(frame[1])]);
			haptics.extend_from_slice(&[to_s16(frame[4]), to_s16(frame[5])]);
		}
		Self {
			controller,
			speaker,
			haptics,
			frames,
			restart,
			at: std::time::SystemTime::now(),
		}
	}
}

/// Latency probe (env `MOONSHINE_DS_PROBE`): logs the start of each haptic burst, a sample of
/// channels 3-4 above 500 after at least 100 ms below, dated at the tap. Mirrors the departure
/// probe of ds5-usbip's tests/latency (steambox_monitor.py).
#[derive(Default)]
pub(crate) struct BurstProbe {
	/// Frames since the last burst, per controller.
	quiet_frames: [usize; MAX_CONTROLLERS],
}

impl BurstProbe {
	pub fn enabled() -> bool {
		std::env::var_os("MOONSHINE_DS_PROBE").is_some()
	}

	pub fn feed(&mut self, chunk: &DualSenseAudioChunk) {
		let Some(quiet_frames) = self.quiet_frames.get_mut(usize::from(chunk.controller)) else {
			return;
		};
		for (i, frame) in chunk.haptics.as_chunks::<2>().0.iter().enumerate() {
			if frame[0].unsigned_abs() > 500 || frame[1].unsigned_abs() > 500 {
				if *quiet_frames >= 4800 {
					let at = chunk.at + std::time::Duration::from_secs_f64(i as f64 / 48000.0);
					let t = at
						.duration_since(std::time::UNIX_EPOCH)
						.unwrap_or_default()
						.as_secs_f64();
					tracing::info!(controller = chunk.controller, "moonshine-ds: probe burst t={t:.6}");
				}
				*quiet_frames = 0;
			} else {
				*quiet_frames = quiet_frames.saturating_add(1);
			}
		}
	}
}

fn to_s16(sample: f32) -> i16 {
	(sample.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

static SINK: Mutex<Option<crossbeam_channel::Sender<DualSenseAudioChunk>>> = Mutex::new(None);
static OWNERS: Mutex<[u64; MAX_CONTROLLERS]> = Mutex::new([0; MAX_CONTROLLERS]);
static CLIENT_FEATURES: Mutex<Option<u32>> = Mutex::new(None);
/// The sound card of each USB/IP DualSense, by controller index: its sysfs path without `/sys`,
/// with the token of the pad that registered it (see [`set_card`]).
static CARDS: Mutex<[Option<(u64, String)>; MAX_CONTROLLERS]> = Mutex::new([const { None }; MAX_CONTROLLERS]);
static NEXT_CARD_TOKEN: AtomicU64 = AtomicU64::new(1);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether the DualSense sink is enabled: by `gamepad.dualsense = "usbip"` (`configured`), or by
/// the test override `MOONSHINE_DS_SINK`.
pub(crate) fn enabled(configured: bool) -> bool {
	configured || std::env::var_os("MOONSHINE_DS_SINK").is_some()
}

/// Makes a new session's chunk queue the target of [`try_send`], and forgets old owners.
pub(crate) fn register() -> Receiver<DualSenseAudioChunk> {
	let (tx, rx) = crossbeam_channel::bounded(CHANNEL_CAPACITY);
	*lock(&SINK) = Some(tx);
	*lock(&OWNERS) = [0; MAX_CONTROLLERS];
	rx
}

pub(crate) fn unregister() {
	*lock(&SINK) = None;
}

/// Hands a chunk to the control loop without blocking the audio clock. The chunk is dropped when
/// the queue is full or no session listens.
pub(crate) fn try_send(chunk: DualSenseAudioChunk) {
	if let Some(tx) = lock(&SINK).as_ref() {
		match tx.try_send(chunk) {
			Ok(()) | Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {},
		}
	}
}

/// Registers the sound card (sysfs path without `/sys`) of the USB/IP DualSense of `controller`, which
/// makes that controller's DualSense sink appear. Returns the token that [`remove_card`] needs.
pub(crate) fn set_card(controller: u16, card: String) -> Option<u64> {
	let token = NEXT_CARD_TOKEN.fetch_add(1, Ordering::Relaxed);
	let mut cards = lock(&CARDS);
	let slot = cards.get_mut(usize::from(controller))?;
	*slot = Some((token, card));
	Some(token)
}

/// Removes the card of `controller` if `token` still owns it: a pad that replaced another on the
/// same index has already registered its own card, which stays.
pub(crate) fn remove_card(controller: u16, token: u64) {
	let mut cards = lock(&CARDS);
	if let Some(slot) = cards.get_mut(usize::from(controller))
		&& slot.as_ref().is_some_and(|(owner, _)| *owner == token)
	{
		*slot = None;
	}
}

/// Every controller with a sound card, in index order, with the card.
pub(crate) fn cards() -> Vec<(u16, String)> {
	lock(&CARDS)
		.iter()
		.enumerate()
		.filter_map(|(controller, slot)| Some((controller as u16, slot.as_ref()?.1.clone())))
		.collect()
}

/// Records the owner that the client bound to a controller's speaker. Zero clears it.
pub(crate) fn set_owner(controller: u16, owner: u64) {
	if let Some(slot) = lock(&OWNERS).get_mut(controller as usize) {
		*slot = owner;
	}
}

/// The owner bound to a controller's speaker, if the client bound one.
pub(crate) fn owner(controller: u16) -> Option<u64> {
	lock(&OWNERS)
		.get(controller as usize)
		.copied()
		.filter(|&owner| owner != 0)
}

/// Stores the client's session flags from its ANNOUNCE, `None` when it sent none.
pub(crate) fn set_client_features(features: Option<u32>) {
	*lock(&CLIENT_FEATURES) = features;
}

/// The client's session flags, `None` when it did not announce them.
pub(crate) fn client_features() -> Option<u32> {
	*lock(&CLIENT_FEATURES)
}

/// A speaker binding from the client: the event after its 4-byte type is controller u16,
/// version u16 (= 1), owner u64 (nonzero).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SpeakerBinding {
	pub controller: u16,
	pub owner: u64,
}

impl SpeakerBinding {
	pub fn from_bytes(body: &[u8]) -> Result<Self, ()> {
		if body.len() < 12 {
			return Err(());
		}
		let controller = u16::from_le_bytes([body[0], body[1]]);
		let version = u16::from_le_bytes([body[2], body[3]]);
		let owner = u64::from_le_bytes(body[4..12].try_into().unwrap());
		if version != 1 || controller as usize >= MAX_CONTROLLERS || owner == 0 {
			return Err(());
		}
		Ok(Self { controller, owner })
	}
}

/// Number of frames in interleaved stereo `samples`, if it is 1..=`max` frames.
fn frame_count(samples: &[i16], max: usize) -> Option<usize> {
	if !samples.len().is_multiple_of(2) {
		return None;
	}
	let frames = samples.len() / 2;
	(1..=max).contains(&frames).then_some(frames)
}

/// Wraps a body in the control payload header: type u16, length u16 (body bytes).
fn framed(packet_type: u16, body: &[u8]) -> Vec<u8> {
	let mut payload = Vec::with_capacity(4 + body.len());
	payload.extend(packet_type.to_le_bytes());
	payload.extend((body.len() as u16).to_le_bytes());
	payload.extend(body);
	payload
}

fn push_samples(body: &mut Vec<u8>, samples: &[i16]) {
	for sample in samples {
		body.extend(sample.to_le_bytes());
	}
}

/// A haptics packet (type 0x5601) for `samples`, interleaved L/R, 1..=240 frames.
pub(crate) fn haptics_packet(controller: u16, sequence: u32, samples: &[i16]) -> Option<Vec<u8>> {
	let frames = frame_count(samples, MAX_PACKET_FRAMES)?;
	if controller as usize >= MAX_CONTROLLERS {
		return None;
	}
	let mut body = Vec::with_capacity(HAPTICS_HEADER_LEN + frames * 4);
	body.extend([1, 1]);
	body.extend(controller.to_le_bytes());
	body.extend(sequence.to_le_bytes());
	body.extend((frames as u16).to_le_bytes());
	body.extend([0, 0]);
	push_samples(&mut body, samples);
	Some(framed(HAPTICS_PACKET_TYPE, &body))
}

/// A controller speaker packet (type 0x5602). The generation and the owner must be nonzero, and
/// the sample position must leave room for the frames.
pub(crate) fn speaker_packet(
	controller: u16,
	generation: u32,
	sequence: u32,
	position: u64,
	discontinuity: bool,
	owner: u64,
	samples: &[i16],
) -> Option<Vec<u8>> {
	let frames = frame_count(samples, MAX_PACKET_FRAMES)?;
	if controller as usize >= MAX_CONTROLLERS || generation == 0 || owner == 0 || position > u64::MAX - frames as u64 {
		return None;
	}
	let mut body = Vec::with_capacity(SPEAKER_HEADER_LEN + frames * 4);
	body.extend([2, 1]);
	body.extend(controller.to_le_bytes());
	body.extend(generation.to_le_bytes());
	body.extend(sequence.to_le_bytes());
	body.extend(position.to_le_bytes());
	body.extend((frames as u16).to_le_bytes());
	body.extend((u16::from(discontinuity)).to_le_bytes());
	body.extend(owner.to_le_bytes());
	push_samples(&mut body, samples);
	Some(framed(SPEAKER_PACKET_TYPE, &body))
}

fn is_silent(samples: &[i16]) -> bool {
	samples.iter().all(|&sample| sample == 0)
}

/// Turns one controller's chunks into packets. It keeps the speaker generation, the sample position
/// within it, and the packet sequences, and skips packets that are all silence. One forwarder per
/// controller: the streams of different controllers do not share these.
#[derive(Debug, Default)]
pub(crate) struct Forwarder {
	generation: u32,
	/// Stereo frames since the start of the generation.
	position: u64,
	haptics_sequence: u32,
	speaker_sequence: u32,
	/// A speaker packet went out in the current generation.
	speaker_started: bool,
	last_chunk: Option<Instant>,
}

impl Forwarder {
	/// Packets (with their payload headers) for one chunk, to the chunk's controller, given the client's
	/// session flags and the owner bound to that controller's speaker. Silent packets are left out; the
	/// positions still advance.
	pub fn packets(
		&mut self,
		chunk: &DualSenseAudioChunk,
		now: Instant,
		features: u32,
		owner: Option<u64>,
	) -> Vec<Vec<u8>> {
		let haptics_on = features & FEATURE_HAPTICS_PCM != 0;
		let speaker_on = features & FEATURE_SPEAKER_PCM != 0 && owner.is_some();

		let resumed = self
			.last_chunk
			.is_none_or(|last| now.duration_since(last) > GENERATION_GAP);
		self.last_chunk = Some(now);
		if chunk.restart || resumed {
			self.generation = match self.generation.wrapping_add(1) {
				0 => 1,
				generation => generation,
			};
			self.position = 0;
			self.speaker_started = false;
			tracing::info!(
				"DualSense audio forwarding: haptics={haptics_on} speaker={speaker_on} controller={}",
				chunk.controller
			);
		}

		let mut packets = Vec::new();
		if haptics_on {
			for block in chunk.haptics.chunks(HAPTICS_FRAMES_PER_PACKET * 2) {
				if is_silent(block) {
					continue;
				}
				if let Some(packet) = haptics_packet(chunk.controller, self.haptics_sequence, block) {
					self.haptics_sequence = self.haptics_sequence.wrapping_add(1);
					packets.push(packet);
				}
			}
		}
		if let Some(owner) = owner.filter(|_| speaker_on) {
			for (index, block) in chunk.speaker.chunks(SPEAKER_MAX_FRAMES_PER_PACKET * 2).enumerate() {
				if is_silent(block) {
					continue;
				}
				let position = self.position + (index * SPEAKER_MAX_FRAMES_PER_PACKET) as u64;
				let discontinuity = !self.speaker_started;
				if let Some(packet) = speaker_packet(
					chunk.controller,
					self.generation,
					self.speaker_sequence,
					position,
					discontinuity,
					owner,
					block,
				) {
					self.speaker_sequence = self.speaker_sequence.wrapping_add(1);
					self.speaker_started = true;
					packets.push(packet);
				}
			}
		}

		self.position = self.position.wrapping_add(chunk.frames as u64);
		packets
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const BOTH: u32 = FEATURE_HAPTICS_PCM | FEATURE_SPEAKER_PCM;

	fn chunk(frames: usize, speaker: i16, haptics: i16, restart: bool) -> DualSenseAudioChunk {
		DualSenseAudioChunk {
			controller: 0,
			speaker: vec![speaker; frames * 2],
			haptics: vec![haptics; frames * 2],
			frames,
			restart,
			at: std::time::SystemTime::now(),
		}
	}

	fn packet_type(packet: &[u8]) -> u16 {
		u16::from_le_bytes([packet[0], packet[1]])
	}

	fn u32_at(body: &[u8], at: usize) -> u32 {
		u32::from_le_bytes(body[at..at + 4].try_into().unwrap())
	}

	fn u64_at(body: &[u8], at: usize) -> u64 {
		u64::from_le_bytes(body[at..at + 8].try_into().unwrap())
	}

	#[test]
	fn haptics_packet_has_the_documented_layout() {
		let samples: Vec<i16> = (0..48 * 2).map(|i| i as i16).collect();
		let packet = haptics_packet(0, 7, &samples).unwrap();
		assert_eq!(packet_type(&packet), 0x5601);
		assert_eq!(packet.len(), 4 + 12 + 48 * 4);
		let length = u16::from_le_bytes([packet[2], packet[3]]) as usize;
		assert_eq!(length, packet.len() - 4);

		let body = &packet[4..];
		assert_eq!(&body[0..2], &[1, 1]);
		assert_eq!(u16::from_le_bytes([body[2], body[3]]), 0);
		assert_eq!(u32_at(body, 4), 7);
		assert_eq!(u16::from_le_bytes([body[8], body[9]]), 48);
		assert_eq!(&body[10..12], &[0, 0]);
		assert_eq!(i16::from_le_bytes([body[12], body[13]]), 0);
		assert_eq!(i16::from_le_bytes([body[14], body[15]]), 1);
	}

	#[test]
	fn haptics_packet_rejects_bad_frames_and_controllers() {
		assert!(haptics_packet(0, 0, &[]).is_none());
		assert!(haptics_packet(0, 0, &[1]).is_none());
		assert!(haptics_packet(0, 0, &vec![0; 241 * 2]).is_none());
		assert!(haptics_packet(0, 0, &vec![0; 240 * 2]).is_some());
		assert!(haptics_packet(16, 0, &[0, 0]).is_none());
	}

	#[test]
	fn speaker_packet_has_the_documented_layout() {
		let samples = vec![5i16; 240 * 2];
		let packet = speaker_packet(0, 3, 9, 4800, true, 0xABCD, &samples).unwrap();
		assert_eq!(packet_type(&packet), 0x5602);
		assert_eq!(packet.len(), 4 + 32 + 240 * 4);
		let body = &packet[4..];
		assert_eq!(&body[0..2], &[2, 1]);
		assert_eq!(u16::from_le_bytes([body[2], body[3]]), 0);
		assert_eq!(u32_at(body, 4), 3);
		assert_eq!(u32_at(body, 8), 9);
		assert_eq!(u64_at(body, 12), 4800);
		assert_eq!(u16::from_le_bytes([body[20], body[21]]), 240);
		assert_eq!(u16::from_le_bytes([body[22], body[23]]), 1);
		assert_eq!(u64_at(body, 24), 0xABCD);
	}

	#[test]
	fn speaker_packet_rejects_zero_generation_owner_and_overflow() {
		let samples = vec![0i16; 2];
		assert!(speaker_packet(0, 0, 0, 0, false, 1, &samples).is_none());
		assert!(speaker_packet(0, 1, 0, 0, false, 0, &samples).is_none());
		assert!(speaker_packet(0, 1, 0, u64::MAX, false, 1, &samples).is_none());
		assert!(speaker_packet(0, 1, 0, u64::MAX - 1, false, 1, &samples).is_some());
		assert!(speaker_packet(0, 1, 0, 0, false, 1, &vec![0; 241 * 2]).is_none());
	}

	#[test]
	fn speaker_binding_parses_the_client_event() {
		let mut raw = Vec::new();
		raw.extend(3u16.to_le_bytes());
		raw.extend(1u16.to_le_bytes());
		raw.extend(0x1122u64.to_le_bytes());
		assert_eq!(
			SpeakerBinding::from_bytes(&raw),
			Ok(SpeakerBinding {
				controller: 3,
				owner: 0x1122
			})
		);

		let mut wrong_version = raw.clone();
		wrong_version[2] = 2;
		assert!(SpeakerBinding::from_bytes(&wrong_version).is_err());
		let mut no_owner = raw.clone();
		no_owner[4..12].fill(0);
		assert!(SpeakerBinding::from_bytes(&no_owner).is_err());
		let mut bad_controller = raw.clone();
		bad_controller[0] = 16;
		assert!(SpeakerBinding::from_bytes(&bad_controller).is_err());
		assert!(SpeakerBinding::from_bytes(&raw[..11]).is_err());
	}

	#[test]
	fn tap_splits_speaker_and_actuators_and_clamps() {
		let mut tap = vec![0.0f32; 6];
		tap[0] = 0.25;
		tap[1] = -2.0;
		tap[2] = 0.9; // centre: not forwarded
		tap[4] = 1.0;
		tap[5] = -1.0;
		let chunk = DualSenseAudioChunk::from_surround51(2, &tap, true);
		assert_eq!(chunk.controller, 2);
		assert_eq!(chunk.frames, 1);
		assert!(chunk.restart);
		assert_eq!(chunk.speaker, vec![8192, -32767]);
		assert_eq!(chunk.haptics, vec![32767, -32767]);
	}

	#[test]
	fn one_tick_makes_five_haptics_packets_and_two_speaker_packets() {
		let mut forwarder = Forwarder::default();
		let packets = forwarder.packets(&chunk(240, 100, 100, true), Instant::now(), BOTH, Some(7));
		let types: Vec<u16> = packets.iter().map(|p| packet_type(p)).collect();
		assert_eq!(types, [0x5601, 0x5601, 0x5601, 0x5601, 0x5601, 0x5602, 0x5602]);
		// Small enough for an unfragmented unreliable ENet packet (888 bytes), with the encryption
		// overhead (~24 bytes).
		assert!(packets.iter().all(|p| p.len() + 32 <= 888));
	}

	#[test]
	fn silent_packets_are_skipped_and_positions_still_advance() {
		let mut forwarder = Forwarder::default();
		let now = Instant::now();
		assert!(
			forwarder
				.packets(&chunk(240, 0, 0, true), now, BOTH, Some(7))
				.is_empty()
		);

		let packets = forwarder.packets(&chunk(240, 100, 0, false), now, BOTH, Some(7));
		assert_eq!(packets.len(), 2);
		assert_eq!(packet_type(&packets[0]), 0x5602);
		assert_eq!(u64_at(&packets[1][4..], 12), 360, "second packet of the tick");
		let body = &packets[0][4..];
		assert_eq!(u32_at(body, 4), 1, "generation");
		assert_eq!(u64_at(body, 12), 240, "position after the silent tick");
		assert_eq!(
			u16::from_le_bytes([body[22], body[23]]),
			1,
			"first packet of the generation"
		);
	}

	#[test]
	fn discontinuity_is_only_on_the_first_sent_speaker_packet() {
		let mut forwarder = Forwarder::default();
		let now = Instant::now();
		forwarder.packets(&chunk(240, 100, 0, true), now, BOTH, Some(7));
		let packets = forwarder.packets(&chunk(240, 100, 0, false), now, BOTH, Some(7));
		let speaker = packets.last().unwrap();
		let body = &speaker[4..];
		assert_eq!(u16::from_le_bytes([body[22], body[23]]), 0);
		assert_eq!(u64_at(body, 12), 360, "position of the last packet of the second tick");
		assert_eq!(u32_at(body, 8), 3, "fourth speaker packet sequence");
	}

	#[test]
	fn a_restart_or_a_gap_starts_a_new_generation() {
		let mut forwarder = Forwarder::default();
		let now = Instant::now();
		let generation = |packets: &[Vec<u8>]| u32_at(&packets.last().unwrap()[4..], 4);

		let first = forwarder.packets(&chunk(240, 100, 0, true), now, BOTH, Some(7));
		assert_eq!(generation(&first), 1);

		let short_gap = now + Duration::from_millis(100);
		let second = forwarder.packets(&chunk(240, 100, 0, false), short_gap, BOTH, Some(7));
		assert_eq!(generation(&second), 1);

		let long_gap = short_gap + Duration::from_millis(600);
		let third = forwarder.packets(&chunk(240, 100, 0, false), long_gap, BOTH, Some(7));
		assert_eq!(generation(&third), 2);
		assert_eq!(u64_at(&third[0][4..], 12), 0);

		let restart = long_gap + Duration::from_millis(10);
		let fourth = forwarder.packets(&chunk(240, 100, 0, true), restart, BOTH, Some(7));
		assert_eq!(generation(&fourth), 3);
	}

	#[test]
	fn speaker_waits_for_an_owner() {
		let mut forwarder = Forwarder::default();
		let now = Instant::now();
		let unbound = forwarder.packets(&chunk(240, 100, 0, true), now, FEATURE_SPEAKER_PCM, None);
		assert!(unbound.is_empty());

		let bound = forwarder.packets(&chunk(240, 100, 0, false), now, FEATURE_SPEAKER_PCM, Some(7));
		assert_eq!(bound.len(), 2);
		let body = &bound[0][4..];
		assert_eq!(u64_at(body, 12), 240, "position counts the unbound tick");
		assert_eq!(u16::from_le_bytes([body[22], body[23]]), 1, "first sent packet");
	}

	#[test]
	fn a_1khz_tick_is_one_haptics_and_one_speaker_packet() {
		let mut forwarder = Forwarder::default();
		let packets = forwarder.packets(&chunk(48, 100, 100, true), Instant::now(), BOTH, Some(7));
		let types: Vec<u16> = packets.iter().map(|p| packet_type(p)).collect();
		assert_eq!(types, [0x5601, 0x5602]);

		let speaker = &packets[1][4..];
		assert_eq!(u16::from_le_bytes([speaker[20], speaker[21]]), 48, "frames of the tick");
		assert_eq!(u64_at(speaker, 12), 0, "first position of the generation");
		assert_eq!(
			u16::from_le_bytes([speaker[22], speaker[23]]),
			1,
			"first packet of the generation"
		);
		let haptics = &packets[0][4..];
		assert_eq!(u16::from_le_bytes([haptics[8], haptics[9]]), 48, "frames of the tick");
	}

	#[test]
	fn positions_and_sequences_run_on_across_1khz_ticks() {
		let mut forwarder = Forwarder::default();
		let now = Instant::now();
		forwarder.packets(&chunk(48, 100, 100, true), now, BOTH, Some(7));
		for tick in 1..=20u32 {
			let packets = forwarder.packets(&chunk(48, 100, 100, false), now, BOTH, Some(7));
			let speaker = &packets.last().unwrap()[4..];
			assert_eq!(u64_at(speaker, 12), 48 * tick as u64, "position of tick {tick}");
			assert_eq!(u32_at(speaker, 8), tick, "speaker sequence of tick {tick}");
			let haptics = &packets[0][4..];
			assert_eq!(u32_at(haptics, 4), tick, "haptics sequence of tick {tick}");
			assert_eq!(
				u16::from_le_bytes([speaker[22], speaker[23]]),
				0,
				"later packets are continuous"
			);
		}
	}

	#[test]
	fn silent_1khz_ticks_send_nothing_but_keep_the_position() {
		let mut forwarder = Forwarder::default();
		let now = Instant::now();
		forwarder.packets(&chunk(48, 0, 0, true), now, BOTH, Some(7));
		for _ in 0..5 {
			assert!(
				forwarder
					.packets(&chunk(48, 0, 0, false), now, BOTH, Some(7))
					.is_empty()
			);
		}
		let packets = forwarder.packets(&chunk(48, 100, 0, false), now, BOTH, Some(7));
		assert_eq!(packets.len(), 1, "only the speaker is not silent");
		assert_eq!(u64_at(&packets[0][4..], 12), 48 * 6, "six silent ticks came before");
	}

	#[test]
	fn a_1khz_chunk_comes_from_a_48_frame_tap() {
		let tap = vec![0.25f32; 48 * 6];
		let chunk = DualSenseAudioChunk::from_surround51(0, &tap, false);
		assert_eq!(chunk.frames, 48);
		assert_eq!(chunk.speaker.len(), 96);
		assert_eq!(chunk.haptics.len(), 96);
	}

	#[test]
	fn client_flags_select_the_packet_types() {
		let mut forwarder = Forwarder::default();
		let now = Instant::now();
		let speaker_only = forwarder.packets(&chunk(240, 100, 100, true), now, FEATURE_SPEAKER_PCM, Some(7));
		assert_eq!(
			speaker_only.iter().map(|p| packet_type(p)).collect::<Vec<_>>(),
			[0x5602, 0x5602]
		);

		let haptics_only = forwarder.packets(&chunk(240, 100, 100, false), now, FEATURE_HAPTICS_PCM, None);
		assert_eq!(haptics_only.len(), 5);
		assert!(haptics_only.iter().all(|p| packet_type(p) == 0x5601));
	}

	/// The controller index of a packet's body (after the 4-byte payload header), at byte 2 of the
	/// haptics body and of the speaker body alike.
	fn controller_of(packet: &[u8]) -> u16 {
		u16::from_le_bytes([packet[6], packet[7]])
	}

	#[test]
	fn chunks_are_tagged_with_their_controller_and_packets_follow_it() {
		let tap = vec![0.5f32; 48 * 6];
		let chunk = DualSenseAudioChunk::from_surround51(5, &tap, false);
		assert_eq!(chunk.controller, 5);

		let mut forwarder = Forwarder::default();
		let packets = forwarder.packets(&chunk, Instant::now(), BOTH, Some(9));
		assert!(!packets.is_empty());
		assert!(packets.iter().all(|packet| controller_of(packet) == 5));
	}

	#[test]
	fn each_controller_keeps_its_own_forwarder_state() {
		let now = Instant::now();
		let mut zero = Forwarder::default();
		let mut one = Forwarder::default();
		let mut speaker_packets = Vec::new();
		for _ in 0..3 {
			let from_zero = DualSenseAudioChunk {
				controller: 0,
				..chunk(48, 100, 0, false)
			};
			let from_one = DualSenseAudioChunk {
				controller: 1,
				..chunk(48, 100, 0, false)
			};
			speaker_packets.extend(zero.packets(&from_zero, now, FEATURE_SPEAKER_PCM, Some(7)));
			speaker_packets.extend(one.packets(&from_one, now, FEATURE_SPEAKER_PCM, Some(8)));
		}
		let sequences: Vec<(u16, u32, u64)> = speaker_packets
			.iter()
			.map(|packet| (controller_of(packet), u32_at(&packet[4..], 8), u64_at(&packet[4..], 12)))
			.collect();
		// Each forwarder counts its own sequence and position: the two controllers do not share them.
		assert_eq!(
			sequences.iter().filter(|s| s.0 == 0).map(|s| s.1).collect::<Vec<_>>(),
			[0, 1, 2]
		);
		assert_eq!(
			sequences.iter().filter(|s| s.0 == 1).map(|s| s.1).collect::<Vec<_>>(),
			[0, 1, 2]
		);
		assert_eq!(
			sequences.iter().filter(|s| s.0 == 1).map(|s| s.2).collect::<Vec<_>>(),
			[0, 48, 96]
		);
	}

	#[test]
	fn burst_probe_counts_quiet_frames_per_controller() {
		let mut probe = BurstProbe::default();
		let quiet = DualSenseAudioChunk {
			controller: 1,
			..chunk(48, 0, 0, false)
		};
		let loud = DualSenseAudioChunk {
			controller: 0,
			..chunk(48, 0, 1000, false)
		};
		probe.feed(&quiet);
		probe.feed(&loud);
		assert_eq!(probe.quiet_frames[1], 48);
		assert_eq!(probe.quiet_frames[0], 0);
	}

	#[test]
	fn card_registry_sets_lists_and_clears_per_controller() {
		// Controller 13 is used by no other test.
		let first = set_card(13, "/devices/vhci/usb1/1-2/1-2:1.2/sound/card4".into()).unwrap();
		assert!(cards().contains(&(13, "/devices/vhci/usb1/1-2/1-2:1.2/sound/card4".to_string())));

		// A new pad on the same index replaces the card; the old pad's removal leaves it alone.
		let second = set_card(13, "/devices/vhci/usb1/1-3/1-3:1.2/sound/card5".into()).unwrap();
		remove_card(13, first);
		assert!(cards().contains(&(13, "/devices/vhci/usb1/1-3/1-3:1.2/sound/card5".to_string())));

		remove_card(13, second);
		assert!(!cards().iter().any(|(controller, _)| *controller == 13));
		assert_eq!(set_card(MAX_CONTROLLERS as u16, String::new()), None);
	}
}
