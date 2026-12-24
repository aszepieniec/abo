//! abo: the books, their model and store, and the command line. The web
//! interface is abo-web's, beside it.

pub mod cli;
pub mod figures;
pub mod command;
pub mod corporate;
pub mod files;
mod gixed;
pub mod input;
pub mod invoice;
pub mod links;
pub mod hand;
pub mod log;
pub mod making;
pub mod mend;
pub mod model;
pub mod pdf;
pub mod questions;
pub mod report;
pub mod repo;
pub mod store;
pub mod statement;
pub mod views;
#[cfg(any(test, feature = "testkit"))]
pub mod cli_tests;
#[cfg(any(test, feature = "testkit"))]
pub mod suggested;

/// The documents, for the tests that hold code to them: abo-web's too.
#[cfg(any(test, feature = "testkit"))]
pub mod docs {
    pub const MODEL: &str = include_str!("../MODEL.md");
    pub const DESIGN: &str = include_str!("../DESIGN.md");
}


use anyhow::{bail, Result};
use cli::Cli;

/// What abo shells out to. It runs three external programs and owns none of
/// them, so a missing one is a setup problem worth naming at startup rather
/// than a puzzling failure three steps into a workflow.
pub struct Dep {
    pub name: &'static str,
    pub needed_for: &'static str,
    pub install: &'static str,
    pub required: bool,
}

const DEPS: &[Dep] = &[
    Dep {
        name: "git",
        needed_for: "every commit: the repository is the database",
        install: "https://git-scm.com/downloads",
        required: true,
    },
    Dep {
        name: "hledger",
        needed_for: "validating entries and computing every figure in a report",
        install: "https://hledger.org/install.html",
        required: true,
    },
    Dep {
        name: "typst",
        needed_for: "invoice and statement PDFs",
        install: "https://github.com/typst/typst#installation",
        required: false,
    },
];

/// hledger, run as abo runs it: in a locale that reads UTF-8. Under `C` or
/// `POSIX`, as a service or cron often has, hledger cannot read a journal
/// holding any letter outside ASCII.
pub(crate) fn hledger() -> std::process::Command {
    let mut c = std::process::Command::new("hledger");
    let set = ["LC_ALL", "LC_CTYPE", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()));
    if !set.is_some_and(|s| s.to_lowercase().replace('-', "").contains("utf8")) {
        c.env("LC_ALL", "C.UTF-8");
    }
    c
}

/// What hledger printed. On Windows it ends its lines with `\r\n`, whose
/// `\r` abo would print as a `?`.
pub(crate) fn hledger_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// Looked for, not run: hledger takes 20 ms to say its version, a third of
/// what a short command takes.
fn installed(name: &str) -> bool {
    found(name).is_some()
}

/// Where `name` is on PATH, the first a run of it would find.
pub(crate) fn found(name: &str) -> Option<std::path::PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    #[cfg(unix)]
    let runs = |m: &std::fs::Metadata| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let runs = |_: &std::fs::Metadata| true;
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(&file)).find(|f| std::fs::metadata(f).is_ok_and(|m| m.is_file() && runs(&m)))
}

/// Fails on a missing required program; returns the optional ones that are
/// absent so the caller can say so without stopping.
pub fn preflight() -> Result<Vec<&'static Dep>> {
    let missing: Vec<&Dep> = DEPS.iter().filter(|d| !installed(d.name)).collect();
    let (required, optional): (Vec<_>, Vec<_>) = missing.into_iter().partition(|d| d.required);
    if !required.is_empty() {
        let mut m = String::from("abo needs programs that are not installed:\n");
        for d in required {
            m += &format!("  {:<8} {}\n           {}\n", d.name, d.needed_for, d.install);
        }
        bail!("{}", m.trim_end());
    }
    Ok(optional)
}


