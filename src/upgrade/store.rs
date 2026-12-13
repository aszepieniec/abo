//! The books on disk, read and changed through the model (MODEL.md): a
//! change is an `Op`, applied by `model::apply`, written as `render` writes
//! it, and committed with the line of the log that says what made it.

use crate::model::{self, Files};
use crate::store::{sha256, text_files};
use crate::repo;
use anyhow::{bail, Context as _, Result};

use std::path::{Path, PathBuf};

/// Who wrote a comment, and when, as its lines in the journal say.
pub use crate::model::Writer as Written;

use super::last;
use super::text::Noted;

pub struct Old {
    pub root: PathBuf,
    pub books: Noted,
    /// What `read` found wrong, and documents or PDFs not as the books say.
    pub problems: Vec<String>,
}

impl Old {
    pub fn open(dir: &Path) -> Result<Old> {
        if !dir.is_dir() {
            bail!("there is no directory {}: --dir names the directory of the books", dir.display());
        }
        let root = repo::books_root(dir)?.with_context(|| {
            format!("there are no books here: no abo.toml in {} or any directory above it. Run abo in the directory of your books, or give it with --dir; `abo init` opens new ones", dir.display())
        })?;
        // A change stopped half way, where no abo holds the books now: taken
        // back before anything is read — by a page abo-web shows, or read
        // for a change before its lock is taken. Held, it is the holder's.
        repo::no_links(&root)?;
        let mut files = text_files(&root)?;
        // As they are: what differs from abo's last commit is read from them.
        let disk = files.clone();
        // Ids abo gave, up to its last commit: an entry with one above them,
        // written by hand, is none of abo's whatever its tags, a protected
        // difference `abo restore` takes out (§8, P3), and read as none.
        // Read from that commit's files, `LAST`, not from HEAD's history: a
        // commit of abo's amended, reworded, squashed or reset away by hand
        // is still what abo gave (§8, P1).
        // Where HEAD is against abo's last commit, before any file is read
        // (P4).
        let (last, line) = last::abo_last(&root).map_or((None, last::Line::One), |(l, line)| (Some(l), line));
        let by_abo = last.as_deref().and_then(|l| files_at_in(&root, l, &["journal"]).ok()).map(|f| last::given(&f));
        // The lines set aside, by file, to name each problem at its line.
        let mut aside: Vec<(String, Vec<usize>)> = vec![];
        if let Some(g) = by_abo {
            aside = set_aside(&mut files, g);
        }
        let reads = hledger_reads(&root);
        let (books, mut problems) = read_files(&root, &files, reads.clone());
        // A line after one set aside: its number in the file as it is.
        for p in problems.iter_mut() {
            for (k, at) in &aside {
                let Some(rest) = p.strip_prefix(&format!("{k}:")) else { continue };
                let Some((n, tail)) = rest.split_once(':').and_then(|(n, t)| Some((n.parse::<usize>().ok()?, t))) else { continue };
                let n = at.iter().fold(n, |n, &r| if r <= n { n + 1 } else { n });
                *p = format!("{k}:{n}:{tail}");
            }
        }
        // Of the entries, those abo wrote: the rest are typed by hand.
        let written = books.as_ref().map_or(0, |b| b.entries.len()).saturating_sub(problems.iter().filter(|p| p.contains("is an entry abo did not write")).count());
        let mut books = match (books, &line) {
            (Some(b), _) => b,
            // On two lines, that is said alone: their files, merged, may be
            // what cannot be read.
            (None, last::Line::Apart(said)) if under_way(&root).is_none() => {
                return Err(anyhow::anyhow!("the books cannot be read as HEAD holds them, and:\n  {said}"));
            }
            (None, _) => {
                let mend = match (under_way(&root), &line) {
                    (Some(w), _) => format!("Mend it so: {w}."),
                    (None, last::Line::Behind(said)) => format!("{said}."),
                    (None, _) if !untracked(&root).is_empty() => untracked_mend(&root, &untracked(&root)),
                    (None, _) => unreadable_mend(&root, &problems),
                };
                return Err(anyhow::anyhow!("the books cannot be read:\n  {}\n{mend}", problems.join("\n  ")));
            }
        };
        // An id once given is given again by nothing (G-O12): the last
        // entries taken out by hand, with the next id main.journal gave,
        // leave gaps their ids are kept by, which tidy writes.
        // A year not included holds its entries yet: none taken out.
        let year = |k: &String| k.strip_prefix("journal/").and_then(|n| n.strip_suffix(".journal")).is_some_and(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()));
        let unread = files.keys().filter(|k| year(k)).any(|k| reads.as_ref().is_some_and(|r| !r.contains(k)));
        let given = if unread || !matches!(line, last::Line::One) || problems.iter().any(|p| p.contains("neither abo nor hledger reads it")) { 0 } else { by_abo.unwrap_or(0) };
        let differences = match line {
            last::Line::Apart(said) => vec![last::Difference { said, part: last::Part::Lines }],
            last::Line::Behind(said) => vec![last::Difference { said, part: last::Part::Behind }],
            last::Line::One => last.as_deref().map(|l| last::differences(&root, l, &disk, &books, written, true)).unwrap_or_default(),
        };
        // Entries abo's last commit holds are put back by `abo restore`,
        // which their ids come back with: said so, not here.
        let restored = differences.iter().any(|d| matches!(&d.part, last::Part::Block(last::Key::Id(id)) if *id > books.entries.len()));
        if given > books.entries.len() && !restored {
            let from = books.entries.len() + 1;
            let which = if from == given { format!("entry {given} was") } else { format!("entries {from} to {given} were") };
            problems.push(format!(
                "journal/main.journal: not as abo writes it: ids up to {given} were given, and {which} taken out by hand, with the next id it gave; `abo tidy` writes `; next id: {}` there, so that no id is given again",
                given + 1
            ));
        }
        if given > books.entries.len() {
            books.entries.resize_with(given, || model::Entry::gone().into());
        }
        // What differs from abo's last commit in what abo alone writes.
        // But notes inside abo's entries and entries typed by hand into the
        // closed period, which the upgrade carries to the hand journal.
        problems.extend(differences.iter().filter(|d| !matches!(d.part, last::Part::Notes(_) | last::Part::Closed(_))).map(|d| d.said.clone()));
        // What hledger reads, where the text is not as abo writes it: as abo
        // reads it, or said, and mended by hand (MODEL.md §8).
        // hledger reads the files on disk: a block set aside, said as a
        // difference, is not said again as read otherwise.
        let set_aside = |p: &String| aside.iter().any(|(k, at)| p.strip_prefix(&format!("{k}:")).and_then(|r| r.split(':').next()?.parse::<usize>().ok()).is_some_and(|n| at.contains(&n)));
        problems.extend(hledger_differs(&root, &files, &books).into_iter().filter(|p| !set_aside(p)));
        // The hashes the books hold are checks: the files must have them.
        let mut binaries: Vec<(String, String)> = books.documents.iter().map(|(h, d)| (d.path(h), h.clone())).collect();
        // A document committed that no line of its index names: filed once,
        // its line taken out by hand, and the books would forget it.
        let filed: std::collections::HashSet<&str> = binaries.iter().map(|(p, _)| p.as_str()).collect();
        let kept = repo::git_in(&root, &["ls-files", "-z", "--", "bills", "contracts", "invoices"]).unwrap_or_default();
        // Under invoices/, abo's own files are by number, `2026-0017.pdf`;
        // an external invoice's PDF has a date first, and its index names it.
        let issued = |f: &str| f == "invoices/index" || f.rsplit('/').next().is_some_and(|n| n.len() < 10 || n.as_bytes().get(10) != Some(&b'-') || n.ends_with(".json"));
        for f in kept.split('\0').filter(|f| !f.is_empty() && !filed.contains(f) && !(f.starts_with("invoices/") && issued(f))) {
            let index = if f.starts_with("bills/") { "bills/index" } else if f.starts_with("invoices/") { "invoices/index" } else { "contracts/index" };
            // Under bills/ or contracts/, one abo's last commit's index
            // does not name is a difference, which `abo restore` takes out;
            // one whose line was taken out, the index's.
            let restored = differences.iter().any(|d| matches!(&d.part, last::Part::File(p) | last::Part::Document(p) if p == f || p == index));
            if !last::own(f) && !restored {
                problems.push(format!("{f}: a document committed that no line of {index} names, where abo files a document only where a line of its index names it: put the line back if one was taken out by hand (git log -p -- {index} shows it), or take the file out with git rm"));
            }
        }
        // Numbered anew by a hand edit, said already: not where its PDF is.
        let renumbered = problems.iter().any(|p| p.contains("an issued invoice never changes, so one was changed by hand") || p.contains("but an issued invoice never changes"));
        for id in (1..=books.entries.len()).filter(|_| !renumbered) {
            if let (Some(n), model::Kind::Invoice { pdf, .. } | model::Kind::CreditNote { pdf, .. }) = (books.number_text(id), &books.entries[id - 1].kind) {
                binaries.push((model::invoice_path(&n, "pdf"), pdf.clone()));
            }
        }
        // What HEAD holds: a document on disk alone is in no clone (G-O1).
        let committed: std::collections::BTreeSet<String> = repo::git_in(&root, &["ls-tree", "-r", "--name-only", "HEAD", "--", "bills", "contracts", "invoices"]).unwrap_or_default().lines().map(str::to_string).collect();
        // One abo's last commit holds otherwise is said with the
        // differences from it, and put back by `abo restore`.
        let restores: std::collections::BTreeSet<&str> = differences.iter().filter_map(|d| match &d.part {
            last::Part::Document(p) => Some(p.as_str()),
            _ => None,
        }).collect();
        for (rel, hash) in binaries.into_iter().filter(|(rel, _)| !restores.contains(rel.as_str())) {
            match std::fs::read(root.join(&rel)) {
                Ok(bytes) if sha256(&bytes) == hash && !committed.is_empty() && !committed.contains(&rel) => problems.push(format!("{rel}: not committed: commit it (git add -- {rel}, then git commit)")),
                Ok(bytes) if sha256(&bytes) == hash => {}
                Ok(_) => problems.push(format!("{rel}: changed since it was filed: its hash is not the one the books hold")),
                // Where HEAD holds it as filed, taken out and not committed.
                Err(_) if repo::git_bytes(&root, &format!("HEAD:{rel}")).is_ok_and(|b| sha256(&b) == hash) => problems.push(format!("{rel}: missing: put it back (git restore --source=HEAD --staged --worktree -- {rel})")),
                Err(_) => problems.push(format!("{rel}: missing")),
            }
        }
        // A git that converts line endings writes abo's files otherwise
        // than their commits hold them: said, whether or not it has yet.
        if let Some((what, mend)) = converts(&root) {
            problems.push(format!("{what}; {mend}"));
        }
        // Two lines are said alone: nothing else is mended on them, and
        // nothing offered for it, `abo tidy` say, runs.
        if let Some(d) = differences.iter().find(|d| d.part == last::Part::Lines) {
            problems = vec![d.said.clone()];
        }
        let _ = (last, differences);
        Ok(Old { root, books, problems })
    }

    /// Who wrote comments `ids`, which an abo before 2026-12-13 wrote
    /// without saying so, as `tidy` writes it once (MODEL.md §2.10): the
    /// author of the latest commit of abo's in `LAST`'s history that
    /// `comment` made giving its id, and their date, as the commit holds
    /// them, no mailmap. Its id is read from its subject, `Comment <id> on
    /// …`, or, the commit reworded, from the tag it wrote.
    pub(crate) fn from_history(&self, ids: &[usize]) -> Result<std::collections::BTreeMap<usize, Written>> {
        let mut out = std::collections::BTreeMap::new();
        if ids.is_empty() {
            return Ok(out);
        }
        let from = match repo::git_in(&self.root, &["rev-parse", "--verify", "-q", LAST]) {
            Ok(_) => LAST,
            Err(_) => "HEAD",
        };
        // %an and %ae, not %aN: as the commit records them, whatever a
        // mailmap says; and no setting of the person's that maps authors.
        let bare = [("GIT_CONFIG_GLOBAL", "/dev/null".to_string()), ("GIT_CONFIG_NOSYSTEM", "1".to_string())];
        let log = repo::git_env(&self.root, &["log", "--format=%H%x1f%T%x1f%P%x1f%an%x1f%ae%x1f%ai%x1f%(trailers:key=Gateway-User,valueonly,separator=%x01)%x1f%B%x1e", from], &bare)?;
        for c in log.split('\x1e') {
            let [h, t, p, n, e, at, user, b] = c.trim_start().splitn(8, '\x1f').collect::<Vec<_>>()[..] else { continue };
            if !abos(b, t, p.split_whitespace().next()) {
                continue;
            }
            let subject = b.lines().next().unwrap_or_default();
            let given: Vec<usize> = match subject.strip_prefix("Comment ").and_then(|r| r.split_once(" on ")).and_then(|(id, _)| id.parse::<usize>().ok()) {
                Some(id) => vec![id],
                // Reworded: its id is the tag `comment` wrote.
                None if b.lines().any(|l| l.starts_with("abo comment ")) => { // not said
                    let d = repo::git_in(&self.root, &["diff-tree", "-p", "--unified=0", h, "--", "journal"]).unwrap_or_default();
                    d.lines().filter_map(|l| l.strip_prefix('+')?.trim().strip_prefix("; comment: ")?.parse().ok()).collect()
                }
                None => continue,
            };
            let user = user.split('\x01').map(str::trim).find(|u| !u.is_empty());
            for id in given.into_iter().filter(|id| ids.contains(id)) {
                if let (false, Some(w)) = (out.contains_key(&id), model::Writer::read(&format!("{n} <{e}>"), user, at)) {
                    out.insert(id, w);
                }
            }
        }
        Ok(out)
    }
}
/// What git is in the middle of in the books, if anything, said with its
/// own two ways out of it.
fn under_way(root: &Path) -> Option<String> {
    let git = root.join(repo::git_in(root, &["rev-parse", "--git-dir"]).ok()?.trim());
    // A merge of a line that holds commits of abo's this copy's line does
    // not: finished, two lines (§8, P4).
    if git.join("MERGE_HEAD").exists() && last::apart(root, "MERGE_HEAD") {
        return Some(String::from("call off the merge git is in the middle of (git merge --abort): it joins a line that holds commits of abo's that this copy's line does not, and finished, it would leave the books on two lines of history (MODEL §8, P4); a change of that line is made again by whoever made it, in a fresh clone of this copy's books"));
    }
    let (what, go_on, off) = if git.join("MERGE_HEAD").exists() {
        ("merge", "git commit", "git merge --abort")
    } else if git.join("rebase-merge").exists() || git.join("rebase-apply").exists() {
        ("rebase", "git rebase --continue", "git rebase --abort")
    } else if git.join("CHERRY_PICK_HEAD").exists() {
        ("cherry-pick", "git cherry-pick --continue", "git cherry-pick --abort")
    } else if git.join("REVERT_HEAD").exists() {
        ("revert", "git revert --continue", "git revert --abort")
    } else {
        return None;
    };
    Some(format!("finish the {what} git is in the middle of — settle each file it names, git add it, then {go_on} — or call it off ({off}), which puts the books back as they were before it"))
}

