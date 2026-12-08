#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-session — loginctl session lifecycle CLI.
//!
//! Usage:
//!   sigmaos-session list              # sessions
//!   sigmaos-session show <id>         # session detail
//!   sigmaos-session terminate <id>    # plan terminate (dry-run)
//!   sigmaos-session kill <pid>        # plan SIGKILL (dry-run)
//!
//! All mutating ops print the argv plan; pass --yes to execute.

use session_lifecycle as lib;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: sigmaos-session <list|show|terminate|kill> [args]");
        return ExitCode::from(2);
    }
    let yes = args.iter().any(|a| a == "--yes");
    match args[1].as_str() {
        "list" => match lib::list_sessions() {
            Ok(v) => {
                for (id, uid, user) in &v {
                    println!("{id:>4} {uid:>6} {user}");
                }
                println!("{} session(s)", v.len());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        "show" => {
            let Some(id) = args.get(2) else {
                eprintln!("usage: sigmaos-session show <id>");
                return ExitCode::from(2);
            };
            match lib::show_session(id) {
                Ok(s) => {
                    println!(
                        "id={} uid={} user={} state={:?} seat={:?} tty={:?}",
                        s.id, s.uid, s.user, s.state, s.seat, s.tty
                    );
                    println!("service={:?} leader={:?} type={:?} class={:?} desktop={:?} remote={:?} active={}",
                        s.service, s.leader, s.type_, s.class, s.desktop, s.remote, s.active);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        "terminate" => {
            let Some(id) = args.get(2) else {
                eprintln!("usage: sigmaos-session terminate <id> [--yes]");
                return ExitCode::from(2);
            };
            let argv = lib::terminate_argv(id);
            if !yes {
                println!("# dry-run: {}", argv.join(" "));
                return ExitCode::SUCCESS;
            }
            match std::process::Command::new(&argv[0])
                .args(&argv[1..])
                .status()
            {
                Ok(s) if s.success() => ExitCode::SUCCESS,
                Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        "kill" => {
            let Some(pid) = args.get(2).and_then(|s| s.parse::<u32>().ok()) else {
                eprintln!("usage: sigmaos-session kill <pid> [--yes]");
                return ExitCode::from(2);
            };
            let argv = lib::kill_argv(pid);
            if !yes {
                println!("# dry-run: {}", argv.join(" "));
                return ExitCode::SUCCESS;
            }
            match std::process::Command::new(&argv[0])
                .args(&argv[1..])
                .status()
            {
                Ok(s) if s.success() => ExitCode::SUCCESS,
                Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("usage: sigmaos-session <list|show|terminate|kill> [args]");
            ExitCode::from(2)
        }
    }
}
