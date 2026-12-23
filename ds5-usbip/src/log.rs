// SPDX-License-Identifier: MIT
// Logging hook of the library: the caller decides where messages go.

/// Receives one log line, without the trailing newline.
///
/// `None` means silent: the library never writes to stdout or stderr by
/// itself.
pub type LogFn = Option<Box<dyn Fn(&str) + Send + Sync>>;
