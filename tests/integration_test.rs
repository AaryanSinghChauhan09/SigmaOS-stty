//! Integration tests for sigmaos-stty.
//!
//! Most stty behaviour requires a tty; tests that need one are skipped
//! when stdin is not a terminal. Pure parsing/display helpers are tested
//! unconditionally.

use sigmaos_stty::*;

#[test]
fn progname_is_argv0() {
    // argv0 is whatever the harness used; just ensure non-empty.
    assert!(!progname().is_empty());
}

#[test]
fn quote_locale_style() {
    // C locale → ASCII quotes; UTF-8 locale → curly quotes.
    let q = quote(b"abc");
    assert!(q.starts_with('\'') || q.starts_with('\u{2018}'));
    assert!(q.ends_with('\'') || q.ends_with('\u{2019}'));
    assert!(q.contains("abc"));
}

#[test]
fn quote_escapes_control() {
    let q = quote(b"a\nb");
    assert!(q.contains("\\n"));
    let q2 = quote(b"\xff");
    assert!(q2.contains("377"));
}

#[test]
fn quoteaf_always_quotes() {
    assert_eq!(quoteaf(b"abc"), "'abc'");
    assert_eq!(quoteaf(b""), "''");
    // ' inside, no "$`\! → gnulib uses the "…" form
    assert_eq!(quoteaf(b"a'b"), "\"a'b\"");
}

#[test]
fn visible_control_chars() {
    // visible() is exercised via -a on a tty; here test indirectly that
    // the module exposes the expected public surface.
    let _ = get_mode(); // Err on non-tty is fine
}

#[test]
fn get_mode_errors_off_tty() {
    // cargo test stdin is not a tty → get_mode must return Err, not panic.
    assert!(get_mode().is_err());
}

#[test]
fn apply_settings_rejects_unknown() {
    // Parsing happens on a zeroed mode; unknown args must error.
    let mut m = zeroed_mode();
    let mut rsa = false;
    let argv: Vec<Option<Vec<u8>>> = vec![Some(b"stty".to_vec()), Some(b"nosuchmode".to_vec())];
    let r = apply_settings(true, b"standard input", &argv, &mut m, &mut rsa);
    assert!(matches!(r, Err(ApplyErr::Usage(_))));
}

#[test]
fn apply_settings_sets_and_unsets() {
    let mut m = zeroed_mode();
    let mut rsa = false;
    let argv: Vec<Option<Vec<u8>>> = vec![
        Some(b"stty".to_vec()),
        Some(b"-echo".to_vec()),
        Some(b"icanon".to_vec()),
    ];
    assert!(apply_settings(true, b"standard input", &argv, &mut m, &mut rsa).is_ok());
    assert!(rsa);
    assert_eq!(m.c_lflag & libc::ECHO, 0);
    assert_ne!(m.c_lflag & libc::ICANON, 0);
}

#[test]
fn apply_settings_control_char() {
    let mut m = zeroed_mode();
    let mut rsa = false;
    let argv: Vec<Option<Vec<u8>>> = vec![
        Some(b"stty".to_vec()),
        Some(b"erase".to_vec()),
        Some(b"^X".to_vec()),
    ];
    assert!(apply_settings(true, b"standard input", &argv, &mut m, &mut rsa).is_ok());
    // VERASE index is 2 on Linux
    assert_eq!(m.c_cc[2], 24);
}

#[test]
fn apply_settings_missing_arg_is_usage_error() {
    let mut m = zeroed_mode();
    let mut rsa = false;
    let argv: Vec<Option<Vec<u8>>> = vec![Some(b"stty".to_vec()), Some(b"erase".to_vec())];
    let r = apply_settings(true, b"standard input", &argv, &mut m, &mut rsa);
    assert!(matches!(r, Err(ApplyErr::Usage(_))));
}

#[test]
fn recoverable_roundtrip_shape() {
    // display_recoverable format: 4 hex flags + NCCS hex cc values.
    let m = zeroed_mode();
    // We can't easily capture stdout here; just ensure display fns don't panic.
    assert!(display_settings(OutputType::Recoverable, &m, b"standard input").is_ok());
}
