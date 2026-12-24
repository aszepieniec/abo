//! What is wrong in the books' files, or in how git holds them, and the
//! commands of abo's that end it, as data (MODEL.md §5.7, §8): each is a
//! `Mend`, written out here alone. abo names no command of git's.

use crate::command::quoted;

/// A command of abo's that mends: abo names no command of git's (MODEL.md
/// §8).
#[derive(Clone, Debug, PartialEq)]
pub enum Mend {
    /// abo's files written again from the log.
    Restore,
}

thread_local! {
    /// The books the command given is for, where the person is not at their
    /// root.
    static THERE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// A command given from `from`, naming the books by `--dir` where `named`:
/// what is offered for them is written to run from there.
pub(crate) fn given_from(from: &std::path::Path, named: bool) {
    let full = |p: &std::path::Path| dunce::canonicalize(p).ok();
    let there = crate::repo::books_root(from).ok().flatten().and_then(|root| match full(&root) == full(from) {
        true => named.then(|| from.to_path_buf()),
        false => full(&root),
    });
    THERE.with(|t| *t.borrow_mut() = there.map(|d| quoted(&d.to_string_lossy())));
}

impl Mend {
    /// The command, as a shell takes it, from where the person is.
    pub fn run(&self) -> String {
        let of = THERE.with(|t| t.borrow().clone()).map(|d| format!(" --dir={d}")).unwrap_or_default();
        let word = match self {
            Mend::Restore => "restore",
        };
        format!("abo{of} {word}")
    }
}

/// The command between backquotes, as a sentence names one.
impl std::fmt::Display for Mend {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "`{}`", self.run())
    }
}

/// What is wrong, in words, and what mends it, as data: no code reads the
/// words, which name no command but a `Mend`'s.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problem {
    said: String,
    mends: Vec<Mend>,
    /// The rule broken, where the state breaks one.
    pub of: Option<crate::model::Violation>,
}

impl Problem {
    pub fn new(said: impl Into<String>) -> Problem {
        Problem { said: said.into(), ..Default::default() }
    }

    pub fn of(mut self, rule: &crate::model::Violation) -> Problem {
        self.of = Some(rule.clone());
        self
    }

    /// `mend`, named as `say` puts it into words.
    pub fn with(mut self, mend: Mend, say: impl FnOnce(&Mend) -> String) -> Problem {
        self.said += &say(&mend);
        self.mends.push(mend);
        self
    }

    /// `more` said after it.
    pub fn and(mut self, more: impl AsRef<str>) -> Problem {
        self.said += more.as_ref();
        self
    }

    /// `other` said after it, with its mends.
    pub fn joined(mut self, between: &str, other: Problem) -> Problem {
        self.said += between;
        self.said += &other.said;
        self.mends.extend(other.mends);
        self
    }

    pub fn mends(&self) -> &[Mend] {
        &self.mends
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

impl std::error::Error for Problem {}

/// `problems`, each on a line of its own, `between` two.
pub fn listed(problems: &[Problem], between: &str) -> String {
    problems.iter().map(Problem::to_string).collect::<Vec<_>>().join(between)
}
