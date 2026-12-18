//! The two setups abo works in (MODEL.md §8): books that are their own
//! home, and a clone of a bare home on the one branch that home holds.
//! Every other is refused, with its mend. A change in a clone is made on
//! the home's last commit and reaches the home before it is said made; the
//! home takes no other history.

use crate::repo;
use anyhow::{bail, Context as _, Result};
use std::path::{Path, PathBuf};

/// The key of git's configuration that makes books their own home, set to
/// `self` by `abo init`, `abo upgrade`, or by hand: the mend `MAKE_OWN`.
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
pub const MAKE_OWN: &str = "`git config abo.home self`";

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

pub fn setup(root: &Path) -> std::result::Result<Setup, String> {
    let head = git(root, &["symbolic-ref", "-q", "--short", "HEAD"]);
    let unborn = rev(root, "HEAD").is_none();
    let at = |b: &Option<String>| match (b, unborn) {
        (None, _) => format!("detached, at {}", git(root, &["rev-parse", "--short", "HEAD"]).unwrap_or_default()),
        (Some(b), true) => format!("on {b}, which holds no commit"),
        (Some(b), false) => format!("on {b}"),
    };
    if is_own(root) {
        return match (git(root, &["config", "--get", BRANCH]).or_else(|| head.clone()), &head) {
            (Some(b), Some(h)) if b == *h && !unborn => Ok(Setup::Own(b)),
            (Some(b), _) => Err(format!("these books are their own home, and abo changes them on their branch {b} alone; HEAD is {}: `git checkout {b}`", at(&head))),
            (None, _) => Err(format!("these books are their own home, and abo changes them on one branch alone; HEAD is {}: `git checkout <branch>`, the branch that holds them", at(&head))),
        };
    }
    let Some(h) = of(root) else {
        // The branch that follows a home, which a clone is changed on: not
        // one whose upstream is gone, the home's branch renamed say.
        let follows = git(root, &["for-each-ref", "--format=%(refname:short) %(upstream) %(upstream:track)", "refs/heads"]).unwrap_or_default();
        let follows = follows.lines().map(|l| l.split(' ').collect::<Vec<_>>()).find(|w| w.get(1).is_some_and(|u| !u.is_empty()) && w.get(2) != Some(&"[gone]"));
        let mend = match follows.map(|w| w[0]) {
            Some(b) => format!("`git checkout {b}`, the branch that follows the home"),
            None => "`git fetch <remote>`, then `git branch -u <remote>/<branch>`, the home's branch".into(),
        };
        let none = match &head {
            Some(_) if !unborn => ", which follows no home",
            _ => "",
        };
        // Books with no remote follow no home: making them their own is
        // the mend that is left.
        let own = match git(root, &["remote"]) {
            None => format!(". Or make them their own home, {MAKE_OWN}"),
            Some(_) => String::new(),
        };
        return Err(format!("these books are not their own home, and HEAD is {}{none}: abo changes a clone of a bare home only on the branch that follows the home's: {mend}{own}", at(&head)));
    };
    if let Some(dir) = &h.local {
        if !bare(dir) {
            return Err(not_bare(&h, dir));
        }
        if let Some(held) = git(dir, &["symbolic-ref", "-q", "HEAD"]).filter(|b| *b != h.branch) {
            return Err(other_branch(root, &h, &held));
        }
    }
    Ok(Setup::Clone(h))
}

fn bare(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--is-bare-repository"]).is_some_and(|b| b == "true")
}

fn not_bare(h: &Home, dir: &Path) -> String {
    // A clone of a clone: its home is the home of the clone it follows.
    if let Some(up) = of(dir).filter(|u| u.remote != "." && !is_own(dir)) {
        let url = up.local.and_then(|p| p.canonicalize().ok()).map_or(up.url, |p| p.display().to_string());
        return format!("the books' home, {}, is a clone with a working tree, and its home is {url}: abo changes a clone of that home alone. Follow it: `git remote set-url {} {url}`", h.named(), h.remote);
    }
    format!(
        "the books' home, {}, has a working tree: abo changes a clone only where its home is a bare repository, as a push would change the files under whoever works there. Make the home bare (`git clone --bare {} <home>.git`, and here `git remote set-url {} <home>.git`), and work in clones of it alone; or make these books their own home, {MAKE_OWN}, and their home takes no change of theirs",
        h.named(),
        h.url,
        h.remote
    )
}

