//! stty — faithful GNU coreutils 9.4 port.
#![forbid(unsafe_code)]

use sigmaos_stty::*;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;

const VERSION: &str = "stty (GNU coreutils) 9.4\n\
Copyright (C) 2023 Free Software Foundation, Inc.\n\
License GPLv3+: GNU GPL version 3 or later <https://gnu.org/licenses/gpl.html>.\n\
This is free software: you are free to change and redistribute it.\n\
There is NO WARRANTY, to the extent permitted by law.\n\
\n\
Written by David MacKenzie.\n";

const HELP: &str = r#"Usage: @PROG@ [-F DEVICE | --file=DEVICE] [SETTING]...
  or:  @PROG@ [-F DEVICE | --file=DEVICE] [-a|--all]
  or:  @PROG@ [-F DEVICE | --file=DEVICE] [-g|--save]
Print or change terminal characteristics.

Mandatory arguments to long options are mandatory for short options too.
  -a, --all          print all current settings in human-readable form
  -g, --save         print all current settings in a stty-readable form
  -F, --file=DEVICE  open and use the specified DEVICE instead of stdin
      --help        display this help and exit
      --version     output version information and exit

Optional - before SETTING indicates negation.  An * marks non-POSIX
settings.  The underlying system defines which settings are available.

Special characters:
 * discard CHAR  CHAR will toggle discarding of output
   eof CHAR      CHAR will send an end of file (terminate the input)
   eol CHAR      CHAR will end the line
 * eol2 CHAR     alternate CHAR for ending the line
   erase CHAR    CHAR will erase the last character typed
   intr CHAR     CHAR will send an interrupt signal
   kill CHAR     CHAR will erase the current line
 * lnext CHAR    CHAR will enter the next character quoted
   quit CHAR     CHAR will send a quit signal
 * rprnt CHAR    CHAR will redraw the current line
   start CHAR    CHAR will restart the output after stopping it
   stop CHAR     CHAR will stop the output
   susp CHAR     CHAR will send a terminal stop signal
 * swtch CHAR    CHAR will switch to a different shell layer
 * werase CHAR   CHAR will erase the last word typed

Special settings:
   N             set the input and output speeds to N bauds
 * cols N        tell the kernel that the terminal has N columns
 * columns N     same as cols N
 * [-]drain      wait for transmission before applying settings (on by default)
   ispeed N      set the input speed to N
 * line N        use line discipline N
   min N         with -icanon, set N characters minimum for a completed read
   ospeed N      set the output speed to N
 * rows N        tell the kernel that the terminal has N rows
 * size          print the number of rows and columns according to the kernel
   speed         print the terminal speed
   time N        with -icanon, set read timeout of N tenths of a second

Control settings:
   [-]clocal     disable modem control signals
   [-]cread      allow input to be received
 * [-]crtscts    enable RTS/CTS handshaking
   csN           set character size to N bits, N in [5..8]
   [-]cstopb     use two stop bits per character (one with '-')
   [-]hup        send a hangup signal when the last process closes the tty
   [-]hupcl      same as [-]hup
   [-]parenb     generate parity bit in output and expect parity bit in input
   [-]parodd     set odd parity (or even parity with '-')
 * [-]cmspar     use "stick" (mark/space) parity

Input settings:
   [-]brkint     breaks cause an interrupt signal
   [-]icrnl      translate carriage return to newline
   [-]ignbrk     ignore break characters
   [-]igncr      ignore carriage return
   [-]ignpar     ignore characters with parity errors
 * [-]imaxbel    beep and do not flush a full input buffer on a character
   [-]inlcr      translate newline to carriage return
   [-]inpck      enable input parity checking
   [-]istrip     clear high (8th) bit of input characters
 * [-]iutf8      assume input characters are UTF-8 encoded
 * [-]iuclc      translate uppercase characters to lowercase
 * [-]ixany      let any character restart output, not only start character
   [-]ixoff      enable sending of start/stop characters
   [-]ixon       enable XON/XOFF flow control
   [-]parmrk     mark parity errors (with a 255-0-character sequence)
   [-]tandem     same as [-]ixoff

Output settings:
 * bsN           backspace delay style, N in [0..1]
 * crN           carriage return delay style, N in [0..3]
 * ffN           form feed delay style, N in [0..1]
 * nlN           newline delay style, N in [0..1]
 * [-]ocrnl      translate carriage return to newline
 * [-]ofdel      use delete characters for fill instead of NUL characters
 * [-]ofill      use fill (padding) characters instead of timing for delays
 * [-]olcuc      translate lowercase characters to uppercase
 * [-]onlcr      translate newline to carriage return-newline
 * [-]onlret     newline performs a carriage return
 * [-]onocr      do not print carriage returns in the first column
   [-]opost      postprocess output
 * tabN          horizontal tab delay style, N in [0..3]
 * tabs          same as tab0
 * -tabs         same as tab3
 * vtN           vertical tab delay style, N in [0..1]