/// The books' files that hold a change not committed: another file is
/// not abo's to sign or to hold up.
fn edited(root: &Path) -> Result<Vec<String>> {
    let ours = ["status", "--porcelain", "-z", "--untracked-files=no", "--", "abo.toml", "journal", "invoices", "bills", "contracts", "partners.toml", "templates", "corporate"];
    let mut files = porcelain(&repo::git_in(root, &ours)?);
    // Not committed, and read as the books all the same: an agreement,
    // an invoice's content, an index, the partners, a journal. Committed
    // on, the books would hold what their history lacks; a journal's
    // entries typed by hand are taken in once it is committed, so that
    // the log, replayed, finds them (G-O8).
    let read = ["status", "--porcelain", "-z", "--untracked-files=all", "--", "abo.toml", "partners.toml", "invoices", "bills/index", "contracts", "journal"];
    let state = |f: &str| {
        ["abo.toml", "partners.toml", "bills/index", "contracts/index", "invoices/index"].contains(&f)
            || (f.starts_with("journal/") && f.ends_with(".journal"))
            || (f.starts_with("invoices/") && f.ends_with(".json"))
            || f.strip_prefix("contracts/").is_some_and(|r| !r.contains('/') && r.ends_with(".toml"))
    };
    let untracked = repo::git_in(root, &read)?;
    for f in porcelain(&untracked).into_iter().filter(|f| state(f)) {
        if !files.contains(&f) && repo::git_in(root, &["--literal-pathspecs", "ls-files", "--error-unmatch", "--", &f]).is_err() {
            files.push(f);
        }
    }
    // The bytes on disk, compared by abo: a file git's stat cache or its
    // line-ending conversion calls unchanged may not be (MODEL §8).
    for f in unlike(root, "HEAD", &ours[5..]) {
        if !files.contains(&f) {
            files.push(f);
        }
    }
    Ok(files)
}

