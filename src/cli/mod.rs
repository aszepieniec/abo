//! The command line: what clap reads, what each command does, and the
//! questions it asks on the terminal.

pub(crate) mod args;
pub(crate) mod partners;
mod offers;
pub(crate) mod ops;
mod prompt;
pub(crate) mod run;

pub(crate) use args::{command, Cli};
#[cfg(test)]
pub(crate) use args::PASSED_HELP;
pub use offers::{gate, gated};
pub(crate) use offers::{runs, tried, tried_all};
pub(crate) use run::{hints, run};
#[cfg(test)]
pub(crate) use offers::copy_books;
pub use prompt::{confirm, NI};

/// The words of a command, `abo` left off, as clap reads them.
pub(crate) fn parsed(argv: &[String]) -> Result<Cli, String> {
    use clap::FromArgMatches as _;
    // Made once a thread: replay reads every line of the log with it.
    thread_local!(static COMMAND: std::cell::RefCell<clap::Command> = std::cell::RefCell::new(command()));
    let m = COMMAND.with(|c| c.borrow_mut().try_get_matches_from_mut(std::iter::once("abo".to_string()).chain(argv.iter().cloned()))).map_err(|e| e.to_string().trim().to_string())?;
    Cli::from_arg_matches(&m).map_err(|e| e.to_string().trim().to_string())
}

/// The configuration `abo init` with the words `argv` opens books with:
/// its flags answering its questions, as they do with `--ni`.
pub(crate) fn init_config(argv: &[String]) -> Result<crate::model::Config, String> {
    let args::Cmd::Init { name, flags } = parsed(argv)?.cmd else { return Err("not `abo init`".into()) };
    let mut given = flags.answers().map_err(|e| format!("{e:#}"))?.unwrap_or_default();
    given.insert("name".into(), name.join(" "));
    let mut answers = crate::questions::Answers::new();
    let mut f = prompt::Flags::new(given);
    crate::questions::walk(crate::questions::INIT, "", &mut answers, &Default::default(), &mut f).map_err(|e| format!("{e:#}"))?;
    f.done().map_err(|e| format!("{e:#}"))?;
    Ok(crate::questions::books(&answers).config)
}