fn other_branch(root: &Path, h: &Home, held: &str) -> String {
    let b = held.trim_start_matches("refs/heads/");
    // The clone's branch of that name, where it has one; else one made,
    // which follows the home's.
    let mend = match rev(root, held) {
        Some(_) => format!("`git checkout {b}`"),
        None => format!("`git fetch {0} && git checkout --track {0}/{b}`", h.remote),
    };
    format!("the books' home, {}, holds the books on its branch {b} alone, and HEAD follows {}: abo changes a clone on the home's branch alone: {mend}", h.url, h.branch.trim_start_matches("refs/heads/"))
}

fn unreached(root: &Path, h: &Home, e: impl std::fmt::Display) -> String {
    let then = match rev(root, SENT) {
        Some(c) => format!("reach it, and `abo check` says whether {}, sent before, is made: do not give that command again before", what(root, &c)),
        None => "reach it, and run the command again".into(),
    };
    format!("the books' home, {}, cannot be reached ({e:#}), and abo makes a change only on the home's last commit: {then}", h.named())
}

/// Whether the repository `remote` names holds `refs/abo/home`, and the
/// branch its HEAD names: read there, `git ls-remote`.
fn read(root: &Path, remote: &str) -> Result<(bool, Option<String>)> {
    let ls = repo::git_in(root, &["ls-remote", "--symref", "--", remote, "HEAD", BARE])?;
    let held = ls.lines().find_map(|l| Some(l.strip_prefix("ref: ")?.strip_suffix("\tHEAD")?.to_string()));
    Ok((ls.lines().any(|l| l.ends_with(&format!("\t{BARE}"))), held))
}

/// The setup of the books at `root` (MODEL.md §8), as a change judges it:
/// `setup`, and the home read (`read`). Books that are their own home and
/// follow a bare home of abo's are refused; one not reached, not.
pub fn judge(root: &Path) -> std::result::Result<Setup, String> {
    let h = match setup(root)? {
        Setup::Clone(h) => h,
        Setup::Own(b) => {
            if let Some(h) = of(root).filter(|h| h.remote != ".").filter(|h| read(root, &h.remote).is_ok_and(|(abo, _)| abo)) {
                return Err(format!(
                    "these books are their own home, and their branch {b} follows {}, a bare home of abo's: two homes give one number twice. Where they are a clone of that home, `git config --unset abo.home`; where they are books of their own, `git branch --unset-upstream`",
                    h.named()
                ));
            }
            return Ok(Setup::Own(b));
        }
    };
    let (abo, held) = read(root, &h.remote).map_err(|e| unreached(root, &h, e))?;
    if !abo {
        return Err(format!(
            "the books' home, {}, is not a bare home of abo's: abo changes a clone only where its home is a bare repository that takes abo's history alone. Where it is one, run `abo receive --install` in it; else make these books their own home, {MAKE_OWN}, and their home takes no change of theirs",
            h.named()
        ));
    }
    if let Some(held) = held.filter(|b| *b != h.branch) {
        return Err(other_branch(root, &h, &held));
    }
    Ok(Setup::Clone(h))
}

