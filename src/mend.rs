//! What is wrong in the books' files, or in how git holds them, and the ways
//! out of it, as data (MODEL.md §5.7, §8): each command that changes the books
//! or their repository and is named in words is a `Mend`, written out here
//! alone, and a test runs each where it is named (`every_mend_mends`).

use crate::command::quoted;

/// A command that mends, with its values. Every command of git's that abo
/// names is one, so that each is written out, for the books it is for, in one
/// place (`Step::written`).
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
    /// abo no longer tries to make the change that waits.
    GiveUp,
    /// The books' commit pushed to a home that holds no branch.
    PushNew { remote: String, branch: String },
    /// The branch that holds the books named as the home's, in the home.
    SetHead(String),
    Push { remote: String, branch: String },
    Rebase { remote: String, branch: String },
    /// What the home does not hold kept on a branch, and the home's taken;
    /// with `hand`, this file put back.
    Aside { commit: String, home: String, hand: Option<String> },
    /// The books' files committed, where none is.
    CommitAll,
    /// Files git is to hold no more, kept on disk.
    Untrack(Vec<String>),
    /// `git merge` and the like, called off; and gone on with, once settled.
    CallOff(&'static str),
    GoOn(&'static str),
    Unshallow,
    /// A file a person wrote, committed by them: `force` where git may
    /// ignore it.
    Commit { file: String, force: bool },
    /// A file taken out of the books, and off the disk.
    TakeOut(String),
    /// A file as a commit holds it, shown.
    Show { commit: String, file: String },
    /// Whose name commits bear, in these books or everywhere: theirs to fill
    /// in.
    Identity { everywhere: bool },
    /// The home's branch followed, and the history of another copy taken:
    /// which, the person knows.
    Upstream,
    TakeHistory,
    /// The home's commits taken by a clone.
    Pull,
}

/// Where a command runs.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Books,
    Home,
    Anywhere,
}

/// One command, its words as a shell takes each.
struct Step {
    program: &'static str,
    at: At,
    words: Vec<String>,
}

fn step(program: &'static str, at: At, words: &[&str]) -> Step {
    Step { program, at, words: words.iter().map(|w| quoted(w)).collect() }
}

fn git(words: &[&str]) -> Step {
    step("git", At::Books, words)
}

impl Step {
    /// With `name` to be filled in, last.
    fn blank(mut self, name: &str) -> Step {
        self.words.push(format!("<{name}>"));
        self
    }

    /// As it is run from where the person is: the one place that says which
    /// books a command is for.
    fn written(&self) -> String {
        let there = THERE.with(|t| t.borrow().clone()).filter(|_| self.at == At::Books);
        let of = there.map(|d| if self.program == "git" { format!(" -C {d}") } else { format!(" --dir={d}") }).unwrap_or_default();
        format!("{}{of} {}", self.program, self.words.join(" "))
    }
}

thread_local! {
    /// The books the command given is for, where the person is not at their
    /// root.
    static THERE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// A command given from `from`, naming the books by `--dir` where `named`:
/// what is offered for them is written to run from there.
pub(crate) fn given_from(from: &std::path::Path, named: bool) {
    let full = |p: &std::path::Path| p.canonicalize().ok();
    let there = crate::repo::books_root(from).ok().flatten().and_then(|root| match full(&root) == full(from) {
        true => named.then(|| from.to_path_buf()),
        false => full(&root),
    });
    THERE.with(|t| *t.borrow_mut() = there.map(|d| quoted(&d.to_string_lossy())));
}

impl Mend {
    /// The command, as a shell takes it, from where the person is.
    pub fn run(&self) -> String {
        self.steps().iter().map(Step::written).collect::<Vec<_>>().join(" && ")
    }

    fn steps(&self) -> Vec<Step> {
        match self {
            Mend::Restore => vec![step("abo", At::Books, &["restore"])],
            Mend::Checkout(b) => vec![git(&["checkout", b])],
            Mend::Track { remote, branch } => vec![git(&["fetch", remote]), git(&["checkout", "--track", &format!("{remote}/{branch}")])],
            Mend::OwnHome => vec![git(&["config", "abo.home", "self"])],
            Mend::NotOwn => vec![git(&["config", "--unset", "abo.home"])],
            Mend::NoUpstream => vec![git(&["branch", "--unset-upstream"])],
            Mend::Follow { remote, url } => vec![git(&["remote", "set-url", remote, url])],
            Mend::BareHome { url, bare, remote } => vec![git(&["clone", "--bare", url, bare]), step("abo", At::Anywhere, &["--dir", bare, "receive", "--install"]), git(&["remote", "set-url", remote, bare])],
            Mend::Install => vec![step("abo", At::Home, &["receive", "--install"])],
            Mend::PushThere { remote, url } => vec![git(&["remote", "set-url", "--push", remote, url])],
            Mend::GiveUp => vec![step("abo", At::Books, &["give-up"])],
            Mend::PushNew { remote, branch } => vec![git(&["push", "-u", remote, &format!("HEAD:refs/heads/{branch}")])],
            Mend::SetHead(b) => vec![step("git", At::Home, &["symbolic-ref", "HEAD", &format!("refs/heads/{b}")])],
            Mend::Push { remote, branch } => vec![git(&["push", remote, &format!("HEAD:{branch}")])],
            Mend::Rebase { remote, branch } => vec![git(&["pull", "--rebase", remote, branch]), git(&["push", remote, &format!("HEAD:{branch}")])],
            Mend::Aside { commit, home, hand } => {
                let aside = format!("aside-{commit}");
                let mut v = vec![git(&["branch", "-f", &aside]), git(&["reset", "--hard", home])];
                v.extend(hand.as_ref().map(|f| git(&["checkout", &aside, "--", f])));
                v
            }
            Mend::CommitAll => vec![git(&["add", "-A"]), git(&["commit", "-m", "The books"])],
            Mend::Untrack(files) => vec![git(&[&["--literal-pathspecs", "rm", "--cached", "-f", "--"][..], &files.iter().map(String::as_str).collect::<Vec<_>>()].concat())],
            Mend::CallOff(what) => vec![git(&[what, "--abort"])],
            Mend::GoOn("merge") => vec![git(&["commit"])],
            Mend::GoOn(what) => vec![git(&[what, "--continue"])],
            Mend::Unshallow => vec![git(&["fetch", "--unshallow"])],
            Mend::Commit { file, force } => {
                let add: &[&str] = if *force { &["--literal-pathspecs", "add", "--force", "--"] } else { &["--literal-pathspecs", "add", "--"] };
                vec![git(&[add, &[file]].concat()), git(&["--literal-pathspecs", "commit", "-m", "By hand", "--", file])]
            }
            Mend::TakeOut(file) => vec![git(&["--literal-pathspecs", "rm", "--", file])],
            Mend::Show { commit, file } => vec![git(&["show", &format!("{commit}:{file}")])],
            Mend::Identity { everywhere: true } => ["user.name", "user.email"].map(|k| step("git", At::Anywhere, &["config", "--global", k]).blank(&k[5..])).into(),
            Mend::Identity { everywhere: false } => ["user.name", "user.email"].map(|k| git(&["config", k]).blank(&k[5..])).into(),
            Mend::Upstream => vec![git(&["fetch"]), git(&["branch", "-u"]).blank("remote>/<branch")],
            Mend::TakeHistory => vec![git(&["fetch"]).blank("copy"), git(&["reset", "--hard", "FETCH_HEAD"])],
            Mend::Pull => vec![git(&["pull"])],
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