/// The paths under `paths` that git holds at `rev`, or in its index, whose
/// bytes on disk are not `rev`'s: one taken out or added too. Compared by
/// abo, each file's bytes hashed as they are (`--no-filters`), never through
/// git's stat cache nor its line-ending conversion (MODEL §8): what abo
/// reads is the bytes. Where `rev` is none, as before the first commit,
/// none.
pub(crate) fn unlike(root: &Path, rev: &str, paths: &[&str]) -> Vec<String> {
    use std::collections::{BTreeMap, BTreeSet};
    let listed = |args: &[&str]| -> Option<String> {
        let mut a = args.to_vec();
        a.push("--");
        a.extend(paths);
        repo::git_in(root, &a).ok()
    };
    let Some(tree) = listed(&["ls-tree", "-r", "-z", rev]) else { return vec![] };
    // `<mode> blob <oid>\t<path>`: a link or a submodule is none of abo's
    // files, nor read as one.
    let held: BTreeMap<&str, &str> = tree
        .split('\0')
        .filter_map(|e| {
            let (meta, path) = e.split_once('\t')?;
            let mut m = meta.split(' ');
            let (mode, kind, oid) = (m.next()?, m.next()?, m.next()?);
            (kind == "blob" && mode.starts_with("100")).then_some((path, oid))
        })
        .collect();
    let index = listed(&["ls-files", "-z"]).unwrap_or_default();
    let mut all: BTreeSet<&str> = held.keys().copied().collect();
    all.extend(index.split('\0').filter(|p| !p.is_empty()));
    // A name with a newline in it is passed over: git reads the names to
    // hash a line each.
    all.retain(|p| !p.contains('\n'));
    let on_disk: Vec<&str> = all.iter().copied().filter(|p| std::fs::symlink_metadata(root.join(p)).is_ok_and(|m| m.is_file())).collect();
    let hashed: Vec<String> = match on_disk.is_empty() {
        true => vec![],
        false => {
            let out = (|| {
                use std::io::Write as _;
                let mut c = repo::git().current_dir(root).args(["hash-object", "--no-filters", "--stdin-paths"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
                let mut stdin = c.stdin.take()?;
                let list: String = on_disk.iter().map(|p| format!("{p}\n")).collect();
                let writer = std::thread::spawn(move || stdin.write_all(list.as_bytes()));
                let out = c.wait_with_output().ok()?;
                writer.join().ok()?.ok()?;
                out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect::<Vec<_>>())
            })();
            // Not hashed: as git says, from its own reading.
            match out.filter(|h| h.len() == on_disk.len()) {
                Some(h) => h,
                None => return vec![],
            }
        }
    };
    let disk: BTreeMap<&str, &str> = on_disk.iter().copied().zip(hashed.iter().map(String::as_str)).collect();
    all.into_iter().filter(|p| held.get(p) != disk.get(p)).map(String::from).collect()
}

/// What makes this copy's git write abo's files otherwise than HEAD holds
/// them, or read them otherwise than they are: `core.autocrlf` true or
/// input, or a `text`, `eol` or `crlf` attribute on one of them. Said with
/// how it is turned off (MODEL §8): what, and the mend.
pub(crate) fn converts(root: &Path) -> Option<(String, String)> {
    // As the copy's git is set, not as abo runs it.
    let autocrlf = std::process::Command::new("git").current_dir(root).args(["config", "--get", "core.autocrlf"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase()).unwrap_or_default();
    if ["true", "input", "yes", "on", "1"].contains(&autocrlf.as_str()) {
        return Some((format!("this copy's git converts line endings, as core.autocrlf is {autocrlf}: it writes a carriage return into each line of a file it checks out, or reads past one written, where abo reads the bytes"), "turn off git's conversion of line endings in the books (git config core.autocrlf false)".into()));
    }
    let files = repo::git_in(root, &["ls-files", "-z", "--", "abo.toml", "journal", "invoices", "bills", "contracts", "partners.toml"]).ok()?;
    let files: Vec<&str> = files.split('\0').filter(|f| !f.is_empty() && !f.contains('\n')).collect();
    if files.is_empty() {
        return None;
    }
    let mut a = vec!["--literal-pathspecs", "check-attr", "-z", "text", "eol", "crlf", "--"];
    a.extend(&files);
    let out = repo::git_in(root, &a).ok()?;
    let items: Vec<&str> = out.split('\0').collect();
    let given: Vec<(&str, &str, &str)> = items.chunks(3).filter(|c| c.len() == 3).map(|c| (c[0], c[1], c[2])).filter(|(_, _, v)| !["unspecified", "unset"].contains(v)).collect();
    let path = given.first()?.0;
    // Each such attribute of the first file given one, as .gitattributes writes it.
    let said = given.iter().filter(|(p, _, _)| *p == path).map(|(_, a, v)| if *v == "set" { a.to_string() } else { format!("{a}={v}") }).collect::<Vec<_>>().join(" ");
    Some((
        format!("this copy's git converts line endings, as its attributes give {path} `{said}`: it writes a carriage return into each line of a file it checks out, or reads past one written, where abo reads the bytes"),
        format!("take `{said}`, which makes git convert line endings, out of .gitattributes, or .git/info/attributes, where it is given, and commit that"),
    ))
}

/// Those of `edited` git does not track: a change not committed whatever
/// it says, never one `abo restore` puts back (§8).
fn untracked(root: &Path) -> Vec<String> {
    edited(root).unwrap_or_default().into_iter().filter(|f| repo::git_in(root, &["--literal-pathspecs", "ls-files", "--error-unmatch", "--", f]).is_err()).collect()
}

/// What is said of `files`, which git does not track, where the books
/// cannot be read: a change not committed, to commit or take out.
fn untracked_mend(root: &Path, files: &[String]) -> String {
    let these = files.iter().map(|f| crate::command::quoted(f)).collect::<Vec<_>>().join(" ");
    let verb = if files.len() == 1 { "is" } else { "are" };
    format!("{these} {verb} not committed: git does not track {}, a change abo did not make, and abo runs no command while it is there. Please commit it yourself ({}); or {}.", if files.len() == 1 { "it" } else { "them" }, commit_command(root, files), taken_out(root, files))
}

/// How what cannot be read is mended: by hand at the line named; or the
/// change not committed in a file that cannot be read taken out; or the
/// commit made by hand that brought it reverted. A change in a file that
/// reads is not to be thrown away for it.
fn unreadable_mend(root: &Path, problems: &[String]) -> String {
    let mut named: Vec<String> = problems.iter().filter_map(|p| p.split(':').next()).map(String::from).collect();
    named.dedup();
    let changed: Vec<String> = repo::git_in(root, &["status", "--porcelain", "-z", "--untracked-files=all"]).map(|s| porcelain(&s)).unwrap_or_default();
    // A problem may be said at another file than the one changed (an
    // invoice's content, said at its entry): a change in one of the books'
    // own files is named too, but taken out only if it is what cannot be
    // read; one that reads is not thrown away for it.
    let state = |f: &str| ["abo.toml", "partners.toml", "bills/index", "contracts/index", "invoices/index"].contains(&f) || f.starts_with("journal/") || (f.starts_with("invoices/") && f.ends_with(".json")) || f.strip_prefix("contracts/").is_some_and(|r| !r.contains('/') && r.ends_with(".toml"));
    let maybe: Vec<String> = changed.into_iter().filter(|f| state(f) && !named.contains(f)).collect();
    let mut said = format!("Mend it by hand at the line named; or {}", taken_out(root, &named));
    for f in &maybe {
        said.push_str(&format!("; if {} is what cannot be read: {}", crate::command::quoted(f), taken_out(root, std::slice::from_ref(f))));
    }
    said
}

/// How `files` are committed by hand: those git does not track added
/// first; those deleted or renamed, already staged, committed as they are.
/// `git`, and `--literal-pathspecs` where a name holds what git would
/// read as a pattern, so that the command given takes those files alone.
fn git_for(files: &[&String]) -> &'static str {
    if files.iter().any(|f| f.contains(['*', '?', '[', ']', '\\'])) { "git --literal-pathspecs" } else { "git" }
}

fn commit_command(root: &Path, files: &[String]) -> String {
    let q = |fs: &[&String]| fs.iter().map(|f| crate::command::quoted(f)).collect::<Vec<_>>().join(" ");
    let all: Vec<&String> = files.iter().collect();
    let loose: Vec<&String> = files.iter().filter(|f| repo::git_in(root, &["--literal-pathspecs", "ls-files", "--error-unmatch", "--", f]).is_err() && root.join(f).symlink_metadata().is_ok()).collect();
    let git = git_for(&all);
    match loose.is_empty() {
        true => format!("{git} commit -m '...' -- {}", q(&all)),
        false => format!("{git} add -- {} && {git} commit -m '...' -- {}", q(&loose), q(&all)),
    }
}

/// How each of `files` is taken out, by what git holds of it: one the last
/// commit lacks, moved out of the books, unstaged first if staged; one it
/// holds otherwise, put back as it holds it; one as it holds it, index and
/// all, its edit committed already by hand, by reverting the commits made
/// by hand that changed it, named; none such, by hand alone.
fn taken_out(root: &Path, files: &[String]) -> String {
    let q = |fs: &[&String]| fs.iter().map(|f| crate::command::quoted(f)).collect::<Vec<_>>().join(" ");
    let in_head = |f: &String| repo::git_in(root, &["cat-file", "-e", &format!("HEAD:{f}")]).is_ok();
    let as_head = |f: &String| {
        in_head(f) && root.join(f).exists() && repo::git_in(root, &["--literal-pathspecs", "diff", "--quiet", "HEAD", "--", f]).is_ok() && repo::git_in(root, &["--literal-pathspecs", "diff", "--cached", "--quiet", "HEAD", "--", f]).is_ok()
    };
    let staged = |f: &String| repo::git_in(root, &["--literal-pathspecs", "ls-files", "--error-unmatch", "--", f]).is_ok();
    // A file renamed by hand: what it was is put back, and it goes, by one
    // restore of both, as the last commit holds its content.
    // Only one the same as it was, staged and on disk: one changed besides
    // is a file the last commit lacks, kept and moved out, as restoring it
    // would lose the change.
    let blob = |spec: &str| repo::git_in(root, &["rev-parse", "-q", "--verify", spec]).ok().map(|b| b.trim().to_string());
    let on_disk = |f: &str| repo::git_in(root, &["hash-object", "--", f]).ok().map(|b| b.trim().to_string());
    let renamed: Vec<String> = repo::git_in(root, &["diff", "--cached", "--name-status", "-M", "HEAD"])
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with('R'))
        .filter_map(|l| {
            let mut parts = l.split('\t').skip(1);
            let (was, to) = (parts.next()?, parts.next()?);
            let held = blob(&format!("HEAD:{was}"));
            (held.is_some() && blob(&format!(":{to}")) == held && on_disk(to) == held).then(|| to.to_string())
        })
        .collect();
    let (new, rest): (Vec<&String>, Vec<&String>) = files.iter().partition(|f| !in_head(f) && !renamed.contains(f));
    let (committed, changed): (Vec<&String>, Vec<&String>) = rest.into_iter().partition(|f| as_head(f));
    let (new_staged, new_loose): (Vec<&String>, Vec<&String>) = new.into_iter().partition(|f| staged(f));
    let mut ways = vec![];
    if !changed.is_empty() {
        ways.push(format!("take it out ({} restore --source=HEAD --staged --worktree -- {}), which puts back what the last commit holds", git_for(&changed), q(&changed)));
    }
    if !new_staged.is_empty() {
        ways.push(format!("unstage {} ({} rm --cached -f -- {0}, which keeps the file) and move it out of the books, as the last commit holds none of it", q(&new_staged), git_for(&new_staged)));
    }
    if !new_loose.is_empty() {
        ways.push(format!("move {} out of the books, as the last commit holds none of it", q(&new_loose)));
    }
    // Committed as it is: no commit is named to revert, as which one brought
    // what is amiss, and what later commits stand on it, git alone cannot
    // say. It is mended by hand, and committed; git log shows what changed.
    if !committed.is_empty() {
        ways.push(format!("{} is committed as it is: mend it by hand and commit it yourself (git log -p -- {0} shows each change to it)", q(&committed)));
    }
    if ways.is_empty() {
        return "nothing git holds to put back: it is mended by hand".into();
    }
    ways.join("; ")
}

