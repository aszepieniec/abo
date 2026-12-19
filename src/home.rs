//! The two setups abo works in (MODEL.md §8): books that are their own
//! home, and a clone of a bare home on the one branch that home holds.
//! Every other is refused, with its mend. A change in a clone is made on
//! the home's last commit and reaches the home before it is said made; the
//! home takes no other history.

use crate::mend::{Mend, Problem};
use crate::repo;
use anyhow::{bail, Context as _, Result};
use std::path::{Path, PathBuf};

/// The key of git's configuration that makes books their own home, set to
/// `self` by `abo init`, `abo upgrade`, or by hand: `Mend::OwnHome`.
const KEY: &str = "abo.home";
/// The branch books that are their own home are changed on, recorded.
const BRANCH: &str = "abo.branch";
/// The ref a bare home of abo's holds, which its clones look for.
const BARE: &str = "refs/abo/home";
/// The commit last sent to the home, until it is known whether it was taken.
pub const SENT: &str = "refs/abo/sent";
/// The push option an earlier build had books that are their own home send
/// with every push: taken out where it is set.
const FROM_OWN: &str = "abo-home=self";
/// The mend that makes books their own home.

/// The upstream of the branch HEAD is on: the home of a clone.
pub struct Home {
    /// The remote, as git names it, and its URL.
    pub remote: String,
    pub url: String,
    /// The branch there, `refs/heads/master`.
    pub branch: String,
    /// The ref that holds its last commit as last fetched, `refs/remotes/origin/master`.
    pub tracking: String,
    /// Its directory, where it is on this computer.
    local: Option<PathBuf>,
}

impl Home {
    /// The ref as a person types it: `origin/master`.
    pub fn short(&self) -> String {
        self.tracking.trim_start_matches("refs/remotes/").trim_start_matches("refs/heads/").to_string()
    }

