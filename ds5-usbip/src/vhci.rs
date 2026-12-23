// SPDX-License-Identifier: MIT
// Helpers for the vhci-hcd kernel driver: parsing of its "status" file and
// writes to its "attach" / "detach" files. Pure text handling; the file
// accesses use std::fs and never touch the host's sysfs unless a tool asks
// for it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Sysfs directory of the vhci-hcd platform device.
pub const DEFAULT_SYSFS: &str = "/sys/devices/platform/vhci_hcd.0";

/// Port status value of a free port (VDEV_ST_NULL).
pub const STATUS_NULL: i32 = 4;

/// One line of the status file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
	/// "hs" (high speed) or "ss" (super speed).
	pub hub: String,
	pub port: i32,
	/// 4 = free (`STATUS_NULL`).
	pub status: i32,
}

/// Parses the text of the status file (header line
/// "hub port sta spd dev sockfd local_busid", then one line per port).
/// Lines that do not parse are skipped, so the header is ignored.
pub fn parse_status(text: &str) -> Vec<Port> {
	text.split('\n').filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Port> {
	let mut rest = line;
	let hub = next_word(&mut rest)?;
	let port = next_int(&mut rest)?;
	let status = next_int(&mut rest)?;
	Some(Port {
		hub: hub.to_string(),
		port,
		status,
	})
}

/// Mirrors `istream >> std::string`: skips whitespace, reads up to the next
/// whitespace.
fn next_word<'a>(rest: &mut &'a str) -> Option<&'a str> {
	let s = rest.trim_start();
	if s.is_empty() {
		*rest = s;
		return None;
	}
	let end = s.find(char::is_whitespace).unwrap_or(s.len());
	let (word, tail) = s.split_at(end);
	*rest = tail;
	Some(word)
}

/// Mirrors `istream >> int`: skips whitespace, then an optional sign and
/// decimal digits. Trailing characters stay in `rest`, as with C++ streams.
fn next_int(rest: &mut &str) -> Option<i32> {
	let s = rest.trim_start();
	let sign_len = usize::from(s.starts_with(['+', '-']));
	let digits = s[sign_len..].bytes().take_while(u8::is_ascii_digit).count();
	if digits == 0 {
		*rest = s;
		return None;
	}
	let end = sign_len + digits;
	// Out of range for i32: the C++ stream sets failbit, so this is None too.
	let value: i32 = s[..end].parse().ok()?;
	*rest = &s[end..];
	Some(value)
}

/// First high-speed port with status `STATUS_NULL` that is not in `skip`.
pub fn pick_free_port(ports: &[Port], skip: &[i32]) -> Option<i32> {
	ports
		.iter()
		.find(|p| p.hub == "hs" && p.status == STATUS_NULL && !skip.contains(&p.port))
		.map(|p| p.port)
}

/// Where the device on high-speed port `port` appears in sysfs: port 0 of root hub 5 is
/// `usb5/5-1`. It is known before the device is attached.
pub fn device_path(sysfs: &str, port: i32) -> Option<PathBuf> {
	let hub = fs::read_dir(Path::new(sysfs)).ok()?.flatten().find(|entry| {
		let is_hub = entry.file_name().to_string_lossy().starts_with("usb");
		is_hub && fs::read_to_string(entry.path().join("speed")).is_ok_and(|speed| speed.trim() == "480")
	})?;
	let bus = hub.file_name().to_string_lossy().strip_prefix("usb")?.to_string();
	Some(hub.path().join(format!("{bus}-{}", port + 1)))
}

/// Text written to the attach file: "port fd devid speed" (no newline).
pub fn attach_line(port: i32, fd: i32, devid: u32, speed: i32) -> String {
	format!("{port} {fd} {devid} {speed}")
}