/// The paths `git status --porcelain -z` names, as they are: not quoted, as
/// git quotes a name with a `"` or a letter outside ASCII without `-z`. A
/// rename or a copy, staged or not, names its old path in the item after
/// it, which is a path of the change too: what takes the change out, or
/// commits it, names both.
fn porcelain(out: &str) -> Vec<String> {
    let mut paths: Vec<String> = vec![];
    let mut items = out.split('\0').filter(|i| !i.is_empty());
    while let Some(i) = items.next() {
        paths.push(i.get(3..).unwrap_or(i).to_string());
        if i.get(..2).is_some_and(|xy| xy.contains(['R', 'C'])) {
            paths.extend(items.next().map(String::from));
        }
    }
    paths.dedup();
    paths
}

/// The text files `render` writes, as commit `rev` has them.
pub(crate) fn files_at(root: &Path, rev: &str) -> Result<Files> {
    files_at_in(root, rev, &["abo.toml", "journal", "invoices", "bills/index", "contracts", "partners.toml"])
}

/// Those of them under `paths`.
fn files_at_in(root: &Path, rev: &str, paths: &[&str]) -> Result<Files> {
    let mut ls = vec!["ls-tree", "-r", "--name-only", rev, "--"];
    ls.extend(paths);
    let names = repo::git_in(root, &ls)?;
    let mut f = Files::new();
    let contract = |n: &str| n == "contracts/index" || n.strip_prefix("contracts/").is_some_and(|c| c.ends_with(".toml") && !c.contains('/'));
    for rel in names.lines().filter(|n| ["abo.toml", "bills/index", "invoices/index", "partners.toml"].contains(n) || contract(n) || n.ends_with(".journal") || (n.starts_with("invoices/") && n.ends_with(".json"))) {
        f.insert(rel.to_string(), repo::git_in(root, &["show", &format!("{rev}:{rel}")])?);
    }
    Ok(f)
}

