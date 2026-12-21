//! What a copy reads, and what it writes (MODEL.md §8). The books are those
//! of one commit, the books' commit, read from git alone. A change is made on
//! that commit and moves it, in git alone. The files on disk are written out
//! of it, for a person to read, by `print`, and nothing reads them back.

use crate::home::{self, Setup};
use crate::mend::{Mend, Problem};
use crate::repo::{self, Stamp};
use crate::store::{self, ours, HAND, LAST};
use anyhow::{bail, Context as _, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// The commit whose files are written out on disk, in books that are their
/// own home, where HEAD moves before they are.
const SHOWN: &str = "refs/abo/shown";

/// The start of the name of the directory new books are made in, within the
/// one they are opened in.
pub(crate) const NEW: &str = ".abo-new-";

/// A file as a commit holds it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Blob {
    pub exec: bool,
    /// git's name for its bytes.
    pub oid: String,
}

/// The files a commit holds, by their paths: no link, and no repository.
pub(crate) type Tree = BTreeMap<String, Blob>;

pub(crate) fn tree(root: &Path, at: &str) -> Result<Tree> {
    let out = repo::git_in(root, &["ls-tree", "-r", "-z", at, "--"])?;
    // `<mode> blob <oid>\t<path>`
    let read = |e: &str| {
        let (meta, path) = e.split_once('\t')?;
        let mut m = meta.split(' ');
        let (mode, kind, oid) = (m.next()?, m.next()?, m.next()?);
        (kind == "blob" && mode.starts_with("100")).then(|| (path.to_string(), Blob { exec: mode == "100755", oid: oid.into() }))
    };
    Ok(out.split('\0').filter_map(read).collect())
}

/// The books' commit, and how this copy is set up, as git says now. Kept by
/// nothing: books read hold the commit they were read from alone
/// (`Store::at`), and what moves the books reads this anew.
#[derive(Clone, Debug)]
pub(crate) struct Base {
    /// The last commit of the books' home: in books that are their own home,
    /// the one `refs/abo/last` names, or one after it that its home would
    /// take; in a clone, the home's branch as last fetched.
    pub at: String,
    /// Why abo changes nothing in this copy as it is set up, if so: then it
    /// is HEAD's, to look at alone.
    pub apart: Option<Problem>,
    /// Whether the books are their own home.
    pub own: bool,
    /// The ref it was read from, HEAD, and what each held.
    pub refs: (String, String, String),
}

fn rev(root: &Path, r: &str) -> Option<String> {
    repo::git_in(root, &["rev-parse", "--verify", "-q", r]).ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty())
}

