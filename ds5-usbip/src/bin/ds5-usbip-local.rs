// SPDX-License-Identifier: MIT
// ds5-usbip-local: attaches the emulated DualSense to the local vhci-hcd
// without any network (see ds5_usbip::local). Runs until SIGINT / SIGTERM.
//
// Against a real /sys this attaches a device to the host kernel: use --sysfs
// with a fake directory for tests.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use ds5_usbip::descriptors as ds;
use ds5_usbip::session::VerboseFn;
use ds5_usbip::vhci;
use ds5_usbip::{Callbacks, DeviceConfig, DualSenseDevice, LocalAttachment, SessionCallbacks};

static STOP: AtomicBool = AtomicBool::new(false);
/// Last output report logged, and how many identical ones followed it.
static LAST_OUTPUT: Mutex<(Vec<u8>, usize)> = Mutex::new((Vec::new(), 0));

#[derive(Debug)]
struct Options {
	sysfs: String,
	dump: Option<String>,
	verbose: bool,
}

enum Command {
	Run(Options),
	Help,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
	m.lock().unwrap_or_else(PoisonError::into_inner)
}

extern "C" fn on_stop_signal(_signal: libc::c_int) {
	STOP.store(true, Ordering::SeqCst);
}

fn usage(argv0: &str) {
	println!(
		"Usage: {argv0} [options]

Attaches an emulated DualSense to the local vhci-hcd, without a network (socketpair).
With the real /sys, the device appears in the host's kernel.

  --sysfs DIR         folder of vhci-hcd (default {})
  -d, --dump FILE     write the received PCM (S16_LE, 4 channels, 48 kHz)
  -v, --verbose       log control requests and UNLINKs
  -h, --help          this help",
		vhci::DEFAULT_SYSFS
	);
}

/// Value of an option: `--name=value`, or the next argument.
fn take_value<I: Iterator<Item = String>>(key: &str, inline: Option<String>, args: &mut I) -> Result<String, String> {
	inline
		.or_else(|| args.next())
		.ok_or_else(|| format!("option {key} needs a value"))
}

fn parse_args<I: Iterator<Item = String>>(mut args: I) -> Result<Command, String> {
	let mut opts = Options {
		sysfs: vhci::DEFAULT_SYSFS.to_string(),
		dump: None,
		verbose: false,
	};
	while let Some(arg) = args.next() {
		let (key, inline) = match arg.split_once('=') {
			Some((k, v)) if k.starts_with("--") => (k, Some(v.to_string())),
			_ => (arg.as_str(), None),
		};
		match key {
			"-h" | "--help" => return Ok(Command::Help),
			"-v" | "--verbose" => opts.verbose = true,
			"--sysfs" => opts.sysfs = take_value(key, inline, &mut args)?,
			"-d" | "--dump" => opts.dump = Some(take_value(key, inline, &mut args)?),
			_ if arg.starts_with("-d") && !arg.starts_with("--") => opts.dump = Some(arg[2..].to_string()),
			_ => return Err(format!("unknown option: {arg}")),
		}
	}
	Ok(Command::Run(opts))
}

/// Logs an output report (0x02 decoded), once per change, as the C++ tool does.
fn log_output_report(r: &[u8]) {
	let Some(&first) = r.first() else {
		return;
	};
	let mut last = locked(&LAST_OUTPUT);
	if last.0 == r {
		last.1 += 1;
		return;
	}
	let same = last.1;
	*last = (r.to_vec(), 0);
	drop(last);

	let hex: String = r.iter().map(|b| format!("{b:02x}")).collect();
	if r.len() >= 23 && first == 0x02 {
		// Offsets include the report id byte: 1-2 flags, 3-4 rumble, 11 right trigger mode, 22 left trigger mode.
		eprintln!(
			"hid: output (after {same} identical) flags {:02x} {:02x} rumble R {:3} L {:3} | trigger R mode {:02x} L mode {:02x} | {hex}",
			r[1], r[2], r[3], r[4], r[11], r[22]
		);
	} else {
		eprintln!("hid: output 0x{first:02x} {} bytes | {hex}", r.len());
	}
}

fn device() -> Arc<DualSenseDevice> {
	Arc::new(DualSenseDevice::new(
		DeviceConfig::default(),
		Callbacks {
			output_report: Some(Box::new(|r: &[u8]| log_output_report(r))),
			feature_set: Some(Box::new(|r: &[u8]| {
				eprintln!(
					"hid: SET_REPORT(feature 0x{:02x}) {} bytes",
					r.first().copied().unwrap_or(0),
					r.len()
				);
			})),
			interface_changed: Some(Box::new(|intf: u8, alt: u8| {
				let name = if intf == ds::AUDIO_OUT_INTERFACE {
					"output (speaker + haptics)"
				} else {
					"input (microphone)"
				};
				let state = if alt != 0 { "open" } else { "closed" };
				eprintln!("audio: stream {name} {state}");
			})),
		},
	))
}