/// The files hledger reads from main.journal, in the order it reads them,
/// each as often as it does: `journal/2026.journal` for one in the books,
/// the path hledger gives for any other. None where hledger cannot read
/// them.
fn hledger_reads(root: &Path) -> Option<Vec<String>> {
    // main.journal as abo writes it, each include a name of a file there:
    // read as hledger reads it without asking it.
    let main = std::fs::read_to_string(root.join("journal/main.journal")).ok()?;
    let plain: Option<Vec<String>> = main
        .lines()
        .filter(|l| !l.starts_with("; next id: "))
        .map(|l| l.strip_prefix("include ").filter(|n| n.ends_with(".journal") && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') && root.join("journal").join(n).is_file()).map(|n| format!("journal/{n}")))
        .collect();
    if let Some(p) = plain {
        return Some(p);
    }
    let out = crate::hledger().arg("--no-conf").arg("-f").arg(root.join("journal/main.journal")).arg("files").output().ok().filter(|o| o.status.success())?;
    let dirs: Vec<String> = [Some(root.join("journal")), std::fs::canonicalize(root.join("journal")).ok()].into_iter().flatten().map(|d| format!("{}/", d.display())).collect();
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| dirs.iter().find_map(|d| l.strip_prefix(d.as_str())).map_or_else(|| l.to_string(), |n| format!("journal/{n}")))
            .collect(),
    )
}

