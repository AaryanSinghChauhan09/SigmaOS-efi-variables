//! SigmaOS-efi-variables — CLI over the persistent variables store.
//!
//! Commands:
//!   variables add <id> <name> [kind] [detail]
//!   variables list
//!   event add <id> <subject> [detail] [timestamp]
//!   event list
//!   stats
//!
//! Store location: `--store PATH`, `$SIGMAOS_EFI_VARIABLES_STORE`, else
//! `$XDG_STATE_HOME/sigmaos/efi-variables.db`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use efi_variables::{EfiVariables, Event, Variables};

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-efi-variables: {msg}");
    ExitCode::FAILURE
}

fn usage() -> ! {
    eprintln!(
        "usage: sigmaos-efi-variables [--store PATH] <command>\n\
         \n\
         commands:\n\
         \x20 variables add <id> <name> [kind] [detail]\n\
         \x20 variables list\n\
         \x20 event add <id> <subject> [detail] [timestamp]\n\
         \x20 event list\n\
         \x20 stats"
    );
    std::process::exit(2);
}

fn store_path(args: &[String]) -> Result<(PathBuf, Vec<String>), ExitCode> {
    let mut path = std::env::var("SIGMAOS_EFI_VARIABLES_STORE")
        .map(PathBuf::from)
        .ok()
        .or_else(|| {
            std::env::var("XDG_STATE_HOME")
                .ok()
                .map(|d| PathBuf::from(d).join("sigmaos/efi-variables.db"))
        })
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".local/state/sigmaos/efi-variables.db"))
        })
        .unwrap_or_else(|| PathBuf::from("efi-variables.db"));
    let mut rest = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--store" {
            match it.next() {
                Some(p) => path = PathBuf::from(p),
                None => return Err(fail("--store requires a path")),
            }
        } else {
            rest.push(a.clone());
        }
    }
    Ok((path, rest))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `nvram` subcommands read/write real efivarfs variables.