/// Reads a whole file as text. `None` if it cannot be read.
fn read_text(path: &str) -> Option<String> {
	fs::read(path)
		.ok()
		.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads and parses `<sysfs>/status`. `None` if the file cannot be read
/// (vhci-hcd not loaded?).
pub fn load_ports(sysfs: &str) -> Option<Vec<Port>> {
	let text = read_text(&format!("{sysfs}/status"))?;
	Some(parse_status(&text))
}

/// Writes "port fd devid speed" to `<sysfs>/attach`. The kernel takes its own
/// reference on `fd`, so the caller may close its copy afterwards.
pub fn attach_device(sysfs: &str, port: i32, fd: i32, devid: u32, speed: i32) -> io::Result<()> {
	fs::write(format!("{sysfs}/attach"), attach_line(port, fd, devid, speed))
}

/// Writes the port number to `<sysfs>/detach`.
pub fn detach_port(sysfs: &str, port: i32) -> io::Result<()> {
	fs::write(format!("{sysfs}/detach"), port.to_string())
}

#[cfg(test)]
mod tests {
	use super::*;

	const SAMPLE: &str = "hub port sta spd dev      sockfd local_busid\n\
hs  0000 004 000 00000000 000000 0-0\n\
hs  0001 006 002 00010002 000003 1-1\n\
hs  0002 004 000 00000000 000000 0-0\n\
ss  0008 004 000 00000000 000000 0-0\n";

	#[test]
	fn parse_status_skips_header_and_keeps_ports() {
		let ports = parse_status(SAMPLE);
		assert_eq!(ports.len(), 4);
		assert_eq!(
			ports[0],
			Port {
				hub: "hs".into(),
				port: 0,
				status: 4
			}
		);
		assert_eq!(
			ports[1],
			Port {
				hub: "hs".into(),
				port: 1,
				status: 6
			}
		);
		assert_eq!(
			ports[3],
			Port {
				hub: "ss".into(),
				port: 8,
				status: 4
			}
		);
	}

	#[test]
	fn parse_status_empty_and_garbage() {
		assert!(parse_status("").is_empty());
		assert!(parse_status("hub port sta\nhs x y\nhs 1\n").is_empty());
	}

	#[test]
	fn pick_free_port_respects_skip_and_hub() {
		let ports = parse_status(SAMPLE);
		assert_eq!(pick_free_port(&ports, &[]), Some(0));
		assert_eq!(pick_free_port(&ports, &[0]), Some(2));
		// Port 1 is in use (status 6), port 8 is super speed: neither is picked.
		assert_eq!(pick_free_port(&ports, &[0, 2]), None);
	}

	#[test]
	fn attach_line_format() {
		assert_eq!(attach_line(1, 5, 65538, 3), "1 5 65538 3");
	}

	#[test]
	fn the_path_of_a_port_is_on_the_high_speed_hub() {
		let dir = std::env::temp_dir().join(format!("ds5-usbip-vhci-path-{}", std::process::id()));
		for (hub, speed) in [("usb3", "10000\n"), ("usb4", "480\n")] {
			fs::create_dir_all(dir.join(hub)).unwrap();
			fs::write(dir.join(hub).join("speed"), speed).unwrap();
		}
		fs::write(dir.join("usbip_debug"), "").unwrap();
		let sysfs = dir.to_str().unwrap();
		assert_eq!(device_path(sysfs, 0), Some(dir.join("usb4/4-1")));
		assert_eq!(device_path(sysfs, 7), Some(dir.join("usb4/4-8")));
		assert_eq!(device_path(&format!("{sysfs}/missing"), 0), None);
		fs::remove_dir_all(&dir).unwrap();
	}

	#[test]
	fn sysfs_files_round_trip() {
		let dir = std::env::temp_dir().join(format!("ds5-usbip-vhci-test-{}", std::process::id()));
		fs::create_dir_all(&dir).unwrap();
		let sysfs = dir.to_str().unwrap();

		fs::write(dir.join("status"), SAMPLE).unwrap();
		assert_eq!(load_ports(sysfs).unwrap().len(), 4);
		assert!(load_ports(&format!("{sysfs}/missing")).is_none());

		attach_device(sysfs, 1, 5, 65538, 3).unwrap();
		assert_eq!(fs::read_to_string(dir.join("attach")).unwrap(), "1 5 65538 3");

		detach_port(sysfs, 3).unwrap();
		assert_eq!(fs::read_to_string(dir.join("detach")).unwrap(), "3");

		fs::remove_dir_all(&dir).unwrap();
	}
}
