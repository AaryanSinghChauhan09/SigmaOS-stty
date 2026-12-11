#![forbid(unsafe_code)]
use sigmaos_stty::{format_settings, get_attrs};
use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "--version") {
        println!("Usage: stty [-F DEVICE] [SETTING]...\n\nPrint or change terminal characteristics.\n\n  -F, --file=DEVICE   open and use the specified DEVICE instead of stdin\n  -a, --all           print all current settings in human-readable form\n  -g, --save          print all current settings in stty-readable form\n      --help        display this help and exit\n      --version     output version information and exit");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version") {
        println!("stty (SigmaOS) 0.1.0");
        return ExitCode::SUCCESS;
    }
    // settings mode: apply settings — minimal support for common ones
    let settings: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    if !settings.is_empty() {
        // apply: support echo, -echo, icanon, -icanon, rows N, cols N
        match get_attrs() {
            Ok(mut t) => {
                for s in &settings {
                    sigmaos_stty::apply_setting(&mut t, s);
                }
                let _ = sigmaos_stty::set_attrs(&t);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("stty: 'standard input': {e}");
                ExitCode::from(1)
            }
        }
    } else {
        match get_attrs() {
            Ok(t) => {
                println!("{}", format_settings(&t));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("stty: 'standard input': {e}");
                ExitCode::from(1)
            }
        }
    }
}
