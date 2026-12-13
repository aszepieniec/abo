//! abo: the books, their model and store, and the command line. The web
//! interface is abo-web's, beside it.

pub mod cli;
pub mod command;
pub mod corporate;
pub mod input;
pub mod invoice;
pub mod links;
pub mod log;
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

fn installed(name: &str) -> bool {
    !matches!(
        std::process::Command::new(name).arg("--version").output(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound
    )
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
    // SAFETY: at the start of main, before any thread, the default action.
    unsafe {
        let _ = nix::sys::signal::signal(nix::sys::signal::Signal::SIGPIPE, nix::sys::signal::SigHandler::SigDfl);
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
    if cli.parse_only {
        return std::process::ExitCode::SUCCESS;
    }
    let json = cli.json;
    let dir = cli.dir.clone().or_else(|| std::env::current_dir().ok());
    match cli::run(cli) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            // 2 when what was typed cannot be read, as clap's own; 1 for the rest.
            let code = if e.downcast_ref::<input::Unreadable>().is_some() { 2 } else { 1 };
            // Under --json a refusal is part of the API too, so it is JSON on
            // stdout like everything else; otherwise anyhow's usual report.
            // Each offer in what is said tried first, on a copy (MODEL §8).
            let books = dir.as_deref().and_then(|d| repo::books_root(d).ok().flatten());
            // The command run, as a try takes it: what its message says of
            // it is no offer.
            let mut own: Vec<String> = vec![];
            let mut args = std::env::args().skip(1);
            while let Some(a) = args.next() {
                match a.as_str() {
                    "--dir" => drop(args.next()),
                    "--json" | "--ni" => {}
                    _ if a.starts_with("--dir=") => {}
                    _ => own.push(a),
                }
            }
            let said = |text: String| match &books {
                Some(root) => cli::gate(root, &text, &own),
                None => text,
            };
            if json {
                let rules: Vec<&str> = e.downcast_ref::<store::Refused>().map(|r| r.0.iter().map(|v| v.code).collect()).unwrap_or_default();
                println!("{}", serde_json::json!({ "error": said(format!("{e:#}")), "rules": rules }));
            } else {
                // A refusal says so itself; anything else, its causes on one line.
                match e.downcast_ref::<store::Refused>() {
                    Some(r) => {
                        eprintln!("{}", model::answer::printed(&said(r.to_string())));
                        // The books as they stand, to offer no command they would refuse.
                        let books = dir.as_deref().and_then(|d| store::Store::open(d).ok()).map(|s| s.books);
                        let mut try_ = cli::hints(r, books.as_ref());
                        // Each tried first, on a copy: none offered that is refused.
                        if let Some(root) = dir.as_deref().and_then(|d| store::Store::open(d).ok()).map(|s| s.root) {
                            try_.retain(|h| cli::runs(&root, h));
                            // `X in place of Y`: what was typed, so, tried too.
                            let typed: Vec<String> = std::env::args().skip(1).collect();
                            // `else `abo account add Y``: that, then what was typed, tried too;
                            // each side kept only if it runs.
                            try_ = try_
                                .into_iter()
                                .filter_map(|h| {
                                    // `A`, then `B`: each, in turn, on one copy.
                                    if h.contains("`, then `") {
                                        let argvs: Option<Vec<Vec<String>>> = h.split(", then ").map(|c| crate::command::unshell(c.strip_prefix('`')?.strip_suffix('`')?)).collect();
                                        return argvs.is_some_and(|a| cli::tried_all(&root, &a)).then_some(h);
                                    }
                                    let Some((x, rest)) = h.split_once(" in place of ") else { return Some(h) };
                                    let (y, add) = rest.split_once(", if that is what was meant; else ").map_or((rest, None), |(y, a)| (y, Some(a)));
                                    if x.contains(' ') || y.contains(' ') {
                                        return Some(h);
                                    }
                                    let x_runs = cli::tried(&root, &typed.iter().map(|a| swapped(a, y, x)).collect::<Vec<_>>());
                                    let add_argv = add.and_then(|a| a.strip_prefix('`')?.strip_suffix('`')).and_then(crate::command::unshell);
                                    let add_runs = add_argv.is_some_and(|a| cli::tried_all(&root, &[a, typed.clone()]));
                                    match (x_runs, add_runs) {
                                        (true, true) => Some(h.clone()),
                                        (true, false) => Some(format!("{x} in place of {y}")),
                                        (false, true) => add.map(String::from),
                                        (false, false) => None,
                                    }
                                })
                                .collect();
                        }
                        if !try_.is_empty() {
                            eprintln!("Try:\n  {}", model::answer::printed(&try_.join("\n  ")));
                        }
                    }
                    None => eprintln!("Error: {}", model::answer::printed(&said(format!("{e:#}")))),
                }
            }
            std::process::ExitCode::from(code)
        }
    }
}

/// `arg` with the account `y` in it, as a whole name, `x`: not where `y`
/// is part of another's, `Assets:Saving` of `Assets:Savings`.
fn swapped(arg: &str, y: &str, x: &str) -> String {
    let edge = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || c == '=');
    let mut out = String::new();
    let mut rest = arg;
    while let Some(i) = rest.find(y) {
        let whole = edge(rest[..i].chars().next_back()) && edge(rest[i + y.len()..].chars().next());
        out.push_str(&rest[..i]);
        out.push_str(if whole { x } else { y });
        rest = &rest[i + y.len()..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_account_is_swapped_as_a_whole_name() {
        assert_eq!(super::swapped("Assets:Savings 5", "Assets:Saving", "Assets:Savingz"), "Assets:Savings 5");
        assert_eq!(super::swapped("Assets:Saving 5", "Assets:Saving", "Assets:Savings"), "Assets:Savings 5");
        assert_eq!(super::swapped("Assets:Saving", "Assets:Saving", "Assets:Savings"), "Assets:Savings");
    }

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