fn nvram_command(args: &[String]) -> Option<ExitCode> {
    if args.first().map(String::as_str) != Some("nvram") {
        return None;
    }
    let opt = |flag: &str, default: &str| -> String {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .unwrap_or_else(|| default.to_string())
    };
    let sub = args.get(1).map(String::as_str).unwrap_or("");
    if !matches!(sub, "list" | "get" | "set") {
        eprintln!("usage: nvram <list|get|set> ...");
        return Some(ExitCode::from(2));
    }
    let result: Result<(), String> = (|| {
        let dir = std::path::PathBuf::from(opt("--dir", efivar::efivars::DEFAULT_DIR));
        match sub {
            "list" => {
                let vars = efivar::efivars::read_all(&dir).map_err(|e| e.to_string())?;
                use std::io::Write;
                let mut out = std::io::BufWriter::new(std::io::stdout().lock());
                for v in &vars {
                    let _ = writeln!(
                        out,
                        "{}\t{}\tattrs=0x{:08x}\t{} bytes",
                        v.name,
                        v.guid,
                        v.attributes,
                        v.data.len()
                    );
                }
            }
            "get" => {
                let name = args.get(2).ok_or("usage: nvram get <name> [--guid G]")?;
                let guid = args
                    .windows(2)
                    .find(|w| w[0] == "--guid")
                    .and_then(|w| efivar::efivars::parse_guid(&w[1]));
                let vars = match guid {
                    Some(g) => efivar::efivars::read_one(&dir, name, &g)
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .collect::<Vec<_>>(),
                    None => efivar::efivars::find_by_name(&dir, name).map_err(|e| e.to_string())?,
                };
                match vars.first() {
                    Some(v) => {
                        println!("{}-{} attrs=0x{:08x}", v.name, v.guid, v.attributes);
                        let hex: String = v
                            .data
                            .iter()
                            .take(128)
                            .map(|b| format!("{b:02x}"))
                            .collect();
                        println!("{hex}");
                        if let Some(s) = v.as_utf16() {
                            if !s.is_empty() {
                                println!("utf16: {s:?}");
                            }
                        }
                        if let Some(s) = v.as_u8() {
                            println!("u8: {s}");
                        }
                    }
                    None => return Err(format!("{name}: not found")),
                }
            }
            "set" => {
                let name = args
                    .get(2)
                    .ok_or("usage: nvram set <name> <hex> [--guid G] [--attrs N]")?;
                let hex = args
                    .get(3)
                    .ok_or("usage: nvram set <name> <hex> [--guid G] [--attrs N]")?;
                let guid = args
                    .windows(2)
                    .find(|w| w[0] == "--guid")
                    .and_then(|w| efivar::efivars::parse_guid(&w[1]))
                    .unwrap_or(efivar::EfiGuid::GLOBAL);
                let attrs = args
                    .windows(2)
                    .find(|w| w[0] == "--attrs")
                    .and_then(|w| u32::from_str_radix(w[1].trim_start_matches("0x"), 16).ok())
                    .unwrap_or(0x7);
                let clean: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
                if !clean.len().is_multiple_of(2) {
                    return Err("hex data must have even length".into());
                }
                let mut data = Vec::with_capacity(clean.len() / 2);
                for i in (0..clean.len()).step_by(2) {
                    data.push(u8::from_str_radix(&clean[i..i + 2], 16).map_err(|e| e.to_string())?);
                }
                efivar::efivars::write_one(&dir, name, &guid, attrs, &data)
                    .map_err(|e| format!("{}: {e}", dir.display()))?;
                println!("wrote {} bytes to {}-{}", data.len(), name, guid);
            }
            _ => unreachable!(),
        }
        Ok(())
    })();
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = nvram_command(&args) {
        return code;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        usage();
    }
    let (path, rest) = match store_path(&args) {
        Ok(v) => v,
        Err(code) => return code,
    };
    let mut store = match EfiVariables::load_from(&path) {
        Ok(s) => s,
        Err(e) => return fail(format!("cannot load {}: {e}", path.display())),
    };
    let (cmd, rest) = match rest.split_first() {
        Some((c, sub)) => (c.as_str(), sub),
        None => usage(),
    };

    let mut dirty = false;
    match cmd {
        "variables" => match rest.first().map(String::as_str) {
            Some("add") => {
                let (id, name) = match (rest.get(1), rest.get(2)) {
                    (Some(i), Some(n)) => (i.clone(), n.clone()),
                    _ => usage(),
                };
                let kind = rest.get(3).cloned().unwrap_or_else(|| "default".into());
                let detail = rest.get(4).cloned().unwrap_or_default();
                match store.add_variables(Variables {
                    id,
                    name,
                    kind,
                    detail,
                }) {
                    Ok(()) => dirty = true,
                    Err(e) => return fail(e),
                }
            }
            Some("list") => {
                for it in store.variabless() {
                    println!("{}\t{}\t{}\t{}", it.id, it.name, it.kind, it.detail);
                }
            }
            _ => usage(),
        },
        "event" => match rest.first().map(String::as_str) {
            Some("add") => {
                let (id, subject) = match (rest.get(1), rest.get(2)) {
                    (Some(i), Some(s)) => (i.clone(), s.clone()),
                    _ => usage(),
                };
                let detail = rest.get(3).cloned().unwrap_or_default();
                let timestamp = match rest.get(4) {
                    Some(t) => match t.parse::<u64>() {
                        Ok(v) => v,
                        Err(_) => return fail(format!("invalid timestamp: {t}")),
                    },
                    None => now(),
                };
                match store.add_event(Event {
                    id,
                    subject,
                    detail,
                    timestamp,
                }) {
                    Ok(()) => dirty = true,
                    Err(e) => return fail(e),
                }
            }
            Some("list") => {
                for e in store.events() {
                    println!("{}\t{}\t{}\t{}", e.id, e.subject, e.timestamp, e.detail);
                }
            }
            _ => usage(),
        },
        "stats" => {
            println!("variabless: {}", store.variables_count());
            println!("events: {}", store.event_count());
        }
        _ => usage(),
    }

    if dirty {
        if let Err(e) = store.save_to(&path) {
            return fail(format!("cannot save {}: {e}", path.display()));
        }
    }
    ExitCode::SUCCESS
}