    fn named(&self) -> String {
        format!("{} ({})", self.url, self.branch.trim_start_matches("refs/heads/"))
    }
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    repo::git_in(root, args).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The ref that holds the upstream of the branch HEAD is on, if it has one.
fn upstream(root: &Path) -> Option<String> {
    // None set for the branch: none, without git asked.
    let b = git(root, &["symbolic-ref", "-q", "--short", "HEAD"]);
    if b.and_then(|b| repo::settings(root, &format!("branch.{b}.merge"))).is_some_and(|m| m.is_empty()) {
        return None;
    }
    git(root, &["rev-parse", "--symbolic-full-name", "@{u}"])
}

/// The upstream of the branch HEAD is on, if it has one.
pub fn of(root: &Path) -> Option<Home> {
    let tracking = upstream(root)?;
    let b = git(root, &["symbolic-ref", "-q", "--short", "HEAD"])?;
    let remote = git(root, &["config", &format!("branch.{b}.remote")])?;
    let branch = git(root, &["config", &format!("branch.{b}.merge")])?;
    let url = match remote.as_str() {
        "." => root.display().to_string(),
        r => git(root, &["remote", "get-url", r]).unwrap_or_else(|| r.to_string()),
    };
    let local = local(root, &url);
    Some(Home { remote, url, branch, tracking, local })
}

/// Whether the books at `root` are their own home: so set; or, where
/// nothing is set, books abo kept as their own home before it set it,
/// with abo's last commit and no upstream.
pub fn is_own(root: &Path) -> bool {
    match git(root, &["config", "--get", KEY]) {
        Some(v) => v == "self",
        None => upstream(root).is_none() && rev(root, crate::store::LAST).is_some(),
    }
}

/// The setup of the books at `root` (MODEL.md §8), as far as it is read
/// without reaching the home: refused, with its mend.
pub enum Setup {
    /// Their own home, changed on this branch.
    Own(String),
    /// A clone of this home.
    Clone(Home),
}

pub fn setup(root: &Path) -> std::result::Result<Setup, Problem> {
    let head = git(root, &["symbolic-ref", "-q", "--short", "HEAD"]);
    let unborn = rev(root, "HEAD").is_none();
    let at = |b: &Option<String>| match (b, unborn) {
        (None, _) => format!("detached, at {}", git(root, &["rev-parse", "--short", "HEAD"]).unwrap_or_default()),
        (Some(b), true) => format!("on {b}, which holds no commit"),
        (Some(b), false) => format!("on {b}"),
    };
    if is_own(root) {
        return match (git(root, &["config", "--get", BRANCH]).or_else(|| head.clone()), &head) {
            (Some(b), Some(h)) if b == *h && (!unborn || rev(root, crate::store::LAST).is_some()) => Ok(Setup::Own(b)),
            (Some(b), Some(h)) if b == *h => Err(Problem::new(format!("these books are their own home, and their branch {b} holds no commit: commit their files ")).with(Mend::CommitAll, |c| format!("({c})"))),
            (Some(b), _) => Err(Problem::new(format!("these books are their own home, and abo changes them on their branch {b} alone; HEAD is {}", at(&head))).with(Mend::Checkout(b), |c| format!(": {c}"))),
            (None, _) => Err(Problem::new(format!("these books are their own home, and abo changes them on one branch alone; HEAD is {}: check out the branch that holds them", at(&head)))),
        };
    }
    let Some(h) = of(root) else {
        // The branch that follows a home, which a clone is changed on: not
        // one whose upstream is gone, the home's branch renamed say.
        let follows = git(root, &["for-each-ref", "--format=%(refname:short) %(upstream) %(upstream:track)", "refs/heads"]).unwrap_or_default();
        let follows = follows.lines().map(|l| l.split(' ').collect::<Vec<_>>()).find(|w| w.get(1).is_some_and(|u| !u.is_empty()) && w.get(2) != Some(&"[gone]"));
        let none = match &head {
            Some(_) if !unborn => ", which follows no home",
            _ => "",
        };
        // Books with no remote follow no home: making them their own is
        // the mend that is left.
        let why = Problem::new(format!("these books are not their own home, and HEAD is {}{none}: abo changes a clone of a bare home only on the branch that follows the home's: ", at(&head)));
        let why = match follows.map(|w| w[0].to_string()) {
            Some(b) => why.with(Mend::Checkout(b), |c| format!("{c}, the branch that follows the home")),
            None if git(root, &["remote"]).is_none() => return Err(why.with(Mend::OwnHome, |c| format!("these have no home to follow. Make them their own, {c}"))),
            None => why.with(Mend::Upstream, |c| format!("have this one follow it, by the names it has there, {c}")),
        };
        return Err(match git(root, &["remote"]) {
            None => why.with(Mend::OwnHome, |c| format!(". Or make them their own home, {c}")),
            Some(_) => why,
        });
    };
    if let Some(dir) = &h.local {
        if !bare(dir) {
            return Err(not_bare(&h, dir));
        }
        if let Some(held) = git(dir, &["symbolic-ref", "-q", "HEAD"]).filter(|b| *b != h.branch && rev(dir, b).is_some()) {
            return Err(other_branch(root, &h, &held));
        }
    }
    Ok(Setup::Clone(h))
}

fn bare(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--is-bare-repository"]).is_some_and(|b| b == "true")
}

fn not_bare(h: &Home, dir: &Path) -> Problem {
    // A clone of a clone: its home is the home of the clone it follows.
    if let Some(up) = of(dir).filter(|u| u.remote != "." && !is_own(dir)) {
        let url = up.local.and_then(|p| p.canonicalize().ok()).map_or(up.url, |p| p.display().to_string());
        return Problem::new(format!("the books' home, {}, is a clone with a working tree, and its home is {url}: abo changes a clone of that home alone. Follow it: ", h.named())).with(Mend::Follow { remote: h.remote.clone(), url }, Mend::to_string);
    }
    let bare = format!("{}.git", h.url.trim_end_matches('/').trim_end_matches("/.git"));
    Problem::new(format!("the books' home, {}, has a working tree: abo changes a clone only where its home is a bare repository, as a push would change the files under whoever works there. Make a bare home of it, ", h.named()))
        .with(Mend::BareHome { url: h.url.clone(), bare, remote: h.remote.clone() }, |c| format!("{c}, and work in clones of that alone"))
        .with(Mend::OwnHome, |c| format!("; or make these books their own home, {c}, and their home takes no change of theirs"))
}

fn other_branch(root: &Path, h: &Home, held: &str) -> Problem {
    let b = held.trim_start_matches("refs/heads/");
    // The clone's branch of that name, where it has one; else one made,
    // which follows the home's.
    let mend = match rev(root, held) {
        Some(_) => Mend::Checkout(b.into()),
        None => Mend::Track { remote: h.remote.clone(), branch: b.into() },
    };
    Problem::new(format!("the books' home, {}, holds the books on its branch {b} alone, and HEAD follows {}: abo changes a clone on the home's branch alone: ", h.url, h.branch.trim_start_matches("refs/heads/"))).with(mend, Mend::to_string)
}

fn unreached(root: &Path, h: &Home, e: impl std::fmt::Display) -> String {
    let then = match rev(root, SENT) {
        Some(c) => format!("reach it. {}, given before, waits: the next command that changes the books, once it is reached, makes that change first; do not give it again", what(root, &c)),
        None => "reach it, and run the command again".into(),
    };
    format!("the books' home, {}, cannot be reached ({e:#}), and abo makes a change only on the home's last commit: {then}", h.named())
}

/// What the repository `remote` names holds: `refs/abo/home` or not, the
/// branch its HEAD names, and its branches: read there, `git ls-remote`.
struct There {
    abos: bool,
    head: Option<String>,
    branches: Vec<String>,
}

fn read(root: &Path, remote: &str) -> Result<There> {
    let ls = repo::git_in(root, &["ls-remote", "--symref", "--", remote, "HEAD", BARE, "refs/heads/*"])?;
    let head = ls.lines().find_map(|l| Some(l.strip_prefix("ref: ")?.strip_suffix("\tHEAD")?.to_string()));
    let names: Vec<&str> = ls.lines().filter(|l| !l.starts_with("ref: ")).filter_map(|l| Some(l.split_once('\t')?.1)).collect();
    Ok(There { abos: names.contains(&BARE), head, branches: names.into_iter().filter(|n| n.starts_with("refs/heads/")).map(String::from).collect() })
}

/// The setup of the books at `root` (MODEL.md §8), as a change judges it:
/// `setup`, and the home read (`read`). Books that are their own home and
/// follow a bare home of abo's are refused; one not reached, not.
pub fn judge(root: &Path) -> std::result::Result<Setup, Problem> {
    let h = match setup(root)? {
        Setup::Clone(h) => h,
        Setup::Own(b) => {
            if let Some(h) = of(root).filter(|h| h.remote != ".").filter(|h| read(root, &h.remote).is_ok_and(|t| t.abos)) {
                return Err(Problem::new(format!("these books are their own home, and their branch {b} follows {}, a bare home of abo's: two homes give one number twice. Where they are a clone of that home, ", h.named()))
                    .with(Mend::NotOwn, Mend::to_string)
                    .with(Mend::NoUpstream, |c| format!("; where they are books of their own, {c}")));
            }
            return Ok(Setup::Own(b));
        }
    };
    let there = read(root, &h.remote).map_err(|e| Problem::new(unreached(root, &h, e)))?;
    if !there.abos {
        return Err(Problem::new(format!("the books' home, {}, is not a bare home of abo's: abo changes a clone only where its home is a bare repository that takes abo's history alone. Where it is one, run ", h.named()))
            .with(Mend::Install, |c| format!("{c} in it"))
            .with(Mend::OwnHome, |c| format!("; else make these books their own home, {c}, and their home takes no change of theirs")));
    }
    // The home holds the books on the branch its HEAD names, as a case of
    // each: that one there, another alone, or none at all.
    let short = |b: &str| b.trim_start_matches("refs/heads/").to_string();
    match there.head {
        Some(held) if there.branches.contains(&held) && held == h.branch => {}
        Some(held) if there.branches.contains(&held) => return Err(other_branch(root, &h, &held)),
        held => {
            let Some(b) = there.branches.iter().find(|b| **b == h.branch).or(there.branches.first()) else {
                let to = held.unwrap_or_else(|| h.branch.clone());
                return Err(Problem::new(format!("the books' home, {}, holds no branch, and so no books: push the books there first, ", h.named())).with(Mend::PushNew { remote: h.remote.clone(), branch: short(&to) }, Mend::to_string));
            };
            return Err(Problem::new(format!("the books' home, {}, names {} as its branch, which it does not hold; it holds {}. Run ", h.named(), held.as_deref().map_or("no branch".into(), short), short(b))).with(Mend::SetHead(short(b)), |c| format!("{c} in it")));
        }
    }
    Ok(Setup::Clone(h))
}

/// Whether a change whose answer was not heard is made, said in words.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub made: bool,
    pub said: String,
}

