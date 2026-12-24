//! What a copy reads, and what it writes (MODEL.md §8). The books are those
//! of one commit, the books' commit, read from git alone. A change is made on
//! that commit and moves it, in git alone. The files on disk are written out
//! of it, for a person to read, by `print`, and nothing reads them back.

use crate::mend::{Mend, Problem};
use crate::repo::{self, Stamp};
use crate::store::{self, ours, HAND};
use anyhow::{bail, Context as _, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// The commit whose files are on disk, from the moment HEAD moves until those
/// of the commit it moves to are written: there, the files are not whole.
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

/// The books' commit, as git says now. Kept by nothing: books read hold the
/// commit they were read from alone (`Store::at`), and what moves the books
/// reads this anew.
#[derive(Clone, Debug)]
pub(crate) struct Base {
    /// HEAD; or, where commits made by hand on top of abo's last change files
    /// of abo's, that one, abo's last.
    pub at: String,
    pub head: String,
}

fn rev(root: &Path, r: &str) -> Option<String> {
    repo::git_in(root, &["rev-parse", "--verify", "-q", r]).ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty())
}

fn below(root: &Path, a: &str, b: &str) -> bool {
    a == b || repo::git_in(root, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

/// The books' commit in the repository at `root`.
pub(crate) fn base(root: &Path) -> Result<Base> {
    let head = repo::head(root);
    if head.is_empty() {
        return Err(Problem::new("the books are in no commit: commit their files").into());
    }
    let at = match store::abos_commit(root, &head) {
        Some(c) if c != head && admits(root, &c, &head).is_err() => c,
        _ => head.clone(),
    };
    Ok(Base { at, head })
}

fn changed(root: &Path, c: &str) -> Vec<String> {
    repo::git_in(root, &["diff-tree", "--no-commit-id", "--root", "--name-only", "-r", "-z", c]).unwrap_or_default().split('\0').filter(|p| !p.is_empty()).map(String::from).collect()
}

/// Whether commit `c` changes one of abo's files (MODEL.md §7.1): the hand
/// journal is the person's.
fn changes_ours(root: &Path, c: &str) -> bool {
    changed(root, c).iter().any(|p| p != crate::store::HAND && crate::store::ours(p))
}

/// Whether the commits made by hand after `old`, abo's last, up to `new` leave
/// the books as they are: none a merge, and none of abo's files changed.
fn admits(root: &Path, old: &str, new: &str) -> std::result::Result<(), ()> {
    let added = repo::git_in(root, &["rev-list", "--parents", &format!("{old}..{new}")]).map_err(|_| ())?;
    let by_hand = |l: &str| {
        let mut w = l.split_whitespace();
        let c = w.next().unwrap_or_default();
        w.count() < 2 && !changes_ours(root, c)
    };
    if added.lines().all(by_hand) { Ok(()) } else { Err(()) }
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

/// `names` by themselves folded, for `same_file`.
pub(crate) fn by_fold<'a>(names: impl Iterator<Item = &'a String>) -> BTreeMap<String, &'a String> {
    names.map(|n| (crate::corporate::folded(n), n)).collect()
}

/// The one of `names`, not `p` itself, that is the same file on disk: `d.txt`
/// for `D.TXT`, on a disk that takes the two for one, as a Mac's or Windows'.
pub(crate) fn same_file<'a>(root: &Path, names: &BTreeMap<String, &'a String>, p: &str) -> Option<&'a String> {
    let other = *names.get(&crate::corporate::folded(p)).filter(|o| ***o != *p)?;
    #[cfg(unix)]
    let id = |p: &str| std::fs::symlink_metadata(root.join(p)).ok().map(|m| (std::os::unix::fs::MetadataExt::dev(&m), std::os::unix::fs::MetadataExt::ino(&m)));
    // The name as the disk has it, whichever is asked for.
    #[cfg(not(unix))]
    let id = |p: &str| dunce::canonicalize(root.join(p)).ok();
    (id(p).is_some() && id(p) == id(other)).then_some(other)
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
/// then HEAD moved to it, at one instant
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
        named.push(dunce::canonicalize(&at)?.display().to_string());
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
    let why = format!("commit: {}", m.msg.lines().next().unwrap_or_default());
    moved(root, base, &c, &why)?.into_iter().for_each(store::note);
    // Ignored: the commit is made, and git ignores this hook's answer too.
    let _ = repo::git_in(root, &["hook", "run", "--ignore-missing", "post-commit"]);
    print(root, &c, &[&base.at, &base.head]).said.into_iter().for_each(store::note);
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