fn below(root: &Path, a: &str, b: &str) -> bool {
    a == b || repo::git_in(root, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

/// The books' commit of the copy at `root`.
pub(crate) fn base(root: &Path) -> Result<Base> {
    let head = repo::head(root);
    let some = |h: &str| Some(h.to_string()).filter(|h| !h.is_empty());
    let none = || Problem::new("the books are in no commit: commit their files");
    Ok(match home::setup(root) {
        Ok(Setup::Clone(h)) => {
            let held = rev(root, &h.tracking).unwrap_or_default();
            let at = some(&held).or_else(|| some(&head)).with_context(none)?;
            Base { at, apart: None, own: false, refs: (h.tracking, held, head) }
        }
        Ok(Setup::Own(_)) => {
            let last = rev(root, LAST);
            let at = match (&last, some(&head)) {
                (Some(l), Some(h)) if *l != h && home::admits(root, Some(l), &h).is_err() => l.clone(),
                // Kept by no abo before: the last commit of abo's, and what
                // a home takes after it.
                (None, Some(h)) => match store::abos_commit(root, &h) {
                    Some(c) if c != h && home::admits(root, Some(&c), &h).is_err() => c,
                    _ => h,
                },
                (_, Some(h)) => h,
                (Some(l), None) => l.clone(),
                (None, None) => return Err(none().into()),
            };
            if last.as_deref() != Some(&at) && store::log_at(root, &at).is_some() {
                if last.is_some() && rev(root, SHOWN) == last {
                    // The files git put on disk with those commits stand
                    // there. Ignored: not recorded, the next read finds it.
                    let _ = repo::git_in(root, &["update-ref", SHOWN, &at]);
                }
                // Ignored: not recorded, the next read finds it again.
                let _ = repo::git_in(root, &["update-ref", LAST, &at]);
            }
            Base { refs: (LAST.into(), at.clone(), head), at, apart: None, own: true }
        }
        Err(why) => {
            let at = some(&head).filter(|h| store::log_at(root, h).is_some()).or_else(|| rev(root, LAST)).or_else(|| some(&head)).with_context(none)?;
            Base { at, apart: Some(why), own: home::is_own(root), refs: (LAST.into(), rev(root, LAST).unwrap_or_default(), head) }
        }
    })
}

/// The same, of a copy abo changes; else refused, for why it does not.
pub(crate) fn changed_here(root: &Path) -> Result<Base> {
    let base = base(root)?;
    match &base.apart {
        Some(why) => anyhow::bail!("{why}"),
        None => Ok(base),
    }
}

/// The commit the books of the copy at `root` are read from; blank where
/// there is none.
pub fn at(root: &Path) -> String {
    base(root).map(|b| b.at).unwrap_or_default()
}

/// The bytes each of `paths` has in commit `at`.
fn bytes(root: &Path, at: &str, paths: &[String]) -> Result<Vec<Vec<u8>>> {
    if paths.is_empty() { Ok(vec![]) } else { crate::corporate::blobs(root, at, paths) }
}

/// git's name for the bytes of each of `paths` that is a file on disk.
pub(crate) fn on_disk<'a>(root: &Path, paths: impl Iterator<Item = &'a String>) -> Result<BTreeMap<&'a str, String>> {
    let there: Vec<&str> = paths.map(String::as_str).filter(|p| !p.contains('\n') && std::fs::symlink_metadata(root.join(p)).is_ok_and(|m| m.is_file())).collect();
    if there.is_empty() {
        return Ok(BTreeMap::new());
    }
    let hashed = match crate::gixed::hashes(root, &there) {
        Some(h) => h,
        None => hashes(root, &there, false)?,
    };
    anyhow::ensure!(hashed.len() == there.len(), "git did not read every file of the books");
    Ok(there.into_iter().zip(hashed).collect())
}

/// git's name for the bytes of each of `files`, kept in its store where
/// `keep`: as they are, no line ending converted.
fn hashes(root: &Path, files: &[&str], keep: bool) -> Result<Vec<String>> {
    let mut args = vec!["hash-object", "--no-filters", "--stdin-paths"];
    if keep {
        args.push("-w");
    }
    let list: String = files.iter().map(|p| format!("{p}\n")).collect();
    Ok(repo::git_input(root, &args, &[], list.as_bytes())?.lines().map(String::from).collect())
}

/// A commit to make on the books': what it writes and takes out, whole.
pub(crate) struct Made<'a> {
    pub puts: &'a [(String, Vec<u8>)],
    pub gone: &'a [String],
    pub exec: &'a [String],
    pub msg: &'a str,
}

