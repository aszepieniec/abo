//! The books' home (MODEL.md §8): the one copy whose history is the books'.
//! A copy whose branch has an upstream has that as its home; any other is
//! its own. A change is made on the home's last commit and reaches the home
//! before it is said made; the home takes no other history.

use crate::repo;
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

/// The upstream of the branch HEAD is on: the home of these books.
pub struct Home {
    /// The remote, as git names it, and its URL.
    pub remote: String,
    pub url: String,
    /// The branch there, `refs/heads/master`.
    pub branch: String,
    /// The ref that holds its last commit as last fetched, `refs/remotes/origin/master`.
    pub tracking: String,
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

/// The home of the books at `root`, where it is not they themselves.
pub fn of(root: &Path) -> Option<Home> {
    let git = |args: &[&str]| repo::git_in(root, args).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let tracking = git(&["rev-parse", "--symbolic-full-name", "@{u}"])?;
    let b = git(&["symbolic-ref", "-q", "--short", "HEAD"])?;
    let remote = git(&["config", &format!("branch.{b}.remote")])?;
    let branch = git(&["config", &format!("branch.{b}.merge")])?;
    let url = match remote.as_str() {
        "." => root.display().to_string(),
        r => git(&["remote", "get-url", r]).unwrap_or_else(|| r.to_string()),
    };
    Some(Home { remote, url, branch, tracking })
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
}

fn rev(root: &Path, r: &str) -> Option<String> {
    repo::git_in(root, &["rev-parse", "--verify", "-q", &format!("{r}^{{commit}}")]).ok().map(|h| h.trim().to_string())
}

fn below(root: &Path, a: &str, b: &str) -> bool {
    repo::git_in(root, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

/// Before a change: the home's branch fetched, and HEAD brought forward to
/// its last commit where HEAD is behind it. Refused, with the mend, where
/// the home cannot be reached or HEAD holds a commit it does not.
pub fn sync(root: &Path) -> Result<Synced> {
    let Some(h) = of(root) else {
        install(root);
        return Ok(Synced::Own);
    };
    let spec = format!("+{}:{}", h.branch, h.tracking);
    if let Err(e) = repo::git_in(root, &["fetch", "-q", "--no-tags", "--", &h.remote, &spec]) {
        bail!(
            "the books' home, {}, cannot be reached ({e:#}), and abo makes a change only on the home's last commit: reach it, and run the command again. Where these books are no longer to follow it, make them their own home: `git branch --unset-upstream`; the home then takes no change of theirs",
            h.named()
        );
    }
    if let Some(dir) = local(root, &h.url) {
        install(&dir);
    }
    let head = rev(root, "HEAD").unwrap_or_default();
    let Some(tip) = rev(root, &h.tracking) else { bail!("the books' home, {}, holds no such branch: push the books there first, `git push -u {} HEAD`", h.named(), h.remote) };
    if head == tip {
        return Ok(Synced::Same);
    }
    if !below(root, &head, &tip) {
        bail!("{}", apart(root, &h).unwrap_or_else(|| "these books are not as their home holds them".into()));
    }
    let n = repo::git_in(root, &["rev-list", "--count", &format!("{head}..{tip}")])?.trim().parse().unwrap_or(0);
    if let Err(e) = repo::git_in(root, &["merge", "-q", "--ff-only", &tip]) {
        bail!(
            "the books' home, {}, holds {n} commit{} these books do not yet, and git does not bring {} in over a change not committed here ({e:#}): take the change out of each file git names (abo's own files abo writes again, `git checkout -- <file>`), or commit it, and run the command again",
            h.named(),
            if n == 1 { "" } else { "s" },
            if n == 1 { "it" } else { "them" }
        );
    }
    Ok(Synced::Forward(n))
}

/// The books at `root` synced (`sync`) by the command line before it reads
/// them for a change; the change's own sync is then not made again.
static SYNCED: std::sync::Mutex<Option<(PathBuf, usize)>> = std::sync::Mutex::new(None);

pub fn synced(root: &Path) -> Result<()> {
    let n = match sync(root)? {
        Synced::Forward(n) => n,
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

/// After a change's commit: sent to the home. Refused there, or not sent,
/// the commit is taken back, as HEAD was `before`, and the change refused.
pub fn push(root: &Path, before: &str) -> Result<()> {
    let Some(h) = of(root) else { return Ok(()) };
    let to = format!("HEAD:{}", h.branch);
    let out = repo::git().current_dir(root).args(["push", "-q", "--porcelain", "--", &h.remote, &to]).output()?;
    if out.status.success() {
        return Ok(());
    }
    let said: Vec<String> = String::from_utf8_lossy(&out.stderr).lines().map(|l| l.trim_start_matches("remote:").trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with("error: failed to push") && !l.starts_with("hint:")).collect();
    let back = repo::git_in(root, &["reset", "-q", "--keep", before]);
    let undone = match back {
        Ok(_) => "the change is not made: its commit is taken back".to_string(),
        Err(e) => format!("its commit could not be taken back ({e:#}): `git reset --keep {before}` takes it back"),
    };
    bail!(
        "the books' home, {}, did not take the change: {}; {undone}. Run the command again: abo makes it on the home's last commit. Where the home takes no push at all, as a download link does not, the books change there alone; or these are made their own home, `git branch --unset-upstream`, and the home takes no change of theirs",
        h.named(),
        said.join(" ")
    );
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
            let short = &head[..head.len().min(7)];
            s += &format!(". Keep them aside and take the home's: `git branch aside-{short} && git reset --hard {}`, once anything not committed is committed or taken out", h.short());
            let lost = lost(root, &tip, &head);
            if lost.is_empty() {
                s += "; no change of the books is in them but the home's";
            } else {
                s += &format!("; then make again what the home does not hold:\n  {}", lost.join("\n  "));
            }
        }
    }
    Some(s)
}

/// The changes `head` holds that `tip` does not: each line of its log the
/// home's does not hold, as the command that makes it again; each commit
/// that changes abo's files with no line, by its subject.
fn lost(root: &Path, tip: &str, head: &str) -> Vec<String> {
    let log = |r: &str| repo::git_bytes(root, &format!("{r}:{}", crate::log::PATH)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let home = log(tip);
    let held: std::collections::BTreeSet<&str> = home.lines().collect();
    let mine = log(head);
    // A log's first line starts the books: none is made again.
    let mut said: Vec<String> = mine
        .lines()
        .filter(|l| !held.contains(l) && crate::log::Line::read(l).is_none_or(|l| l.command.split_whitespace().nth(1) != Some("init")))
        .map(|raw| match crate::log::Line::read(raw) {
            Some(l) => format!("{} <{}>'s, of {}: {}", l.name, l.email, l.date, l.command),
            None => format!("a line of the log: {raw}"),
        })
        .collect();
    let commits = repo::git_in(root, &["rev-list", "--reverse", "--no-merges", &format!("{tip}..{head}")]).unwrap_or_default();
    for c in commits.lines() {
        if changes_ours(root, c) && !changed_log(root, c) {
            let s = repo::git_in(root, &["log", "-1", "--format=%h %an: %s", c]).unwrap_or_default();
            said.push(format!("commit {}, which changes abo's files with no line of the log: what it did, abo has not booked", s.trim()));
        }
    }
    said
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
/// refused unless the home takes it.
pub fn receive() -> Result<()> {
    let root = PathBuf::from(".");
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
        let why = if zero(new) {
            repo::git_bytes(&root, &format!("{old}:{}", crate::log::PATH)).is_ok().then(|| format!("{b} holds the books, and the home keeps it"))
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

/// The hooks: before a push, `abo receive`; after it, the branch checked
/// out recorded as abo's last commit, which a reset past it then shows.
fn hooks() -> [(&'static str, String); 2] {
    let exe = std::env::current_exe().ok().filter(|p| p.file_stem().is_some_and(|s| s == "abo")).map(|p| p.display().to_string()).unwrap_or_else(|| "abo".into());
    let q = format!("'{}'", exe.replace('\'', r"'\''"));
    [
        ("pre-receive", format!("#!/bin/sh\n{MARK}\nabo={q}\ncommand -v \"$abo\" >/dev/null 2>&1 || abo=abo\nexec \"$abo\" receive\n")),
        ("post-receive", format!("#!/bin/sh\n{MARK}\nhead=$(git symbolic-ref -q HEAD)\nwhile read old new ref; do\n  [ \"$ref\" = \"$head\" ] && git update-ref {} \"$new\"\ndone\nexit 0\n", crate::store::LAST)),
    ]
}

/// The repository at `dir` made a home: abo's hooks, where no other hook
/// is; and, with a branch checked out, a push to it written to its files,
/// as `receive.denyCurrentBranch=updateInstead` does. Done quietly: a home
/// abo cannot write in keeps what it has.
pub fn install(dir: &Path) {
    let Ok(at) = repo::git_in(dir, &["rev-parse", "--git-path", "hooks"]) else { return };
    let to = dir.join(at.trim());
    for (name, text) in hooks() {
        let at = to.join(name);
        match std::fs::read_to_string(&at) {
            Ok(t) if t == text || !t.contains(MARK) => continue,
            _ => {}
        }
        let _ = std::fs::create_dir_all(&to).and_then(|()| std::fs::write(&at, &text));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755));
        }
    }
    let bare = repo::git_in(dir, &["rev-parse", "--is-bare-repository"]).is_ok_and(|b| b.trim() == "true");
    let set = repo::git_in(dir, &["config", "--get", "receive.denyCurrentBranch"]).is_ok_and(|v| v.trim() == "updateInstead");
    if !bare && !set {
        let _ = repo::git_in(dir, &["config", "receive.denyCurrentBranch", "updateInstead"]);
    }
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
