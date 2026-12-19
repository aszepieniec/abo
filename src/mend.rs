//! What is wrong in the books' files, or in how git holds them, and the ways
//! out of it, as data (MODEL.md §5.7, §8): each command that changes the books
//! or their repository and is named in words is a `Mend`, written out here
//! alone, and a test runs each where it is named (`every_mend_mends`).

use crate::command::quoted;

/// A command that mends, with its values. Run in the books' directory, but
/// for `Install`, run in their home.
#[derive(Clone, Debug, PartialEq)]
pub enum Mend {
    /// abo's files written again from the log.
    Restore,
    Checkout(String),
    /// A branch of the home's not here yet, made and followed.
    Track { remote: String, branch: String },
    /// The books made their own home; and a clone again.
    OwnHome,
    NotOwn,
    NoUpstream,
    /// Another home followed.
    Follow { remote: String, url: String },
    /// A bare home made of the books followed, and followed.
    BareHome { url: String, bare: String, remote: String },
    Install,
    /// git pushes where it fetches from.
    PushThere { remote: String, url: String },
    /// The change that waits dropped.
    GiveUp,
    PushNew { remote: String },
    Pull { remote: String, branch: String },
    Push { remote: String, branch: String },
    Rebase { remote: String, branch: String },
    /// What the home does not hold kept on a branch, and the home's taken;
    /// with `hand`, this file put back.
    Aside { commit: String, home: String, hand: Option<String> },
    /// The home's history taken.
    TakeHome(String),
    /// The books' files committed, where none is.
    CommitAll,
    /// A file as a commit holds it.
    From { commit: String, file: String },
    /// Files committed by hand: those git does not track yet added first.
    Commit { files: Vec<String>, loose: Vec<String> },
    /// Files as the last commit holds them.
    PutBack(Vec<String>),
    /// Files git is to hold no more, kept on disk.
    Untrack(Vec<String>),
    Unstage(String),
    /// `git merge` and the like, called off.
    CallOff(&'static str),
    NoConversion,
    Unshallow,
}

/// `git`, and `--literal-pathspecs` where a name holds what git would read as
/// a pattern, so that the command given takes those files alone.
fn git_for(files: &[String]) -> &'static str {
    if files.iter().any(|f| f.contains(['*', '?', '[', ']', '\\'])) { "git --literal-pathspecs" } else { "git" }
}

impl Mend {
    /// The command, as a shell takes it.
    pub fn run(&self) -> String {
        let all = |fs: &[String]| fs.iter().map(|f| quoted(f)).collect::<Vec<_>>().join(" ");
        match self {
            Mend::Restore => "abo restore".into(), // not said
            Mend::Checkout(b) => format!("git checkout {}", quoted(b)),
            Mend::Track { remote, branch } => format!("git fetch {remote} && git checkout --track {remote}/{branch}"),
            Mend::OwnHome => "git config abo.home self".into(),
            Mend::NotOwn => "git config --unset abo.home".into(),
            Mend::NoUpstream => "git branch --unset-upstream".into(),
            Mend::Follow { remote, url } => format!("git remote set-url {remote} {}", quoted(url)),
            Mend::BareHome { url, bare, remote } => format!("git clone --bare {0} {1} && abo --dir {1} receive --install && git remote set-url {remote} {1}", quoted(url), quoted(bare)), // not said
            Mend::Install => "abo receive --install".into(), // not said
            Mend::PushThere { remote, url } => format!("git remote set-url --push {remote} {}", quoted(url)),
            Mend::GiveUp => "git update-ref -d refs/abo/sent".into(),
            Mend::PushNew { remote } => format!("git push -u {remote} HEAD"),
            Mend::Pull { remote, branch } => format!("git pull --ff-only {remote} {branch}"),
            Mend::Push { remote, branch } => format!("git push {remote} HEAD:{branch}"),
            Mend::Rebase { remote, branch } => format!("git pull --rebase {remote} {branch} && git push {remote} HEAD:{branch}"),
            Mend::Aside { commit, home, hand } => {
                let back = hand.as_ref().map(|f| format!(" && git checkout aside-{commit} -- {f}")).unwrap_or_default();
                format!("git branch -f aside-{commit} && git reset --hard {home}{back}")
            }
            Mend::TakeHome(home) => format!("git reset --hard {home}"),
            Mend::CommitAll => "git add -A && git commit -m 'The books'".into(),
            Mend::From { commit, file } => format!("git restore --source={commit} -- {}", quoted(file)),
            Mend::Commit { files, loose } if loose.is_empty() => format!("{} commit -m '...' -- {}", git_for(files), all(files)),
            Mend::Commit { files, loose } => format!("{0} add --force -- {1} && {0} commit -m '...' -- {2}", git_for(files), all(loose), all(files)),
            Mend::PutBack(files) => format!("{} restore --source=HEAD --staged --worktree -- {}", git_for(files), all(files)),
            Mend::Untrack(files) => format!("{} rm --cached -f -- {}", git_for(files), all(files)),
            Mend::Unstage(f) => format!("git restore --staged -- {}", quoted(f)),
            Mend::CallOff(what) => format!("git {what} --abort"),
            Mend::NoConversion => "git config core.autocrlf false".into(),
            Mend::Unshallow => "git fetch --unshallow".into(),
        }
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

/// `e`, met as the home was asked or a change judged, as a problem: itself
/// where it is one, with its mends.
impl From<anyhow::Error> for Problem {
    fn from(e: anyhow::Error) -> Problem {
        match e.downcast_ref::<Problem>() {
            // Said with what was put before it, if anything was.
            Some(p) => Problem { said: format!("{e:#}"), ..p.clone() },
            None => Problem::new(format!("{e:#}")),
        }
    }
}

/// `problems`, each on a line of its own, `between` two.
pub fn listed(problems: &[Problem], between: &str) -> String {
    problems.iter().map(Problem::to_string).collect::<Vec<_>>().join(between)
}