/// `m` committed on `base`, whose files are `held`: in git's store alone,
/// then sent to the home, and the books' commit moved to it, at one instant
/// (MODEL.md §5.6). Then the files on disk are written out of it, which fails
/// nothing. Its hash; none where it leaves every file but the log as it is.
pub(crate) fn commit(root: &Path, base: &Base, held: &Tree, stamp: &Stamp, m: &Made) -> Result<Option<String>> {
    let mode = |p: &str| if m.exec.iter().any(|e| e == p) || held.get(p).is_some_and(|b| b.exec) { "100755" } else { "100644" };
    // Each file's bytes put in git's store, by way of a directory of abo's.
    let dir = store::in_git(root, "abo-put").context("git names no place for what abo writes")?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let _out = store::Gone(dir.clone());
    let mut named = vec![];
    for (i, (_, b)) in m.puts.iter().enumerate() {
        let at = dir.join(i.to_string());
        std::fs::write(&at, b)?;
        named.push(at.canonicalize()?.display().to_string());
    }
    let oids = hashes(root, &named.iter().map(String::as_str).collect::<Vec<_>>(), true)?;
    anyhow::ensure!(oids.len() == m.puts.len(), "git did not keep every file of the change");
    let as_held = |((p, _), oid): (&(String, Vec<u8>), &String)| p == crate::log::PATH || held.get(p).is_some_and(|b| b.oid == *oid && (b.exec || mode(p) == "100644"));
    if m.puts.iter().zip(&oids).all(as_held) && !m.gone.iter().any(|p| held.contains_key(p)) {
        return Ok(None);
    }
    let index = store::in_git(root, "abo-index").context("git names no place for abo's index")?;
    store::cleared(&index);
    let env = [("GIT_INDEX_FILE", index.to_string_lossy().into_owned())];
    let r = (|| {
        repo::git_env(root, &["read-tree", &base.at], &env)?;
        // What goes, before what comes: a file may take a directory's place.
        let mut info: String = m.gone.iter().map(|p| format!("0 {}\t{p}\0", "0".repeat(40))).collect();
        info.extend(m.puts.iter().zip(&oids).map(|((p, _), oid)| format!("{} {oid}\t{p}\0", mode(p))));
        repo::git_input(root, &["update-index", "-z", "--index-info"], &env, info.as_bytes())?;
        let tree = repo::git_env(root, &["write-tree"], &env)?;
        // As `git commit` commits: its hook before, which may refuse it.
        repo::git_env(root, &["hook", "run", "--ignore-missing", "pre-commit"], &env)?;
        let msg = tidy(m.msg);
        repo::git_input(root, &["commit-tree", tree.trim(), "-p", &base.at, "-F", "-"], &stamp.env(), msg.as_bytes()).map(|c| c.trim().to_string())
    })();
    store::cleared(&index);
    let c = r?;
    let _held = repo::Unstopped::till_answered();
    home::send(root, &c)?;
    let why = format!("commit: {}", m.msg.lines().next().unwrap_or_default());
    match moved(root, base, &c, &why) {
        Ok(said) => said.into_iter().for_each(store::note),
        Err(e) if base.own => return Err(e),
        // Made, as the home's log holds it: the next fetch says so here.
        Err(e) => store::note(format!("the books' home took the change, and it is made; this copy could not note it yet ({e:#}), and the next command that changes the books does")),
    }
    // Ignored: the commit is made, and git ignores this hook's answer too.
    let _ = repo::git_in(root, &["hook", "run", "--ignore-missing", "post-commit"]);
    let p = print(root, &c, &[&base.at, &base.refs.2]);
    // It waits no more: last, so that abo stopped before it, or the files not
    // written, leaves it to be said made.
    if !p.failed {
        home::drop_sent(root);
    }
    p.said.into_iter().for_each(store::note);
    Ok(Some(c))
}