Local settings:
   [-]crterase   echo erase characters as backspace-space-backspace
 * crtkill       kill all line by obeying the echoprt and echoe settings
 * -crtkill      kill all line by obeying the echoctl and echok settings
 * [-]ctlecho    echo control characters in hat notation ('^c')
   [-]echo       echo input characters
 * [-]echoctl    same as [-]ctlecho
   [-]echoe      same as [-]crterase
   [-]echok      echo a newline after a kill character
 * [-]echoke     same as [-]crtkill
   [-]echonl     echo newline even if not echoing other characters
 * [-]echoprt    echo erased characters backward, between '\' and '/'
 * [-]extproc    enable "LINEMODE"; useful with high latency links
 * [-]flusho     discard output
   [-]icanon     enable special characters: erase, kill, werase, rprnt
   [-]iexten     enable non-POSIX special characters
   [-]isig       enable interrupt, quit, and suspend special characters
   [-]noflsh     disable flushing after interrupt and quit special characters
 * [-]prterase   same as [-]echoprt
 * [-]tostop     stop background jobs that try to write to the terminal
 * [-]xcase      with icanon, escape with '\' for uppercase characters

Combination settings:
 * [-]LCASE      same as [-]lcase
   cbreak        same as -icanon
   -cbreak       same as icanon
   cooked        same as brkint ignpar istrip icrnl ixon opost isig
                 icanon, eof and eol characters to their default values
   -cooked       same as raw
   crt           same as echoe echoctl echoke
   dec           same as echoe echoctl echoke -ixany intr ^c erase 0177
                 kill ^u
 * [-]decctlq    same as [-]ixany
   ek            erase and kill characters to their default values
   evenp         same as parenb -parodd cs7
   -evenp        same as -parenb cs8
 * [-]lcase      same as xcase iuclc olcuc
   litout        same as -parenb -istrip -opost cs8
   -litout       same as parenb istrip opost cs7
   nl            same as -icrnl -onlcr
   -nl           same as icrnl -inlcr -igncr onlcr -ocrnl -onlret
   oddp          same as parenb parodd cs7
   -oddp         same as -parenb cs8
   [-]parity     same as [-]evenp
   pass8         same as -parenb -istrip cs8
   -pass8        same as parenb istrip cs7
   raw           same as -ignbrk -brkint -ignpar -parmrk -inpck -istrip
                 -inlcr -igncr -icrnl -ixon -ixoff -icanon -opost
                 -isig -iuclc -ixany -imaxbel -xcase min 1 time 0
   -raw          same as cooked
   sane          same as cread -ignbrk brkint -inlcr -igncr icrnl
                 icanon iexten echo echoe echok -echonl -noflsh
                 -ixoff -iutf8 -iuclc -ixany imaxbel -xcase -olcuc -ocrnl
                 opost -ofill onlcr -onocr -onlret nl0 cr0 tab0 bs0 vt0 ff0
                 isig -tostop -ofdel -echoprt echoctl echoke -extproc -flusho,
                 all special characters to their default values

Handle the tty line connected to standard input.  Without arguments,
prints baud rate, line discipline, and deviations from stty sane.  In
settings, CHAR is taken literally, or coded as in ^c, 0x37, 0177 or
127; special values ^- or undef used to disable special characters.

GNU coreutils online help: <https://www.gnu.org/software/coreutils/>
Full documentation <https://www.gnu.org/software/coreutils/stty>
or available locally via: info '(coreutils) stty invocation'
"#;

fn prog() -> String {
    std::env::args_os()
        .next()
        .map(|a| String::from_utf8_lossy(a.as_bytes()).into_owned())
        .unwrap_or_else(|| "stty".to_string())
}

fn die(e: ApplyErr) -> ! {
    eprintln!("{}", e.render());
    std::process::exit(1);
}

// ------------------------------------------------------------------
// getopt_long("-agF:") emulation — session model matching glibc's
// optind/nextchar behaviour as consumed by stty.c's argi/opti loop.
// ------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Ev {
    All,
    Save,
    File(Vec<u8>),
    Debug,
    Help,
    Version,
    /// non-option or unrecognized element survives as a setting;
    /// payload is its argv index (for the -drain/noargs check)
    Survivor(usize),
    /// end of options ("--" or end of argv)
    End,
}