/// What a change sent to the home came to, by the home's last commit
/// (MODEL.md §8): made where that holds its commit; not made, for good,
/// where the home has moved on without it, as it then takes it no more;
/// open where the home's last commit is still the one it was made on, and a
/// push under way may yet land.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Made,
    Not,
    Open,
}

fn fate(root: &Path, c: &str, tip: &str) -> Fate {
    if below(root, c, tip) {
        Fate::Made
    } else if below(root, tip, c) {
        Fate::Open
    } else {
        Fate::Not
    }
}

/// A commit as its change is said: by its subject.
pub(crate) fn what(root: &Path, c: &str) -> String {
    format!("\"{}\"", git(root, &["log", "-1", "--format=%s", c]).unwrap_or_default())
}

/// The change that waits given up: it is known not to be taken, or made.
/// False where it is there still, and the next command finds what became
/// of it: nothing is said not made then that may yet be sent.
pub(crate) fn drop_sent(root: &Path) -> bool {
    rev(root, SENT).is_none() || repo::git_in(root, &["update-ref", "-d", SENT]).is_ok()
}

/// The id of the change that waits, if one does.
pub(crate) fn waits(root: &Path) -> Option<String> {
    let log = crate::store::log_at(root, &rev(root, SENT)?)?;
    Some(crate::log::Line::read(log.lines().last()?)?.name())
}

/// Where git pushes for the home, if that is another address than it
/// fetches the home from: what is taken there, the home may not hold.
fn elsewhere(root: &Path, h: &Home) -> Option<String> {
    let url = |a: &[&str]| repo::git_in(root, &[&["remote", "get-url"][..], a, &["--", &h.remote]].concat()).map(|u| u.trim().to_string()).ok();
    let (to, home) = (url(&["--push"])?, url(&[])?);
    (to != home).then(|| format!("git pushes to {to}, and not to the home: {} has it push there", Mend::PushThere { remote: h.remote.clone(), url: home }))
}

/// How a change that waits is given up: the home, refusing it in no words
/// abo knows, would hold every change after it up.
fn give_up(c: &Mend) -> String {
    format!(" Do not give it again; where the home will never take it, {c} gives it up, and it is not made")
}

fn rev(root: &Path, r: &str) -> Option<String> {
    repo::git_in(root, &["rev-parse", "--verify", "-q", &format!("{r}^{{commit}}")]).ok().map(|h| h.trim().to_string())
}