/// A message as `git commit -m` writes it: each line without the blanks it
/// ends in, no blank line first or last, nor two in a row.
fn tidy(msg: &str) -> String {
    let mut lines: Vec<&str> = vec![];
    for l in msg.lines().map(str::trim_end) {
        if !(l.is_empty() && lines.last().is_none_or(|p| p.is_empty())) {
            lines.push(l);
        }
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    lines.join("\n") + "\n"
}

/// The books' commit moved from `base`'s to `to`, at one instant: the one
/// place it moves (MODEL.md §5.8). In books that are their own home, the
/// branch goes with it; where that was at neither commit nor before them, it
/// is kept as another branch, said. In a clone the home holds `to` already.
pub(crate) fn moved(root: &Path, base: &Base, to: &str, why: &str) -> Result<Vec<String>> {
    let _held = repo::Unstopped::new();
    let (name, held, head) = &base.refs;
    let zero = "0".repeat(to.len());
    let or = |h: &str| if h.is_empty() { zero.clone() } else { h.to_string() };
    let (mut books, mut branch, mut said) = (String::new(), String::new(), vec![]);
    if base.own {
        books = format!("update {name} {to} {}\n", or(held));
        if head != to {
            branch += &format!("update HEAD {to} {}\n", or(head));
        }
        // Whose files stand on disk until they are written.
        if !head.is_empty() && rev(root, SHOWN).is_none() {
            branch += &format!("update {SHOWN} {head}\n");
        }
        if !head.is_empty() && !below(root, head, &base.at) && !below(root, head, to) {
            let aside = format!("aside-{}", &head[..7]);
            branch += &format!("update refs/heads/{aside} {head}\n");
            said.push(format!("the books' branch was at commit {}, which abo's history does not hold: that is kept as the branch {aside}, and the books' branch is where abo left it, with what was done since", &head[..7]));
        }
    } else if rev(root, name).is_none_or(|t| !below(root, to, &t)) {
        books = format!("update {name} {to}\n");
    }
    if books.is_empty() {
        return Ok(said);
    }
    let set = |refs: &str| repo::git_input(root, &["update-ref", "-m", why, "--stdin"], &[], format!("start\n{refs}prepare\ncommit\n").as_bytes());
    // What git says of it is said, and decides nothing: the books' commit is
    // read, and the branch after it.
    let mut tries = 1;
    while let (git, true) = (set(&format!("{books}{branch}")), rev(root, name).as_deref() != Some(to)) {
        if tries == 3 || rev(root, name).unwrap_or_default() != *held {
            return Err(git.err().unwrap_or_else(|| anyhow::anyhow!("git moved nothing")).context("the change is not in the books"));
        }
        tries += 1;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if base.own && rev(root, "HEAD").as_deref() != Some(to) {
        if let Err(e) = set(&branch) {
            said.push(format!("the books' branch could not be moved to the change ({e:#}): the next command that changes the books, or {}, moves it", Mend::Restore));
        }
    }
    Ok(said)
}

/// What `print` did, and what there is to say of it.
#[derive(Default)]
pub(crate) struct Printed {
    /// Each file written or taken out.
    pub did: Vec<String>,
    /// A file a person edited, kept aside; and what it did not write, and why.
    pub said: Vec<String>,
    /// Whether it was stopped by an error, half way.
    pub failed: bool,
}

/// The files on disk written out of commit `to`, as a function of it and of
/// the disk (MODEL.md §8). It fails nothing: what it could not write, it says,
/// and the next command that changes the books, or `abo restore`, writes.
/// `known`: commits whose files may stand there as abo wrote them.
pub(crate) fn print(root: &Path, to: &str, known: &[&str]) -> Printed {
    let mut p = Printed::default();
    let _held = repo::Unstopped::new();
    if let Err(e) = write(root, to, known, &mut p) {
        p.failed = true;
        p.said.push(format!("the books' files on disk could not all be written ({e:#}): what the books say is in git, whole, and {}, or the next command that changes them, writes the files", Mend::Restore));
    }
    p
}

fn write(root: &Path, to: &str, known: &[&str], out: &mut Printed) -> Result<()> {
    let base = base(root)?;
    let head = repo::head(root);
    if base.apart.is_some() {
        return Ok(());
    }
    if let Some(w) = store::under_way(root) {
        out.said.push(format!("the files on disk are left as they are, as git is in the middle of something there: {w}"));
        return Ok(());
    }
    if !base.own && !head.is_empty() && !below(root, &head, to) {
        out.said.push("the files on disk are left as they are, as this copy's branch holds commits the books' home does not: `abo check` says what to do with them".into());
        return Ok(());
    }
    let new = tree(root, to)?;
    // The commits whose files may stand there, as abo or git wrote them: none
    // where the books were opened just now.
    let shown = if base.own { rev(root, SHOWN).unwrap_or_default() } else { head.clone() };
    let mut of: Vec<&str> = std::iter::once(shown.as_str()).chain(known.iter().copied()).filter(|k| !k.is_empty()).collect();
    of.dedup();
    let mut stood = vec![];
    for k in of.iter().filter(|k| **k != to) {
        stood.push(tree(root, k)?);
    }
    if of.is_empty() {
        stood.push(Tree::new());
    }
    let abos = |p: &str| ours(p) && p != HAND;
    // What is not abo's is touched only where one of them has it otherwise.
    let all: BTreeSet<&String> = stood.iter().flat_map(|t| t.keys()).chain(new.keys()).collect();
    let (mine, theirs): (Vec<&String>, Vec<&String>) = all.into_iter().filter(|p| abos(p) || stood.iter().any(|t| t.get(*p) != new.get(*p))).partition(|p| abos(p));
    let disk = on_disk(root, mine.iter().chain(&theirs).copied())?;
    let oid = |t: &Tree, p: &str| t.get(p).map(|b| b.oid.clone());
    let odd = |p: &str| std::fs::symlink_metadata(root.join(p)).is_ok_and(|m| !m.is_file());
    let differs = |p: &&String| disk.get(p.as_str()).cloned() != oid(&new, p) || odd(p);
    let as_stood = |p: &str| stood.iter().any(|t| oid(t, p) == disk.get(p).cloned()) && !odd(p);
    let held_up: Vec<&str> = theirs.iter().copied().filter(differs).map(String::as_str).filter(|p| !as_stood(p)).collect();
    if !held_up.is_empty() {
        out.said.push(format!("the files on disk are left as they are: {} {} a change not committed, and the books hold another version of {}. Commit it, or take it out; then {} writes them", held_up.join(", "), if held_up.len() == 1 { "holds" } else { "hold" }, if held_up.len() == 1 { "it" } else { "them" }, Mend::Restore));
        return Ok(());
    }
    let todo: Vec<&String> = mine.into_iter().chain(theirs.iter().copied()).filter(differs).collect();
    if !todo.is_empty() {
        // A file that is none of those: a person's work, kept.
        let mut edited: Vec<&String> = todo.iter().copied().filter(|p| disk.contains_key(p.as_str()) && !as_stood(p)).collect();
        edited.retain(|p| !std::iter::once(to).chain(of.iter().copied()).any(|at| converted(root, at, p)));
        if !edited.is_empty() {
            let dir = format!(".abo/aside/{}", Stamp::now(root).map(|s| s.time).unwrap_or_default());
            for p in edited {
                let at = root.join(&dir).join(p);
                std::fs::create_dir_all(at.parent().unwrap_or(root))?;
                std::fs::copy(root.join(p), &at)?;
                out.said.push(format!("{p} was edited by hand, and is written again as the books hold it: the edited one is kept, {dir}/{p}"));
            }
        }
        let (puts, gone): (Vec<&String>, Vec<&String>) = todo.iter().partition(|p| new.contains_key(**p));
        for p in gone {
            match std::fs::remove_file(root.join(p)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).with_context(|| p.clone()),
                _ => {}
            }
            // A directory it empties goes, as git keeps none.
            for d in Path::new(p).ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()) {
                if std::fs::remove_dir(root.join(d)).is_err() {
                    break;
                }
            }
            out.did.push(format!("{p}: taken out"));
        }
        let puts: Vec<String> = puts.into_iter().cloned().collect();
        for (p, b) in puts.iter().zip(bytes(root, to, &puts)?) {
            let file = root.join(p);
            std::fs::create_dir_all(file.parent().unwrap_or(root)).with_context(|| p.clone())?;
            // Who may read it is the person's to say; whether it runs, the
            // books'.
            #[cfg(unix)]
            let mode = std::fs::metadata(&file).ok().filter(|m| m.is_file()).map(|m| m.permissions());
            store::write_whole(&file, &b, new[p].exec).with_context(|| p.clone())?;
            #[cfg(unix)]
            if let Some(mut m) = mode.filter(|_| !new[p].exec) {
                use std::os::unix::fs::PermissionsExt as _;
                m.set_mode(m.mode() & !0o111);
                std::fs::set_permissions(&file, m).with_context(|| p.clone())?;
            }
            out.did.push(format!("{p}: written again"));
        }
    }
    // git's index, which holds what a person staged of other files still.
    let mut staged = vec!["--literal-pathspecs", "diff-index", "--cached", "--name-only", "--no-renames", "-z", to, "--"];
    staged.extend(store::OURS);
    staged.extend(theirs.iter().map(|p| p.as_str()));
    let index: BTreeSet<String> = repo::git_in(root, &staged)?.split('\0').filter(|p| !p.is_empty() && *p != HAND || theirs.iter().any(|t| t == p)).map(String::from).chain(todo.into_iter().cloned()).collect();
    store::indexed(root, to, &index.into_iter().collect::<Vec<_>>())?;
    // The branch of a clone last: until it is there, the files are written
    // again.
    if !base.own && head != to {
        repo::git_in(root, &["update-ref", "-m", "abo: brought forward", "HEAD", to, if head.is_empty() { "" } else { &head }])?;
    }
    if base.own && rev(root, SHOWN).as_deref() != Some(to) {
        repo::git_in(root, &["update-ref", SHOWN, to])?;
    }
    // Last: while it is there, the files of books just opened are not whole.
    for d in opening(root) {
        std::fs::remove_dir_all(d)?;
    }
    Ok(())
}