/// What making a change on the home's last commit did first.
#[derive(Debug, PartialEq)]
pub enum Synced {
    /// The books are their own home.
    Own,
    /// HEAD is the home's last commit.
    Same,
    /// HEAD was behind it, and is brought forward by this many commits.
    Forward(usize),
    /// What became of a change sent before whose answer was not heard
    /// (`settle`), the books brought forward: said, as whoever made it was
    /// told that it was not known.
    Settled(Told),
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
fn what(root: &Path, c: &str) -> String {
    format!("\"{}\"", git(root, &["log", "-1", "--format=%s", c]).unwrap_or_default())
}

/// The change sent to the home and not settled, in words, if there is one.
pub(crate) fn sent(root: &Path) -> Option<String> {
    rev(root, SENT).map(|c| what(root, &c))
}

/// How a change never settled is given up: the home, refusing it in no words
/// abo knows, would hold every change after it up.
const GIVE_UP: &str = "where the home will never take it, `git update-ref -d refs/abo/sent` gives it up, and it is not made";

fn rev(root: &Path, r: &str) -> Option<String> {
    repo::git_in(root, &["rev-parse", "--verify", "-q", &format!("{r}^{{commit}}")]).ok().map(|h| h.trim().to_string())
}

fn below(root: &Path, a: &str, b: &str) -> bool {
    repo::git_in(root, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

/// The home's branch fetched: the home, HEAD, and the home's last commit; or
/// the branch of books that are their own home. Refused where the home
/// cannot be reached, or is none of abo's.
fn fetched(root: &Path) -> Result<std::result::Result<(Home, String, String), String>> {
    let h = match judge(root).map_err(anyhow::Error::msg)? {
        Setup::Own(b) => return Ok(Err(b)),
        Setup::Clone(h) => h,
    };
    let spec = format!("+{}:{}", h.branch, h.tracking);
    repo::git_in(root, &["fetch", "-q", "--no-tags", "--", &h.remote, &spec]).map_err(|e| anyhow::anyhow!(unreached(root, &h, e)))?;
    let head = rev(root, "HEAD").unwrap_or_default();
    let Some(tip) = rev(root, &h.tracking) else { bail!("the books' home, {}, holds no such branch: push the books there first, `git push -u {} HEAD`", h.named(), h.remote) };
    Ok(Ok((h, head, tip)))
}

/// The books at `root` compared with their home, fetched, for `abo check`:
/// nothing in them is changed. What there is to say, if anything: the home
/// not reached, or not at the commit these books are at; and what became of
/// a change whose answer was not heard (`send`).
pub fn compared(root: &Path) -> Option<Pulled> {
    let (h, head, tip) = match fetched(root) {
        Ok(Ok(f)) => f,
        Ok(Err(_)) => return None,
        Err(e) => return Some(Pulled::Apart(format!("{e:#}"))),
    };
    let sent = rev(root, SENT).map(|c| (fate(root, &c, &tip), what(root, &c)));
    if let Some((Fate::Open, what)) = &sent {
        return Some(Pulled::Apart(format!("{what}, sent to the books' home, {}, whose answer was not heard, is not settled: the home does not hold it, and may yet take it. Do not give that command again: the next abo command that changes the books sends the same change once more, and says what became of it; {GIVE_UP}", h.named())));
    }
    if head != tip && !below(root, &head, &tip) {
        return apart(root, &h).map(Pulled::Apart);
    }
    // Said here, it is settled, and said no more.
    if sent.is_some() {
        // Ignored: left there, it is said once more.
        let _ = repo::git_in(root, &["update-ref", "-d", SENT]);
    }
    let told = sent.map(|(f, what)| told(root, &h, f, &what, &tip));
    if head == tip {
        return told.map(Pulled::Settled);
    }
    let n = git(root, &["rev-list", "--count", &format!("{head}..{tip}")]).unwrap_or_default();
    let (s, them) = if n == "1" { ("", "it") } else { ("s", "them") };
    let told = told.map(|t| format!(". {}", t.said)).unwrap_or_default();
    Some(Pulled::Apart(format!("these books are behind their home, {}, which holds {n} commit{s} they do not: `git pull --ff-only {} {}` brings {them} in, as does the next abo command that changes the books{told}", h.named(), h.remote, h.branch.trim_start_matches("refs/heads/"))))
}

/// What became of `what`, a change whose answer was not heard, in words.
/// Not made as the home moved on without it, its last change is named: a
/// command that takes back the last change, or the last statement, now means
/// another than it did.
fn told(root: &Path, h: &Home, fate: Fate, what: &str, tip: &str) -> Told {
    let made = fate == Fate::Made;
    let moved = match fate {
        Fate::Not => format!(", but look at the books first, `abo log`: the home holds other changes since, the last {}, and a command that takes back the last of something would take back one of those", self::what(root, tip)),
        _ => String::new(),
    };
    let said = match made {
        true => format!("{what} is made: the books' home, {}, took it, though its answer was not heard then. Give that command again only if it is to be made once more", h.named()),
        false => format!("{what} is not made: the books' home, {}, whose answer was not heard then, did not take it. Give that command again if it is still to be made{moved}", h.named()),
    };
    Told { made, said }
}

/// Before a change: the home's branch fetched, and HEAD brought forward to
/// its last commit where HEAD is behind it. Refused, with the mend, where
/// the home cannot be reached or HEAD holds a commit it does not. A change
/// sent before whose answer was not heard is settled here (`send`).
pub fn sync(root: &Path) -> Result<Synced> {
    let (h, head, mut tip) = match fetched(root)? {
        Ok(f) => f,
        Err(b) => {
            own(root, Some(&b));
            return Ok(Synced::Own);
        }
    };
    if head != tip && !below(root, &head, &tip) {
        bail!("{}", apart(root, &h).unwrap_or_else(|| "these books are not as their home holds them".into()));
    }
    let told = match rev(root, SENT) {
        Some(c) => {
            let what = what(root, &c);
            // Open, the same commit is sent again: taken twice, it is made
            // once.
            let came = match fate(root, &c, &tip) {
                Fate::Open => match push(root, &h, &c) {
                    Pushed::Taken | Pushed::Held => {
                        tip = c;
                        Fate::Made
                    }
                    // Refused now says nothing of the push before, which the
                    // home may be taking as it refuses this one: its last
                    // commit does, read again.
                    Pushed::Refused(said) => {
                        let spec = format!("+{}:{}", h.branch, h.tracking);
                        let held = repo::git_in(root, &["fetch", "-q", "--no-tags", "--", &h.remote, &spec]).ok().and_then(|_| rev(root, &h.tracking));
                        tip = held.unwrap_or(tip);
                        match fate(root, &c, &tip) {
                            Fate::Open => bail!("{what}, sent to the books' home, {}, before, is not settled: sent again now, the home did not take it ({said}), and may yet take what was sent before. Nothing else is done: do not give that command again; `abo check`, in a moment, says whether it is made; {GIVE_UP}", h.named()),
                            f => f,
                        }
                    }
                    Pushed::Unheard(said) | Pushed::Unsent(said) => bail!("{what}, sent to the books' home, {}, before, is not settled: sent again now, its answer was not heard ({said}). Nothing else is done: do not give that command again; `abo check` says whether it is made once the home is reached; {GIVE_UP}", h.named()),
                },
                f => f,
            };
            Some(told(root, &h, came, &what, &tip))
        }
        None => None,
    };
    let n = if head == tip { 0 } else { repo::git_in(root, &["rev-list", "--count", &format!("{head}..{tip}")])?.trim().parse().unwrap_or(0) };
    if head != tip {
        if let Err(e) = crate::store::forward(root, &head, &tip) {
            bail!(
                "the books' home, {}, holds {n} commit{} these books do not yet, and git does not bring {} in over a change not committed here ({e:#}): take the change out of each file git names (abo's own files abo writes again, `git checkout -- <file>`), or commit it, and run the command again",
                h.named(),
                if n == 1 { "" } else { "s" },
                if n == 1 { "it" } else { "them" }
            );
        }
    }
    if let Some(mut told) = told {
        repo::git_in(root, &["update-ref", "-d", SENT])?;
        told.said += ". Nothing else is done";
        return Ok(Synced::Settled(told));
    }
    Ok(if head == tip { Synced::Same } else { Synced::Forward(n) })
}

/// The books at `root` synced (`sync`) by the command line before it reads
/// them for a change; the change's own sync is then not made again.
static SYNCED: std::sync::Mutex<Option<(PathBuf, usize)>> = std::sync::Mutex::new(None);

/// `by_the_books`: what the command changes, or how much, is what the books
/// say and not what was typed, so it is not made on books whoever gave it
/// has not seen.
pub fn synced(root: &Path, by_the_books: bool) -> Result<()> {
    let n = match sync(root)? {
        Synced::Forward(n) if by_the_books => bail!("the books' home held {n} change{} these books did not, and they are brought forward to it now, the last {}; this command goes by what the books hold, so it is not made: look at them, and run it again if it is still what is meant", if n == 1 { "" } else { "s" }, what(root, "HEAD")),
        Synced::Forward(n) => n,
        Synced::Settled(t) => bail!("{}", t.said),
        _ => 0,
    };
    *SYNCED.lock().unwrap_or_else(|e| e.into_inner()) = Some((root.to_path_buf(), n));
    Ok(())
}

/// Whether `synced` was made for the books at `root`, and by how many
/// commits it brought them forward; taken once.
pub fn taken(root: &Path) -> Option<usize> {
    let mut s = SYNCED.lock().unwrap_or_else(|e| e.into_inner());
    match s.as_ref().is_some_and(|(r, _)| r == root) {
        true => s.take().map(|(_, n)| n),
        false => None,
    }
}

/// What `pull` found to say.
#[derive(Clone, Debug)]
pub enum Pulled {
    /// `Synced::Settled`.
    Settled(Told),
    /// The home not reached, or a setup or a history it does not take: the
    /// books are as last fetched, and take no change.
    Apart(String),
}

/// The books at `root` read from their home, before they are read here: a
/// clone brought forward to it. What there is to say of it, if anything.
pub fn pull(root: &Path) -> Option<Pulled> {
    match sync(root) {
        Ok(Synced::Settled(t)) => Some(Pulled::Settled(t)),
        Ok(_) => None,
        Err(e) => Some(Pulled::Apart(format!("{e:#}"))),
    }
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

/// A change's commit `c`, made in git's store alone, sent to the home: made
/// once the home holds it. False where the books are their own home, and
/// nothing is sent. Refused by the home, the change is not made. Where the
/// home fell silent, the same commit is sent again, which the home takes
/// once at most; and where it stays silent, whether it took the change is
/// not known, and said so: `SENT` keeps `c`, and the next `sync` settles it.
pub(crate) fn send(root: &Path, c: &str) -> Result<bool> {
    if is_own(root) {
        return Ok(false);
    }
    // Neither: never taken for books that are their own home, whose change
    // would be made here alone.
    let h = of(root).context("abo could not read which home these books have, so the change is not made; run the command again")?;
    anyhow::ensure!(rev(root, SENT).is_none(), "a change sent before is not settled yet, and this one is not made: `abo check` says what became of it");
    repo::git_in(root, &["update-ref", SENT, c])?;
    let given_up = || repo::git_in(root, &["update-ref", "-d", SENT]).map(drop);
    let spec = format!("+{}:{}", h.branch, h.tracking);
    let mut first = true;
    loop {
        let said = match push(root, &h, c) {
            Pushed::Taken => return Ok(true),
            // Never sent before, and there: the same change, made on the
            // same commit in the same second under one name, from another
            // copy. That one is made, and this one is not.
            Pushed::Held if first => {
                given_up()?;
                bail!("the same change was made from another copy at the same moment, and the books' home, {}, took that one; this one is not made. Run the command again only if it is to be made twice", h.named());
            }
            Pushed::Held => return Ok(true),
            // Refused as the home holds the commit already, by a push
            // before: that is read below.
            Pushed::Refused(said) if first => {
                given_up()?;
                let again = match ["non-fast-forward", "fetch first", "incorrect old value", "cannot lock ref"].iter().any(|w| said.contains(w)) {
                    true => "Run the command again: abo makes it on the home's last commit",
                    false => "What refused it is to be mended first; then run the command again",
                };
                bail!("the books' home, {}, did not take the change: {said}; the change is not made. {again}", h.named());
            }
            Pushed::Unsent(said) if first => {
                given_up()?;
                bail!("the books' home, {}, was not reached to send the change: {said}; the change is not made. Run the command again once it is", h.named());
            }
            Pushed::Refused(said) | Pushed::Unsent(said) | Pushed::Unheard(said) => said,
        };
        let held = repo::git_in(root, &["fetch", "-q", "--no-tags", "--", &h.remote, &spec]).ok().and_then(|_| rev(root, &h.tracking));
        match held.map(|tip| fate(root, c, &tip)) {
            Some(Fate::Made) => return Ok(true),
            Some(Fate::Not) => {
                given_up()?;
                bail!("the books' home, {}, did not take the change: {said}; the change is not made. Run the command again: abo makes it on the home's last commit", h.named());
            }
            Some(Fate::Open) if first => first = false,
            _ => bail!("the books' home, {}, fell silent as the change was sent: {said}; whether it took the change is not known, and these books do not hold it. Once the home is reached, `abo check` says what became of it: do not give the command again before", h.named()),
        }
    }
}

/// What `HEAD` holds that the home, as last fetched, does not, said with
/// its mend; none where HEAD is the home's last commit or behind it.
pub fn apart(root: &Path, h: &Home) -> Option<String> {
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
    s += ": abo makes a change only on the home's last commit, and the home takes no history but that";
    match (theirs, admits(root, Some(&tip), &head)) {
        (0, Ok(())) => s += &format!(". The home takes them, as each is abo's or leaves abo's files as they were: send them, `git push {} HEAD:{}`", h.remote, h.branch.trim_start_matches("refs/heads/")),
        (_, why) => {
            if let Err(why) = why {
                s += &format!(". The home would not take them: {why}");
            }
            let journal = crate::store::HAND;
            // Commits that change the hand journal alone: put on the home's.
            let files = repo::git_in(root, &["log", "--format=", "--name-only", &format!("{tip}..{head}")]).unwrap_or_default();
            if files.lines().all(|f| f.is_empty() || f == journal) {
                s += &format!(". They change {journal} alone: put them on the home's, `git pull --rebase {0} {1} && git push {0} HEAD:{1}`", h.remote, h.branch.trim_start_matches("refs/heads/"));
                return Some(s);
            }
            let short = &head[..head.len().min(7)];
            // The hand journal is the person's, not the books': written
            // back where the home's is as it was when the two parted, else
            // merged by hand.
            let hand = |r: &str| repo::git_bytes(root, &format!("{r}:{journal}")).ok();
            let base = repo::git_in(root, &["merge-base", &tip, &head]).map(|b| b.trim().to_string()).unwrap_or_default();
            let (mine, home) = (hand(&head), hand(&tip));
            let back = match mine != home && home == hand(&base) {
                true => format!(" && git checkout aside-{short} -- {journal}"),
                false => String::new(),
            };
            s += &format!(". Keep them aside and take the home's: `git branch -f aside-{short} && git reset --hard {}{back}`, once anything not committed is committed or taken out", h.short());
            if !back.is_empty() {
                s += &format!(", which writes your {journal} back as these books hold it, the home's unchanged since they parted");
            } else if mine != home {
                s += &format!(". The home's {journal} and yours both changed since they parted: merge yours, `git show aside-{short}:{journal}`, into the home's, {journal}, by hand");
            }
            let lost = lost(root, &tip, &head);
            let filed = repo::git_in(root, &["diff", "--name-only", "--no-renames", "--diff-filter=A", &base, &head, "--", "bills", "contracts", "corporate"]).unwrap_or_default();
            let docs = if filed.lines().any(|f| !f.ends_with("/index")) { format!(". The documents they filed are on aside-{short}") } else { String::new() };
            if lost.is_empty() {
                s += "; no change of the books is in them but the home's";
            } else {
                s += &format!("; then make again what the home does not hold, each as the books then stand: an id or a number said here is of the books kept aside, and the home's may be another's{docs}:\n  {}", lost.join("\n  "));
            }
        }
    }
    Some(s)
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
    let undo = crate::command::shell(&["undo"]);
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
            Some(l) if l.command == undo && said.last().is_some_and(|(back, _)| *back) => drop(said.pop()),
            l => said.push((l.is_some_and(|l| l.command != undo), about("%an <%ae>, %as: %s"))),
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
        bail!("these books have a working tree, and take no push: books that are their own home are changed in them alone, and a clone pushes to a bare home (MODEL.md §8). Make the copy that pushes its own home, {MAKE_OWN}, or keep the books in a bare home and clone it");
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
        _ => std::fs::create_dir_all(&to).and_then(|()| std::fs::write(&at, &text)).with_context(|| format!("{} could not be written", at.display()))?,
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
        bail!("{} has a working tree: `abo receive --install` makes a bare repository the home of its clones. Books with a working tree are their own home, by `abo init` or {MAKE_OWN}", dir.display());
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