fn below(root: &Path, a: &str, b: &str) -> bool {
    repo::git_in(root, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

/// The home's branch fetched: the home, its last commit as it was fetched
/// before, and now; or the branch of books that are their own home. Refused
/// where the home cannot be reached, or is none of abo's.
fn fetched(root: &Path) -> Result<std::result::Result<(Home, String, String), String>> {
    let h = match judge(root)? {
        Setup::Own(b) => return Ok(Err(b)),
        Setup::Clone(h) => h,
    };
    let was = rev(root, &h.tracking).unwrap_or_default();
    let spec = format!("+{}:{}", h.branch, h.tracking);
    repo::git_in(root, &["fetch", "-q", "--no-tags", "--", &h.remote, &spec]).map_err(|e| anyhow::anyhow!(unreached(root, &h, e)))?;
    // Fetched just now.
    let tip = rev(root, &h.tracking).with_context(|| format!("{} was fetched, and is not there", h.tracking))?;
    Ok(Ok((h, was, tip)))
}

/// The books at `root` compared with their home, fetched, for `abo check`:
/// nothing in them is changed. What there is to say, if anything: the home
/// not reached, or not at the commit these books are at; and a change that
/// waits, or waited and is made.
pub fn compared(root: &Path) -> Option<Pulled> {
    let (h, _, tip) = match fetched(root) {
        Ok(Ok(f)) => f,
        Ok(Err(_)) => return None,
        Err(e) => return Some(Pulled::Apart(e.into())),
    };
    let head = rev(root, "HEAD").unwrap_or_default();
    let sent = rev(root, SENT).map(|c| (fate(root, &c, &tip), what(root, &c)));
    if let Some((Fate::Open | Fate::Not, what)) = &sent {
        return Some(Pulled::Behind(Problem::new(format!("{what}, sent to the books' home, {}, whose answer was not heard, waits: the next command that changes the books makes it first, and says what became of it.", h.named())).with(Mend::GiveUp, give_up)));
    }
    if head != tip && !below(root, &head, &tip) {
        return apart(root, &h).map(Pulled::Behind);
    }
    // Said here, it waits no more.
    drop_sent(root);
    let told = sent.map(|(_, what)| Told { made: true, said: format!("{what}, given before, whose answer was not heard then, is made: the books' home, {}, holds it", h.named()) });
    if head == tip {
        return told.map(Pulled::Settled);
    }
    let n = git(root, &["rev-list", "--count", &format!("{head}..{tip}")]).unwrap_or_default();
    let (s, them) = if n == "1" { ("", "it") } else { ("s", "them") };
    let told = told.map(|t| format!(". {}", t.said)).unwrap_or_default();
    Some(Pulled::Behind(Problem::new(format!("these books are behind their home, {}, which holds {n} commit{s} they do not: ", h.named())).with(Mend::Restore, |c| format!("{c} brings {them} in, as does the next abo command that changes the books{told}"))))
}

/// The home as it was fetched just now, for a change or a page.
pub(crate) struct Seen {
    /// Its branch as it was fetched before.
    was: String,
    tip: String,
    /// The commit of the change that waits, if one does.
    pub waits: Option<String>,
}

/// The home of the books at `root` fetched, and the books' commit with it;
/// none where they are their own, which are set up so. Refused, with the mend,
/// where it cannot be reached.
pub(crate) fn look(root: &Path) -> Result<Option<Seen>> {
    match fetched(root)? {
        Ok((_, was, tip)) => Ok(Some(Seen { was, tip, waits: rev(root, SENT) })),
        Err(b) => {
            own(root, Some(&b));
            Ok(None)
        }
    }
}

impl Seen {
    /// The files on disk written as the home's last commit holds them, where
    /// they are of another: what it wrote over, or could not write, is said.
    pub fn forward(&self, root: &Path) {
        if repo::head(root) != self.tip {
            crate::files::print(root, &self.tip, &[&self.was]).said.into_iter().for_each(crate::store::note);
        }
    }

    /// The commit `c` of the change that waits, sent again unless the home
    /// holds it: made, true; false where the home moved on without it, and
    /// takes that commit no more.
    pub fn again(&mut self, root: &Path, c: &str) -> Result<bool> {
        match fate(root, c, &self.tip) {
            Fate::Made => {}
            Fate::Not => return Ok(false),
            Fate::Open => match send(root, c, true) {
                Ok(_) => self.tip = c.into(),
                Err(e) if matches!(e.downcast_ref(), Some(NotTaken::Moved)) => return Ok(false),
                Err(e) => return Err(e),
            },
        }
        drop_sent(root);
        Ok(true)
    }
}

/// What `pull` or `compared` found to say.
#[derive(Clone, Debug)]
pub enum Pulled {
    /// The books are behind their home, or a change waits: the next change
    /// makes it so itself.
    Behind(Problem),
    /// A change that waited is made, or refused for good.
    Settled(Told),
    /// The home not reached, or a setup or a history it does not take: the
    /// books are as last fetched, and take no change.
    Apart(Problem),
}

/// What a push came to.
enum Pushed {
    Taken,
    /// The home held the very commit already.
    Held,
    /// By the home, or by git before it: what was said.
    Refused(String),
    /// Sent, or perhaps sent, and no answer heard.
    Unheard(String),
    /// The home not reached, and nothing sent.
    Unsent(String),
}

/// Commit `c` pushed to the home's branch.
fn push(root: &Path, h: &Home, c: &str) -> Pushed {
    let to = format!("{c}:{}", h.branch);
    let out = match repo::git().current_dir(root).args(["push", "--porcelain", "--", &h.remote, &to]).output() {
        Ok(o) => o,
        Err(e) => return Pushed::Unsent(format!("git could not be run: {e}")),
    };
    if out.status.success() {
        // Without -q, which keeps `=`, nothing to send, unsaid.
        let held = String::from_utf8_lossy(&out.stdout).lines().any(|l| l.starts_with("=\t"));
        return if held { Pushed::Held } else { Pushed::Taken };
    }
    // What the home said, on stderr; and git's reason, which `--porcelain`
    // writes on stdout, on the line of the ref refused: `!\t<ref>\t<reason>`.
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let mut said: Vec<String> = err.lines().map(|l| l.trim_start_matches("remote:").trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with("error: failed to push") && !l.starts_with("hint:")).collect();
    let reasons: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.strip_prefix("!\t")).map(|l| l.rsplit('\t').next().unwrap_or(l).to_string()).collect();
    let rejected = reasons.iter().any(|r| r.contains("rejected]"));
    said.extend(reasons);
    if said.is_empty() {
        said.push("it gave no reason".into());
    }
    let said = said.join(" ");
    // git's words where the line fails before the home has answered at all,
    // and nothing is sent yet; and no word of a line, where a hook of these
    // books refused the push before it began.
    let unmet = ["Could not read from remote repository", "hung up upon initial contact", "unable to access"].iter().any(|w| err.contains(w));
    let hook = out.status.code() == Some(1) && !["hung up", "disconnect", "fatal:", "RPC failed"].iter().any(|w| err.contains(w));
    match (rejected, unmet, hook) {
        (true, ..) | (_, _, true) => Pushed::Refused(said),
        (_, true, _) => Pushed::Unsent(said),
        _ => Pushed::Unheard(said),
    }
}

/// Why the home does not hold a change's commit sent to it.
#[derive(Debug)]
pub(crate) enum NotTaken {
    /// Its branch is no longer at the commit the change was made on.
    Moved,
    /// Refused, every push of it answered: said, with why.
    Refused(String),
    /// An answer was not heard: the change waits (MODEL.md §5.6).
    Waits(Problem),
}

impl std::fmt::Display for NotTaken {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            NotTaken::Moved => write!(f, "the books' home took another's change first"),
            NotTaken::Refused(s) => f.write_str(s),
            NotTaken::Waits(p) => p.fmt(f),
        }
    }
}