/// What an abo opening the books at `root` made them in, left there.
fn opening(root: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(root).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(NEW)).map(|e| e.path()).collect()
}

/// Whether `p` on disk is as `at` holds it but for its line endings, as a git
/// that converts them writes it.
fn converted(root: &Path, at: &str, p: &str) -> bool {
    let Ok(d) = std::fs::read(root.join(p)) else { return false };
    let text = String::from_utf8_lossy(&d).replace("\r\n", "\n");
    repo::git_bytes(root, &format!("{at}:{p}")).is_ok_and(|b| b == text.as_bytes())
}

/// What in the files on disk is not the books', for `abo check` to say. None
/// of it changes what the books say, nor holds a change up.
pub(crate) fn notes(root: &Path, base: &Base, held: &Tree) -> Vec<Problem> {
    let mut said = vec![];
    if base.apart.is_some() {
        return said;
    }
    if let Some(w) = store::under_way(root) {
        said.push(Problem::new("git is in the middle of something in this copy, and the files on disk are not written until it is done: ").joined("", w));
    }
    let head = &base.refs.2;
    if base.own && !head.is_empty() && *head != base.at {
        let what = if below(root, head, &base.at) { "does not hold the last changes" } else { "holds what abo's history does not" };
        said.push(Problem::new(format!("the books' branch is at commit {}, which {what}: the books are as abo left them, at {}, and ", &head[..7], &base.at[..7])).with(Mend::Restore, |c| format!("{c}, or the next change, puts the branch back there, and keeps what it would leave behind as the branch aside-{}", &head[..7])));
    }
    // A clone whose branch holds commits its home does not has the files of
    // those: how it stands to its home is said apart.
    if !base.own && !below(root, head, &base.at) {
        return said;
    }
    // A file put among the books' documents by hand, which abo knows nothing
    // of: not in a commit, and named by nothing.
    let among: Vec<&str> = ["bills", "invoices"].into_iter().filter(|d| root.join(d).is_dir()).collect();
    if !among.is_empty() {
        let stray = repo::git_in(root, &[&["ls-files", "--others", "--exclude-standard", "-z", "--"][..], &among].concat()).unwrap_or_default();
        said.extend(stray.split('\0').filter(|p| !p.is_empty() && !held.contains_key(*p)).map(|p| Problem::new(format!("{p}: not in the books, though it is among their documents: `abo file --help` says how one is filed"))));
    }
    let abos: Vec<&String> = held.keys().filter(|p| ours(p) && *p != HAND).collect();
    let Ok(disk) = on_disk(root, abos.iter().copied()) else { return said };
    // Of a clone behind its home, a file as the clone's commit holds it was
    // changed by nobody: that the clone is behind is said apart.
    let was = if !base.own && *head != base.at { tree(root, head).unwrap_or_default() } else { Tree::default() };
    let behind = |p: &String| *head != base.at && !base.own && disk.get(p.as_str()) == was.get(p.as_str()).map(|b| &b.oid);
    for p in abos.into_iter().filter(|p| disk.get(p.as_str()) != Some(&held[*p].oid) && !behind(p)) {
        let what = match std::fs::read(root.join(p)) {
            Ok(b) => {
                let text = |b: Vec<u8>| String::from_utf8(b).ok();
                match (text(b), repo::git_bytes(root, &format!("{}:{p}", base.at)).ok().and_then(text)) {
                    (Some(a), Some(b)) => {
                        let at = a.split('\n').zip(b.split('\n')).position(|(x, y)| x != y).unwrap_or(a.lines().count().min(b.lines().count()));
                        // Past its end, a newline or a line gone after it: its last line.
                        format!("{p}:{}: not as the books hold it{}", (at + 1).min(a.lines().count().max(1)), store::differs(&a, &b, at))
                    }
                    _ => format!("{p}: not as the books hold it"),
                }
            }
            Err(_) => format!("{p}: missing on disk"),
        };
        said.push(Problem::new(format!("{what}; it changes nothing in the books, and ")).with(Mend::Restore, |c| format!("{c}, or the next change, writes it again, and keeps an edited one aside")));
    }
    said
}

