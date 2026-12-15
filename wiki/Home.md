# SigmaOS-stty

`SigmaOS-stty` is a byte-faithful Rust port of the `stty(1)` command
from GNU coreutils 9.4: it prints or changes terminal line settings,
supporting the full mode/speed surface, `-a`/`-g` output styles,
combination modes, and `-F` device selection.

## What it does

`stty [-F DEVICE] [SETTING]...` / `stty -a` / `stty -g`

Supported surface:

- **Mode tables** — complete `mode_info`/`control_info` port:
  control modes (parenb, parodd, cmspar, cs5–cs8, hupcl, cstopb,
  cread, clocal, crtscts), input modes (ignbrk, brkint, ignpar,
  parmrk, inpck, istrip, inlcr, igncr, icrnl, ixon, ixoff, iuclc,
  ixany, imaxbel, iutf8), output modes (opost, olcuc, onlcr,
  ocrnl, onocr, onlret, ofill, ofdel, nl1/nl0, cr1–cr3/cr0,
  tab1–tab3/tab0, bs1/bs0, vt1/vt0, ff1/ff0), local modes (isig,
  icanon, iexten, echo, echoe, echok, echonl, noflsh, xcase,
  tostop, echoctl, echoke, echoprt, flusho, exproc) with correct
  REV/NOARGS/OMITTED flag semantics.
- **Combination modes** — sane, raw, cooked, cbreak, ek, dec, crt,
  parity, nl, tabs, lcase, pass8, litout, decctlq applied in
  stty.c order.
- **Speeds** — full B0–B4000000 table; `speed`/`ispeed`/`ospeed`
  operands with `check_speed` asymmetry diagnostics
  (`ispeed`/`ospeed`/`baud` mismatch errors).
- **Control characters** — `intr`, `quit`, `erase`, `kill`, `eof`,
  `eol`, `eol2`, `swtch`, `start`, `stop`, `susp`, `dsusp`,
  `rprnt`, `werase`, `lnext`, `discard`, `status`, `min`, `time`
  with `^c`/`undef`/`0x37`/`0177`/`127`/`^-` value parsing.
- **`-a` display** — speed, rows/cols, line discipline, all control
  chars, and mode groups wrapped via `wrapf` to `COLUMNS`
  (default 80).
- **`-g` save/restore** — `speed:iflag:oflag:cflag:lflag:cc…` hex
  round-trip; `-g` output is accepted back as settings.
- **Devices** — `-F`/`--file` via open+dup2, `-` for stdin,
  TIOCSWINSZ window-size setting.
- **Apply semantics** — check-then-apply flow, `TCSADRAIN`/
  `TCSETS`/`TCSETSW`/`TCSETSF`/`TCSAFLUSH` selection, `eq_mode`
  post-`tcsetattr` verification, "unable to perform all requested
  operations" vs errno diagnostics.
- **CLI** — getopt_long emulation with permutation, `-a`/`-g`
  mutual exclusion ("output style" errors), `--` handling, long-option
  abbreviation, hidden `-debug` long option (invoked as `---debug`),
  and GNU 9.4 `--help`/`--version` text.
- **Diagnostics** — `invalid argument ‘x’` + `Try '… --help'`,
  quotef'd device names, errno strings without Rust `(os error N)`
  suffixes.

## Verification

Differential-tested byte-identical (modulo argv[0] identity) vs
GNU stty 9.4 across ~3,500 pty-isolated cases: 202-case option
matrix, 19 state-change sequences, 3,000 randomized fuzz cases,
plus `--debug` traces, `-g` round-trips, `COLUMNS` wrapping, and
locale variants.

## Build

```sh
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