struct Scanner<'a> {
    av: &'a [Vec<u8>],
    /// absolute index of next element to inspect
    next: usize,
    /// elements already consumed as options/option-args
    consumed: Vec<bool>,
    done: bool,
}

const LONGOPTS: &[(&str, u8, bool)] = &[
    // (name, kind, has_arg)  kind: 'a'=all 'g'=save 'F'=file 'd'=debug 'h'=help 'v'=version
    ("all", b'a', false),
    ("save", b'g', false),
    ("file", b'F', true),
    ("-debug", b'd', false),
    ("help", b'h', false),
    ("version", b'v', false),
];

impl<'a> Scanner<'a> {
    /// Scan one getopt "session": consecutive option elements starting at
    /// self.next.  Stops at the first non-option/'?'/"--"/end, returning
    /// that terminating event (the element itself is NOT consumed).
    fn session(&mut self) -> Vec<Ev> {
        let mut evs = Vec::new();
        loop {
            if self.done || self.next >= self.av.len() {
                self.done = true;
                evs.push(Ev::End);
                return evs;
            }
            let i = self.next;
            let e = &self.av[i];
            if e == b"--" {
                // terminator: not consumed; everything after survives too
                self.done = true;
                evs.push(Ev::End);
                return evs;
            }
            if e.first() != Some(&b'-') || e.len() == 1 {
                // non-option (incl. bare "-")
                evs.push(Ev::Survivor(i));
                self.next = i + 1;
                return evs;
            }
            if e[1] == b'-' {
                // long option
                let body = &e[2..];
                let eq = body.iter().position(|&b| b == b'=');
                let (name, inline) = match eq {
                    Some(p) => (&body[..p], Some(&body[p + 1..])),
                    None => (body, None),
                };
                let mut found: Option<&(&str, u8, bool)> = None;
                if !name.is_empty() {
                    let mut matches = LONGOPTS
                        .iter()
                        .filter(|(n, _, _)| n.as_bytes().starts_with(name));
                    if let Some(m) = matches.next() {
                        if matches.next().is_none() {
                            found = Some(m);
                        }
                    }
                }
                let Some(&(cname, kind, has_arg)) = found else {
                    // unrecognized/ambiguous/empty → '?' → survives
                    evs.push(Ev::Survivor(i));
                    self.next = i + 1;
                    return evs;
                };
                let _ = cname;
                if !has_arg && inline.is_some() {
                    // "option '--X' doesn't allow an argument" → '?'
                    evs.push(Ev::Survivor(i));
                    self.next = i + 1;
                    return evs;
                }
                let (optarg, consumed_next) = if has_arg {
                    match inline {
                        Some(v) => (Some(v.to_vec()), false),
                        None => {
                            if i + 1 < self.av.len() {
                                (Some(self.av[i + 1].clone()), true)
                            } else {
                                // missing argument → '?' → survives
                                evs.push(Ev::Survivor(i));
                                self.next = i + 1;
                                return evs;
                            }
                        }
                    }
                } else {
                    (None, false)
                };
                match kind {
                    b'a' => evs.push(Ev::All),
                    b'g' => evs.push(Ev::Save),
                    b'F' => evs.push(Ev::File(optarg.unwrap())),
                    b'd' => evs.push(Ev::Debug),
                    b'h' => evs.push(Ev::Help),
                    b'v' => evs.push(Ev::Version),
                    _ => unreachable!(),
                }
                self.consumed[i] = true;
                if consumed_next {
                    self.consumed[i + 1] = true;
                }
                self.next = i + 1 + consumed_next as usize;
            } else {
                // short option cluster
                let e = self.av[i].clone();
                let mut j = 1usize;
                let mut elem_consumed = false;
                let mut extra_consumed = false;
                while j < e.len() {
                    let c = e[j];
                    j += 1;
                    match c {
                        b'a' => evs.push(Ev::All),
                        b'g' => evs.push(Ev::Save),
                        b'F' => {
                            if j < e.len() {
                                evs.push(Ev::File(e[j..].to_vec()));
                                elem_consumed = true;
                                break;
                            } else if i + 1 < self.av.len() {
                                evs.push(Ev::File(self.av[i + 1].clone()));
                                elem_consumed = true;
                                extra_consumed = true;
                                break;
                            } else {
                                // missing arg → '?' → element survives
                                evs.push(Ev::Survivor(i));
                                self.next = i + 1;
                                return evs;
                            }
                        }
                        _ => {
                            // unrecognized → '?' → element survives,
                            // session ends (prior events in cluster kept)
                            evs.push(Ev::Survivor(i));
                            self.next = i + 1;
                            return evs;
                        }
                    }
                }
                if j >= e.len() {
                    elem_consumed = true;
                }
                if elem_consumed {
                    self.consumed[i] = true;
                    if extra_consumed {
                        self.consumed[i + 1] = true;
                    }
                    self.next = i + 1 + extra_consumed as usize;
                }
            }
        }
    }
}