/// Refused where a file of `paths`, none of abo's, holds a change on disk that
/// is not committed: what writes there would lose it.
pub(crate) fn committed<'a>(root: &Path, held: &Tree, paths: impl Iterator<Item = (&'a String, Option<&'a Vec<u8>>)>) -> Result<()> {
    for (p, new) in paths.filter(|(p, _)| !ours(p)) {
        let file = root.join(p);
        // A file where a directory is to be.
        if let Some(a) = Path::new(p).ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()).find(|a| std::fs::symlink_metadata(root.join(a)).is_ok_and(|m| !m.is_dir()) && !held.contains_key(&a.to_string_lossy().into_owned())) {
            bail!("{} is a file not committed, where this change has a directory: move it elsewhere first", a.display());
        }
        let Ok(m) = std::fs::symlink_metadata(&file) else {
            // Gone from disk: nothing there to lose.
            continue;
        };
        if m.is_dir() {
            continue;
        }
        let disk = on_disk(root, std::iter::once(p))?;
        let same = held.get(p).map(|b| b.oid.as_str()) == disk.get(p.as_str()).map(String::as_str);
        if !same && std::fs::read(&file).ok().as_ref() != new {
            bail!("{p} holds a change not committed, and this change would write over it: commit it yourself, or take it out of the books, first");
        }
    }
    Ok(())
}

/// What an abo stopped half way left: its own files in git's directory taken
/// out, as one abo at a time holds the books; and, in books that are their own
/// home, the files on disk of the last change written.
pub(crate) fn swept(root: &Path) {
    let git = root.join(".git");
    for n in ["abo-index", "abo-staging"].iter().filter(|n| git.join(n).exists()) {
        store::cleared(&git.join(n));
    }
    let _ = std::fs::remove_dir_all(git.join("abo-put"));
    let Some(last) = rev(root, LAST).filter(|l| repo::head(root) == *l && home::is_own(root)) else { return };
    // Moved, or opened, and stopped before every file was written.
    if !opening(root).is_empty() || rev(root, SHOWN).is_some_and(|s| s != last) {
        print(root, &last, &[]).said.into_iter().for_each(store::note);
    }
}

/// The files, shared between a state and the next.
pub(crate) type Held = Arc<Tree>;