/// Where hledger reads the books' journals otherwise than abo: hledger's
/// reading of them against its reading of them as abo writes them, by
/// date, description and each posting's account, dates, amounts, costs
/// and balance assertion. As abo writes them without the comments it keeps
/// and reads nothing of: a comment hledger reads a date or an amount in is
/// one abo does not. Asked only of text not so written, as text abo wrote
/// hledger reads as abo does (tested).
fn hledger_differs(root: &Path, files: &Files, books: &Noted) -> Vec<String> {
    let mut stopped = None;
    let differs = read_otherwise(root, files, books, &mut stopped);
    stopped.into_iter().chain(differs).collect()
}

/// What `hledger_differs` says of a reading, hledger's reason it stopped,
/// where it read on past a balance assertion that fails, in `stopped`.
fn read_otherwise(root: &Path, files: &Files, books: &Noted, stopped: &mut Option<String>) -> Option<String> {
    let mut bare = books.clone();
    bare.notes = Default::default();
    let rendered = super::text::render(&bare);
    let journals = |f: &Files| f.iter().filter(|(k, _)| k.starts_with("journal/")).map(|(k, v)| (k.clone(), v.clone())).collect::<std::collections::BTreeMap<_, _>>();
    if journals(files) == journals(&rendered) {
        return None;
    }
    let print_as = |main: &Path, more: &[&str]| -> std::result::Result<serde_json::Value, String> {
        let o = crate::hledger().arg("--no-conf").arg("-f").arg(main).args(["print", "-O", "json"]).args(more).output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
        }
        serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())
    };
    let print = |main: &Path| print_as(main, &[]);
    // A file included twice is said on its own, and refuses reports: what
    // hledger reads of each is compared, read once.
    let reads = hledger_reads(root);
    let mut seen = std::collections::BTreeSet::new();
    let once = reads.iter().flatten().any(|f| !seen.insert(f)).then(|| once_each(root, reads.iter().flatten())).flatten();
    let main = once.as_deref().unwrap_or(&root.join("journal/main.journal")).to_path_buf();
    let theirs = match print(&main) {
        Ok(v) => v,
        // Stopped by a balance assertion that fails: read past it, so that
        // the assertion, which abo does not write, is said as read
        // otherwise, and tidy waits rather than drop it.
        Err(e) => match print_as(&main, &["--ignore-assertions"]) {
            Ok(v) => {
                *stopped = Some(hledger_cannot(&e));
                v
            }
            // Read by hledger not at all: nothing it reads is lost by tidy,
            // which writes it as abo reads it.
            Err(_) => return Some(hledger_cannot(&e)),
        },
    };
    // As abo writes them, where git keeps nothing: in .git.
    let dir = in_git(root, "abo-as-written")?;
    let _ = std::fs::remove_dir_all(&dir);
    for (k, v) in journals(&rendered) {
        let path = dir.join(&k);
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, v).ok()?;
    }
    let ours = print(&dir.join("journal/main.journal"));
    let _ = std::fs::remove_dir_all(&dir);
    if let Some(once) = &once {
        let _ = std::fs::remove_dir_all(once.parent()?);
    }
    let ours = ours.ok()?;
    let amount = |a: &serde_json::Value| -> Option<(rust_decimal::Decimal, String)> {
        let q = &a["aquantity"];
        let d = rust_decimal::Decimal::try_from_i128_with_scale(q["decimalMantissa"].as_i64()? as i128, q["decimalPlaces"].as_u64()? as u32).ok()?;
        Some((d.normalize(), a["acommodity"].as_str()?.to_string()))
    };
    let key = |t: &serde_json::Value| -> String {
        let mut ps: Vec<String> = t["tpostings"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                let mut amts: Vec<String> = p["pamount"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| {
                        let (q, c) = amount(a)?;
                        // A cost, as the total it is, `@` or `@@`, unsigned:
                        // hledger signs a `@@` total as its amount, not a `@` unit.
                        let cost = a["acost"].as_object().and_then(|k| {
                            let (u, cc) = amount(&k["contents"])?;
                            Some(format!(" @@ {} {cc}", if k["tag"] == "UnitCost" { (u * q.abs()).normalize() } else { u.abs() }))
                        });
                        Some(format!("{q} {c}{}", cost.unwrap_or_default()))
                    })
                    .collect();
                amts.sort();
                let assert = p["pbalanceassertion"].get("baamount").and_then(amount).map(|(q, c)| format!(" = {q} {c}")).unwrap_or_default();
                let dated = |k: &str| p[k].as_str().map(|d| format!(" on {d}")).unwrap_or_default();
                format!("{}  {}{}{}{assert}", p["paccount"].as_str().unwrap_or_default(), amts.join(", "), dated("pdate"), dated("pdate2"))
            })
            .collect();
        ps.sort();
        format!("{}{} {:?}: {}", t["tdate"].as_str().unwrap_or_default(), t["tdate2"].as_str().map(|d| format!("={d}")).unwrap_or_default(), t["tdescription"].as_str().unwrap_or_default(), ps.join("; "))
    };
    let mut only: Vec<(String, String)> = vec![];
    // An invoice's or credit note's abo issued: its postings follow from
    // its .json, and tidy writes them back as it says, which is said.
    let derived = |t: &serde_json::Value| {
        // Its id as hledger reads the tag, `id:3` as `id: 3` (§7.2).
        let id = t["ttags"].as_array().into_iter().flatten().find(|p| p[0] == "id").and_then(|p| p[1].as_str()?.trim().parse::<usize>().ok());
        id.and_then(|id| books.entry(id)).is_some_and(|e| matches!(e.kind, model::Kind::Invoice { .. } | model::Kind::CreditNote { .. }))
    };
    // Of those, what tidy does not write back: its dates and its postings'.
    let dates = |t: &serde_json::Value| -> String {
        let mut ps: Vec<String> = t["tpostings"].as_array().into_iter().flatten().map(|p| format!("{} on {}{}", p["paccount"].as_str().unwrap_or_default(), p["pdate"].as_str().unwrap_or("its date"), p["pdate2"].as_str().map(|d| format!("={d}")).unwrap_or_default())).collect();
        ps.sort();
        format!("{}{} {:?}: {}", t["tdate"].as_str().unwrap_or_default(), t["tdate2"].as_str().map(|d| format!("={d}")).unwrap_or_default(), t["tdescription"].as_str().unwrap_or_default(), ps.join("; "))
    };
    let key = |t: &serde_json::Value| if derived(t) { dates(t) } else { key(t) };
    let mut left: Vec<String> = ours.as_array().into_iter().flatten().map(key).collect();
    for t in theirs.as_array().into_iter().flatten() {
        let k = key(t);
        match left.iter().position(|o| *o == k) {
            Some(i) => {
                left.remove(i);
            }
            None => {
                let at = t["tsourcepos"].get(0).map(|p| {
                    let name = p["sourceName"].as_str().unwrap_or_default();
                    let name = name.rsplit_once("/journal/").map_or(name.to_string(), |(_, n)| format!("journal/{n}"));
                    format!("{name}:{}", p["sourceLine"])
                });
                only.push((at.unwrap_or_else(|| "journal/main.journal".into()), k));
            }
        }
    }
    let said = match (only.first(), left.first()) {
        (None, None) => return None,
        (Some((at, h)), Some(a)) => format!("{at}: hledger reads it otherwise than abo: hledger reads {h}, where abo reads {a}"),
        (Some((at, h)), None) => format!("{at}: hledger reads it otherwise than abo: hledger reads {h}, which abo does not"),
        (None, Some(a)) => format!("journal/main.journal: hledger reads it otherwise than abo: abo reads {a}, which hledger does not"),
    };
    Some(format!("{said}; abo changes nothing, `abo tidy` included, until it is written by hand so that both read it alike, and committed"))
}

