#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-efivars — EFI variable inspector CLI.
//!
//! Usage:
//!   sigmaos-efivars list [dir]         # all vars
//!   sigmaos-efivars boot               # boot order + entries
//!   sigmaos-efivars secureboot         # SecureBoot state
//!   sigmaos-efivars get <name>         # dump one var
//!
//! Env SIGMAOS_EFIVARS overrides /sys/firmware/efi/efivars.

use efi_variables as lib;
use std::path::PathBuf;
use std::process::ExitCode;

fn dir() -> PathBuf {
    PathBuf::from(
        std::env::var("SIGMAOS_EFIVARS").unwrap_or_else(|_| "/sys/firmware/efi/efivars".into()),
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: sigmaos-efivars <list|boot|secureboot|get> [args]");
        return ExitCode::from(2);
    }
    let d = args.get(2).map(PathBuf::from).unwrap_or_else(dir);
    let vars = lib::scan(&d);
    if vars.is_empty() && !d.exists() {
        eprintln!("{}: not found (UEFI system?)", d.display());
        return ExitCode::FAILURE;
    }
    match args[1].as_str() {
        "list" => {
            for v in &vars {
                let gn = lib::guid_name(&v.guid).unwrap_or("");
                println!(
                    "{:<50} attrs={:#06x} {}B {}",
                    v.file,
                    v.attributes,
                    v.data.len(),
                    gn
                );
            }
            println!("{} variable(s)", vars.len());
            ExitCode::SUCCESS
        }
        "boot" => {
            let order = lib::boot_order(&vars);
            println!("BootOrder: {:?}", order);
            for v in lib::boot_entries(&vars) {
                println!(
                    "  {}: {}",
                    v.name,
                    v.boot_description().unwrap_or_else(|| "(binary)".into())
                );
            }
            ExitCode::SUCCESS
        }
        "secureboot" => match lib::secureboot_state(&vars) {
            Some(true) => {
                println!("SecureBoot: ENABLED");
                ExitCode::SUCCESS
            }
            Some(false) => {
                println!("SecureBoot: disabled");
                ExitCode::SUCCESS
            }
            None => {
                println!("SecureBoot: unknown (var missing)");
                ExitCode::FAILURE
            }
        },
        "get" => {
            let Some(name) = args.get(3) else {
                eprintln!("usage: sigmaos-efivars get <name> [dir]");
                return ExitCode::from(2);
            };
            match vars.iter().find(|v| v.name == *name) {
                Some(v) => {
                    println!("{} (attrs={:#x})", v.name, v.attributes);
                    if let Some(s) = v.utf16_string() {
                        println!("  str: {s}");
                    }
                    println!("  data: {} byte(s)", v.data.len());
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("{name}: not found");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("usage: sigmaos-efivars <list|boot|secureboot|get> [args]");
            ExitCode::from(2)
        }
    }
}
