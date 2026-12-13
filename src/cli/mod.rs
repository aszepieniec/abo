//! The command line: what clap reads, what each command does, and the
//! questions it asks on the terminal.

pub(crate) mod args;
mod partners;
mod offers;
mod prompt;
mod run;

pub(crate) use args::{command, Cli};
#[cfg(test)]
pub(crate) use args::PASSED_HELP;
pub use offers::{gate, gated};
pub(crate) use offers::{runs, tried, tried_all};
pub(crate) use run::{hints, run};
#[cfg(test)]
pub(crate) use offers::copy_books;
pub use prompt::{confirm, NI};