/// hledger's reading of `files`, `hledger print -O json`, balance
/// assertions read past (the comparison says one that fails): written where
/// git keeps nothing, in .git, as abo holds them, a file set aside or one at
/// a commit's, and each transaction's place named as the books name files.
fn hledger_entries(root: &Path, files: &Files) -> std::result::Result<serde_json::Value, String> {
    let dir = in_git(root, "abo-as-held").ok_or("journal/main.journal: hledger cannot read it: no place to put the books for it")?;
    let _ = std::fs::remove_dir_all(&dir);
    let r = (|| {
        // What main.journal includes that abo holds no text of, `extra.ledger`, as it is on disk.
        for e in std::fs::read_dir(root.join("journal")).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
            std::fs::create_dir_all(dir.join("journal")).map_err(|e| e.to_string())?;
            std::fs::copy(e.path(), dir.join("journal").join(e.file_name())).map_err(|e| e.to_string())?;
        }
        for (k, v) in files {
            let path = dir.join(k);
            std::fs::create_dir_all(path.parent().unwrap_or(&dir)).map_err(|e| e.to_string())?;
            std::fs::write(&path, v).map_err(|e| e.to_string())?;
        }
        let o = crate::hledger().arg("--no-conf").arg("-f").arg(dir.join("journal/main.journal")).args(["print", "-I", "-O", "json"]).output().map_err(|e| format!("hledger cannot be run: {e}"))?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
        }
        let mut v: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?;
        let prefixes: Vec<String> = [Some(dir.clone()), std::fs::canonicalize(&dir).ok()].into_iter().flatten().map(|d| format!("{}/", d.display())).collect();
        for t in v.as_array_mut().into_iter().flatten() {
            for at in t["tsourcepos"].as_array_mut().into_iter().flatten() {
                if let Some(n) = at["sourceName"].as_str().and_then(|n| prefixes.iter().find_map(|p| n.strip_prefix(p.as_str()))) {
                    at["sourceName"] = n.to_string().into();
                }
            }
        }
        Ok(v)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    // Its error names the books where they are.
    r.map_err(|e| hledger_cannot(&[dir.clone()].into_iter().chain(std::fs::canonicalize(&dir).ok()).fold(e, |e, d| e.replace(&d.display().to_string(), &root.display().to_string()))))
}