fn main() {
    let p = prog();
    let args_os: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let mut av: Vec<Vec<u8>> = Vec::with_capacity(args_os.len() + 1);
    av.push(p.clone().into_bytes());
    for a in &args_os {
        av.push(a.as_os_str().as_bytes().to_vec());
    }

    let mut sc = Scanner {
        av: &av,
        next: 1,
        consumed: vec![false; av.len()],
        done: false,
    };

    let mut verbose_output = false;
    let mut recoverable_output = false;
    let mut output_all = false;
    let mut output_recoverable = false;
    let mut file_name: Option<Vec<u8>> = None;
    let mut noargs = true;

    // ---- pass 1: option scan ----
    loop {
        let evs = sc.session();
        let mut terminated = false;
        for ev in evs {
            match ev {
                Ev::All => {
                    verbose_output = true;
                    output_all = true;
                }
                Ev::Save => {
                    recoverable_output = true;
                    output_recoverable = true;
                }
                Ev::File(f) => {
                    if file_name.is_some() {
                        eprintln!("{}", error_msg("only one device may be specified", None));
                        std::process::exit(1);
                    }
                    file_name = Some(f);
                }
                Ev::Debug => {}
                Ev::Help => {
                    print!("{}", HELP.replace("@PROG@", &p));
                    let _ = std::io::stdout().flush();
                    std::process::exit(0);
                }
                Ev::Version => {
                    print!("{VERSION}");
                    let _ = std::io::stdout().flush();
                    std::process::exit(0);
                }
                Ev::Survivor(i) => {
                    let a = &sc.av[i];
                    if a != b"-drain" && a != b"drain" {
                        noargs = false;
                    }
                }
                Ev::End => terminated = true,
            }
        }
        if terminated || sc.done {
            break;
        }
    }

    // ---- mutual exclusion / modes-with-style checks ----
    if verbose_output && recoverable_output {
        eprintln!(
            "{}",
            error_msg(
                "the options for verbose and stty-readable output styles are\nmutually exclusive",
                None
            )
        );
        std::process::exit(1);
    }
    if !noargs && (verbose_output || recoverable_output) {
        eprintln!(
            "{}",
            error_msg(
                "when specifying an output style, modes may not be set",
                None
            )
        );
        std::process::exit(1);
    }

    let device_name: Vec<u8> = file_name
        .clone()
        .unwrap_or_else(|| b"standard input".to_vec());

    // argv with consumed option slots as None (like GNU's nulled argv)
    let mut settings_argv: Vec<Option<Vec<u8>>> = vec![None; av.len()];
    settings_argv[0] = Some(p.clone().into_bytes());
    for i in 1..av.len() {
        if !sc.consumed[i] {
            settings_argv[i] = Some(av[i].clone());
        }
    }

    // ---- checking pass ----
    if !noargs && !verbose_output && !recoverable_output {
        let mut check_mode: Mode = zeroed_mode();
        let mut rsa = false;
        if let Err(e) = apply_settings(
            true,
            &device_name,
            &settings_argv,
            &mut check_mode,
            &mut rsa,
        ) {
            die(e);
        }
    }

    // ---- device open ----
    if file_name.is_some() {
        if let Err(e) = reopen_stdin(&file_name.clone().unwrap(), &device_name) {
            die(e);
        }
    }

    // ---- tcgetattr ----
    let mut mode = match get_mode() {
        Ok(m) => m,
        Err(e) => {
            eprintln!(
                "{}",
                error_msg(&format!("{}: {}", quotef(&device_name), e), None)
            );
            std::process::exit(1);
        }
    };

    // ---- display modes ----
    if verbose_output || recoverable_output || noargs {
        set_max_col(screen_columns());
        set_current_col(0);
        let ot = if output_all {
            OutputType::All
        } else if output_recoverable {
            OutputType::Recoverable
        } else {
            OutputType::Changed
        };
        if let Err(e) = display_settings(ot, &mode, &device_name) {
            die(e);
        }
        std::process::exit(0);
    }

    // ---- real apply ----
    let mut require_set_attr = false;
    if let Err(e) = apply_settings(
        false,
        &device_name,
        &settings_argv,
        &mut mode,
        &mut require_set_attr,
    ) {
        die(e);
    }
    if require_set_attr {
        if let Err(e) = commit_mode(&mode, &device_name) {
            die(e);
        }
    }
}
