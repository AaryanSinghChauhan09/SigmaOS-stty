//! stty — change and print terminal line settings.
//!
//! Faithful port of GNU coreutils 9.4 `stty.c`: mode/control tables,
//! combination settings (sane/raw/cooked/cbreak/ek/dec/crt/parity/nl/
//! tabs/lcase/pass8/litout/decctlq), -a/-g/changed display formats,
//! recoverable (-g) parse, speed tables, window-size handling, and the
//! apply_settings two-pass checking/apply flow. libc termios FFI is used
//! directly (as in SigmaOS-env/SigmaOS-printf) because GNU semantics
//! depend on the raw c_iflag/c_oflag/c_cflag/c_lflag/c_cc/c_ispeed/
//! c_ospeed/c_line fields.

use std::ffi::CString;
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;

// ------------------------------------------------------------------
// libc termios FFI
// ------------------------------------------------------------------

unsafe extern "C" {
    fn tcgetattr(fd: i32, termios: *mut libc::termios) -> i32;
    fn tcsetattr(fd: i32, action: i32, termios: *const libc::termios) -> i32;
    fn cfgetispeed(t: *const libc::termios) -> libc::speed_t;
    fn cfgetospeed(t: *const libc::termios) -> libc::speed_t;
    fn cfsetispeed(t: *mut libc::termios, speed: libc::speed_t) -> i32;
    fn cfsetospeed(t: *mut libc::termios, speed: libc::speed_t) -> i32;
    fn ioctl(fd: i32, request: u64, arg: *mut libc::c_void) -> i32;
    fn open(path: *const libc::c_char, flags: i32, ...) -> i32;
    fn dup2(oldfd: i32, newfd: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

const TCSANOW: i32 = 0;
const TCSADRAIN: i32 = 1;
const O_RDONLY: i32 = 0;
const O_NONBLOCK: i32 = 0o4000;
const F_GETFL: i32 = 3;
const F_SETFL: i32 = 4;
const TIOCGWINSZ: u64 = 0x5413;
const TIOCSWINSZ: u64 = 0x5414;

fn errno() -> i32 {
    io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn err_str(e: i32) -> String {
    unsafe {
        let p = libc::strerror(e);
        if p.is_null() {
            return format!("Unknown error {e}");
        }
        std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// Zeroed termios for the checking pass (unsafe kept inside lib).
pub fn zeroed_mode() -> Mode {
    unsafe { std::mem::zeroed() }
}

/// program_name = argv[0] verbatim (GNU set_program_name).
pub fn progname() -> String {
    std::env::args_os()
        .next()
        .map(|a| String::from_utf8_lossy(a.as_os_str().as_bytes()).into_owned())
        .unwrap_or_else(|| "stty".to_string())
}

/// error(status, errno, fmt): "{prog}: {msg}" + optional ": {err}".
pub fn error_msg(msg: &str, err: Option<i32>) -> String {
    match err {
        Some(e) if e != 0 => format!("{}: {}: {}", progname(), msg, err_str(e)),
        _ => format!("{}: {}", progname(), msg),
    }
}

/// usage(EXIT_FAILURE): error + Try-help line.
pub fn usage_fail_msg(msg: &str) -> String {
    format!(
        "{}\nTry '{} --help' for more information.",
        error_msg(msg, None),
        progname()
    )
}

/// quotef: shell_escape (quote only when needed).
pub fn quotef(s: &[u8]) -> String {
    let needs = s.iter().any(|&b| {
        !(b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'_' | b'-' | b'.' | b'/' | b':' | b'@' | b'%' | b'+' | b',' | b'='
            ))
    });
    if !needs && !s.is_empty() {
        return String::from_utf8_lossy(s).into_owned();
    }
    quoteaf(s)
}

// ------------------------------------------------------------------
// quotearg (locale / shell-escape styles) — same engine as SigmaOS-env
// ------------------------------------------------------------------

fn utf8_locale() -> bool {
    use std::sync::OnceLock;
    static CACHE: OnceLock<bool> = OnceLock::new();
    *CACHE.get_or_init(|| unsafe {
        libc::setlocale(libc::LC_ALL, b"\0".as_ptr() as *const libc::c_char);
        let cs = libc::nl_langinfo(libc::CODESET);
        if cs.is_null() {
            return false;
        }
        let s = std::ffi::CStr::from_ptr(cs).to_string_lossy();
        s.eq_ignore_ascii_case("UTF-8") || s.eq_ignore_ascii_case("UTF8")
    })
}

fn utf8_decode(b: &[u8]) -> Option<(char, usize)> {
    let b0 = *b.first()?;
    if b0 < 0x80 {
        return Some((b0 as char, 1));
    }
    let (cp, len) = if b0 & 0xe0 == 0xc0 {
        (b0 as u32 & 0x1f, 2)
    } else if b0 & 0xf0 == 0xe0 {
        (b0 as u32 & 0x0f, 3)
    } else if b0 & 0xf8 == 0xf0 {
        (b0 as u32 & 0x07, 4)
    } else if b0 & 0xfc == 0xf8 {
        (b0 as u32 & 0x03, 5)
    } else if b0 & 0xfe == 0xfc {
        (b0 as u32 & 0x01, 6)
    } else {
        return None;
    };
    if b.len() < len {
        return None;
    }
    let mut cp = cp;
    for &x in &b[1..len] {
        if x & 0xc0 != 0x80 {
            return None;
        }
        cp = (cp << 6) | (x as u32 & 0x3f);
    }
    let min = match len {
        2 => 0x80,
        3 => 0x800,
        4 => 0x10000,
        5 => 0x200000,
        _ => 0x4000000,
    };
    if cp < min || cp > 0x7fffffff || (0xd800..=0xdfff).contains(&cp) {
        return None;
    }
    char::from_u32(cp).map(|c| (c, len))
}

/// locale_quoting_style via quote(): ‘x’ in UTF-8 locales, 'x' otherwise.
pub fn quote(s: &[u8]) -> String {
    let utf8 = utf8_locale();
    let (l, r) = if utf8 {
        ('\u{2018}', '\u{2019}')
    } else {
        ('\'', '\'')
    };
    let mut out = String::new();
    out.push(l);
    let mut i = 0usize;
    while i < s.len() {
        let b = s[i];
        match b {
            0x07 => out.push_str("\\a"),
            0x08 => out.push_str("\\b"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            0x0b => out.push_str("\\v"),
            0x0c => out.push_str("\\f"),
            b'\r' => out.push_str("\\r"),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(b as char),
            _ => {
                if utf8 {
                    if let Some((ch, len)) = utf8_decode(&s[i..]) {
                        if len > 1 && !ch.is_control() {
                            out.push(ch);
                            i += len;
                            continue;
                        }
                    }
                }
                out.push_str(&format!("\\{:03o}", b));
            }
        }
        i += 1;
    }
    out.push(r);
    out
}

/// shell_escape_always_quoting_style via quoteaf().
pub fn quoteaf(s: &[u8]) -> String {
    let utf8 = utf8_locale();
    let printable = |b: u8| (0x20..=0x7e).contains(&b);
    let mut needs_ansi = false;
    let mut i = 0usize;
    while i < s.len() {
        let b = s[i];
        if printable(b) && b != b'\'' {
            i += 1;
            continue;
        }
        if utf8 && b >= 0x80 {
            if let Some((ch, len)) = utf8_decode(&s[i..]) {
                if len > 1 && !ch.is_control() {
                    i += len;
                    continue;
                }
            }
        }
        if b == b'\'' {
            i += 1;
            continue;
        }
        needs_ansi = true;
        break;
    }
    if !needs_ansi {
        let has_squote = s.contains(&b'\'');
        let has_dq_special = s
            .iter()
            .any(|&b| matches!(b, b'"' | b'$' | b'`' | b'\\' | b'!'));
        if has_squote && !has_dq_special {
            let mut out = String::from("\"");
            for &b in s {
                match b {
                    b'"' | b'$' | b'`' | b'\\' | b'!' => {
                        out.push('\\');
                        out.push(b as char);
                    }
                    _ => out.push(b as char),
                }
            }
            out.push('"');
            return out;
        }
        let mut out = String::from("'");
        for &b in s {
            if b == b'\'' {
                out.push_str("'\\''");
            } else {
                out.push(b as char);
            }
        }
        out.push('\'');
        return out;
    }
    let ansi_escape = |out: &mut String, b: u8| match b {
        0x07 => out.push_str("\\a"),
        0x08 => out.push_str("\\b"),
        b'\t' => out.push_str("\\t"),
        b'\n' => out.push_str("\\n"),
        0x0b => out.push_str("\\v"),
        0x0c => out.push_str("\\f"),
        b'\r' => out.push_str("\\r"),
        b'\\' => out.push_str("\\\\"),
        b'\'' => out.push_str("\\'"),
        _ => out.push_str(&format!("\\{:03o}", b)),
    };
    let mut out = String::new();
    let mut i = 0usize;
    while i < s.len() {
        let b = s[i];
        let simple = printable(b)
            || b == b'\''
            || (utf8
                && b >= 0x80
                && utf8_decode(&s[i..])
                    .map(|(ch, _)| !ch.is_control())
                    .unwrap_or(false));
        if simple {
            let mut j = i;
            while j < s.len() {
                let b2 = s[j];
                let ok = printable(b2)
                    || b2 == b'\''
                    || (utf8
                        && b2 >= 0x80
                        && utf8_decode(&s[j..])
                            .map(|(ch, len)| !ch.is_control() && len > 1)
                            .unwrap_or(false));
                if !ok {
                    break;
                }
                if b2 >= 0x80 && utf8_decode(&s[j..]).is_some() {
                    j += utf8_decode(&s[j..]).map(|(_, l)| l).unwrap_or(1);
                } else {
                    j += 1;
                }
            }
            if i == 0 {
                out.push('\'');
            }
            let start = i;
            i = j;
            out.push('\'');
            out.push_str(&String::from_utf8_lossy(&s[start..i]));
            out.push('\'');
            continue;
        }
        if !out.ends_with("$'") && !out.is_empty() && !out.ends_with('\'') {
            // already handled below
        }
        out.push_str("$'");
        ansi_escape(&mut out, b);
        i += 1;
        // continue ansi run until a simple char
        while i < s.len() {
            let b2 = s[i];
            let is_simple = printable(b2)
                || b2 == b'\''
                || (utf8
                    && b2 >= 0x80
                    && utf8_decode(&s[i..])
                        .map(|(ch, _)| !ch.is_control())
                        .unwrap_or(false));
            if is_simple {
                break;
            }
            ansi_escape(&mut out, b2);
            i += 1;
        }
        out.push('\'');
    }
    out
}

// ------------------------------------------------------------------
// termios helpers
// ------------------------------------------------------------------

pub type Mode = libc::termios;

/// tcgetattr on stdin. Returns (mode, errno-string) — caller prints.
pub fn get_mode() -> Result<Mode, String> {
    let mut m: Mode = unsafe { std::mem::zeroed() };
    if unsafe { tcgetattr(0, &mut m) } != 0 {
        return Err(err_str(errno()));
    }
    Ok(m)
}

fn tcsetattr_wr(action: i32, m: &Mode) -> Result<(), String> {
    if unsafe { tcsetattr(0, action, m) } != 0 {
        return Err(err_str(errno()));
    }
    Ok(())
}

fn get_winsize() -> Result<libc::winsize, String> {
    let mut w: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { ioctl(1, TIOCGWINSZ, &mut w as *mut _ as *mut libc::c_void) } != 0 {
        return Err(err_str(errno()));
    }
    Ok(w)
}

/// fd_reopen equivalent: reopen device on stdin.
/// device_name is the quotef'd operand for diagnostics.
pub fn reopen_stdin(path: &[u8], device_name: &[u8]) -> Result<(), ApplyErr> {
    let c = CString::new(path).unwrap_or_default();
    let fd = unsafe { open(c.as_ptr(), O_RDONLY | O_NONBLOCK) };
    if fd < 0 {
        return Err(ApplyErr::Fatal(format!(
            "{}: {}",
            quotef(device_name),
            err_str(errno())
        )));
    }
    if unsafe { dup2(fd, 0) } < 0 {
        let e = errno();
        unsafe { close(fd) };
        return Err(ApplyErr::Fatal(format!(
            "{}: {}",
            quotef(device_name),
            err_str(e)
        )));
    }
    unsafe { close(fd) };
    let flags = unsafe { fcntl(0, F_GETFL) };
    if flags == -1 {
        return Err(ApplyErr::Fatal(format!(
            "{}: couldn't reset non-blocking mode: {}",
            quotef(device_name),
            err_str(errno())
        )));
    }
    if unsafe { fcntl(0, F_SETFL, flags & !O_NONBLOCK) } == -1 {
        return Err(ApplyErr::Fatal(format!(
            "{}: couldn't reset non-blocking mode: {}",
            quotef(device_name),
            err_str(errno())
        )));
    }
    Ok(())
}

/// screen_columns(): TIOCGWINSZ on stdout, else $COLUMNS, else 80.
pub fn screen_columns() -> i64 {
    if let Ok(w) = get_winsize() {
        if w.ws_col > 0 {
            return w.ws_col as i64;
        }
    }
    if let Ok(v) = std::env::var("COLUMNS") {
        let (n, _, err) = xstrtol_simple(v.as_bytes(), "");
        if err == 0 && n > 0 && n <= i64::from(i32::MAX) {
            return n;
        }
    }
    80
}

// ------------------------------------------------------------------
// mode_info / control_info tables (Linux/glibc resolved)
// ------------------------------------------------------------------

const SANE_SET: u8 = 1;
const SANE_UNSET: u8 = 2;
const REV: u8 = 4;
const OMIT: u8 = 8;
const NO_SETATTR: u8 = 16;

#[derive(Clone, Copy, PartialEq)]
enum ModeType {
    Control,
    Input,
    Output,
    Local,
    Combination,
}

struct ModeInfo {
    name: &'static str,
    mtype: ModeType,
    flags: u8,
    bits: u32,
    mask: u32,
}

use libc::*;
use ModeType::*;

// Delay masks resolved for Linux (TABDLY path).
const TABDLY_V: u32 = TAB3;

static MODE_INFO: &[ModeInfo] = &[
    ModeInfo {
        name: "parenb",
        mtype: Control,
        flags: REV,
        bits: PARENB,
        mask: 0,
    },
    ModeInfo {
        name: "parodd",
        mtype: Control,
        flags: REV,
        bits: PARODD,
        mask: 0,
    },
    ModeInfo {
        name: "cmspar",
        mtype: Control,
        flags: REV,
        bits: CMSPAR,
        mask: 0,
    },
    ModeInfo {
        name: "cs5",
        mtype: Control,
        flags: 0,
        bits: CS5,
        mask: CSIZE,
    },
    ModeInfo {
        name: "cs6",
        mtype: Control,
        flags: 0,
        bits: CS6,
        mask: CSIZE,
    },
    ModeInfo {
        name: "cs7",
        mtype: Control,
        flags: 0,
        bits: CS7,
        mask: CSIZE,
    },
    ModeInfo {
        name: "cs8",
        mtype: Control,
        flags: 0,
        bits: CS8,
        mask: CSIZE,
    },
    ModeInfo {
        name: "hupcl",
        mtype: Control,
        flags: REV,
        bits: HUPCL,
        mask: 0,
    },
    ModeInfo {
        name: "hup",
        mtype: Control,
        flags: REV | OMIT,
        bits: HUPCL,
        mask: 0,
    },
    ModeInfo {
        name: "cstopb",
        mtype: Control,
        flags: REV,
        bits: CSTOPB,
        mask: 0,
    },
    ModeInfo {
        name: "cread",
        mtype: Control,
        flags: SANE_SET | REV,
        bits: CREAD,
        mask: 0,
    },
    ModeInfo {
        name: "clocal",
        mtype: Control,
        flags: REV,
        bits: CLOCAL,
        mask: 0,
    },
    ModeInfo {
        name: "crtscts",
        mtype: Control,
        flags: REV,
        bits: CRTSCTS,
        mask: 0,
    },
    ModeInfo {
        name: "ignbrk",
        mtype: Input,
        flags: SANE_UNSET | REV,
        bits: IGNBRK,
        mask: 0,
    },
    ModeInfo {
        name: "brkint",
        mtype: Input,
        flags: SANE_SET | REV,
        bits: BRKINT,
        mask: 0,
    },
    ModeInfo {
        name: "ignpar",
        mtype: Input,
        flags: REV,
        bits: IGNPAR,
        mask: 0,
    },
    ModeInfo {
        name: "parmrk",
        mtype: Input,
        flags: REV,
        bits: PARMRK,
        mask: 0,
    },
    ModeInfo {
        name: "inpck",
        mtype: Input,
        flags: REV,
        bits: INPCK,
        mask: 0,
    },
    ModeInfo {
        name: "istrip",
        mtype: Input,
        flags: REV,
        bits: ISTRIP,
        mask: 0,
    },
    ModeInfo {
        name: "inlcr",
        mtype: Input,
        flags: SANE_UNSET | REV,
        bits: INLCR,
        mask: 0,
    },
    ModeInfo {
        name: "igncr",
        mtype: Input,
        flags: SANE_UNSET | REV,
        bits: IGNCR,
        mask: 0,
    },
    ModeInfo {
        name: "icrnl",
        mtype: Input,
        flags: SANE_SET | REV,
        bits: ICRNL,
        mask: 0,
    },
    ModeInfo {
        name: "ixon",
        mtype: Input,
        flags: REV,
        bits: IXON,
        mask: 0,
    },
    ModeInfo {
        name: "ixoff",
        mtype: Input,
        flags: SANE_UNSET | REV,
        bits: IXOFF,
        mask: 0,
    },
    ModeInfo {
        name: "tandem",
        mtype: Input,
        flags: REV | OMIT,
        bits: IXOFF,
        mask: 0,
    },
    ModeInfo {
        name: "iuclc",
        mtype: Input,
        flags: SANE_UNSET | REV,
        bits: IUCLC,
        mask: 0,
    },
    ModeInfo {
        name: "ixany",
        mtype: Input,
        flags: SANE_UNSET | REV,
        bits: IXANY,
        mask: 0,
    },
    ModeInfo {
        name: "imaxbel",
        mtype: Input,
        flags: SANE_SET | REV,
        bits: IMAXBEL,
        mask: 0,
    },
    ModeInfo {
        name: "iutf8",
        mtype: Input,
        flags: SANE_UNSET | REV,
        bits: IUTF8,
        mask: 0,
    },
    ModeInfo {
        name: "opost",
        mtype: Output,
        flags: SANE_SET | REV,
        bits: OPOST,
        mask: 0,
    },
    ModeInfo {
        name: "olcuc",
        mtype: Output,
        flags: SANE_UNSET | REV,
        bits: OLCUC,
        mask: 0,
    },
    ModeInfo {
        name: "ocrnl",
        mtype: Output,
        flags: SANE_UNSET | REV,
        bits: OCRNL,
        mask: 0,
    },
    ModeInfo {
        name: "onlcr",
        mtype: Output,
        flags: SANE_SET | REV,
        bits: ONLCR,
        mask: 0,
    },
    ModeInfo {
        name: "onocr",
        mtype: Output,
        flags: SANE_UNSET | REV,
        bits: ONOCR,
        mask: 0,
    },
    ModeInfo {
        name: "onlret",
        mtype: Output,
        flags: SANE_UNSET | REV,
        bits: ONLRET,
        mask: 0,
    },
    ModeInfo {
        name: "ofill",
        mtype: Output,
        flags: SANE_UNSET | REV,
        bits: OFILL,
        mask: 0,
    },
    ModeInfo {
        name: "ofdel",
        mtype: Output,
        flags: SANE_UNSET | REV,
        bits: OFDEL,
        mask: 0,
    },
    ModeInfo {
        name: "nl1",
        mtype: Output,
        flags: SANE_UNSET,
        bits: NL1,
        mask: NLDLY,
    },
    ModeInfo {
        name: "nl0",
        mtype: Output,
        flags: SANE_SET,
        bits: NL0,
        mask: NLDLY,
    },
    ModeInfo {
        name: "cr3",
        mtype: Output,
        flags: SANE_UNSET,
        bits: CR3,
        mask: CRDLY,
    },
    ModeInfo {
        name: "cr2",
        mtype: Output,
        flags: SANE_UNSET,
        bits: CR2,
        mask: CRDLY,
    },
    ModeInfo {
        name: "cr1",
        mtype: Output,
        flags: SANE_UNSET,
        bits: CR1,
        mask: CRDLY,
    },
    ModeInfo {
        name: "cr0",
        mtype: Output,
        flags: SANE_SET,
        bits: CR0,
        mask: CRDLY,
    },
    ModeInfo {
        name: "tab3",
        mtype: Output,
        flags: SANE_UNSET,
        bits: TAB3,
        mask: TABDLY_V,
    },
    ModeInfo {
        name: "tab2",
        mtype: Output,
        flags: SANE_UNSET,
        bits: TAB2,
        mask: TABDLY_V,
    },
    ModeInfo {
        name: "tab1",
        mtype: Output,
        flags: SANE_UNSET,
        bits: TAB1,
        mask: TABDLY_V,
    },
    ModeInfo {
        name: "tab0",
        mtype: Output,
        flags: SANE_SET,
        bits: TAB0,
        mask: TABDLY_V,
    },
    ModeInfo {
        name: "bs1",
        mtype: Output,
        flags: SANE_UNSET,
        bits: BS1,
        mask: BSDLY,
    },
    ModeInfo {
        name: "bs0",
        mtype: Output,
        flags: SANE_SET,
        bits: BS0,
        mask: BSDLY,
    },
    ModeInfo {
        name: "vt1",
        mtype: Output,
        flags: SANE_UNSET,
        bits: VT1,
        mask: VTDLY,
    },
    ModeInfo {
        name: "vt0",
        mtype: Output,
        flags: SANE_SET,
        bits: VT0,
        mask: VTDLY,
    },
    ModeInfo {
        name: "ff1",
        mtype: Output,
        flags: SANE_UNSET,
        bits: FF1,
        mask: FFDLY,
    },
    ModeInfo {
        name: "ff0",
        mtype: Output,
        flags: SANE_SET,
        bits: FF0,
        mask: FFDLY,
    },
    ModeInfo {
        name: "isig",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: ISIG,
        mask: 0,
    },
    ModeInfo {
        name: "icanon",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: ICANON,
        mask: 0,
    },
    ModeInfo {
        name: "iexten",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: IEXTEN,
        mask: 0,
    },
    ModeInfo {
        name: "echo",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: ECHO,
        mask: 0,
    },
    ModeInfo {
        name: "echoe",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: ECHOE,
        mask: 0,
    },
    ModeInfo {
        name: "crterase",
        mtype: Local,
        flags: REV | OMIT,
        bits: ECHOE,
        mask: 0,
    },
    ModeInfo {
        name: "echok",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: ECHOK,
        mask: 0,
    },
    ModeInfo {
        name: "echonl",
        mtype: Local,
        flags: SANE_UNSET | REV,
        bits: ECHONL,
        mask: 0,
    },
    ModeInfo {
        name: "noflsh",
        mtype: Local,
        flags: SANE_UNSET | REV,
        bits: NOFLSH,
        mask: 0,
    },
    ModeInfo {
        name: "xcase",
        mtype: Local,
        flags: SANE_UNSET | REV,
        bits: XCASE,
        mask: 0,
    },
    ModeInfo {
        name: "tostop",
        mtype: Local,
        flags: SANE_UNSET | REV,
        bits: TOSTOP,
        mask: 0,
    },
    ModeInfo {
        name: "echoprt",
        mtype: Local,
        flags: SANE_UNSET | REV,
        bits: ECHOPRT,
        mask: 0,
    },
    ModeInfo {
        name: "prterase",
        mtype: Local,
        flags: REV | OMIT,
        bits: ECHOPRT,
        mask: 0,
    },
    ModeInfo {
        name: "echoctl",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: ECHOCTL,
        mask: 0,
    },
    ModeInfo {
        name: "ctlecho",
        mtype: Local,
        flags: REV | OMIT,
        bits: ECHOCTL,
        mask: 0,
    },
    ModeInfo {
        name: "echoke",
        mtype: Local,
        flags: SANE_SET | REV,
        bits: ECHOKE,
        mask: 0,
    },
    ModeInfo {
        name: "crtkill",
        mtype: Local,
        flags: REV | OMIT,
        bits: ECHOKE,
        mask: 0,
    },
    ModeInfo {
        name: "flusho",
        mtype: Local,
        flags: SANE_UNSET | REV,
        bits: FLUSHO,
        mask: 0,
    },
    ModeInfo {
        name: "extproc",
        mtype: Local,
        flags: SANE_UNSET | REV,
        bits: EXTPROC,
        mask: 0,
    },
    ModeInfo {
        name: "evenp",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "parity",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "oddp",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "nl",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "ek",
        mtype: Combination,
        flags: OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "sane",
        mtype: Combination,
        flags: OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "cooked",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "raw",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "pass8",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "litout",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "cbreak",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "decctlq",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "tabs",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "lcase",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "LCASE",
        mtype: Combination,
        flags: REV | OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "crt",
        mtype: Combination,
        flags: OMIT,
        bits: 0,
        mask: 0,
    },
    ModeInfo {
        name: "dec",
        mtype: Combination,
        flags: OMIT,
        bits: 0,
        mask: 0,
    },
];

struct ControlInfo {
    name: &'static str,
    saneval: u8,
    offset: usize,
}

// c_cc indices on Linux/glibc.
const VINTR: usize = 0;
const VQUIT: usize = 1;
const VERASE: usize = 2;
const VKILL: usize = 3;
const VEOF: usize = 4;
const VTIME: usize = 5;
const VMIN: usize = 6;
const VSWTC: usize = 7;
const VSTART: usize = 8;
const VSTOP: usize = 9;
const VSUSP: usize = 10;
const VEOL: usize = 11;
const VREPRINT: usize = 12;
const VDISCARD: usize = 13;
const VWERASE: usize = 14;
const VLNEXT: usize = 15;
const VEOL2: usize = 16;
const NCCS: usize = 32;
const VDISABLE: u8 = 0;

const fn control(c: u8) -> u8 {
    c & 0x1f
}

static CONTROL_INFO: &[ControlInfo] = &[
    ControlInfo {
        name: "intr",
        saneval: control(b'c'),
        offset: VINTR,
    },
    ControlInfo {
        name: "quit",
        saneval: 28,
        offset: VQUIT,
    },
    ControlInfo {
        name: "erase",
        saneval: 127,
        offset: VERASE,
    },
    ControlInfo {
        name: "kill",
        saneval: control(b'u'),
        offset: VKILL,
    },
    ControlInfo {
        name: "eof",
        saneval: control(b'd'),
        offset: VEOF,
    },
    ControlInfo {
        name: "eol",
        saneval: VDISABLE,
        offset: VEOL,
    },
    ControlInfo {
        name: "eol2",
        saneval: VDISABLE,
        offset: VEOL2,
    },
    ControlInfo {
        name: "swtch",
        saneval: VDISABLE,
        offset: VSWTC,
    },
    ControlInfo {
        name: "start",
        saneval: control(b'q'),
        offset: VSTART,
    },
    ControlInfo {
        name: "stop",
        saneval: control(b's'),
        offset: VSTOP,
    },
    ControlInfo {
        name: "susp",
        saneval: control(b'z'),
        offset: VSUSP,
    },
    ControlInfo {
        name: "rprnt",
        saneval: control(b'r'),
        offset: VREPRINT,
    },
    ControlInfo {
        name: "werase",
        saneval: control(b'w'),
        offset: VWERASE,
    },
    ControlInfo {
        name: "lnext",
        saneval: control(b'v'),
        offset: VLNEXT,
    },
    ControlInfo {
        name: "flush",
        saneval: control(b'o'),
        offset: VDISCARD,
    },
    ControlInfo {
        name: "discard",
        saneval: control(b'o'),
        offset: VDISCARD,
    },
    ControlInfo {
        name: "min",
        saneval: 1,
        offset: VMIN,
    },
    ControlInfo {
        name: "time",
        saneval: 0,
        offset: VTIME,
    },
];

// ------------------------------------------------------------------
// speeds
// ------------------------------------------------------------------

struct SpeedMap {
    string: &'static str,
    speed: libc::speed_t,
    value: u64,
}

static SPEEDS: &[SpeedMap] = &[
    SpeedMap {
        string: "0",
        speed: B0 as libc::speed_t,
        value: 0,
    },
    SpeedMap {
        string: "50",
        speed: B50 as libc::speed_t,
        value: 50,
    },
    SpeedMap {
        string: "75",
        speed: B75 as libc::speed_t,
        value: 75,
    },
    SpeedMap {
        string: "110",
        speed: B110 as libc::speed_t,
        value: 110,
    },
    SpeedMap {
        string: "134",
        speed: B134 as libc::speed_t,
        value: 134,
    },
    SpeedMap {
        string: "134.5",
        speed: B134 as libc::speed_t,
        value: 134,
    },
    SpeedMap {
        string: "150",
        speed: B150 as libc::speed_t,
        value: 150,
    },
    SpeedMap {
        string: "200",
        speed: B200 as libc::speed_t,
        value: 200,
    },
    SpeedMap {
        string: "300",
        speed: B300 as libc::speed_t,
        value: 300,
    },
    SpeedMap {
        string: "600",
        speed: B600 as libc::speed_t,
        value: 600,
    },
    SpeedMap {
        string: "1200",
        speed: B1200 as libc::speed_t,
        value: 1200,
    },
    SpeedMap {
        string: "1800",
        speed: B1800 as libc::speed_t,
        value: 1800,
    },
    SpeedMap {
        string: "2400",
        speed: B2400 as libc::speed_t,
        value: 2400,
    },
    SpeedMap {
        string: "4800",
        speed: B4800 as libc::speed_t,
        value: 4800,
    },
    SpeedMap {
        string: "9600",
        speed: B9600 as libc::speed_t,
        value: 9600,
    },
    SpeedMap {
        string: "19200",
        speed: B19200 as libc::speed_t,
        value: 19200,
    },
    SpeedMap {
        string: "38400",
        speed: B38400 as libc::speed_t,
        value: 38400,
    },
    SpeedMap {
        string: "exta",
        speed: B19200 as libc::speed_t,
        value: 19200,
    },
    SpeedMap {
        string: "extb",
        speed: B38400 as libc::speed_t,
        value: 38400,
    },
    SpeedMap {
        string: "57600",
        speed: B57600 as libc::speed_t,
        value: 57600,
    },
    SpeedMap {
        string: "115200",
        speed: B115200 as libc::speed_t,
        value: 115200,
    },
    SpeedMap {
        string: "230400",
        speed: B230400 as libc::speed_t,
        value: 230400,
    },
    SpeedMap {
        string: "460800",
        speed: B460800 as libc::speed_t,
        value: 460800,
    },
    SpeedMap {
        string: "500000",
        speed: B500000 as libc::speed_t,
        value: 500000,
    },
    SpeedMap {
        string: "576000",
        speed: B576000 as libc::speed_t,
        value: 576000,
    },
    SpeedMap {
        string: "921600",
        speed: B921600 as libc::speed_t,
        value: 921600,
    },
    SpeedMap {
        string: "1000000",
        speed: B1000000 as libc::speed_t,
        value: 1000000,
    },
    SpeedMap {
        string: "1152000",
        speed: B1152000 as libc::speed_t,
        value: 1152000,
    },
    SpeedMap {
        string: "1500000",
        speed: B1500000 as libc::speed_t,
        value: 1500000,
    },
    SpeedMap {
        string: "2000000",
        speed: B2000000 as libc::speed_t,
        value: 2000000,
    },
    SpeedMap {
        string: "2500000",
        speed: B2500000 as libc::speed_t,
        value: 2500000,
    },
    SpeedMap {
        string: "3000000",
        speed: B3000000 as libc::speed_t,
        value: 3000000,
    },
    SpeedMap {
        string: "3500000",
        speed: B3500000 as libc::speed_t,
        value: 3500000,
    },
    SpeedMap {
        string: "4000000",
        speed: B4000000 as libc::speed_t,
        value: 4000000,
    },
];

fn baud_to_value(speed: libc::speed_t) -> u64 {
    SPEEDS
        .iter()
        .find(|s| s.speed == speed)
        .map(|s| s.value)
        .unwrap_or(0)
}

// ------------------------------------------------------------------
// globals (wrap state + last speeds, like the C statics)
// ------------------------------------------------------------------

use std::cell::RefCell;
thread_local! {
    static MAX_COL: RefCell<i64> = const { RefCell::new(0) };
    static CURRENT_COL: RefCell<i64> = const { RefCell::new(0) };
    static TCSETATTR_OPTIONS: RefCell<i32> = const { RefCell::new(TCSADRAIN) };
    static LAST_IBAUD: RefCell<i64> = const { RefCell::new(-1) };
    static LAST_OBAUD: RefCell<i64> = const { RefCell::new(-1) };
}

pub fn set_max_col(v: i64) {
    MAX_COL.with(|m| *m.borrow_mut() = v);
}
pub fn set_current_col(v: i64) {
    CURRENT_COL.with(|c| *c.borrow_mut() = v);
}
pub fn set_tcsetattr_options(v: i32) {
    TCSETATTR_OPTIONS.with(|t| *t.borrow_mut() = v);
}

// ------------------------------------------------------------------
// wrapf
// ------------------------------------------------------------------

fn wrapf(msg: &str) {
    let buflen = msg.len() as i64;
    CURRENT_COL.with(|cc| {
        let mut c = cc.borrow_mut();
        MAX_COL.with(|mc| {
            let m = *mc.borrow();
            if *c > 0 {
                if m - *c <= buflen {
                    println!();
                    *c = 0;
                } else {
                    print!(" ");
                    *c += 1;
                }
            }
        });
    });
    print!("{msg}");
    let _ = io::stdout().flush();
    CURRENT_COL.with(|cc| *cc.borrow_mut() += buflen);
}

// ------------------------------------------------------------------
// set_mode / combinations
// ------------------------------------------------------------------

fn get_flag(mtype: ModeType, mode: &mut Mode) -> Option<&mut u32> {
    match mtype {
        Control => Some(&mut mode.c_cflag),
        Input => Some(&mut mode.c_iflag),
        Output => Some(&mut mode.c_oflag),
        Local => Some(&mut mode.c_lflag),
        Combination => None,
    }
}

fn get_flag_ref(mtype: ModeType, mode: &Mode) -> Option<u32> {
    let v = match mtype {
        Control => mode.c_cflag,
        Input => mode.c_iflag,
        Output => mode.c_oflag,
        Local => mode.c_lflag,
        Combination => return None,
    };
    Some(v)
}

/// set_mode: returns false only when reversed && !REV.
fn set_mode(info: &ModeInfo, reversed: bool, mode: &mut Mode) -> bool {
    if reversed && (info.flags & REV) == 0 {
        return false;
    }
    if info.mtype != Combination {
        let flag = get_flag(info.mtype, mode).unwrap();
        if reversed {
            *flag = *flag & !info.mask & !info.bits;
        } else {
            *flag = (*flag & !info.mask) | info.bits;
        }
        return true;
    }
    // combination modes
    match info.name {
        "evenp" | "parity" => {
            if reversed {
                mode.c_cflag = (mode.c_cflag & !(PARENB) & !(CSIZE)) | CS8;
            } else {
                mode.c_cflag = (mode.c_cflag & !(PARODD) & !(CSIZE)) | PARENB | CS7;
            }
        }
        "oddp" => {
            if reversed {
                mode.c_cflag = (mode.c_cflag & !(PARENB) & !(CSIZE)) | CS8;
            } else {
                mode.c_cflag = (mode.c_cflag & !(CSIZE)) | CS7 | PARODD | PARENB;
            }
        }
        "nl" => {
            if reversed {
                mode.c_iflag = (mode.c_iflag | ICRNL) & !(INLCR) & !(IGNCR);
                let mut of = mode.c_oflag | ONLCR;
                of &= !(OCRNL);
                of &= !(ONLRET);
                mode.c_oflag = of;
            } else {
                mode.c_iflag &= !(ICRNL);
                mode.c_oflag &= !(ONLCR);
            }
        }
        "ek" => {
            mode.c_cc[VERASE] = CERASE_V;
            mode.c_cc[VKILL] = CKILL_V;
        }
        "sane" => sane_mode(mode),
        "cbreak" => {
            if reversed {
                mode.c_lflag |= ICANON;
            } else {
                mode.c_lflag &= !(ICANON);
            }
        }
        "pass8" => {
            if reversed {
                mode.c_cflag = (mode.c_cflag & !(CSIZE)) | CS7 | PARENB;
                mode.c_iflag |= ISTRIP;
            } else {
                mode.c_cflag = (mode.c_cflag & !(PARENB) & !(CSIZE)) | CS8;
                mode.c_iflag &= !(ISTRIP);
            }
        }
        "litout" => {
            if reversed {
                mode.c_cflag = (mode.c_cflag & !(CSIZE)) | CS7 | PARENB;
                mode.c_iflag |= ISTRIP;
                mode.c_oflag |= OPOST;
            } else {
                mode.c_cflag = (mode.c_cflag & !(PARENB) & !(CSIZE)) | CS8;
                mode.c_iflag &= !(ISTRIP);
                mode.c_oflag &= !(OPOST);
            }
        }
        "raw" | "cooked" => {
            let cooked = (info.name.starts_with('r') && reversed)
                || (info.name.starts_with('c') && !reversed);
            if cooked {
                mode.c_iflag |= BRKINT | IGNPAR | ISTRIP | ICRNL | IXON;
                mode.c_oflag |= OPOST;
                mode.c_lflag |= ISIG | ICANON;
                // VMIN == VEOF? no (6 vs 4); VTIME == VEOL? no (5 vs 11)
            } else {
                mode.c_iflag = 0;
                mode.c_oflag &= !(OPOST);
                mode.c_lflag &= !(ISIG | ICANON | XCASE);
                mode.c_cc[VMIN] = 1;
                mode.c_cc[VTIME] = 0;
            }
        }
        "decctlq" => {
            if reversed {
                mode.c_iflag |= IXANY;
            } else {
                mode.c_iflag &= !(IXANY);
            }
        }
        "tabs" => {
            if reversed {
                mode.c_oflag = (mode.c_oflag & !TABDLY_V) | TAB3;
            } else {
                mode.c_oflag = (mode.c_oflag & !TABDLY_V) | TAB0;
            }
        }
        "lcase" | "LCASE" => {
            if reversed {
                mode.c_lflag &= !(XCASE);
                mode.c_iflag &= !(IUCLC);
                mode.c_oflag &= !(OLCUC);
            } else {
                mode.c_lflag |= XCASE;
                mode.c_iflag |= IUCLC;
                mode.c_oflag |= OLCUC;
            }
        }
        "crt" => {
            mode.c_lflag |= ECHOE | ECHOCTL | ECHOKE;
        }
        "dec" => {
            mode.c_cc[VINTR] = 3;
            mode.c_cc[VERASE] = 127;
            mode.c_cc[VKILL] = 21;
            mode.c_lflag |= ECHOE | ECHOCTL | ECHOKE;
            mode.c_iflag &= !(IXANY);
        }
        _ => {}
    }
    true
}

const CERASE_V: u8 = 127;
const CKILL_V: u8 = control(b'u');

fn sane_mode(mode: &mut Mode) {
    for ci in CONTROL_INFO {
        if VMIN == VEOF && ci.name == "min" {
            break;
        }
        mode.c_cc[ci.offset] = ci.saneval;
    }
    for mi in MODE_INFO {
        if mi.flags & NO_SETATTR != 0 {
            continue;
        }
        if mi.flags & SANE_SET != 0 {
            let f = get_flag(mi.mtype, mode).expect("sane on combination");
            *f = (*f & !mi.mask) | mi.bits;
        } else if mi.flags & SANE_UNSET != 0 {
            let f = get_flag(mi.mtype, mode).expect("sane on combination");
            *f = *f & !mi.mask & !mi.bits;
        }
    }
}

// ------------------------------------------------------------------
// control chars / speeds / integer args
// ------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum SpeedSetting {
    Input,
    Output,
    Both,
}

fn eq_mode(m1: &Mode, m2: &Mode) -> bool {
    m1.c_iflag == m2.c_iflag
        && m1.c_oflag == m2.c_oflag
        && m1.c_cflag == m2.c_cflag
        && m1.c_lflag == m2.c_lflag
        && m1.c_line == m2.c_line
        && m1.c_cc == m2.c_cc
        && unsafe { cfgetispeed(m1) } == unsafe { cfgetispeed(m2) }
        && unsafe { cfgetospeed(m1) } == unsafe { cfgetospeed(m2) }
}

// ------------------------------------------------------------------
// xstrtol / integer_arg
// ------------------------------------------------------------------

const L_OVERFLOW: u32 = 1;
const L_INVALID_SUFFIX_CHAR: u32 = 2;

fn c_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// strtol base-0 for xnumtoumax (signed): optional ws, sign, 0x/0 prefixes.
fn strtol0(b: &[u8]) -> (i128, usize, bool) {
    let mut i = 0usize;
    while i < b.len() && c_isspace(b[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut base: u32 = 10;
    if i + 1 < b.len() && b[i] == b'0' && (b[i + 1] | 32) == b'x' {
        let mut k = i + 2;
        while k < b.len() && b[k].is_ascii_hexdigit() {
            k += 1;
        }
        if k > i + 2 {
            base = 16;
            i += 2;
        }
    } else if i < b.len() && b[i] == b'0' {
        base = 8;
    }
    let mut val: i128 = 0;
    let mut any = false;
    let mut overflow = false;
    while i < b.len() {
        let d = match (b[i] as char).to_digit(base) {
            Some(d) => d,
            None => break,
        };
        val = val * base as i128 + d as i128;
        if val > i64::MAX as i128 {
            val = i64::MAX as i128 + 1;
            overflow = true;
        }
        any = true;
        i += 1;
    }
    if !any {
        return (0, 0, false);
    }
    let v = if neg { -val } else { val };
    (v, i, overflow)
}

/// xnumtoumax(s, 0, 0, maxval, "bB", "invalid integer argument", 0).
/// Err carries (errno_for_message, quoted_arg).
fn xnumtoumax(s: &[u8], maxval: u64) -> Result<u64, (i32, String)> {
    let valid_suffixes = b"bB";
    let bad = |errno: i32| Err((errno, quote(s)));
    let (v, ptr, of) = strtol0(s);
    // strtol consumed nothing
    if ptr == 0 {
        let first = s.first().copied().unwrap_or(0);
        if s.is_empty() || !valid_suffixes.contains(&first) {
            return bad(0);
        }
        // suffix-only implies 1; fall through with tmp=1, ptr=0
    }
    if of {
        return bad(75); // EOVERFLOW "Value too large for defined data type"
    }
    if v < 0 {
        return bad(0);
    }
    let mut tmp: u64 = if ptr == 0 { 1 } else { v as u64 };
    let mut p = ptr;
    if p >= s.len() {
        if tmp > maxval {
            return bad(34); // ERANGE "Numerical result out of range"
        }
        return Ok(tmp);
    }
    let c = s[p];
    if !valid_suffixes.contains(&c) {
        return bad(0);
    }
    tmp = tmp.saturating_mul(if c == b'b' { 512 } else { 1024 });
    p += 1;
    if p < s.len() || tmp > maxval {
        return bad(if p < s.len() { 0 } else { 34 });
    }
    Ok(tmp)
}

fn invalid_int_msg(s: &[u8], errno: i32) -> String {
    let e = match errno {
        34 => "Numerical result out of range".to_string(),
        75 => "Value too large for defined data type".to_string(),
        _ => String::new(),
    };
    if e.is_empty() {
        format!("invalid integer argument: {}", quote(s))
    } else {
        format!("invalid integer argument: {}: {}", quote(s), e)
    }
}

/// integer_arg: on error print diagnostic and exit 1 (xnumtoumax dies).
fn integer_arg(s: &[u8], maxval: u64) -> u64 {
    match xnumtoumax(s, maxval) {
        Ok(v) => v,
        Err((errno, _)) => {
            eprintln!("{}", error_msg(&invalid_int_msg(s, errno), None));
            std::process::exit(1);
        }
    }
}

/// strtol for screen_columns $COLUMNS: base 0, no suffixes, full string.
fn xstrtol_simple(b: &[u8], _suffixes: &str) -> (i64, usize, u32) {
    let (v, ptr, of) = strtol0(b);
    let mut err = 0u32;
    if of {
        err |= L_OVERFLOW;
    }
    if ptr < b.len() {
        err |= L_INVALID_SUFFIX_CHAR;
    }
    (v as i64, ptr, err)
}

// ------------------------------------------------------------------
// recoverable (-g) parse + visible + displays
// ------------------------------------------------------------------

/// visible(): printable representation of a control char.
fn visible(ch: u8) -> String {
    if ch == VDISABLE {
        return "<undef>".to_string();
    }
    let mut out = String::new();
    if ch >= 32 {
        if ch < 127 {
            out.push(ch as char);
        } else if ch == 127 {
            out.push_str("^?");
        } else {
            out.push_str("M-");
            if ch >= 128 + 32 {
                if ch < 128 + 127 {
                    out.push((ch - 128) as char);
                } else {
                    out.push_str("^?");
                }
            } else {
                out.push('^');
                out.push((ch - 128 + 64) as char);
            }
        }
    } else {
        out.push('^');
        out.push((ch + 64) as char);
    }
    out
}

// ------------------------------------------------------------------
// display
// ------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum OutputType {
    Changed,
    All,
    Recoverable,
}

fn display_speed(mode: &Mode, fancy: bool) {
    let ispeed = unsafe { cfgetispeed(mode) };
    let ospeed = unsafe { cfgetospeed(mode) };
    if ispeed == 0 || ispeed == ospeed {
        wrapf(&if fancy {
            format!("speed {} baud;", baud_to_value(ospeed))
        } else {
            format!("{}\n", baud_to_value(ospeed))
        });
    } else {
        wrapf(&if fancy {
            format!(
                "ispeed {} baud; ospeed {} baud;",
                baud_to_value(ispeed),
                baud_to_value(ospeed)
            )
        } else {
            format!("{} {}\n", baud_to_value(ispeed), baud_to_value(ospeed))
        });
    }
    if !fancy {
        set_current_col(0);
    }
}

fn display_window_size_d(fancy: bool, device_name: &[u8]) -> Result<(), ApplyErr> {
    // uses fd 0 for size queries (stdin is the tty after reopen)
    let mut w: libc::winsize = unsafe { std::mem::zeroed() };
    let r = unsafe { ioctl(0, TIOCGWINSZ, &mut w as *mut _ as *mut libc::c_void) };
    if r != 0 {
        let e = errno();
        if e != 22 {
            // EINVAL
            return Err(ApplyErr::Fatal(format!(
                "{}: {}",
                quotef(device_name),
                err_str(e)
            )));
        }
        if !fancy {
            return Err(ApplyErr::Fatal(format!(
                "{}: no size information for this device",
                quotef(device_name)
            )));
        }
    } else {
        wrapf(&if fancy {
            format!("rows {}; columns {};", w.ws_row, w.ws_col)
        } else {
            format!("{} {}\n", w.ws_row, w.ws_col)
        });
        if !fancy {
            set_current_col(0);
        }
    }
    Ok(())
}

fn set_window_size_d(rows: i64, cols: i64, device_name: &[u8]) -> Result<(), ApplyErr> {
    let mut win: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { ioctl(0, TIOCGWINSZ, &mut win as *mut _ as *mut libc::c_void) } != 0 {
        let e = errno();
        if e != 22 {
            return Err(ApplyErr::Fatal(format!(
                "{}: {}",
                quotef(device_name),
                err_str(e)
            )));
        }
    }
    if rows >= 0 {
        win.ws_row = rows as u16;
    }
    if cols >= 0 {
        win.ws_col = cols as u16;
    }
    if unsafe { ioctl(0, TIOCSWINSZ, &mut win as *mut _ as *mut libc::c_void) } != 0 {
        return Err(ApplyErr::Fatal(format!(
            "{}: {}",
            quotef(device_name),
            err_str(errno())
        )));
    }
    Ok(())
}

fn display_changed(mode: &Mode) {
    display_speed(mode, true);
    wrapf(&format!("line = {};", mode.c_line));
    println!();
    set_current_col(0);

    let mut empty_line = true;
    for ci in CONTROL_INFO.iter().take_while(|c| c.name != "min") {
        if mode.c_cc[ci.offset] == ci.saneval {
            continue;
        }
        if ci.name == "flush" {
            continue;
        }
        // VEOF == VMIN? no on Linux (4 vs 6); VSWTCH(7) != VSUSP(10)
        empty_line = false;
        wrapf(&format!("{} = {};", ci.name, visible(mode.c_cc[ci.offset])));
    }
    if mode.c_lflag & ICANON == 0 {
        wrapf(&format!(
            "min = {}; time = {};\n",
            mode.c_cc[VMIN], mode.c_cc[VTIME]
        ));
    } else if !empty_line {
        println!();
    }
    set_current_col(0);

    empty_line = true;
    let mut prev_type = Control;
    for mi in MODE_INFO {
        if mi.flags & OMIT != 0 {
            continue;
        }
        if mi.mtype != prev_type {
            if !empty_line {
                println!();
                set_current_col(0);
                empty_line = true;
            }
            prev_type = mi.mtype;
        }
        let bitsp = get_flag_ref(mi.mtype, mode).unwrap();
        let mask = if mi.mask != 0 { mi.mask } else { mi.bits };
        if bitsp & mask == mi.bits {
            if mi.flags & SANE_UNSET != 0 {
                wrapf(mi.name);
                empty_line = false;
            }
        } else if mi.flags & (SANE_SET | REV) == SANE_SET | REV {
            wrapf(&format!("-{}", mi.name));
            empty_line = false;
        }
    }
    if !empty_line {
        println!();
    }
    set_current_col(0);
}

fn display_all(mode: &Mode, device_name: &[u8]) -> Result<(), ApplyErr> {
    display_speed(mode, true);
    display_window_size_d(true, device_name)?;
    wrapf(&format!("line = {};", mode.c_line));
    println!();
    set_current_col(0);

    for ci in CONTROL_INFO.iter().take_while(|c| c.name != "min") {
        if ci.name == "flush" {
            continue;
        }
        wrapf(&format!("{} = {};", ci.name, visible(mode.c_cc[ci.offset])));
    }
    wrapf(&format!(
        "min = {}; time = {};",
        mode.c_cc[VMIN], mode.c_cc[VTIME]
    ));
    if CURRENT_COL.with(|c| *c.borrow()) != 0 {
        println!();
    }
    set_current_col(0);

    let mut prev_type = Control;
    for mi in MODE_INFO {
        if mi.flags & OMIT != 0 {
            continue;
        }
        if mi.mtype != prev_type {
            println!();
            set_current_col(0);
            prev_type = mi.mtype;
        }
        let bitsp = get_flag_ref(mi.mtype, mode).unwrap();
        let mask = if mi.mask != 0 { mi.mask } else { mi.bits };
        if bitsp & mask == mi.bits {
            wrapf(mi.name);
        } else if mi.flags & REV != 0 {
            wrapf(&format!("-{}", mi.name));
        }
    }
    println!();
    set_current_col(0);
    Ok(())
}

fn check_speed(mode: &Mode) -> Result<(), ApplyErr> {
    let ib = LAST_IBAUD.with(|l| *l.borrow());
    let ob = LAST_OBAUD.with(|l| *l.borrow());
    if ib != -1 && ob != -1 {
        let ispeed = unsafe { cfgetispeed(mode) } as i64;
        let ospeed = unsafe { cfgetospeed(mode) } as i64;
        if ispeed != ib || ospeed != ob {
            return Err(ApplyErr::Fatal(format!(
                "asymmetric input ({}), output ({}) speeds not supported",
                baud_to_value(ib as libc::speed_t),
                baud_to_value(ob as libc::speed_t)
            )));
        }
    }
    Ok(())
}

fn display_recoverable(mode: &Mode) {
    print!(
        "{:x}:{:x}:{:x}:{:x}",
        mode.c_iflag, mode.c_oflag, mode.c_cflag, mode.c_lflag
    );
    for cc in mode.c_cc.iter().take(NCCS) {
        print!(":{cc:x}");
    }
    println!();
}

pub fn display_settings(ot: OutputType, mode: &Mode, device_name: &[u8]) -> Result<(), ApplyErr> {
    match ot {
        OutputType::Changed => display_changed(mode),
        OutputType::All => display_all(mode, device_name)?,
        OutputType::Recoverable => display_recoverable(mode),
    }
    Ok(())
}

// ------------------------------------------------------------------
// apply_settings
// ------------------------------------------------------------------

/// Fatal vs usage-fatal apply errors.
pub enum ApplyErr {
    /// error(EXIT_FAILURE, ...) — "{prog}: {msg}", exit 1.
    Fatal(String),
    /// usage(EXIT_FAILURE) — msg + Try-help, exit 1.
    Usage(String),
}

impl ApplyErr {
    /// Full diagnostic text (without trailing newline).
    pub fn render(&self) -> String {
        match self {
            ApplyErr::Fatal(m) => error_msg(m, None),
            ApplyErr::Usage(m) => usage_fail_msg(m),
        }
    }
}

fn streq(a: &[u8], b: &str) -> bool {
    a == b.as_bytes()
}

/// set_control_char with byte arg.
fn set_control_char_b(info: &ControlInfo, arg: &[u8], mode: &mut Mode) {
    let value: u64 = if info.name == "min" || info.name == "time" {
        integer_arg(arg, u8::MAX as u64)
    } else if arg.len() <= 1 {
        arg.first().copied().unwrap_or(0) as u64
    } else if arg == b"^-" || arg == b"undef" {
        VDISABLE as u64
    } else if arg[0] == b'^' {
        if arg[1] == b'?' {
            127
        } else {
            (arg[1] & !0o140) as u64 & 0xff
        }
    } else {
        integer_arg(arg, u8::MAX as u64)
    };
    mode.c_cc[info.offset] = value as u8;
}

fn set_speed_b(stype: SpeedSetting, arg: &[u8], mode: &mut Mode) -> Result<(), ApplyErr> {
    let baud = SPEEDS
        .iter()
        .find(|s| s.string.as_bytes() == arg)
        .map(|s| s.speed)
        .expect("validated");
    if stype == SpeedSetting::Input || stype == SpeedSetting::Both {
        LAST_IBAUD.with(|l| *l.borrow_mut() = baud as i64);
        if unsafe { cfsetispeed(mode, baud) } != 0 {
            return Err(ApplyErr::Fatal(format!(
                "unsupported ispeed {}",
                quoteaf(arg)
            )));
        }
    }
    if stype == SpeedSetting::Output || stype == SpeedSetting::Both {
        LAST_OBAUD.with(|l| *l.borrow_mut() = baud as i64);
        if unsafe { cfsetospeed(mode, baud) } != 0 {
            return Err(ApplyErr::Fatal(format!(
                "unsupported ospeed {}",
                quoteaf(arg)
            )));
        }
    }
    Ok(())
}

fn recover_mode_b(arg: &[u8], mode: &mut Mode) -> bool {
    // hex fields separated by ':'; flags then NCCS cc bytes
    let mut pos = 0usize;
    let parse_hex = |s: &[u8], pos: &mut usize, delim: u8| -> Option<u64> {
        let mut val: u64 = 0;
        let mut any = false;
        while *pos < s.len() {
            let d = match (s[*pos] as char).to_digit(16) {
                Some(d) => d,
                None => break,
            };
            val = val.checked_mul(16)?.checked_add(d as u64)?;
            any = true;
            *pos += 1;
        }
        if !any {
            return None;
        }
        if *pos < s.len() {
            if delim == 0 || s[*pos] != delim {
                return None;
            }
            *pos += 1;
        } else if delim != 0 {
            return None;
        }
        Some(val)
    };
    let mut flags = [0u64; 4];
    for f in flags.iter_mut() {
        match parse_hex(arg, &mut pos, b':') {
            Some(v) => *f = v,
            None => return false,
        }
    }
    mode.c_iflag = flags[0] as u32;
    mode.c_oflag = flags[1] as u32;
    mode.c_cflag = flags[2] as u32;
    mode.c_lflag = flags[3] as u32;
    for (i, cc) in mode.c_cc.iter_mut().enumerate().take(NCCS) {
        let delim = if i < NCCS - 1 { b':' } else { 0 };
        match parse_hex(arg, &mut pos, delim) {
            Some(v) => *cc = v as u8,
            None => return false,
        }
    }
    pos == arg.len()
}

/// check_argument: missing argument to %s → usage failure.
/// Looks at the RAW next argv slot (consumed options count as missing).
fn check_argument(argv: &[Option<Vec<u8>>], k: usize) -> bool {
    k + 1 >= argv.len() || argv[k + 1].is_none()
}

/// Apply settings; checking=true validates only.
/// `argv` is the full argument vector with consumed option slots as None
/// (argv[0] is the program name).  Iterates like C's settings[k] loop.
pub fn apply_settings(
    checking: bool,
    device_name: &[u8],
    argv: &[Option<Vec<u8>>],
    mode: &mut Mode,
    require_set_attr: &mut bool,
) -> Result<(), ApplyErr> {
    let mut k = 1usize; // argv index, like C
    while k < argv.len() {
        let Some(arg0o) = &argv[k] else {
            k += 1;
            continue;
        };
        let arg0 = arg0o.clone();
        let mut arg: &[u8] = &arg0;
        let mut reversed = false;
        if arg.first() == Some(&b'-') {
            arg = &arg[1..];
            reversed = true;
        }
        if streq(arg, "drain") {
            set_tcsetattr_options(if reversed { TCSANOW } else { TCSADRAIN });
            k += 1;
            continue;
        }
        let mut match_found = false;
        let mut not_set_attr = false;
        if let Some(mi) = MODE_INFO.iter().find(|m| m.name.as_bytes() == arg) {
            if mi.flags & NO_SETATTR == 0 {
                match_found = set_mode(mi, reversed, mode);
                *require_set_attr = true;
            } else {
                match_found = true;
                not_set_attr = true;
            }
        }
        if !match_found && reversed {
            return Err(ApplyErr::Usage(format!(
                "invalid argument {}",
                quote(&arg0)
            )));
        }
        if !match_found {
            if let Some(ci) = CONTROL_INFO.iter().find(|c| c.name.as_bytes() == arg) {
                if check_argument(argv, k) {
                    return Err(ApplyErr::Usage(format!(
                        "missing argument to {}",
                        quote(arg)
                    )));
                }
                match_found = true;
                k += 1;
                set_control_char_b(ci, argv[k].as_ref().unwrap(), mode);
                *require_set_attr = true;
            }
        }
        if !match_found || not_set_attr {
            if streq(arg, "ispeed") {
                if check_argument(argv, k) {
                    return Err(ApplyErr::Usage(format!(
                        "missing argument to {}",
                        quote(arg)
                    )));
                }
                k += 1;
                let v = argv[k].as_ref().unwrap();
                if !SPEEDS.iter().any(|s| s.string.as_bytes() == v) {
                    return Err(ApplyErr::Usage(format!("invalid ispeed {}", quote(v))));
                }
                set_speed_b(SpeedSetting::Input, v, mode)?;
                if checking {
                    k += 1;
                    continue;
                }
                *require_set_attr = true;
            } else if streq(arg, "ospeed") {
                if check_argument(argv, k) {
                    return Err(ApplyErr::Usage(format!(
                        "missing argument to {}",
                        quote(arg)
                    )));
                }
                k += 1;
                let v = argv[k].as_ref().unwrap();
                if !SPEEDS.iter().any(|s| s.string.as_bytes() == v) {
                    return Err(ApplyErr::Usage(format!("invalid ospeed {}", quote(v))));
                }
                set_speed_b(SpeedSetting::Output, v, mode)?;
                if checking {
                    k += 1;
                    continue;
                }
                *require_set_attr = true;
            } else if streq(arg, "rows") {
                if check_argument(argv, k) {
                    return Err(ApplyErr::Usage(format!(
                        "missing argument to {}",
                        quote(arg)
                    )));
                }
                k += 1;
                if checking {
                    k += 1;
                    continue;
                }
                let v = integer_arg(argv[k].as_ref().unwrap(), i32::MAX as u64) as i64;
                set_window_size_d(v, -1, device_name)?;
            } else if streq(arg, "cols") || streq(arg, "columns") {
                if check_argument(argv, k) {
                    return Err(ApplyErr::Usage(format!(
                        "missing argument to {}",
                        quote(arg)
                    )));
                }
                k += 1;
                if checking {
                    k += 1;
                    continue;
                }
                let v = integer_arg(argv[k].as_ref().unwrap(), i32::MAX as u64) as i64;
                set_window_size_d(-1, v, device_name)?;
            } else if streq(arg, "size") {
                if !checking {
                    set_max_col(screen_columns());
                    set_current_col(0);
                    display_window_size_d(false, device_name)?;
                }
            } else if streq(arg, "line") {
                if check_argument(argv, k) {
                    return Err(ApplyErr::Usage(format!(
                        "missing argument to {}",
                        quote(arg)
                    )));
                }
                k += 1;
                let vv = argv[k].as_ref().unwrap();
                let v = integer_arg(vv, u64::MAX);
                let cl = v as u8;
                mode.c_line = cl;
                if cl as u64 != v {
                    eprintln!(
                        "{}",
                        error_msg(&format!("invalid line discipline {}", quote(vv)), None)
                    );
                }
                *require_set_attr = true;
            } else if streq(arg, "speed") {
                if !checking {
                    set_max_col(screen_columns());
                    display_speed(mode, false);
                }
            } else if SPEEDS.iter().any(|s| s.string.as_bytes() == arg) {
                set_speed_b(SpeedSetting::Both, arg, mode)?;
                if checking {
                    k += 1;
                    continue;
                }
                *require_set_attr = true;
            } else {
                if !recover_mode_b(arg, mode) {
                    return Err(ApplyErr::Usage(format!(
                        "invalid argument {}",
                        quote(&arg0)
                    )));
                }
                *require_set_attr = true;
            }
        }
        k += 1;
    }
    if checking {
        check_speed(mode)?;
    }
    Ok(())
}

/// Apply settings then tcsetattr + verify (the non-checking tail of main).
pub fn commit_mode(mode: &Mode, device_name: &[u8]) -> Result<(), ApplyErr> {
    let action = TCSETATTR_OPTIONS.with(|t| *t.borrow());
    tcsetattr_wr(action, mode)
        .map_err(|e| ApplyErr::Fatal(format!("{}: {}", quotef(device_name), e)))?;
    let mut new_mode: Mode = unsafe { std::mem::zeroed() };
    if unsafe { tcgetattr(0, &mut new_mode) } != 0 {
        return Err(ApplyErr::Fatal(format!(
            "{}: {}",
            quotef(device_name),
            err_str(errno())
        )));
    }
    if !eq_mode(mode, &new_mode) {
        return Err(ApplyErr::Fatal(format!(
            "{}: unable to perform all requested operations",
            quotef(device_name)
        )));
    }
    Ok(())
}
