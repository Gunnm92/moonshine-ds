// SPDX-License-Identifier: MIT
// Attachment of the emulated DualSense to the local vhci-hcd, without any
// network: a socketpair replaces the TCP connection. One end is served by a
// UsbipSession, the other goes to the kernel through the vhci "attach" file.
//
// Against a real /sys this attaches a device to the host kernel: pass a fake
// sysfs directory in tests.

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;

use crate::device::DualSenseDevice;
use crate::log::LogFn;
use crate::protocol::SPEED_HIGH;
use crate::session::{SessionCallbacks, UsbipSession, VerboseFn};
use crate::vhci;

/// busid 1-1 as a USB device: bus 1, device 1.
const DEVID: u32 = (1 << 16) | 1;

/// The device attached to a local vhci-hcd port, served by a session.
///
/// Dropping it stops the session, then detaches the port (the detach error,
/// if any, is ignored).
pub struct LocalAttachment {
	session: UsbipSession,
	port: i32,
	sysfs: String,
}

impl LocalAttachment {
	/// Attaches `device` to the first free high-speed port of the vhci-hcd at `sysfs`.
	pub fn attach(
		device: Arc<DualSenseDevice>,
		callbacks: SessionCallbacks,
		log: LogFn,
		sysfs: &str,
	) -> io::Result<Self> {
		Self::attach_with(device, callbacks, log, sysfs, None, &mut |_| {})
	}

	/// Same as [`LocalAttachment::attach`], with the session verbosity set
	/// before the session starts (so the first requests of the kernel are logged).
	/// `before` gets the sysfs folder that the device will have, before it is attached: the
	/// kernel can make the device's nodes at any time after that. It runs again when another
	/// device took the port.
	pub fn attach_with(
		device: Arc<DualSenseDevice>,
		callbacks: SessionCallbacks,
		log: LogFn,
		sysfs: &str,
		verbose: Option<VerboseFn>,
		before: &mut dyn FnMut(&Path),
	) -> io::Result<Self> {
		let (kernel_end, session_end) = UnixStream::pair()?;
		let mut session = UsbipSession::new(OwnedFd::from(session_end), device, callbacks, log);
		session.set_verbose(verbose);
		if !session.start() {
			return Err(io::Error::other("cannot start the USB/IP session"));
		}

		let ports = vhci::load_ports(sysfs).ok_or_else(|| {
			io::Error::new(
				io::ErrorKind::NotFound,
				format!("cannot read {sysfs}/status: is vhci-hcd loaded?"),
			)
		})?;
		let mut taken = Vec::new();
		let port = loop {
			let port = vhci::pick_free_port(&ports, &taken)
				.ok_or_else(|| io::Error::other("vhci-hcd has no free high-speed port"))?;
			if let Some(path) = vhci::device_path(sysfs, port) {
				before(&path);
			}
			match vhci::attach_device(sysfs, port, kernel_end.as_raw_fd(), DEVID, SPEED_HIGH as i32) {
				Ok(()) => break port,
				// Another device took the port since we read the status.
				Err(e) if e.kind() == io::ErrorKind::ResourceBusy => taken.push(port),
				Err(e) => return Err(io::Error::new(e.kind(), format!("cannot write to {sysfs}/attach: {e}"))),
			}
		};
		// The kernel keeps its own reference after attach: close our copy.
		drop(kernel_end);

		Ok(Self {
			session,
			port,
			sysfs: sysfs.to_string(),
		})
	}

	/// The vhci-hcd port the device is attached to.
	pub fn port(&self) -> i32 {
		self.port
	}
}

impl Drop for LocalAttachment {
	fn drop(&mut self) {
		self.session.stop();
		let _ = vhci::detach_port(&self.sysfs, self.port);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::device::DeviceConfig;
	use std::fs;
	use std::path::PathBuf;

	/// Temporary fake vhci-hcd directory, removed on drop.
	struct FakeSysfs(PathBuf);

	impl FakeSysfs {
		fn new(name: &str, status: &str) -> Self {
			let dir = std::env::temp_dir().join(format!("ds5-usbip-local-{name}-{}", std::process::id()));
			let _ = fs::remove_dir_all(&dir);
			fs::create_dir_all(&dir).expect("temp dir");
			fs::write(dir.join("status"), status).expect("status file");
			Self(dir)
		}

		fn path(&self) -> &str {
			self.0.to_str().expect("utf-8 path")
		}

		fn read(&self, file: &str) -> String {
			fs::read_to_string(self.0.join(file)).unwrap_or_default()
		}
	}

	impl Drop for FakeSysfs {
		fn drop(&mut self) {
			let _ = fs::remove_dir_all(&self.0);
		}
	}

	const STATUS: &str = "hub port sta spd dev      sockfd local_busid\n\
hs  0000 006 003 00010001 000003 3-1\n\
hs  0001 004 000 00000000 000000 0-0\n\
ss  0008 004 000 00000000 000000 0-0\n";

	fn device() -> Arc<DualSenseDevice> {
		Arc::new(DualSenseDevice::new(
			DeviceConfig::default(),
			crate::device::Callbacks::default(),
		))
	}

	#[test]
	fn attach_picks_free_high_speed_port_and_writes_attach_line() {
		let sysfs = FakeSysfs::new("attach", STATUS);
		let att = LocalAttachment::attach(device(), SessionCallbacks::default(), None, sysfs.path())
			.expect("attach to the fake sysfs");
		assert_eq!(
			att.port(),
			1,
			"port 0 is in use, port 1 is the first free high-speed port"
		);
		let line = sysfs.read("attach");
		assert!(
			line.starts_with("1 ") && line.ends_with(" 65537 3"),
			"attach line: {line:?}"
		);
		drop(att);
		assert_eq!(sysfs.read("detach"), "1", "dropping the attachment detaches its port");
	}

	#[test]
	fn the_path_is_known_before_the_device_is_attached() {
		let sysfs = FakeSysfs::new("before", STATUS);
		fs::create_dir_all(sysfs.0.join("usb3")).unwrap();
		fs::write(sysfs.0.join("usb3/speed"), "480\n").unwrap();
		let mut seen = Vec::new();
		let _attachment = LocalAttachment::attach_with(
			device(),
			SessionCallbacks::default(),
			None,
			sysfs.path(),
			None,
			&mut |path| seen.push((path.to_path_buf(), sysfs.read("attach"))),
		)
		.expect("attach to the fake sysfs");
		assert_eq!(seen, [(sysfs.0.join("usb3/3-2"), String::new())]);
	}

	#[test]
	fn attach_fails_without_status_file() {
		let sysfs = FakeSysfs::new("nostatus", STATUS);
		let missing = format!("{}/missing", sysfs.path());
		let err = LocalAttachment::attach(device(), SessionCallbacks::default(), None, &missing)
			.err()
			.expect("error expected");
		assert_eq!(err.kind(), io::ErrorKind::NotFound);
		assert!(err.to_string().contains("is vhci-hcd loaded?"));
	}

	#[test]
	fn attach_fails_without_free_port() {
		let sysfs = FakeSysfs::new("full", "hs  0000 006 003 00010001 000003 3-1\n");
		let err = LocalAttachment::attach(device(), SessionCallbacks::default(), None, sysfs.path())
			.err()
			.expect("error expected");
		assert!(err.to_string().contains("no free high-speed port"));
		assert!(sysfs.read("attach").is_empty(), "nothing written to attach");
	}
}