/// HEAD moved from `base`'s to `to`, at one instant: the one place abo moves
/// it (MODEL.md §5.8). Where it was at neither the books' commit nor before
/// it, what it held is kept as another branch, said.
pub(crate) fn moved(root: &Path, base: &Base, to: &str, why: &str) -> Result<Vec<String>> {
    let _held = repo::Unstopped::new();
    let (head, mut said) = (&base.head, vec![]);
    if head == to {
        return Ok(said);
    }
    let mut refs = format!("update HEAD {to} {head}\n");
    // Whose files stand on disk until they are written.
    if rev(root, SHOWN).is_none() {
        refs += &format!("update {SHOWN} {head}\n");
    }
    if !below(root, head, to) {
        let aside = format!("aside-{}", &head[..7]);
        refs += &format!("update refs/heads/{aside} {head}\n");
        said.push(format!("commit {} changed abo's files by hand: it is kept as the branch {aside}, and the books go on from abo's last change", &head[..7]));
    }
    let r = repo::git_input(root, &["update-ref", "-m", why, "--stdin"], &[], format!("start\n{refs}prepare\ncommit\n").as_bytes());
    // Whether it moved is read, whatever git said as it ended.
    if repo::head(root) != to {
        r.context("the change is not in the books")?;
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
    let head = repo::head(root);
    if let Some(w) = store::under_way(root) {
        out.said.push(format!("the files on disk are left as they are, as git is in the middle of something there: {w}"));
        return Ok(());
    }
    let new = tree(root, to)?;
    // The commits whose files may stand there, as abo or git wrote them: none
    // where the books were opened just now.
    let shown = rev(root, SHOWN).unwrap_or(if opening(root).is_empty() { head } else { String::new() });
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
    // A file named otherwise but for case, where the disk takes both names
    // for one: there under its old name, which goes, so written again.
    let old = by_fold(stood.iter().flat_map(|t| t.keys()).filter(|p| !new.contains_key(*p)));
    let renamed: BTreeMap<&str, &String> = disk.keys().filter(|p| new.contains_key(**p)).filter_map(|p| Some((*p, same_file(root, &old, p)?))).collect();
    let differs = |p: &&String| disk.get(p.as_str()).cloned() != oid(&new, p) || odd(p) || renamed.contains_key(p.as_str());
    let as_stood = |p: &str| {
        let was = renamed.get(p).map_or(p, |o| o.as_str());
        stood.iter().any(|t| oid(t, was) == disk.get(p).cloned()) && !odd(p)
    };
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
            // A second in which edits were put aside before: one of its own.
            let at = format!(".abo/aside/{}", Stamp::now(root).map(|s| s.time).unwrap_or_default());
            let dir = (1..).map(|i| if i == 1 { at.clone() } else { format!("{at}-{i}") }).find(|d| !root.join(d).exists()).unwrap_or(at);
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
    if rev(root, SHOWN).is_some() {
        repo::git_in(root, &["update-ref", "-d", SHOWN])?;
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
    if let Some(w) = store::under_way(root) {
        said.push(Problem::new("git is in the middle of something in this copy, and the files on disk are not written until it is done: ").joined("", w));
    }
    let head = &base.head;
    if *head != base.at {
        said.push(Problem::new(format!("commit {} changes abo's files by hand: the books are as abo left them, at {}, and ", &head[..7], &base.at[..7])).with(Mend::Restore, |c| format!("{c}, or the next change, puts the branch back there, and keeps what it would leave behind as the branch aside-{}", &head[..7])));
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
    for p in abos.into_iter().filter(|p| disk.get(p.as_str()) != Some(&held[*p].oid)) {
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
    let folds = std::cell::OnceCell::new();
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
        let was = held.get(p).or_else(|| held.get(same_file(root, folds.get_or_init(|| by_fold(held.keys())), p)?));
        let same = was.map(|b| b.oid.as_str()) == disk.get(p.as_str()).map(String::as_str);
        if !same && std::fs::read(&file).ok().as_ref() != new {
            bail!("{p} holds a change not committed, and this change would write over it: commit it yourself, or take it out of the books, first");
        }
    }
    Ok(())
}

/// What an abo stopped half way left: its own files in git's directory taken
/// out, as one abo at a time holds the books; and the files on disk of the last
/// change written.
pub(crate) fn swept(root: &Path) {
    let git = root.join(".git");
    for n in ["abo-index", "abo-staging"].iter().filter(|n| git.join(n).exists()) {
        store::cleared(&git.join(n));
    }
    let _ = std::fs::remove_dir_all(git.join("abo-put"));
    // HEAD moved, or the books opened, and abo stopped before every file was
    // written.
    if rev(root, SHOWN).is_some() || !opening(root).is_empty() {
        print(root, &repo::head(root), &[]).said.into_iter().for_each(store::note);
    }
}

/// The files, shared between a state and the next.
pub(crate) type Held = Arc<Tree>;