/// The command line, run: what `abo` does with its arguments.
pub fn cli_main() -> std::process::ExitCode {
    // Output piped to `head`, and `head` done: end quietly, as a shell tool
    // does, not panic on the closed pipe. Rust ignores SIGPIPE by default.
    #[cfg(unix)]
    // SAFETY: at the start, main only waiting for this; the default action.
    unsafe {
        // Ignored: left as it was, a closed pipe is said as an error.
        let _ = nix::sys::signal::signal(nix::sys::signal::Signal::SIGPIPE, nix::sys::signal::SigHandler::SigDfl);
    }
    // Windows has no such signal, and on a Mac println! has been seen to
    // panic before it came: that panic ends abo here. 32 is Unix's error for
    // a closed pipe; 109 and 232 Windows', for one closed or being closed.
    {
        const CLOSED: &[&str] = if cfg!(windows) { &["(os error 109)", "(os error 232)"] } else { &["(os error 32)"] };
        let said = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            let closed = |m: &str| m.starts_with("failed printing to std") && CLOSED.iter().any(|e| m.ends_with(e));
            if p.payload().downcast_ref::<String>().is_some_and(|m| closed(m)) {
                std::process::exit(141); // as a shell gives for SIGPIPE
            }
            said(p)
        }));
    }
    // Under --json a usage error is JSON too: the output is the API.
    let cli = match cli::command().try_get_matches().and_then(|m| <Cli as clap::FromArgMatches>::from_arg_matches(&m)) {
        Ok(cli) => cli,
        Err(e) if std::env::args_os().any(|a| a == "--json") && !matches!(e.kind(), clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion) => {
            println!("{}", serde_json::json!({ "error": e.to_string().trim(), "rules": [] }));
            return std::process::ExitCode::from(2);
        }
        Err(e) if matches!(e.kind(), clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion) => e.exit(),
        // clap's own message quotes what was typed: printed, as abo's are.
        Err(e) => {
            eprint!("{}", model::answer::printed(&e.to_string()));
            return std::process::ExitCode::from(u8::try_from(e.exit_code()).unwrap_or(2));
        }
    };
    repo::ONE_COMMAND.store(true, std::sync::atomic::Ordering::Relaxed);
    if cli.parse_only {
        return std::process::ExitCode::SUCCESS;
    }
    let json = cli.json;
    let named = cli.dir.clone();
    let dir = named.clone().or_else(|| std::env::current_dir().ok());
    let words = cli::own(std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect());
    let r = cli::run(cli, words);
    // What became of the files on disk: said, whatever the command.
    for o in store::notes() {
        eprintln!("warning: {}", model::answer::printed(&o));
    }
    match r {
        Ok(()) => std::process::ExitCode::SUCCESS,
        // Once the change is made, nothing after it is its failure
        // (MODEL.md §5): a script that gives it again would make another.
        Err(e) if store::was_made().is_some() => {
            let commit = store::was_made().unwrap_or_default();
            let said = format!("the change is made, as {commit}, and is not to be given again; what came after it failed: {e:#}");
            if json {
                println!("{}", serde_json::json!({ "commit": commit, "warnings": [said] }));
            }
            eprintln!("warning: {}", model::answer::printed(&said));
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            // 2 when what was typed cannot be read, as clap's own; 1 for the rest.
            let code = if e.downcast_ref::<input::Unreadable>().is_some() { 2 } else { 1 };
            // Under --json a refusal is part of the API too, so it is JSON on
            // stdout like everything else; otherwise anyhow's usual report.
            if json {
                let rules: Vec<&str> = e.downcast_ref::<store::Refused>().map(|r| r.0.iter().map(|v| v.code).collect()).unwrap_or_default();
                println!("{}", serde_json::json!({ "error": format!("{e:#}"), "rules": rules }));
            } else {
                // A refusal says so itself; anything else, its causes on one line.
                match e.downcast_ref::<store::Refused>() {
                    Some(r) => {
                        eprintln!("{}", model::answer::printed(&r.to_string()));
                        if let Some(s) = dir.as_deref().and_then(|d| store::Store::open(d).ok()) {
                            if let Some(said) = cli::offer::after(&s.books, &r.1, &r.0, named.as_deref()) {
                                eprintln!("{}", model::answer::printed(&said));
                            }
                        }
                    }
                    None => eprintln!("Error: {}", model::answer::printed(&format!("{e:#}"))),
                }
            }
            std::process::ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dependency_probe() {
        // the two that must be there for the test suite itself to pass
        assert!(super::installed("git"));
        assert!(super::installed("hledger"));
        assert!(!super::installed("abo-no-such-program-4f2a"));
        // a program that exists but exits non-zero on --version still counts
        assert!(super::installed("false"));
    }
}