fn run(opts: &Options) -> Result<(), String> {
	let dump = match &opts.dump {
		Some(path) => {
			let file = File::create(path).map_err(|e| format!("cannot open {path}: {e}"))?;
			Some(Arc::new(Mutex::new(BufWriter::new(file))))
		},
		None => None,
	};

	// SAFETY: on_stop_signal only stores to an atomic, which is async-signal-safe.
	unsafe {
		let handler = on_stop_signal as *const () as libc::sighandler_t;
		libc::signal(libc::SIGINT, handler);
		libc::signal(libc::SIGTERM, handler);
	}

	let session_callbacks = SessionCallbacks {
		audio_out: dump.as_ref().map(|d| {
			let d = Arc::clone(d);
			Box::new(move |pcm: &[u8]| {
				let _ = locked(&d).write_all(pcm);
			}) as Box<dyn Fn(&[u8]) + Send + Sync>
		}),
		closed: Some(Box::new(|| {
			eprintln!("ds5-usbip-local: the kernel closed the session");
		})),
	};
	let log: ds5_usbip::LogFn = Some(Box::new(|msg: &str| eprintln!("{msg}")));
	let verbose: Option<VerboseFn> = if opts.verbose { Some(Box::new(|| true)) } else { None };

	let attachment = LocalAttachment::attach_with(device(), session_callbacks, log, &opts.sysfs, verbose, &mut |_| {})
		.map_err(|e| e.to_string())?;
	eprintln!(
		"ds5-usbip-local: DualSense plugged into port {} ({})",
		attachment.port(),
		opts.sysfs
	);

	while !STOP.load(Ordering::SeqCst) {
		thread::sleep(Duration::from_millis(100));
	}
	// Stops the session, then detaches the port.
	drop(attachment);
	if let Some(d) = &dump {
		let _: io::Result<()> = locked(d).flush();
	}
	Ok(())
}

fn main() -> ExitCode {
	let mut argv = std::env::args();
	let argv0 = argv.next().unwrap_or_else(|| "ds5-usbip-local".to_string());
	match parse_args(argv) {
		Ok(Command::Help) => {
			usage(&argv0);
			ExitCode::SUCCESS
		},
		Ok(Command::Run(opts)) => match run(&opts) {
			Ok(()) => ExitCode::SUCCESS,
			Err(msg) => {
				eprintln!("{msg}");
				ExitCode::from(1)
			},
		},
		Err(msg) => {
			eprintln!("{msg}");
			usage(&argv0);
			ExitCode::from(2)
		},
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn parse(args: &[&str]) -> Result<Command, String> {
		parse_args(args.iter().map(|s| s.to_string()))
	}

	fn run_opts(args: &[&str]) -> Options {
		match parse(args) {
			Ok(Command::Run(o)) => o,
			_ => panic!("expected options for {args:?}"),
		}
	}

	#[test]
	fn defaults() {
		let o = run_opts(&[]);
		assert_eq!(o.sysfs, vhci::DEFAULT_SYSFS);
		assert!(o.dump.is_none() && !o.verbose);
	}

	#[test]
	fn all_forms_of_options() {
		let o = run_opts(&["--sysfs", "/tmp/x", "-d", "out.pcm", "-v"]);
		assert_eq!(
			(o.sysfs.as_str(), o.dump.as_deref(), o.verbose),
			("/tmp/x", Some("out.pcm"), true)
		);
		let o = run_opts(&["--sysfs=/tmp/y", "--dump=a.raw", "--verbose"]);
		assert_eq!((o.sysfs.as_str(), o.dump.as_deref()), ("/tmp/y", Some("a.raw")));
		let o = run_opts(&["-dfile.raw"]);
		assert_eq!(o.dump.as_deref(), Some("file.raw"));
	}

	#[test]
	fn help_and_errors() {
		assert!(matches!(parse(&["-h"]), Ok(Command::Help)));
		assert!(parse(&["--bogus"]).is_err());
		assert!(parse(&["--sysfs"]).is_err(), "missing value");
		assert!(
			parse(&["--haptics-to", "1.2.3.4:5"]).is_err(),
			"RTP options are not supported"
		);
	}
}
