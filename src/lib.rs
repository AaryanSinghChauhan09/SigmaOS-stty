//! stty — change and print terminal line settings.
#![forbid(unsafe_code)]

use rustix::termios::{tcgetattr, tcgetwinsize, tcsetattr, LocalModes, OptionalActions, Termios};
use std::io;

/// Get current terminal attributes for fd 0 (stdin).
pub fn get_attrs() -> io::Result<Termios> {
    let fd = std::io::stdin();
    tcgetattr(&fd).map_err(|e| io::Error::other(e.to_string()))
}

/// Get terminal window size.
pub fn get_winsize() -> io::Result<(u16, u16)> {
    let fd = std::io::stdin();
    tcgetwinsize(&fd)
        .map(|w| (w.ws_row, w.ws_col))
        .map_err(|e| io::Error::other(e.to_string()))
}

/// Apply settings to terminal attrs.
pub fn apply_setting(t: &mut Termios, setting: &str) {
    match setting {
        "echo" => t.local_modes.insert(LocalModes::ECHO),
        "-echo" => t.local_modes.remove(LocalModes::ECHO),
        "icanon" => t.local_modes.insert(LocalModes::ICANON),
        "-icanon" => t.local_modes.remove(LocalModes::ICANON),
        "isig" => t.local_modes.insert(LocalModes::ISIG),
        "-isig" => t.local_modes.remove(LocalModes::ISIG),
        _ => {}
    }
}

/// Set attrs on stdin.
pub fn set_attrs(t: &Termios) -> io::Result<()> {
    let fd = std::io::stdin();
    tcsetattr(&fd, OptionalActions::Now, t).map_err(|e| io::Error::other(e.to_string()))
}

/// Format terminal settings in stty style.
pub fn format_settings(t: &Termios) -> String {
    let mut parts = Vec::new();
    parts.push(format!("speed {} baud;", t.input_speed()));
    parts.push(if t.local_modes.contains(LocalModes::ICANON) {
        "icanon;".to_string()
    } else {
        "-icanon;".to_string()
    });
    parts.push(if t.local_modes.contains(LocalModes::ECHO) {
        "echo;".to_string()
    } else {
        "-echo;".to_string()
    });
    if let Ok((r, c)) = get_winsize() {
        parts.push(format!("rows {r}; columns {c};"));
    }
    parts.join(" ")
}