/// Of `files`, each block of a journal with an id above `g`, those abo
/// gave, written by hand: none of abo's whatever its tags, set aside whole
/// (§8, P3). The lines set aside, by file, numbered from 1.
fn set_aside(files: &mut Files, g: usize) -> Vec<(String, Vec<usize>)> {
    let mut aside = vec![];
    for (k, text) in files.iter_mut().filter(|(k, _)| k.starts_with("journal/") && *k != "journal/main.journal") {
        // Read in its form, `; id:7` as `; id: 7` (§7.2); its lines
        // keep their numbers.
        let form = super::text::formed(text);
        let lines: Vec<&str> = form.lines().collect();
        // Each block, begun at its date line (§8), with an id above
        // those given: set aside whole, with the blank line after it.
        let mut out = vec![false; lines.len()];
        let blank = |j: usize| lines.get(j).is_some_and(|l| l.trim().is_empty());
        for s in last::spans(&lines) {
            let id = lines[s.clone()].iter().take_while(|l| !super::text::posted(l)).any(|l| l.strip_prefix("    ; id: ").and_then(|n| n.trim().parse::<usize>().ok()).is_some_and(|n| n > g));
            if id {
                // Last in its file, with the blank line before.
                let (from, to) = if s.end < lines.len() { (s.start, s.end + usize::from(blank(s.end))) } else { (s.start - usize::from(s.start > 0 && blank(s.start - 1)), s.end) };
                out[from..to].iter_mut().for_each(|x| *x = true);
            }
        }
        let typed = |i: usize| out[i];
        let at: Vec<usize> = (0..lines.len()).filter(|&i| typed(i)).map(|i| i + 1).collect();
        if !at.is_empty() {
            let new: String = text.split_inclusive('\n').enumerate().filter(|(i, _)| !typed(*i)).map(|(_, l)| l).collect();
            *text = new;
            aside.push((k.clone(), at));
        }
    }
    aside
}

/// `files` read, an entry typed by hand as hledger reads it.
pub(crate) fn read_files(root: &Path, files: &Files, reads: Option<Vec<String>>) -> (Option<Noted>, Vec<String>) {
    super::text::read_as_hledger_includes(files, reads, &|| hledger_entries(root, files))
}

/// `name` in the books' git directory, as git finds it: in a worktree's
/// too, where `.git` is a file.
fn in_git(root: &Path, name: &str) -> Option<std::path::PathBuf> {
    let p = repo::git_in(root, &["rev-parse", "--path-format=absolute", "--git-path", name]).ok()?;
    Some(std::path::PathBuf::from(p.trim()))
}

/// A main.journal that includes each of `files` once, in the order hledger
/// reads them, and declares what main.journal does, in a directory of its
/// own in .git, where git keeps nothing: hledger's reading of the books
/// with a file included twice read once.
fn once_each<'a>(root: &Path, files: impl Iterator<Item = &'a String>) -> Option<std::path::PathBuf> {
    let main = std::fs::read_to_string(root.join("journal/main.journal")).ok()?;
    let mut seen = std::collections::BTreeSet::new();
    let includes: String = files.filter(|f| *f != "journal/main.journal" && seen.insert(f.as_str())).map(|f| format!("include {}\n", root.join(f).display())).collect();
    let mut text = String::new();
    let mut put = false;
    for l in main.lines() {
        if l.trim_start().starts_with("include") {
            if !std::mem::replace(&mut put, true) {
                text.push_str(&includes);
            }
        } else {
            text.push_str(l);
            text.push('\n');
        }
    }
    let dir = in_git(root, "abo-as-read")?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join("main.journal"), text).ok()?;
    Some(dir.join("main.journal"))
}

/// hledger's error, as a problem: at the line it names, in the books'
/// terms, `journal/2026.journal:15`, with the reason it gives, the lines of
/// text it shows and its advice on troubleshooting left out.
fn hledger_cannot(e: &str) -> String {
    let mut e = e.strip_prefix("hledger: Error: ").unwrap_or(e);
    // The file that includes it, named first, is not where it is.
    while let Some((_, r)) = e.split_once('\n').filter(|(l, _)| l.starts_with("in file included from ")) {
        e = r;
    }
    let (first, rest) = e.split_once('\n').unwrap_or((e, ""));
    // `/…/journal/2026.journal:15:62:`, or a reason on that line.
    let place = first.trim_end_matches(':').rsplit_once("/journal/").and_then(|(_, f)| {
        let mut p = f.split(':');
        // A line, or the first of a range of them, `4-6`.
        let (name, line) = (p.next()?, p.next()?.split('-').next()?.parse::<usize>().ok()?);
        Some(format!("journal/{name}:{line}"))
    });
    let shown = |l: &str| l.split_once('|').is_some_and(|(n, _)| n.trim().bytes().all(|b| b.is_ascii_digit()));
    let reason: Vec<&str> = if place.is_some() { rest.lines() } else { e.lines() }
        .map(str::trim)
        .filter(|l| !l.is_empty() && !shown(l))
        .take_while(|l| !l.starts_with("To troubleshoot"))
        .collect();
    format!("{}: hledger cannot read it: {}", place.unwrap_or_else(|| "journal/main.journal".into()), reason.join(" ").split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The tree, and the parent, if any, that the message `body` names on its
/// last `: abo-tree` line (§5.4).
fn named(body: &str) -> Option<(&str, Option<&str>)> {
    let mut w = body.lines().filter_map(|l| l.strip_prefix(": abo-tree ")).next_back()?.split_whitespace();
    Some((w.next()?, w.next()))
}

/// Whether a commit whose message is `body`, whose tree is `tree` and whose
/// first parent is `parent` is abo's: its message names that tree and that
/// parent; or, written before abo's messages named parents, that tree
/// alone (§5.4).
pub(crate) fn abos(body: &str, tree: &str, parent: Option<&str>) -> bool {
    named(body).is_some_and(|(t, p)| t == tree.trim() && p.is_none_or(|p| Some(p) == parent.map(str::trim)))
}

/// abo's last commit, kept where git keeps a branch, in `.git` alone: HEAD
/// amended, reset or rebased by hand past it, it is kept, and what it gave
/// with it (MODEL.md §5.4).
pub const LAST: &str = "refs/abo/last";