impl std::error::Error for NotTaken {}

/// A change's commit `c`, made in git's store alone, sent to the home: made
/// once the home holds it. False where the books are their own home, and
/// nothing is sent. `before`: pushed before, and an answer not heard. `SENT`
/// keeps `c` from before its first push until the caller is done with it.
pub(crate) fn send(root: &Path, c: &str, before: bool) -> Result<bool> {
    if is_own(root) {
        return Ok(false);
    }
    // Neither: never taken for books that are their own home, whose change
    // would be made here alone.
    let h = of(root).context("abo could not read which home these books have, so the change is not made; run the command again")?;
    repo::git_in(root, &["update-ref", SENT, c])?;
    let waits = |said: String| Err(NotTaken::Waits(Problem::new(format!("the books' home, {}, was not heard to take {}: {said}. The change waits, and is kept here: the next command that changes the books, or page of abo-web's, makes it first, once the home is reached, and says what became of it.", h.named(), what(root, c))).with(Mend::GiveUp, give_up)).into());
    // Not made, where nothing is left that may send it.
    let refused = |said: String, then: &str| match drop_sent(root) {
        true => Err(NotTaken::Refused(format!("the books' home, {}, {said}; the change is not made. {then}", h.named())).into()),
        false => waits(said),
    };
    let spec = format!("+{}:{}", h.branch, h.tracking);
    let mut unheard = before;
    let mut tries = 0;
    loop {
        tries += 1;
        let (said, mut again) = match push(root, &h, c) {
            Pushed::Taken | Pushed::Held => match elsewhere(root, &h) {
                None => return Ok(true),
                Some(said) => (said, false),
            },
            Pushed::Unsent(said) if !unheard => return refused(format!("was not reached to send the change: {said}"), "Run the command again once it is"),
            // Another push being taken, whose lock it holds a moment.
            Pushed::Refused(said) => (said.clone(), said.contains("lock") && tries < 20), // git's words
            Pushed::Unsent(said) => (said, false),
            Pushed::Unheard(said) => {
                unheard = true;
                (said, tries == 1)
            }
        };
        // What refused it, or fell silent, says nothing of a push before,
        // which the home may have taken: its last commit does.
        let tip = repo::git_in(root, &["fetch", "-q", "--no-tags", "--", &h.remote, &spec]).ok().and_then(|_| rev(root, &h.tracking));
        match tip.as_ref().map(|tip| fate(root, c, tip)) {
            Some(Fate::Made) => return Ok(true),
            Some(Fate::Not) => return Err(NotTaken::Moved.into()),
            Some(Fate::Open) => {}
            None => again = false,
        }
        if again {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        if !unheard {
            return refused(format!("did not take the change: {said}"), "What refused it is to be mended first; then run the command again");
        }
        return waits(said);
    }
}

/// What `HEAD` holds that the home, as last fetched, does not, said with
/// its mend; none where HEAD is the home's last commit or behind it.
fn apart(root: &Path, h: &Home) -> Option<Problem> {
    let head = rev(root, "HEAD")?;
    let tip = rev(root, &h.tracking)?;
    if below(root, &head, &tip) {
        return None;
    }
    let count = |range: String| repo::git_in(root, &["rev-list", "--count", &range]).ok().and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(0);
    let (ours, theirs) = (count(format!("{tip}..{head}")), count(format!("{head}..{tip}")));
    let commits = |n: usize| format!("{n} commit{}", if n == 1 { "" } else { "s" });
    let mut s = format!("these books hold {} their home, {}, does not", commits(ours), h.named());
    if theirs > 0 {
        s += &format!(", and it {} they do not", commits(theirs));
    }
    s += ": the books are the home's, and abo writes the files here again once these are sent there, or put aside";
    let (remote, branch) = (h.remote.clone(), h.branch.trim_start_matches("refs/heads/").to_string());
    match (theirs, admits(root, Some(&tip), &head)) {
        (0, Ok(())) => Some(Problem::new(s + ". The home takes them, as each is abo's or leaves abo's files as they were: send them, ").with(Mend::Push { remote, branch }, Mend::to_string)),
        (_, why) => {
            if let Err(why) = why {
                s += &format!(". The home would not take them: {why}");
            }
            let journal = crate::store::HAND;
            // Commits that change the hand journal alone: put on the home's.
            let files = repo::git_in(root, &["log", "--format=", "--name-only", &format!("{tip}..{head}")]).unwrap_or_default();
            if files.lines().all(|f| f.is_empty() || f == journal) {
                return Some(Problem::new(s + &format!(". They change {journal} alone: put them on the home's, ")).with(Mend::Rebase { remote, branch }, Mend::to_string));
            }
            let short = &head[..head.len().min(7)];
            // The hand journal is the person's, not the books': written
            // back where the home's is as it was when the two parted, else
            // merged by hand.
            let hand = |r: &str| repo::git_bytes(root, &format!("{r}:{journal}")).ok();
            let base = repo::git_in(root, &["merge-base", &tip, &head]).map(|b| b.trim().to_string()).unwrap_or_default();
            let (mine, home) = (hand(&head), hand(&tip));
            let back = mine != home && home == hand(&base);
            let aside = Mend::Aside { commit: short.into(), home: h.short(), hand: back.then(|| journal.into()) };
            let why = Problem::new(s + ". Keep them aside and take the home's: ").with(aside, |c| format!("{c}, once anything not committed is committed or taken out"));
            let mut s = String::new();
            if back {
                s += &format!(", which writes your {journal} back as these books hold it, the home's unchanged since they parted");
            } else if mine != home {
                s += &format!(". The home's {journal} and yours both changed since they parted: merge yours, {}, into the home's, {journal}, by hand", Mend::Show { commit: format!("aside-{short}"), file: journal.into() });
            }
            let lost = lost(root, &tip, &head);
            let filed = repo::git_in(root, &["diff", "--name-only", "--no-renames", "--diff-filter=A", &base, &head, "--", "bills", "contracts", "corporate"]).unwrap_or_default();
            let docs = if filed.lines().any(|f| !f.ends_with("/index")) { format!(". The documents they filed are on aside-{short}") } else { String::new() };
            if lost.is_empty() {
                s += "; no change of the books is in them but the home's";
            } else {
                s += &format!("; then make again what the home does not hold, each as the books then stand: an id or a number said here is of the books kept aside, and the home's may be another's{docs}:\n  {}", lost.join("\n  "));
            }
            Some(why.and(s))
        }
    }
}

/// The changes `head` holds that `tip` does not, oldest first: each said by
/// what it did, its commit's subject, and not as its command, whose ids,
/// numbers and paths are of books gone by; but for those undone since, and
/// the undoing. A commit that changes abo's files with no line, by its
/// subject too.
fn lost(root: &Path, tip: &str, head: &str) -> Vec<String> {
    let log = |r: &str| repo::git_bytes(root, &format!("{r}:{}", crate::log::PATH)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let home = log(tip);
    let held: std::collections::BTreeSet<&str> = home.lines().collect();
    let undo = |l: &crate::log::Line| l.argv().is_some_and(|a| crate::log::undoes(&a));
    // Each with whether an undo after it takes it back.
    let mut said: Vec<(bool, String)> = vec![];
    let commits = repo::git_in(root, &["rev-list", "--reverse", "--no-merges", &format!("{tip}..{head}")]).unwrap_or_default();
    for c in commits.lines().filter(|c| changes_ours(root, c)) {
        let about = |f: &str| repo::git_in(root, &["log", "-1", &format!("--format={f}"), c]).unwrap_or_default().trim().to_string();
        if !changed_log(root, c) {
            said.push((false, format!("commit {}, which changes abo's files with no line of the log: what it did, abo has not booked", about("%h %an: %s"))));
            continue;
        }
        let mine = log(c);
        let Some(last) = mine.lines().last().filter(|l| !held.contains(l)) else { continue };
        match crate::log::Line::read(last) {
            Some(l) if undo(&l) && said.last().is_some_and(|(back, _)| *back) => drop(said.pop()),
            l => said.push((l.is_some_and(|l| !undo(&l)), about("%an <%ae>, %as: %s"))),
        }
    }
    said.into_iter().map(|(_, s)| s).collect()
}

fn changed(root: &Path, c: &str) -> Vec<String> {
    repo::git_in(root, &["diff-tree", "--no-commit-id", "--root", "--name-only", "-r", "-z", c]).unwrap_or_default().split('\0').filter(|p| !p.is_empty()).map(String::from).collect()
}

fn changed_log(root: &Path, c: &str) -> bool {
    changed(root, c).iter().any(|p| p == crate::log::PATH)
}

/// Whether commit `c` changes one of abo's files (MODEL.md §7.1): the hand
/// journal is the person's.
fn changes_ours(root: &Path, c: &str) -> bool {
    changed(root, c).iter().any(|p| p != crate::store::HAND && crate::store::ours(p))
}

/// Whether the home takes `new` over `old` (none where the branch is new):
/// a fast-forward, adding no merge; its log extending the old one's; and
/// each commit it adds that changes abo's files a commit of abo's. A new
/// branch: the last commit that changed its log is abo's.
pub fn admits(root: &Path, old: Option<&str>, new: &str) -> std::result::Result<(), String> {
    let short = |c: &str| repo::git_in(root, &["log", "-1", "--format=%h, \"%s\"", c]).map(|s| s.trim().to_string()).unwrap_or_else(|_| c.to_string());
    let Some(old) = old else {
        return match crate::store::abos_last(root, new) {
            true => Ok(()),
            false => Err(format!("{} is in no commit of abo's at {}", crate::log::PATH, short(new))),
        };
    };
    if !below(root, old, new) {
        return Err(format!("{} does not follow the home's last commit, {}: the home's history would lose commits", short(new), short(old)));
    }
    let added = repo::git_in(root, &["rev-list", "--reverse", "--parents", &format!("{old}..{new}")]).map_err(|e| e.to_string())?;
    for l in added.lines() {
        let mut w = l.split_whitespace();
        let c = w.next().unwrap_or_default();
        if w.count() > 1 {
            return Err(format!("{} is a merge, and the books' history takes none", short(c)));
        }
    }
    let at = |r: &str| repo::git_bytes(root, &format!("{r}:{}", crate::log::PATH)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    // The home's log as abo reads it: that of its last commit of abo's, so
    // that a copy may write back a log changed by hand in the home.
    let (was, now) = (crate::store::abos_log(root, old).unwrap_or_else(|| at(old)), at(new));
    let mut on = now.lines();
    if !was.lines().all(|l| on.next() == Some(l)) {
        return Err(format!("{} at {} does not extend the home's: a line of it is changed or taken out", crate::log::PATH, short(new)));
    }
    for l in added.lines() {
        let c = l.split_whitespace().next().unwrap_or_default();
        if changes_ours(root, c) && !crate::store::is_abos(root, c) {
            return Err(format!("{} changes abo's files and is not a commit of abo's: its message does not hold the command of its log's last line", short(c)));
        }
    }
    Ok(())
}

/// The hook's work, run by git in the home as each push comes (MODEL.md
/// §8): each branch's old and new commit, read from standard input,
/// refused unless the home takes it. Books with a working tree take no
/// push; a bare home takes none but to the branch it holds.
pub fn receive() -> Result<()> {
    let root = PathBuf::from(".");
    if !bare(&root) {
        bail!("these books have a working tree, and take no push: books that are their own home are changed in them alone, and a clone pushes to a bare home (MODEL.md §8). Make the copy that pushes its own home, {}, or keep the books in a bare home and clone it", Mend::OwnHome);
    }
    let held = git(&root, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)?;
    let zero = |h: &str| h.bytes().all(|b| b == b'0');
    for l in input.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        let [old, new, name] = w[..] else { continue };
        if !name.starts_with("refs/heads/") {
            continue;
        }
        let b = name.trim_start_matches("refs/heads/");
        let why = if name != held {
            // Another branch: taken out, as it holds none of the books'
            // history, but never made or moved.
            (!zero(new)).then(|| format!("the home holds the books on its branch {} alone, and takes no other", held.trim_start_matches("refs/heads/")))
        } else if zero(new) {
            Some(format!("{b} holds the books, and the home keeps it"))
        } else {
            admits(&root, (!zero(old)).then_some(old), new).err()
        };
        if let Some(why) = why {
            bail!("the books' home takes no such history, on {b}: {why}. abo makes each change on the home's last commit and sends it here; fetch the home's history and make yours again on it");
        }
    }
    Ok(())
}

/// Says that a hook is abo's.
const MARK: &str = "# abo's: the books' home takes only abo's history (MODEL.md §8).";

/// The hook before a push: `abo receive`.
fn hook() -> String {
    let exe = std::env::current_exe().ok().filter(|p| p.file_stem().is_some_and(|s| s == "abo")).map(|p| p.display().to_string()).unwrap_or_else(|| "abo".into());
    let q = format!("'{}'", exe.replace('\'', r"'\''"));
    format!("#!/bin/sh\n{MARK}\nabo={q}\ncommand -v \"$abo\" >/dev/null 2>&1 || abo=abo\nexec \"$abo\" receive\n")
}

/// abo's hook installed in the repository at `dir`, the one after a push,
/// which an abo before kept, taken out; refused where it cannot be, or
/// where another hook is in its place.
fn hooks(dir: &Path) -> Result<()> {
    let at = git(dir, &["rev-parse", "--git-path", "hooks"]).context("git names no place for its hooks")?;
    let to = dir.join(at);
    let at = to.join("post-receive");
    if std::fs::read_to_string(&at).is_ok_and(|t| t.contains(MARK)) {
        std::fs::remove_file(&at).with_context(|| format!("{} could not be taken out", at.display()))?;
    }
    let at = to.join("pre-receive");
    let text = hook();
    match std::fs::read_to_string(&at) {
        Ok(t) if !t.contains(MARK) => bail!("{} is another's hook, and abo's, which keeps the home's history, belongs in its place: move it out first", at.display()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).with_context(|| format!("{} could not be read", at.display())),
        Ok(t) if t == text => {}
        _ => std::fs::create_dir_all(&to).and_then(|()| crate::store::write_whole(&at, text.as_bytes(), true)).with_context(|| format!("{} could not be written", at.display()))?,
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if std::fs::metadata(&at)?.permissions().mode() & 0o111 != 0o111 {
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).with_context(|| format!("{} could not be made executable", at.display()))?;
        }
    }
    Ok(())
}

/// A key of git's configuration set to `value`, where it is not.
fn set(dir: &Path, key: &str, value: &str) {
    if git(dir, &["config", "--get", key]).as_deref() != Some(value) {
        // Ignored: books abo cannot write in keep what they have (`own`).
        let _ = repo::git_in(dir, &["config", key, value]);
    }
}

/// The books at `root` made their own home, changed on `branch` where none
/// is recorded (MODEL.md §8): so set, with abo's hook, which refuses every
/// push, as git's `receive.denyCurrentBranch=refuse` does to the branch
/// checked out. Done quietly: books abo cannot write in keep what they have.
pub fn own(root: &Path, branch: Option<&str>) {
    set(root, KEY, "self");
    if let (Some(b), None) = (branch, git(root, &["config", "--get", BRANCH])) {
        set(root, BRANCH, b);
    }
    // Ignored where it cannot be: git itself refuses a push to the branch
    // checked out, by the setting below.
    let _ = hooks(root);
    set(root, "receive.denyCurrentBranch", "refuse");
    // Pushes from them are the person's own, a backup's say: no option an
    // earlier build added goes with them.
    if git(root, &["config", "--get-all", "push.pushOption"]).is_some_and(|o| o.lines().any(|l| l == FROM_OWN)) {
        // Ignored: as `set`.
        let _ = repo::git_in(root, &["config", "--unset-all", "push.pushOption", &format!("^{FROM_OWN}$")]);
    }
}

/// `abo receive --install`: the bare repository at `dir` made a home of
/// abo's, its hook and the ref its clones look for; by this alone. Books
/// with a working tree are made their own home otherwise.
pub fn install(dir: &Path) -> Result<()> {
    if !bare(dir) {
        bail!("{} has a working tree: {} makes a bare repository the home of its clones. Books with a working tree are their own home, by `abo init` or {}", dir.display(), Mend::Install, Mend::OwnHome);
    }
    // The hook before the ref that makes it a home: without the one, no
    // clone takes it for one.
    hooks(dir).context("the repository is not made a home of abo's")?;
    if git(dir, &["rev-parse", "-q", "--verify", BARE]).is_none() {
        let tree = repo::git_input(dir, &["hash-object", "-w", "-t", "tree", "--stdin"], &[], b"")?;
        repo::git_in(dir, &["update-ref", BARE, tree.trim()]).context("the repository is not made a home of abo's")?;
    }
    Ok(())
}

/// The directory a home's URL names, where it is on this computer.
fn local(root: &Path, url: &str) -> Option<PathBuf> {
    let p = url.strip_prefix("file://").unwrap_or(url);
    if url.contains("://") && !url.starts_with("file://") {
        return None;
    }
    let p = root.join(p);
    p.is_dir().then_some(p)
}
