//! The books on disk, read and changed through the model (MODEL.md): a
//! change is an `Op`, applied by `model::apply`, written as `render` writes
//! it, and committed with the line of the log that says what made it.

use crate::model::{self, Books, Files, Op, Violation};
use crate::repo::{self, Stamp};
use anyhow::{bail, Context as _, Result};
use sha2::{Digest as _, Sha256};
use std::path::{Path, PathBuf};

/// Who wrote something into the books, and when, as git says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub name: String,
    pub email: String,
    /// The gateway's name for them, where the commit says it (repo::USER).
    pub user: Option<String>,
    /// Seconds since 1970-01-01 UTC.
    pub time: i64,
}

/// Git without the person's own settings, which may tell blame to pass
/// over revisions or map authors to other names: what the commits record.
fn bare() -> Vec<(&'static str, String)> {
    vec![("GIT_CONFIG_GLOBAL", "/dev/null".into()), ("GIT_CONFIG_NOSYSTEM", "1".into())]
}

/// The texts git holds, asked for one at a time by `<commit>:<path>`, each
/// blob read once: two `git cat-file` kept running, one saying a path's
/// blob, the other giving a blob's bytes.
struct Blobs {
    check: (std::process::Child, std::io::BufReader<std::process::ChildStdout>),
    batch: (std::process::Child, std::io::BufReader<std::process::ChildStdout>),
    read: std::collections::HashMap<String, Option<String>>,
}

impl Blobs {
    fn new(root: &Path) -> Result<Blobs> {
        let run = |how: &str| -> Result<(std::process::Child, std::io::BufReader<std::process::ChildStdout>)> {
            let mut c = repo::git()
                .current_dir(root)
                .args(["cat-file", how])
                .envs(bare())
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .context("running git")?;
            let out = std::io::BufReader::new(c.stdout.take().context("git cat-file gave no output")?);
            Ok((c, out))
        };
        Ok(Blobs { check: run("--batch-check")?, batch: run("--batch")?, read: Default::default() })
    }

    /// The blob at `spec`, if git holds one there: its id, and its text if
    /// it is one.
    fn blob(&mut self, spec: &str) -> Option<(String, Option<String>)> {
        use std::io::{BufRead as _, Read as _, Write as _};
        let ask = |(c, out): &mut (std::process::Child, std::io::BufReader<std::process::ChildStdout>), q: &str| -> Option<String> {
            writeln!(c.stdin.as_mut()?, "{q}").ok()?;
            let mut l = String::new();
            out.read_line(&mut l).ok()?;
            Some(l.trim_end().to_string())
        };
        let head = ask(&mut self.check, spec)?;
        let [oid, kind, _] = head.split(' ').collect::<Vec<_>>()[..] else { return None };
        if kind != "blob" {
            return None;
        }
        if let Some(t) = self.read.get(oid) {
            return Some((oid.to_string(), t.clone()));
        }
        let size: usize = ask(&mut self.batch, oid)?.split(' ').nth(2)?.parse().ok()?;
        let mut bytes = vec![0; size + 1];
        self.batch.1.read_exact(&mut bytes).ok()?;
        bytes.pop();
        let t = String::from_utf8(bytes).ok();
        self.read.insert(oid.to_string(), t.clone());
        Some((oid.to_string(), t))
    }
}

impl Drop for Blobs {
    fn drop(&mut self) {
        for (c, _) in [&mut self.check, &mut self.batch] {
            drop(c.stdin.take());
            let _ = c.wait();
        }
    }
}

mod last;
pub use last::holds_up;

pub struct Store {
    pub root: PathBuf,
    pub books: Books,
    /// What `read` found wrong, and documents or PDFs not as the books say.
    pub problems: Vec<String>,
    /// abo's last commit (MODEL.md §8, P4), and what differs from it in
    /// what abo alone writes (P3), which `problems` says too.
    last: Option<String>,
    differences: Vec<last::Difference>,
}

/// A change the rules refuse, with the rules it would break.
#[derive(Debug)]
pub struct Refused(pub Vec<Violation>);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Refused:")?;
        for v in &self.0 {
            write!(f, "\n  {v}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Refused {}

/// New books with no one to name on their commits: no name and email given,
/// and none git has. Said as a terminal can mend it; the web says it under
/// its own fields.
#[derive(Debug)]
pub struct NoIdentity;

impl std::fmt::Display for NoIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "git has no name and email to put on commits: give --git-name and --git-email, or set them with `git config --global`")
    }
}

impl std::error::Error for NoIdentity {}

/// The books, in a state no change is made in: a change someone made to
/// their files outside abo, problems they hold, files that cannot be read.
/// Its text is for whoever keeps the files; a page says it otherwise, to
/// whoever keeps the books, from what kind it is.
#[derive(Debug)]
pub struct Amiss {
    pub kind: AmissKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AmissKind {
    /// Files changed, not by abo, not committed.
    HandEdit,
    /// Problems the books hold, which this change does not mend.
    Problems,
    /// Files that cannot be read at all.
    Unreadable,
    /// Books hledger cannot read as they now are: no report can be made.
    Unreportable,
}

impl std::fmt::Display for Amiss {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Amiss {}

fn amiss(kind: AmissKind, text: String) -> anyhow::Error {
    anyhow::Error::new(Amiss { kind, text })
}

/// The day a change is made: today, or ABO_TODAY, for tests and replays.
pub fn today() -> Result<model::Date> {
    match std::env::var("ABO_TODAY") {
        Ok(d) => model::ymd(&d).with_context(|| format!("ABO_TODAY={d:?} is not a date written yyyy-mm-dd")),
        Err(_) => Ok(jiff::Zoned::now().date()),
    }
}

/// What a document's first bytes say it is — its extension and type — as
/// the bills a person files are: a PDF, or a photograph.
pub fn sniff(bytes: &[u8]) -> Result<(&'static str, &'static str)> {
    whole(bytes)?;
    kind_of(bytes)
}

/// What a filed document is, by its first bytes alone: to serve one filed
/// already, whole or not.
pub fn kind_of(bytes: &[u8]) -> Result<(&'static str, &'static str)> {
    Ok(match bytes {
        [0x25, 0x50, 0x44, 0x46, ..] => ("pdf", "application/pdf"),
        [0xFF, 0xD8, 0xFF, ..] => ("jpg", "image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => ("png", "image/png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => ("webp", "image/webp"),
        _ => bail!("not a PDF, JPEG, PNG or WebP"),
    })
}

/// A document to be filed ends as its kind does: one cut short, or no
/// document at all but its first bytes, is not filed as one.
fn whole(bytes: &[u8]) -> Result<()> {
    let tail = |n: usize| &bytes[bytes.len().saturating_sub(n)..];
    let holds = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    let (whole, what) = match bytes {
        [0x25, 0x50, 0x44, 0x46, ..] => (holds(tail(1024), b"%%EOF"), "PDF"),
        [0xFF, 0xD8, 0xFF, ..] => (holds(tail(64), &[0xFF, 0xD9]), "JPEG"),
        [0x89, b'P', b'N', b'G', ..] => (holds(tail(16), b"IEND"), "PNG"),
        [b'R', b'I', b'F', b'F', a, b, c, d, b'W', b'E', b'B', b'P', ..] => (u32::from_le_bytes([*a, *b, *c, *d]) as usize + 8 == bytes.len(), "WebP"),
        _ => bail!("not a PDF, JPEG, PNG or WebP"),
    };
    if !whole {
        bail!("not a whole {what}: it ends before a {what} does, so it may have been cut short; download or scan it again, and file that");
    }
    Ok(())
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The text files `render` writes, as they are under `root`.
pub fn text_files(root: &Path) -> Result<Files> {
    let mut f = Files::new();
    let mut add = |rel: String| -> Result<()> {
        let text = std::fs::read_to_string(root.join(&rel)).with_context(|| rel.clone())?;
        f.insert(rel, text);
        Ok(())
    };
    add("abo.toml".into())?;
    let list = |dir: &str| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    for name in list("journal").into_iter().filter(|n| n.ends_with(".journal")) {
        add(format!("journal/{name}"))?;
    }
    for year in list("invoices") {
        for name in list(&format!("invoices/{year}")).into_iter().filter(|n| n.ends_with(".json")) {
            add(format!("invoices/{year}/{name}"))?;
        }
    }
    for rel in ["bills/index", "contracts/index", "invoices/index", "partners.toml"] {
        if root.join(rel).is_file() {
            add(rel.into())?;
        }
    }
    for name in list("contracts").into_iter().filter(|n| n.ends_with(".toml")) {
        add(format!("contracts/{name}"))?;
    }
    Ok(f)
}

impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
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
        if changing(&root)?.exists() {
            let _ = repo::lock(&root, false);
        }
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
                return Err(amiss(AmissKind::Unreadable, format!("the books cannot be read as HEAD holds them, and:\n  {said}")));
            }
            (None, _) => {
                let mend = match (under_way(&root), &line) {
                    (Some(w), _) => format!("Mend it so: {w}."),
                    (None, last::Line::Behind(said)) => format!("{said}."),
                    (None, _) if !untracked(&root).is_empty() => untracked_mend(&root, &untracked(&root)),
                    (None, _) if rescues(&root, last.as_deref()) => "What cannot be read is what abo alone writes: `abo restore` puts it back as abo's last commit holds it (MODEL §8, P3).".to_string(),
                    (None, _) => unreadable_mend(&root, &problems),
                };
                return Err(amiss(AmissKind::Unreadable, format!("the books cannot be read:\n  {}\n{mend}", problems.join("\n  "))));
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
            books.entries.resize_with(given, model::Entry::gone);
        }
        // What differs from abo's last commit in what abo alone writes.
        problems.extend(differences.iter().map(|d| d.said.clone()));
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
        Ok(Store { root, books, problems, last, differences })
    }

    /// Apply `op`, write what changed, with `also` — documents and PDFs, by
    /// their path — and commit, logged as the command that makes it.
    /// Refused, nothing is written: a change may not bring a problem the
    /// books did not hold, and makes the files it writes as abo writes them.
    /// None where the change changes nothing: no commit, no line.
    pub fn change(&mut self, op: &Op, also: &[(String, Vec<u8>)]) -> Result<Option<String>> {
        self.changeable()?;
        let n = model::apply(&self.books, op, today()?).map_err(|v| self.held(v))?;
        self.mends(&n)?;
        let argv = crate::command::argv(op, &self.books);
        let what = crate::command::subject(op, &self.books, &n);
        let what = what.as_str();
        let removed: Vec<String> = match op {
            Op::Unfile { sha256 } => self.books.documents.get(sha256).map(|d| d.path(sha256)).into_iter().collect(),
            // An agreement removed takes its signed copies with it.
            Op::AgreementRemove { id } => self.books.documents.iter().filter(|(_, d)| d.version().is_some_and(|(a, _)| a == id)).map(|(h, d)| d.path(h)).collect(),
            // A document filed anew under another path, as an invoice
            // booked again with its date or number put right: moved.
            _ => self.books.documents.iter().filter(|(h, d)| n.documents.get(*h).is_some_and(|e| e.path(h) != d.path(h))).map(|(h, d)| d.path(h)).collect(),
        };
        self.write(n, also, &removed, what, argv)
    }

    /// Operations as one change, one commit, a line of the log each, as
    /// the command of its part:
    /// a document filed and its bill booked, from one form; an agreement
    /// added, its signed copy filed, and the one it replaces ended. Undo
    /// takes back all, as it takes back the commit; none is made if one is
    /// refused.
    pub fn change_all(&mut self, ops: &[&Op], also: &[(String, Vec<u8>)]) -> Result<Option<String>> {
        self.change_logged(ops, also, None).map(|(c, _)| c)
    }

    /// Operations as one change, logged as the one command `argv` that makes
    /// them all, so that the log, run again, makes it as one change, which
    /// one undo takes back (G-O8): a bill paid when it came, a bill filed
    /// with its scan. With what each operation did, in turn.
    pub fn change_as(&mut self, ops: &[&Op], also: &[(String, Vec<u8>)], argv: Vec<String>) -> Result<(Option<String>, Vec<String>)> {
        self.change_logged(ops, also, Some(argv))
    }

    fn change_logged(&mut self, ops: &[&Op], also: &[(String, Vec<u8>)], one: Option<Vec<String>>) -> Result<(Option<String>, Vec<String>)> {
        self.changeable()?;
        let mut n = self.books.clone();
        let mut lines: Vec<(Vec<String>, String)> = vec![];
        for op in ops {
            let next = model::apply(&n, op, today()?).map_err(|v| self.held(v))?;
            self.mends(&next)?;
            lines.push((crate::command::argv(op, &n), crate::command::subject(op, &n, &next)));
            n = next;
        }
        let whats: Vec<String> = lines.iter().map(|(_, w)| w.clone()).collect();
        let Some((argv, what)) = lines.pop() else { return Ok((None, whats)) };
        // The commit's subject says all; each line of the log, its own.
        let lower = |w: &str| w.chars().next().map_or(String::new(), |c| c.to_lowercase().collect::<String>() + &w[c.len_utf8()..]);
        let subject = lines.iter().map(|(_, w)| w.as_str()).chain([what.as_str()]).enumerate().map(|(i, w)| if i == 0 { w.to_string() } else { lower(w) }).collect::<Vec<_>>().join("; ");
        let commit = match one {
            None => self.write_lines(n, also, &[], &subject, lines, what.as_str(), argv)?,
            Some(one) => self.write_lines(n, also, &[], &subject, vec![], &subject, one)?,
        };
        Ok((commit, whats))
    }

    /// Whether the books may be changed: not while a file holds a change no
    /// abo command made, which abo's commit would sign as its own. Problems
    /// the books hold do not stop a change; one it would bring does (`apply`).
    pub fn changeable(&self) -> Result<()> {
        if let Some(why) = self.hand_edit()? {
            return Err(amiss(AmissKind::HandEdit, why));
        }
        if let Some(why) = self.held_up() {
            return Err(amiss(AmissKind::Problems, why));
        }
        Ok(())
    }

    /// What holds every change up but `abo restore`, if anything: each
    /// difference from abo's last commit in what abo alone writes, with its
    /// mend (MODEL.md §8, P3); a merge of two lines, each with changes of
    /// abo's, with the books put back to one (P4).
    pub fn held_up(&self) -> Option<String> {
        let mend = self.restore_mend()?;
        let these: Vec<&str> = self.differences.iter().map(|d| d.said.as_str()).collect();
        Some(format!("the books differ from abo's last commit in what abo alone writes:\n  {}\n{mend}", these.join("\n  ")))
    }

    /// How what differs from abo's last commit is mended, if anything does:
    /// by `abo restore` (P3), or, two lines of history merged, by the books
    /// put back to one (P4).
    pub fn restore_mend(&self) -> Option<String> {
        if self.differences.iter().any(|d| d.part == last::Part::Lines) {
            return Some("the books put back to one line, as said: abo makes no change until then, and `abo restore` does not mend it (MODEL §8, P4)".into());
        }
        if self.differences.iter().any(|d| d.part == last::Part::Behind) {
            return Some("`abo restore`, which moves HEAD forward to abo's last commit: abo makes no other change until then (MODEL §8, P4)".into());
        }
        (!self.differences.is_empty()).then(|| "`abo restore`, which puts back what abo's last commit holds: abo makes no other change until then (MODEL §8, P3). An entry meant otherwise is then changed as abo changes one: `abo revert`, and booked again".into())
    }

    /// `abo restore`: each part of the books that differs from abo's last
    /// commit in what abo alone writes, put back as that commit holds it —
    /// an entry among the others of its file, a file abo alone writes
    /// whole, a document's bytes — and committed as a change of abo's (§8,
    /// P3); where HEAD's history does not hold abo's last commit, with it as
    /// a second parent. The commit, and what was put back.
    pub fn restore(&mut self) -> Result<(String, Vec<String>)> {
        if let Some(why) = self.hand_edit()? {
            return Err(amiss(AmissKind::HandEdit, why));
        }
        if let Some(d) = self.differences.iter().find(|d| d.part == last::Part::Lines) {
            return Err(amiss(AmissKind::Problems, d.said.clone()));
        }
        if let (Some(d), Some(rev)) = (self.differences.iter().find(|d| d.part == last::Part::Behind), &self.last) {
            return forward(&self.root, rev, &d.said);
        }
        let Some(rev) = self.last.clone().filter(|_| !self.differences.is_empty()) else {
            bail!("nothing abo alone writes differs from abo's last commit: there is nothing to put back");
        };
        let held = last::held(&self.root, &rev).context("abo's last commit cannot be read")?;
        let mut parts: Vec<last::Part> = self.differences.iter().map(|d| d.part.clone()).collect();
        parts.sort();
        parts.dedup();
        let (puts, mut gone) = last::restored(&self.root, &held, Some(&self.books), &parts)?;
        let tracked = repo::git_in(&self.root, &["ls-files", "-z"])?;
        gone.retain(|f| self.root.join(f).exists() || tracked.split('\0').any(|t| t == f));
        let mut paths: Vec<String> = puts.iter().map(|(p, _)| p.clone()).chain(gone.iter().cloned()).collect();
        paths.sort();
        paths.dedup();
        let said: Vec<String> = self.differences.iter().map(|d| d.said.split(&format!("; {}", last::HELD)).next().unwrap_or_default().to_string()).collect();
        if paths.is_empty() {
            bail!("`abo restore` found nothing to write back, where the books differ from abo's last commit:\n  {}\nthis is a bug in abo", said.join("\n  "));
        }
        // It commits no books abo cannot read: what cannot be read so is a
        // person's (§8).
        let after = last::applied(text_files(&self.root)?, &(puts.clone(), gone.clone()));
        if let (None, problems) = read_files(&self.root, &after, None) {
            bail!("`abo restore` writes nothing: what abo's last commit holds put back, the books could not be read:\n  {}\nWhat cannot be read is not abo's alone: mend it by hand at the line named, and commit that; `abo restore` then puts back the rest", problems.join("\n  "));
        }
        let what = "Put back what abo's last commit holds";
        let argv = vec!["restore".to_string()];
        let puts: Vec<(&str, &[u8])> = puts.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        let commit = self.commit(&paths, &puts, &gone, &[], &message(what, &[(&argv, what)]))?;
        // Made from abo's last commit, it descends from it (§8).
        let commit = match commit.is_empty() {
            true => commit,
            false => last::descend(&self.root, &rev)?.unwrap_or(commit),
        };
        *self = Store::open(&self.root)?;
        Ok((commit, said))
    }

    /// `abo restore` in the books at `dir`, as `restore`; where they cannot
    /// be read, what abo alone writes put back without them read, if that
    /// is what cannot be read (§8, P3), or HEAD moved forward (P4).
    pub fn restore_at(dir: &Path) -> Result<(String, Vec<String>)> {
        let e = match Store::open(dir) {
            Ok(mut s) => return s.restore(),
            Err(e) => e,
        };
        let Some(root) = e.downcast_ref::<Amiss>().filter(|a| a.kind == AmissKind::Unreadable).and_then(|_| repo::books_root(dir).ok().flatten()) else { return Err(e) };
        // A change not committed, or one under way: as `open` says.
        if under_way(&root).is_some() || !repo::git_in(&root, &["status", "--porcelain", "--untracked-files=no"])?.trim().is_empty() || !untracked(&root).is_empty() {
            return Err(e);
        }
        let Some((rev, line)) = last::abo_last(&root) else { return Err(e) };
        let held = match line {
            last::Line::Apart(_) => return Err(e),
            last::Line::Behind(said) => return forward(&root, &rev, &said),
            last::Line::One => last::held(&root, &rev).context("abo's last commit cannot be read")?,
        };
        let ((mut puts, mut gone), mut said, files, mut parts) = last::rescued(&root, &held)?;
        if puts.is_empty() && gone.is_empty() {
            return Err(e);
        }
        let (books, problems) = read_files(&root, &files, None);
        let Some(books) = books else {
            bail!("{e}\nWhat abo alone writes put back as abo's last commit holds it, the books still cannot be read:\n  {}\nWhat cannot be read is not abo's alone: mend it by hand at the line named, and commit that; `abo restore` then puts back the rest", problems.join("\n  "));
        };
        // The books so read, every other part that differs from abo's last
        // commit put back in the same commit, as on books read: committed
        // apart, abo's commit would hold the rest as its own (P3).
        let written = books.entries.len().saturating_sub(problems.iter().filter(|p| p.contains("is an entry abo did not write")).count());
        let more: Vec<last::Difference> = last::differences(&root, &rev, &files, &books, written, false).into_iter().filter(|d| !parts.contains(&d.part)).collect();
        if !more.is_empty() {
            for d in more {
                said.push(d.said.split(&format!("; {}", last::HELD)).next().unwrap_or_default().to_string());
                if !parts.contains(&d.part) {
                    parts.push(d.part);
                }
            }
            parts.sort();
            (puts, gone) = last::restored(&root, &held, Some(&books), &parts)?;
            let after = last::applied(text_files(&root)?, &(puts.clone(), gone.clone()));
            if let (None, problems) = read_files(&root, &after, None) {
                bail!("{e}\nWhat abo's last commit holds put back, the books still cannot be read:\n  {}\nWhat cannot be read is not abo's alone: mend it by hand at the line named, and commit that; `abo restore` then puts back the rest", problems.join("\n  "));
            }
        }
        let tracked = repo::git_in(&root, &["ls-files", "-z"])?;
        let gone: Vec<String> = gone.into_iter().filter(|f| root.join(f).exists() || tracked.split('\0').any(|t| t == f)).collect();
        let mut paths: Vec<String> = puts.iter().map(|(p, _)| p.clone()).chain(gone.iter().cloned()).collect();
        paths.sort();
        paths.dedup();
        let s = Store { root: root.clone(), books, problems: vec![], last: Some(rev), differences: vec![] };
        let what = "Put back what abo's last commit holds";
        let argv = vec!["restore".to_string()];
        let puts: Vec<(&str, &[u8])> = puts.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        let commit = s.commit(&paths, &puts, &gone, &[], &message(what, &[(&argv, what)]))?;
        let commit = match (commit.is_empty(), &s.last) {
            (false, Some(rev)) => last::descend(&root, rev)?.unwrap_or(commit),
            _ => commit,
        };
        // Read now, what else differs, a declaration say, put back too.
        let mut s = Store::open(&root)?;
        if s.differences.is_empty() {
            return Ok((commit, said));
        }
        let (commit, more) = s.restore()?;
        said.extend(more);
        Ok((commit, said))
    }

    /// What is to be said of changes abo did not make, if there are any:
    /// the change itself, line by line, as git shows it; what it breaks;
    /// why abo runs nothing while it is there, not even what would mend it;
    /// and the two ways to settle it. One text, for every command that is
    /// refused for it and for `abo check`.
    pub fn hand_edit(&self) -> Result<Option<String>> {
        self.hand_edit_as(false)
    }

    /// The same, for `undo` when `undo` is true: committing is not offered,
    /// as abo's last change could no longer be undone after it.
    fn hand_edit_as(&self, undo: bool) -> Result<Option<String>> {
        // HEAD moved back over abo's own change, which the files still hold
        // as abo's last commit does: no change of anyone else's, and
        // `abo restore` moves HEAD forward over it, losing nothing (P4).
        if self.differences.iter().any(|d| d.part == last::Part::Behind) && self.last.as_deref().is_some_and(|l| forwards(&self.root, l)) {
            return Ok(None);
        }
        let files = self.edited()?;
        if files.is_empty() {
            return Ok(None);
        }
        // As a shell takes them: a name may hold a space or a quote.
        let these = files.iter().map(|f| crate::command::quoted(f)).collect::<Vec<_>>().join(" ");
        // Against the last commit: what is staged, `git mv` say, too.
        let mut diff = vec!["--literal-pathspecs", "diff", "--no-ext-diff", "-U0", "--no-color", "HEAD", "--"];
        diff.extend(files.iter().map(String::as_str));
        let lines: Vec<String> = repo::git_in(&self.root, &diff)?
            .lines()
            .filter(|l| (l.starts_with('+') || l.starts_with('-')) && !l.starts_with("+++") && !l.starts_with("---"))
            .map(String::from)
            .collect();
        // On disk as the last commit has it: only git's index holds the
        // change, which no line of the file shows.
        let as_head = |f: &String| std::fs::read(self.root.join(f)).is_ok_and(|b| repo::git_bytes(&self.root, &format!("HEAD:{f}")).is_ok_and(|h| h == b));
        let shown = match lines.len() {
            _ if files.iter().all(as_head) => "\n  (on disk as the last commit has it; only what git has staged differs)".to_string(),
            0 => String::new(),
            n if n <= 12 => format!("\n  {}", lines.join("\n  ")),
            n => format!("\n  {}\n  ... and {} lines more (git diff shows them all)", lines[..12].join("\n  "), n - 12),
        };
        // Line endings alone, as a git that converts them writes a file: no
        // line of git's diff shows it; said so, and the setting with it.
        let endings: Vec<&String> = files.iter().filter(|f| endings_only(&self.root, f)).collect();
        let shown = match endings.is_empty() {
            true => shown,
            false => format!("{shown}\n  ({} {} from the last commit in line endings alone, a carriage return before a newline: abo reads the bytes, as git's diff does not)", endings.iter().map(|f| f.as_str()).collect::<Vec<_>>().join(" "), if endings.len() == 1 { "differs" } else { "differ" }),
        };
        let breaks = self.broken_by_hand()?;
        let said = if breaks.is_empty() { String::new() } else { format!("\nIt breaks the books:\n  {}", breaks.join("\n  ")) };
        // In a merge, a rebase, a cherry-pick or a revert, git's own way out
        // is the one: a path not merged is neither checked out nor
        // committed alone.
        // Not in the last commit: nothing to put back; it is moved out.
        let out = taken_out(&self.root, &files);
        let ways = if let Some(w) = under_way(&self.root) {
            w
        } else if !endings.is_empty() {
            // Written again as HEAD holds them: out of git's index first, as
            // its stat cache would call them unchanged and write nothing.
            let q = endings.iter().map(|f| crate::command::quoted(f)).collect::<Vec<_>>().join(" ");
            let git = git_for(&endings);
            let rest = if endings.len() < files.len() { "; then settle the rest" } else { "" };
            let first = converts(&self.root).map_or(String::new(), |(_, mend)| format!("{mend}; then "));
            format!("{first}write {} again as the last commit holds {} ({git} rm -q --cached -- {q} && {git} checkout HEAD -- {q}){rest}", if endings.len() == 1 { "it" } else { "them" }, if endings.len() == 1 { "it" } else { "them" })
        } else if undo {
            out
        } else if files.iter().all(|f| std::fs::read(self.root.join(f)).is_ok_and(|b| repo::git_bytes(&self.root, &format!("HEAD:{f}")).is_ok_and(|h| h == b))) {
            // Staged, and put back by hand as the last commit has it: only
            // the index holds the change, and a commit of it has nothing.
            out
        } else if breaks.is_empty() {
            format!("commit it yourself ({}); or {out}", commit_command(&self.root, &files))
        } else {
            // Committed, a change that breaks the books would be their history.
            format!("mend it by hand and then commit it yourself; or {out}")
        };
        Ok(Some(format!(
            "{these} {} a change abo did not make:{shown}{said}\n\
             abo runs no command while it is there, not even one that would mend it: abo commits every change it makes, and its commit would take this one in as abo's own. \
             Please {ways}.",
            if files.len() == 1 { "holds" } else { "hold" }
        )))
    }

    /// A refusal for violations the books held already, each of them, is
    /// said as theirs, as `mends` says it, not as the change's: a partner
    /// added is not what holds a number too large.
    fn held(&self, v: Vec<model::Violation>) -> anyhow::Error {
        let before = model::check(&self.books);
        if !v.is_empty() && v.iter().all(|x| before.iter().any(|b| b.code == x.code && b.what == x.what)) {
            if let Err(e) = self.mends(&self.books) {
                return e;
            }
        }
        Refused(v).into()
    }

    /// While the books break a rule, a change is made only if it mends one
    /// and brings none (`apply` refuses what it would bring): nothing is
    /// booked on top of books that do not hold together.
    pub fn mends(&self, n: &Books) -> Result<()> {
        // Text not as abo writes it is written over by any change, which would
        // change it unasked: tidying does it first, and says what it changes.
        let form: Vec<&String> = self.problems.iter().filter(|p| p.contains(": not as abo writes it") || p.ends_with(": says nothing abo would write") || waits(p)).collect();
        // A file git does not track, which tidying would take out: not
        // abo's to take out, so moved out by whoever put it there.
        let tracked = repo::git_in(&self.root, &["ls-files", "-z"]).unwrap_or_default();
        let stray: Vec<&str> = form.iter().filter_map(|p| p.strip_suffix(": says nothing abo would write")).filter(|f| !tracked.split('\0').any(|t| t == *f) && self.root.join(f).exists()).collect();
        if !stray.is_empty() {
            return Err(amiss(
                AmissKind::Problems,
                format!("{} {} in the books, where abo writes, and git does not track {}: abo takes out no file it did not commit, so move {} out of the books first", stray.join(", "), if stray.len() == 1 { "is" } else { "are" }, if stray.len() == 1 { "it" } else { "them" }, if stray.len() == 1 { "it" } else { "them" }),
            ));
        }
        if !form.is_empty() {
            return Err(amiss(
                AmissKind::Problems,
                format!(
                    "the books are not written as abo writes them:\n  {}\n{}",
                    form.iter().map(|p| p.as_str()).collect::<Vec<_>>().join("\n  "),
                    match form.iter().any(|p| waits(p)) {
                        // tidy waits on these too: mended by hand.
                        true => "abo changes nothing, `abo tidy` included, until they are mended by hand, as each line says, and committed",
                        false => "abo changes nothing until `abo tidy` has written them so, and said what it changed",
                    }
                ),
            ));
        }
        let held = model::check(&self.books);
        if !held.is_empty() && model::check(n).len() >= held.len() {
            let these: Vec<&String> = self.problems.iter().filter(|p| held.iter().any(|v| p.ends_with(&v.to_string()))).collect();
            return Err(amiss(
                AmissKind::Problems,
                format!(
                    "the books hold {} that this change does not mend, and abo adds nothing to them until they are mended:\n  {}\n`abo check` says how each is mended",
                    if held.len() == 1 { "a problem" } else { "problems" },
                    these.iter().map(|p| p.as_str()).collect::<Vec<_>>().join("\n  ")
                ),
            ));
        }
        Ok(())
    }

    /// The problems a hand edit not committed brings: those the books hold
    /// that the last commit did not, each with its place.
    pub fn broken_by_hand(&self) -> Result<Vec<String>> {
        let head_files = head_files(&self.root)?;
        let (before_books, read) = read_files(&self.root, &head_files, None);
        let head_abos = before_books.as_ref().map_or(0, |b| b.entries.len()).saturating_sub(read.iter().filter(|p| p.contains("is an entry abo did not write")).count());
        let before = before_books.as_ref().map(model::check).unwrap_or_default();
        let mut broken: Vec<String> = model::check(&self.books)
            .iter()
            .filter(|v| !before.iter().any(|b| b.code == v.code && b.what == v.what))
            .filter_map(|v| self.problems.iter().find(|p| p.ends_with(&v.to_string())).cloned())
            .collect();
        // A change typed into what abo derives changes nothing: committing
        // it is no way to settle it.
        broken.extend(self.problems.iter().filter(|p| p.contains("a change typed here changes nothing")).cloned());
        // What differs from abo's last commit on disk alone: put back, not
        // committed.
        if let (Some(l), Some(head)) = (&self.last, &before_books) {
            let held = last::differences(&self.root, l, &head_files, head, head_abos, false);
            // Said for information alone: no abo command is a way out of a
            // change not committed.
            let what = |p: &str| format!("{}; {}", p.split(&format!("; {}", last::HELD)).next().unwrap_or_default(), last::HELD);
            broken.extend(self.differences.iter().filter(|d| !matches!(d.part, last::Part::Lines | last::Part::Behind) && !held.iter().any(|h| h.part == d.part)).map(|d| what(&d.said)));
        }
        Ok(broken)
    }

    /// The books' files that hold a change not committed: another file is
    /// not abo's to sign or to hold up.
    pub fn edited(&self) -> Result<Vec<String>> {
        edited(&self.root)
    }

    /// Whether `abo tidy` takes in the entries typed by hand: as `abo post`
    /// would book each, or not at all, not in a period closed, not after
    /// today, not to an account moved, not under a statement recorded. Why
    /// not, and the mend by hand, if not.
    pub fn taken_in(&self) -> Result<Result<(), String>> {
        let typed = self.problems.iter().filter(|p| p.contains("is an entry abo did not write")).count();
        let mut was = self.books.clone();
        let hand = was.entries.split_off(was.entries.len() - typed.min(was.entries.len()));
        for (k, e) in hand.into_iter().enumerate() {
            let model::Kind::Plain(postings, link) = e.kind else { continue };
            let id = self.books.entries.len() - typed + k + 1;
            let op = model::Op::Post { date: e.date, description: e.description.clone(), postings: postings.clone(), link, document: None };
            match model::apply(&was, &op, today()?) {
                Ok(n) => was = n,
                Err(v) => {
                    // Nothing runs until the entry is taken in: a price is
                    // written by hand too, as `abo price add` would.
                    let mut hand = v.iter().filter(|v| v.code == "N14").filter_map(|v| v.what.split_once(&format!("\u{60}abo {} ", "price add")).and_then(|(_, r)| r.strip_suffix('\u{60}'))).map(|r| format!(" A price is written by hand into journal/accounts.journal as `P {r}`.")).next().unwrap_or_default();
                    // `abo unrecord` waits on this entry too: the statement is
                    // taken out by hand, its entry and its line in the index.
                    if let Some(d) = v.iter().find(|v| v.code == "N7").and_then(|v| v.what.split(" has a statement on ").nth(1)).and_then(|r| r.split(',').next()) {
                        hand += &format!(" Or, if the statement was wrong, take out by hand its entry, \"Statement of …\" on {d}, and commit that.");
                    }
                    return Ok(Err(format!("`abo tidy` takes in no entry typed by hand that abo would not book: entry {id}, {:?} on {}, is refused:\n  {}\nMend it by hand at the line named, or take it out, and commit that.{hand}", e.description, e.date, v.iter().map(|v| if hand.is_empty() { v.to_string() } else { v.to_string().split("; set one first").next().unwrap_or_default().to_string() }).collect::<Vec<_>>().join("\n  "))));
                }
            }
            // Booked, but not as typed: to an account of its own for a
            // commodity (N12), say. Not taken in as abo would book it.
            let booked = was.postings(id);
            if let Some((t, b)) = postings.iter().zip(&booked).find(|(t, b)| t.account != b.account) {
                // Its amount left out, balancing more than one commodity: a
                // line of its own for this one. Declared already: not again.
                let own = if postings.iter().filter(|p| p.account == t.account).count() > 1 { format!("a line of its own, `{}  {} {}`,", b.account, t.amount.quantity, t.amount.commodity) } else { b.account.clone() };
                let declare = if self.books.accounts.contains(&b.account) { String::new() } else { format!(" and declare {} in journal/accounts.journal", b.account) };
                return Ok(Err(format!("`abo tidy` takes in an entry typed by hand only as `abo post` would book it: entry {id}, {:?} on {}, posts {} {} to {}, which `abo post` books to {} (N12). Write {own} at the line named{declare}, or take the entry out and book it with `abo post`, and commit that.", e.description, e.date, t.amount.quantity, t.amount.commodity, t.account, b.account)));
            }
        }
        Ok(Ok(()))
    }

    /// `abo tidy`: rewrite what is committed as `render` writes it, as one
    /// commit. Changes not committed hold it up, as they hold every change:
    /// they are not abo's to take in. The commit, if one was made, and the
    /// files rewritten.
    pub fn tidy(&mut self) -> Result<(Option<String>, Vec<String>)> {
        self.changeable()?;
        // An entry typed by hand is taken in as it is: one that breaks a
        // rule is mended where it was typed first, not written as abo's.
        // A comment typed by hand abo would drop: it is taken out by hand.
        let notes: Vec<&String> = self.problems.iter().filter(|p| waits(p)).collect();
        if !notes.is_empty() {
            return Err(amiss(AmissKind::Problems, format!("`abo tidy` would drop what these lines say:\n  {}", notes.iter().map(|p| p.as_str()).collect::<Vec<_>>().join("\n  "))));
        }
        // Books that break a rule are not written anew: written so, a
        // statement's balance or a derived posting would say what the books
        // only hold, and hledger read them no longer (G-F5).
        let broken = model::check(&self.books);
        if !broken.is_empty() {
            let these: Vec<&String> = self.problems.iter().filter(|p| broken.iter().any(|v| p.ends_with(&v.to_string()))).collect();
            return Err(amiss(AmissKind::Problems, format!("`abo tidy` writes no books that break a rule:\n  {}\n{}", these.iter().map(|p| p.as_str()).collect::<Vec<_>>().join("\n  "), by_hand_first(&self.books, &broken))));
        }
        if let Err(why) = self.taken_in()? {
            return Err(amiss(AmissKind::Problems, why));
        }
        let differ = render_on_disk(&self.root, &self.books)?;
        if differ.is_empty() {
            return Ok((None, vec![]));
        }
        // Nor books abo cannot read (§8): a note written where abo reads a
        // tag, say.
        let mut written = text_files(&self.root)?;
        written.retain(|k, _| !differ.contains(k));
        written.extend(model::render(&self.books));
        if let Err(e) = model::parse(&written) {
            return Err(amiss(AmissKind::Problems, format!("`abo tidy` writes no books abo cannot read, and written as abo writes them, these could not be:\n  {}\nThis is a bug in abo; mend what the lines it names were written from by hand, and commit that", e.join("\n  "))));
        }
        let books = self.books.clone();
        let commit = self.write(books, &[], &[], "Tidy the books", vec!["tidy".into()])?;
        *self = Store::open(&self.root)?;
        Ok((commit, differ))
    }

    fn write(&mut self, n: Books, also: &[(String, Vec<u8>)], removed: &[String], what: &str, argv: Vec<String>) -> Result<Option<String>> {
        self.write_lines(n, also, removed, what, vec![], what, argv)
    }

    /// `write`, committed as `subject`, with lines of the log before the
    /// change's own for operations made in the same commit.
    #[allow(clippy::too_many_arguments)]
    fn write_lines(&mut self, n: Books, also: &[(String, Vec<u8>)], removed: &[String], subject: &str, before: Vec<(Vec<String>, String)>, what: &str, argv: Vec<String>) -> Result<Option<String>> {
        let (old, new) = (model::render(&self.books), model::render(&n));
        let on_disk = text_files(&self.root)?;
        let mut paths: Vec<String> = new.iter().filter(|(k, v)| on_disk.get(*k) != Some(v)).map(|(k, _)| k.clone()).collect();
        let gone: Vec<String> = old.keys().chain(on_disk.keys()).filter(|k| !new.contains_key(*k)).cloned().collect();
        paths.extend(gone.iter().cloned());
        paths.extend(also.iter().map(|(p, _)| p.clone()));
        paths.extend(removed.iter().cloned());
        paths.sort();
        paths.dedup();
        // What is to go, by what git holds: a file it does not track is not
        // abo's to take out; one gone already, and not tracked, has nothing
        // to commit, and git would refuse its name.
        let tracked: std::collections::BTreeSet<String> = repo::git_in(&self.root, &["ls-files", "-z"])?.split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
        let put = |p: &str| new.contains_key(p) || also.iter().any(|(q, _)| q == p);
        if let Some(p) = paths.iter().find(|p| !put(p) && !tracked.contains(*p) && self.root.join(p).exists()) {
            bail!("{p} is a file git does not track, where this change takes one out: abo takes out no file it did not commit, so move it out of the books first");
        }
        paths.retain(|p| put(p) || tracked.contains(p) || self.root.join(p).exists());
        // Nor is one written over: a document or a PDF put where a file git
        // does not track already lies, other than it, would lose it.
        let in_way = |p: &str, b: &[u8]| self.root.join(p).exists() && std::fs::read(self.root.join(p)).map_or(true, |was| was != b);
        if let Some((p, _)) = also.iter().find(|(p, b)| !tracked.contains(p) && in_way(p, b)) {
            bail!("{p} is a file git does not track, where this change writes one: abo writes over no file it did not commit, so move it out of the books first");
        }
        if paths.is_empty() {
            return Ok(None);
        }
        let mut puts: Vec<(&str, &[u8])> = new.iter().filter(|(k, _)| paths.contains(k)).map(|(k, v)| (k.as_str(), v.as_bytes())).collect();
        puts.extend(also.iter().map(|(p, b)| (p.as_str(), b.as_slice())));
        let mut changes: Vec<(&[String], &str)> = before.iter().map(|(a, w)| (a.as_slice(), w.as_str())).collect();
        changes.push((&argv, what));
        let commit = self.commit(&paths, &puts, &gone.iter().chain(removed).cloned().collect::<Vec<_>>(), &[], &message(subject, &changes))?;
        self.books = n;
        Ok((!commit.is_empty()).then_some(commit))
    }

    /// `paths`, each written as `puts` has it, those in `exec` executable, or
    /// removed as `removes` has it, committed with `msg`; empty where it
    /// changes nothing. Failed, the files are as they were, nothing staged.
    pub(crate) fn commit(&self, paths: &[String], puts: &[(&str, &[u8])], removes: &[String], exec: &[String], msg: &str) -> Result<String> {
        // No paths given to git is every path to git: the whole tree
        // added and committed, what it ignores too.
        anyhow::ensure!(!paths.is_empty(), "abo has nothing to commit; this is a bug in abo");
        // Each file there now is moved aside, not read and written back: a
        // rename writes nothing, so it cannot fail half way for a full disk,
        // and keeps a file's mode and a link as a link. Put back if the
        // change fails; gone once it is made.
        let aside_dir = self.root.join(".abo/aside");
        // What an abo killed half way left there is the last commit's, as
        // every file moved aside is (`changeable`): nothing to keep. One
        // change at a time holds the lock, so none is another's.
        let _ = std::fs::remove_dir_all(&aside_dir);
        let mut aside: Vec<(std::path::PathBuf, std::path::PathBuf)> = vec![];
        let stamp = Stamp::now(&self.root)?;
        let head = repo::git_in(&self.root, &["rev-parse", "HEAD"])?.trim().to_string();
        begin(&self.root, "aside", &head, paths, &[])?;
        let r = (|| -> Result<String> {
            // What goes, before what comes: on a computer that ignores
            // case, `Minutes/a` put as `minutes/a` is the same file, which
            // a remove after would take out. A remove that fails fails the
            // change: none is made in part.
            let _ = removes;
            for (i, rel) in paths.iter().enumerate() {
                let at = self.root.join(rel);
                if std::fs::symlink_metadata(&at).is_ok_and(|m| !m.is_dir()) {
                    let to = aside_dir.join(i.to_string());
                    // `.abo` on another file system than the books, as a link
                    // to one, or not writable: aside in the file's own
                    // directory, under a name ending in `~`, which the
                    // books' .gitignore names.
                    let to = match std::fs::create_dir_all(&aside_dir).and_then(|()| std::fs::rename(&at, &to)) {
                        Ok(()) => to,
                        Err(_) => {
                            let name = at.file_name().unwrap_or_default().to_string_lossy();
                            let beside = at.with_file_name(format!(".{name}.abo-aside-{i}~"));
                            std::fs::rename(&at, &beside).with_context(|| format!("{rel}: it could not be moved aside"))?;
                            beside
                        }
                    };
                    aside.push((at, to));
                }
            }
            // The directories writing makes, which taking it back takes out:
            // none that was there before, empty or not.
            let mut made: Vec<String> = puts.iter().flat_map(|(p, _)| Path::new(p).ancestors().skip(1).filter(|d| !d.as_os_str().is_empty() && !self.root.join(d).exists()).map(|d| d.to_string_lossy().into_owned()).collect::<Vec<_>>()).collect();
            made.sort();
            made.dedup();
            begin(&self.root, "put", &head, paths, &made)?;
            for (rel, bytes) in puts {
                put(&self.root, rel, bytes)?;
                // Its mode as the file it replaces had it; executable where
                // `exec` says, as one moved from such a file.
                let was = aside.iter().find(|(at, _)| *at == self.root.join(rel)).and_then(|(_, to)| std::fs::symlink_metadata(to).ok()).filter(|m| m.is_file());
                if let Some(m) = was {
                    std::fs::set_permissions(self.root.join(rel), m.permissions())?;
                }
                // Windows has no such mode: nothing to set.
                #[cfg(not(unix))]
                let _ = exec;
                #[cfg(unix)]
                if exec.iter().any(|e| e == rel) {
                    use std::os::unix::fs::PermissionsExt as _;
                    std::fs::set_permissions(self.root.join(rel), std::fs::Permissions::from_mode(0o755))?;
                }
            }
            // Each path as it is, never a pattern: a name may hold `*` or
            // `[`; and added though .gitignore names it, as `contract~`.
            let mut add = vec!["--literal-pathspecs", "add", "-A", "--force", "--"];
            add.extend(paths.iter().map(String::as_str));
            repo::git_in(&self.root, &add)?;
            // Written back as the last commit has it — a hand edit tidied
            // away — there is nothing to commit.
            let mut staged = vec!["--literal-pathspecs", "diff", "--cached", "--quiet", "--"];
            staged.extend(paths.iter().map(String::as_str));
            if repo::git_in(&self.root, &staged).is_ok() {
                return Ok(String::new());
            }
            let msg = treed(msg, &paths_tree(&self.root, paths)?, Some(&head));
            let mut commit = vec!["--literal-pathspecs", "commit", "-q", "-m", &msg, "--"];
            commit.extend(paths.iter().map(String::as_str));
            repo::git_env(&self.root, &commit, &stamp.env())?;
            mark(&self.root)?;
            Ok(repo::git_in(&self.root, &["rev-parse", "--short", "HEAD"])?.trim().to_string())
        })();
        let commit = match r {
            Ok(c) => c,
            Err(e) => {
                // As it was: no file half written, nothing left staged; or,
                // where that fails too, as it will be for the next abo.
                if let Err(r) = recover(&self.root) {
                    return Err(e.context(format!("and abo could not yet put the files back as they were ({r:#}); the next abo command does")));
                }
                return Err(e);
            }
        };
        end(&self.root, paths)?;
        // A directory the change emptied goes, as git keeps none and undo
        // leaves none: each above a path taken out, while empty.
        for rel in paths.iter().filter(|p| !puts.iter().any(|(q, _)| q == *p) && !self.root.join(p).exists()) {
            for d in Path::new(rel).ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()) {
                if std::fs::remove_dir(self.root.join(d)).is_err() {
                    break;
                }
            }
        }
        Ok(commit)
    }

    /// What in git holds `abo undo` up, which `abo check` says too. Undo
    /// reverts the last commit, which git does whatever else is changed or
    /// lies beside the books, but not while anything is staged, nor over a
    /// change, or a file not committed, where the commit wrote.
    pub fn git_holds_undo_up(&self) -> Result<Option<String>> {
        // HEAD moved back over abo's own change, staged: said as that, with
        // `abo restore`, after which nothing is staged (P4).
        if self.hand_edit()?.is_none() && self.differences.iter().any(|d| d.part == last::Part::Behind) {
            return Ok(None);
        }
        if let Some(f) = repo::git_in(&self.root, &["diff", "--cached", "--name-only", "-z"])?.split('\0').find(|f| !f.is_empty()) {
            let q = crate::command::quoted(f);
            // Not committed: a commit of it would be the last, and abo's own
            // change could no longer be taken back.
            return Ok(Some(format!("{f} is staged and not committed, and `abo undo` takes nothing back while anything is: unstage it (git restore --staged -- {q}); committed, it would be the last change, and abo's could not be undone")));
        }
        let touched = repo::git_in(&self.root, &["diff-tree", "--no-commit-id", "--name-only", "-z", "-r", "HEAD"]).unwrap_or_default();
        let touched: Vec<&str> = touched.split('\0').filter(|f| !f.is_empty()).collect();
        if !touched.is_empty() {
            // Ignored too: git writes over what .gitignore names, `a~` say.
            // Every file not tracked, whatever status.showUntrackedFiles says.
            let mut status = vec!["--literal-pathspecs", "status", "--porcelain", "-z", "--ignored", "--untracked-files=all", "--"];
            status.extend(touched.iter().copied());
            if let Some(f) = porcelain(&repo::git_in(&self.root, &status)?).into_iter().find(|f| !self.as_before(f)) {
                return Ok(Some(format!("{f} is where the last change wrote, and holds something not committed, which `abo undo` would write over: move it elsewhere first; committed, it would be the last change, and not abo's to undo")));
            }
            // A directory git cannot write in: it would commit a file taken
            // out that it could not take out, or fail half way.
            for p in &touched {
                if let Some(d) = Path::new(p).ancestors().skip(1).map(|a| self.root.join(a)).find(|a| a.is_dir()) {
                    #[cfg(unix)]
                    let unwritable = nix::unistd::access(&d, nix::unistd::AccessFlags::W_OK).is_err();
                    #[cfg(not(unix))]
                    let unwritable = std::fs::metadata(&d).is_ok_and(|m| m.permissions().readonly());
                    if unwritable {
                        return Ok(Some(format!("{} is not writable, and `abo undo` would change what is in it: make it writable first", d.strip_prefix(&self.root).unwrap_or(&d).display())));
                    }
                }
            }
            // A file not committed where the change has a directory.
            for p in &touched {
                for a in Path::new(p).ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()) {
                    if std::fs::symlink_metadata(self.root.join(a)).is_ok_and(|m| !m.is_dir()) {
                        let a = a.display();
                        return Ok(Some(format!("{a} is where the last change has a directory, and is a file or a link not committed, which `abo undo` would write over: move it elsewhere")));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Whether the file at `p`, not committed, is just what taking back the
    /// last change would write there: its bytes those before it.
    fn as_before(&self, p: &str) -> bool {
        let path = self.root.join(p);
        std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) && repo::git_bytes(&self.root, &format!("HEAD~1:{p}")).is_ok_and(|b| std::fs::read(&path).is_ok_and(|was| was == b))
    }

    /// Why the last change cannot be taken back, if it cannot: `undo`
    /// refuses for it, and a page offers Undo only where there is nothing.
    pub fn undo_refused(&self) -> Result<Option<String>> {
        let head = repo::git_in(&self.root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
        let last = lines(&self.root).last().and_then(|l| l["commit"].as_str().map(String::from));
        // abo dates its commit once, as made: one amended, or made again
        // with its message (`git commit -C`), has a later commit date, and
        // is a commit by hand with abo's words. One that names its tree and
        // parent, and holds them, is abo's, reworded or not (§5.4).
        let dates = repo::git_in(&self.root, &["log", "-1", "--format=%aI %cI"])?;
        // Or its tree or parent is not the one abo's message names: changed
        // or rebased by hand.
        let (tree, body) = (repo::git_in(&self.root, &["log", "-1", "--format=%T"])?, repo::git_in(&self.root, &["log", "-1", "--format=%B"])?);
        let parents = repo::git_in(&self.root, &["log", "-1", "--format=%P"])?;
        // Or it changes nothing: abo makes no empty commit.
        let empty = repo::git_in(&self.root, &["rev-parse", "HEAD~1^{tree}"]).is_ok_and(|t| t.trim() == tree.trim());
        // Or it names no tree where an earlier commit of abo's did: its line
        // stripped, by a hand commit with abo's words.
        let unmarked = !body.lines().any(|l| l.starts_with(": abo-tree ")) && repo::git_in(&self.root, &["log", "-1", "--format=%h", "--grep=^: abo-tree ", "HEAD~1"]).is_ok_and(|h| !h.trim().is_empty());
        // Or it is not abo's last commit, as `LAST` names it: a reset or a
        // branch checked out past it (§5.4). Books with no `LAST`, cloned,
        // go by the log.
        let full = repo::git_in(&self.root, &["rev-parse", "HEAD"])?;
        let passed = repo::git_in(&self.root, &["rev-parse", "--verify", "-q", &format!("{LAST}^{{commit}}")]).is_ok_and(|m| m.trim() != full.trim());
        let redated = named(&body).is_none() && dates.split_whitespace().collect::<Vec<_>>().windows(2).any(|w| w[0] != w[1]);
        let remade = redated || retreed(&body, tree.trim(), parents.split_whitespace().next()) || empty || unmarked || passed;
        if last.as_deref() != Some(head.as_str()) || remade {
            // While the books hold a problem, revert waits on it too.
            let after = if self.problems.is_empty() { "" } else { ", once what `abo check` lists is mended" };
            return Ok(Some(format!("the last commit, {head}, is not a change abo made, and `abo undo` takes back only abo's own last change: abo's before it can no longer be undone so. Yours is taken back with git as you see fit; what abo booked, as any entry, by `abo revert <entry>`{after}")));
        }
        // What `abo restore` put back stays: taken back, a change by hand
        // would be abo's last commit's (§8, P3).
        if body.lines().any(|l| l == "abo restore") { // not said
            return Ok(Some(format!("the last change, {head}, put back what abo's last commit held, changed by hand: `abo undo` does not take it back, as abo's commit would then hold the change by hand")));
        }
        // A change abo did not make: taken out, not committed, which would
        // be the last change, and abo's could not be undone.
        if let Some(why) = self.hand_edit_as(true)? {
            return Ok(Some(why));
        }
        if let Some(why) = self.git_holds_undo_up()? {
            return Ok(Some(why));
        }
        if let Some(why) = self.held_up() {
            return Ok(Some(why));
        }
        if repo::git_in(&self.root, &["rev-parse", "--verify", "-q", "HEAD~1"]).is_err() {
            return Ok(Some("the last change opened the books; there is nothing before it to go back to".into()));
        }
        // What the model's undo refuses: an issued invoice taken back.
        if let (Some(before), _) = read_files(&self.root, &files_at(&self.root, "HEAD~1")?, None) {
            if let Err(why) = model::undo(&self.books, &before) {
                return Ok(Some(why));
            }
        }
        Ok(None)
    }

    /// An invoice's or credit note's PDF, by its number, if the books have it.
    pub fn pdf(&self, number: &str) -> Option<Vec<u8>> {
        std::fs::read(self.root.join(model::invoice_path(number, "pdf"))).ok()
    }

    /// Whether the books have that PDF, without reading it.
    pub fn has_pdf(&self, number: &str) -> bool {
        self.root.join(model::invoice_path(number, "pdf")).is_file()
    }

    /// A filed document's bytes, by the path it is filed at: only a document
    /// the books name, never another file.
    pub fn document(&self, path: &str) -> Option<Vec<u8>> {
        self.books.documents.iter().any(|(h, d)| d.path(h) == path).then(|| std::fs::read(self.root.join(path)).ok()).flatten()
    }

    /// Who wrote each comment and when (MODEL.md §2.10). HEAD's history is
    /// walked from HEAD, a commit before its parents. A commit where the
    /// comment is not read — absent, on another entry, no line of it saying
    /// something, or its books unreadable, abo reading nothing of them, a
    /// rule broken elsewhere aside — is passed over. The walk stops
    /// at the first commit holding the comment, on its entry, with another
    /// text; the writing commit is the earliest commit walked before that
    /// stop that holds HEAD's text. Texts are compared as abo reads them,
    /// `꞉` as `:`, form aside. Its author and their date, as the commit
    /// holds them: no mailmap. A comment whose text on disk is not HEAD's,
    /// a hand edit not committed say, has none.
    pub fn written(&self) -> Result<std::collections::BTreeMap<usize, Written>> {
        use std::collections::BTreeMap;
        type Said = BTreeMap<usize, (model::EntryId, Vec<String>)>;
        let read = |f: &Files| -> Said {
            let mut out = Said::new();
            for (_, t) in f.iter().filter(|(k, _)| last::year(k)) {
                for (c, s) in last::comment_texts(t) {
                    out.entry(c).or_insert(s);
                }
            }
            out
        };
        let head = read(&files_at_in(&self.root, "HEAD", &["journal"]).unwrap_or_default());
        let mut want: Said = read(&text_files(&self.root)?).into_iter().filter(|(c, s)| head.get(c) == Some(s)).collect();
        if want.is_empty() {
            return Ok(Default::default());
        }
        let years: Vec<String> = files_at_in(&self.root, "HEAD", &["journal"]).unwrap_or_default().into_keys().filter(|k| last::year(k)).collect();
        // Each commit, and whether it is abo's (§5.4); those an undo of
        // abo's took back, `Undo <hash>` on top of them.
        let log = repo::git_env(&self.root, &["log", "--topo-order", "--format=%H%x1f%T%x1f%P%x1f%B%x1e", "HEAD"], &bare())?;
        let log: Vec<(&str, bool)> = log
            .split('\x1e')
            .filter_map(|c| {
                let [h, t, p, b] = c.trim_start().splitn(4, '\x1f').collect::<Vec<_>>()[..] else { return None };
                Some((h.trim(), abos(b, t, p.split_whitespace().next()), p.split_whitespace().next(), b.starts_with("Undo ")))
            })
            .filter(|(h, ..)| !h.is_empty())
            .map(|(h, abo, p, undo)| (h, abo, (abo && undo).then_some(p).flatten()))
            .collect::<Vec<_>>()
            .into_iter()
            .scan(std::collections::HashSet::new(), |undone: &mut std::collections::HashSet<&str>, (h, abo, of)| {
                undone.extend(of);
                Some((h, abo && !undone.contains(h)))
            })
            .collect();
        let mut blobs = Blobs::new(&self.root)?;
        // Each year's journal read once a blob.
        let mut by_blob: std::collections::HashMap<String, std::rc::Rc<Said>> = std::collections::HashMap::new();
        let mut said = |c: &str, blobs: &mut Blobs| -> Said {
            let mut out = Said::new();
            for y in &years {
                let Some((oid, text)) = blobs.blob(&format!("{c}:{y}")) else { continue };
                let read = by_blob.entry(oid).or_insert_with(|| std::rc::Rc::new(text.map(|t| last::comment_texts(&t)).unwrap_or_default())).clone();
                for (k, s) in read.iter() {
                    out.entry(*k).or_insert_with(|| s.clone());
                }
            }
            out
        };
        let mut seen: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
        // A commit's books are unreadable where abo cannot read them at all,
        // as `open` reads them: a block with an id above those abo gave set
        // aside; one with a rule broken, read (§2.10).
        let given = last::abo_last(&self.root).and_then(|(l, _)| files_at_in(&self.root, &l, &["journal"]).ok()).map(|f| last::given(&f));
        let mut unreadable = |c: &str| {
            *seen.entry(c.to_string()).or_insert_with(|| {
                files_at(&self.root, c).map_or(true, |mut f| {
                    if let Some(g) = given {
                        set_aside(&mut f, g);
                    }
                    read_files(&self.root, &f, None).0.is_none()
                })
            })
        };
        // Each comment's commits holding HEAD's text, latest first.
        let mut held: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for &(c, abo) in &log {
            if want.is_empty() {
                break;
            }
            let here = said(c, &mut blobs);
            let mut stopped = vec![];
            let mut read: Option<bool> = None;
            for (k, (of, text)) in &want {
                match here.get(k) {
                    // A commit of abo's that took it out, `abo uncomment` or
                    // `abo restore`, and no undo took back: the comment
                    // given again later is new (§2.10).
                    None if abo => stopped.push(*k),
                    Some((o, t)) if o == of && t == text => held.entry(*k).or_default().push(c.to_string()),
                    Some((o, t)) if o == of && t.iter().any(|l| !l.trim().is_empty()) => {
                        if !*read.get_or_insert_with(|| unreadable(c)) {
                            stopped.push(*k);
                        }
                    }
                    _ => {}
                }
            }
            for k in stopped {
                want.remove(&k);
            }
        }
        // The earliest of them whose books can be read: one that cannot be
        // is passed over.
        let by: BTreeMap<usize, String> = held.into_iter().filter_map(|(k, cs)| Some((k, cs.iter().rev().find(|c| !unreadable(c)).or(cs.first())?.clone()))).collect();
        let mut all: Vec<&str> = by.values().map(String::as_str).collect();
        all.sort();
        all.dedup();
        if all.is_empty() {
            return Ok(Default::default());
        }
        // %an and %ae, not %aN: as the commit records them, whatever a mailmap says.
        let mut args = vec!["show", "-s", "--no-patch", "--format=%H%x00%an%x00%ae%x00%at%x00%(trailers:key=Gateway-User,valueonly,separator=%x01)%x1e"];
        args.extend(&all);
        let shown = repo::git_env(&self.root, &args, &bare())?;
        let commits: BTreeMap<&str, Written> = shown
            .split('\x1e')
            .filter_map(|l| {
                let [h, n, e, at, user] = l.trim_start().split('\0').collect::<Vec<_>>()[..] else { return None };
                let user = user.split('\x01').map(str::trim).find(|u| !u.is_empty()).map(String::from);
                Some((h, Written { name: n.into(), email: e.into(), user, time: at.parse().ok()? }))
            })
            .collect();
        Ok(by.into_iter().filter_map(|(id, c)| Some((id, commits.get(c.as_str())?.clone()))).collect())
    }

    pub fn diff(&self, commit: &str) -> Result<String> {
        let stat = repo::git_in(&self.root, &["show", "--format=%s%n", "--stat", commit, "--"])?;
        let patch = repo::git_in(&self.root, &["show", "--format=", "--patch", commit, "--", ".", ":(exclude)bills/*/*", ":(exclude)contracts/*/*", ":(exclude)invoices/*/*.pdf"])?;
        Ok(format!("{stat}{patch}"))
    }

    /// Take back the last change: only while it is abo's last, and the files
    /// are as it left them. Undo of an undo is redo.
    pub fn undo(&mut self) -> Result<String> {
        let argv = vec!["undo".to_string()];
        if let Some(why) = self.undo_refused()? {
            bail!(why);
        }
        let head = repo::git_in(&self.root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
        // In the way of the revert, as it would write it: taken out first,
        // as nothing is lost by it.
        let back: Vec<String> = repo::git_in(&self.root, &["diff-tree", "--no-commit-id", "--name-only", "-z", "-r", "HEAD"])?.split('\0').filter(|p| !p.is_empty() && self.as_before(p)).map(String::from).collect();
        for p in &back {
            if repo::git_in(&self.root, &["ls-files", "--error-unmatch", "--literal-pathspecs", "--", p]).is_err() {
                std::fs::remove_file(self.root.join(p))?;
            }
        }
        let stamp = Stamp::now(&self.root)?;
        let what = format!("Undo {head}");
        let after = self.books.clone();
        // Reverted, not yet committed, then committed once, as every change
        // is: a pre-commit hook that refuses refuses the whole undo, which
        // is then taken back, and no bare revert is left with no line of the
        // log. (Reverted and amended, git ran the hook at the amend alone.)
        let touched: Vec<String> = repo::git_in(&self.root, &["diff-tree", "--no-commit-id", "--name-only", "-z", "-r", "HEAD"])?.split('\0').filter(|p| !p.is_empty()).map(String::from).collect();
        let mut recorded = touched.clone();
        recorded.push("journal/main.journal".into());
        let head_full = repo::git_in(&self.root, &["rev-parse", "HEAD"])?.trim().to_string();
        // Each file's mode, which git keeps only whether it is executable,
        // put back as it was if the undo is taken back.
        let modes: Vec<(PathBuf, std::fs::Permissions)> = recorded.iter().map(|p| self.root.join(p)).filter_map(|p| std::fs::symlink_metadata(&p).ok().filter(|m| m.is_file()).map(|m| (p, m.permissions()))).collect();
        begin(&self.root, "undo", &head_full, &recorded, &[])?;
        let r = (|| -> Result<()> {
            repo::git_env(&self.root, &["revert", "--no-commit", "HEAD"], &stamp.env())?;
            // An id given stays given: an entry taken back leaves a gap, which
            // main.journal records when it is the last (MODEL.md §2.3).
            // Read as it is, not opened: opening takes back a change
            // recorded, this one.
            let back = read_files(&self.root, &text_files(&self.root)?, None).0.context("the books as they were cannot be read")?;
            let undone = model::undo(&after, &back).map_err(anyhow::Error::msg)?;
            if undone.entries.len() > back.entries.len() {
                let main = "journal/main.journal";
                put(&self.root, main, model::render(&undone)[main].as_bytes())?;
                repo::git_in(&self.root, &["add", "--", main])?;
            }
            // All it changed stays: the next id, as an id given stays given.
            if repo::git_in(&self.root, &["diff", "--cached", "--quiet", "HEAD"]).is_ok() {
                bail!("the last change, {head}, wrote only what stays, the next id, as an id given is not given again (G-O12): there is nothing to take back");
            }
            let parent = repo::git_in(&self.root, &["rev-parse", "HEAD"])?;
            repo::git_env(&self.root, &["commit", "-q", "-m", &treed(&message(&what, &[(&argv, &what)]), &repo::git_in(&self.root, &["write-tree"])?, Some(&parent))], &stamp.env())?;
            mark(&self.root)?;
            Ok(())
        })();
        if let Err(e) = r {
            // As it was: git's own way first, then each path the change
            // touched as HEAD has it, and none HEAD has not — a revert that
            // failed half way leaves both behind. Nothing else was there
            // (`git_holds_undo_up`).
            if let Err(r) = recover(&self.root) {
                return Err(e.context(format!("and abo could not yet put the files back as they were ({r:#}); the next abo command does")));
            }
            for (p, m) in modes {
                let _ = std::fs::set_permissions(p, m);
            }
            return Err(e);
        }
        let commit = repo::git_in(&self.root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
        end(&self.root, &recorded)?;
        *self = Store::open(&self.root)?;
        Ok(commit)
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

/// Of `f`, a file on disk, whether it differs from HEAD's in its line
/// endings alone: a carriage return before a newline, or none where HEAD's
/// has one, as a git that converts line endings writes it.
fn endings_only(root: &Path, f: &str) -> bool {
    let (Ok(disk), Ok(head)) = (std::fs::read(root.join(f)), repo::git_bytes(root, &format!("HEAD:{f}"))) else { return false };
    let lf = |b: &[u8]| -> Vec<u8> { b.iter().enumerate().filter(|&(i, &c)| !(c == b'\r' && b.get(i + 1) == Some(&b'\n'))).map(|(_, &c)| c).collect() };
    disk != head && lf(&disk) == lf(&head)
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

/// The text files `render` writes, as the last commit has them.
fn head_files(root: &Path) -> Result<Files> {
    files_at(root, "HEAD")
}

/// The text files `render` writes, as commit `rev` has them.
fn files_at(root: &Path, rev: &str) -> Result<Files> {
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

/// The files of `m` whose text on disk is not as `render` writes it.
fn render_on_disk(root: &Path, m: &Books) -> Result<Vec<String>> {
    let on_disk = text_files(root)?;
    let new = model::render(m);
    Ok(new.iter().filter(|(k, v)| on_disk.get(*k) != Some(v)).map(|(k, _)| k.clone()).chain(on_disk.keys().filter(|k| !new.contains_key(*k)).cloned()).collect())
}

fn put(root: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(&p, bytes).with_context(|| rel.to_string())
}

/// A commit's message: its subject, then the command of each operation it
/// holds, as it would be typed (`command::shell`), to copy into a terminal.
/// Where it holds more than one, each command has a comment before it that
/// says what it did. Subject and comments are put on one line first, so
/// that no text typed into them makes a line of its own.
pub(crate) fn message(subject: &str, changes: &[(&[String], &str)]) -> String {
    let one = |t: &str| t.replace(['\n', '\r'], " ");
    let mut m = format!("{}\n\n", one(subject));
    for (argv, what) in changes {
        if changes.len() > 1 {
            m += &format!("# {}\n", one(what));
        }
        m += &format!("{}\n", crate::command::shell(&argv.iter().map(String::as_str).collect::<Vec<_>>()));
    }
    // Whom the gateway says made it, as git's trailers are written: last,
    // after a blank line. The log reads no command in it.
    if let Ok(user) = repo::USER.try_with(Clone::clone) {
        m += &format!("\nGateway-User: {}\n", one(&user));
    }
    m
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
fn hledger_differs(root: &Path, files: &Files, books: &Books) -> Vec<String> {
    let mut stopped = None;
    let differs = read_otherwise(root, files, books, &mut stopped);
    stopped.into_iter().chain(differs).collect()
}

/// What `hledger_differs` says of a reading, hledger's reason it stopped,
/// where it read on past a balance assertion that fails, in `stopped`.
fn read_otherwise(root: &Path, files: &Files, books: &Books, stopped: &mut Option<String>) -> Option<String> {
    let mut bare = books.clone();
    bare.notes = Default::default();
    let rendered = model::render(&bare);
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
        let form = model::formed(text);
        let lines: Vec<&str> = form.lines().collect();
        // Each block, begun at its date line (§8), with an id above
        // those given: set aside whole, with the blank line after it.
        let mut out = vec![false; lines.len()];
        let blank = |j: usize| lines.get(j).is_some_and(|l| l.trim().is_empty());
        for s in last::spans(&lines) {
            let id = lines[s.clone()].iter().take_while(|l| !model::posted(l)).any(|l| l.strip_prefix("    ; id: ").and_then(|n| n.trim().parse::<usize>().ok()).is_some_and(|n| n > g));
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
fn read_files(root: &Path, files: &Files, reads: Option<Vec<String>>) -> (Option<Books>, Vec<String>) {
    model::read_as_hledger_includes(files, reads, &|| hledger_entries(root, files))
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

/// Whether `abo tidy` waits on problem `p`, mended by hand first: what it
/// would drop or write anew, a comment abo keeps nowhere there, a journal
/// abo does not read, an issued invoice changed.
pub fn waits(p: &str) -> bool {
    ["a comment, and abo keeps none", "abo writes no such file", "neither abo nor hledger reads it", "an issued invoice never changes", "hledger reads it otherwise than abo", "a closed period stays closed", "until it is taken out by hand"].iter().any(|w| p.contains(w))
}

/// `abo restore` where HEAD moved back on abo's last commit's line, `rev`
/// (§8, P4): moved forward to it, as `git merge --ff-only` does, over no
/// change not committed. The commit, and what was done.
fn forward(root: &Path, rev: &str, said: &str) -> Result<(String, Vec<String>)> {
    let clean = repo::git_in(root, &["status", "--porcelain", "--untracked-files=no"])?.trim().is_empty();
    if !clean && !forwards(root, rev) {
        bail!("{said}; but not over changes not committed, which git status shows: commit them yourself, or take them out, first");
    }
    let was = repo::git_in(root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
    match clean {
        true => repo::git_in(root, &["merge", "-q", "--ff-only", rev])?,
        // What is not committed is what `rev` holds: HEAD and git's index
        // moved to it, the files as they are.
        false => repo::git_in(root, &["reset", "-q", rev])?,
    };
    let now = repo::git_in(root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
    Ok((now.clone(), vec![format!("HEAD, moved back to {was}, moved forward to abo's last commit, {now}")]))
}

/// Whether what is not committed at `root`, HEAD moved back from abo's
/// last commit `rev` on its line, is what `rev` holds, so that HEAD moved
/// forward to it loses nothing (P4): as after `git reset --soft` or
/// `--mixed` over abo's own change. Every path git status names is one
/// HEAD and `rev` differ in, and every one they differ in is on disk, byte
/// for byte, as `rev` holds it, or, there not, not on disk (P0).
fn forwards(root: &Path, rev: &str) -> bool {
    let Ok(differ) = repo::git_in(root, &["diff", "--no-renames", "--name-only", "-z", "HEAD", rev]) else { return false };
    let differ: std::collections::BTreeSet<&str> = differ.split('\0').filter(|p| !p.is_empty()).collect();
    let Ok(status) = repo::git_in(root, &["status", "--porcelain", "-z", "--no-renames", "--untracked-files=all"]) else { return false };
    let named: Vec<&str> = status.split('\0').filter_map(|e| e.get(3..)).filter(|p| !p.is_empty()).collect();
    !differ.is_empty()
        && named.iter().all(|p| differ.contains(p))
        && differ.iter().all(|p| match (std::fs::read(root.join(p)).ok(), repo::git_bytes(root, &format!("{rev}:{p}")).ok()) {
            (Some(disk), Some(held)) => disk == held,
            (None, None) => true,
            _ => false,
        })
}

/// Whether `abo restore` makes the books at `root`, which cannot be read,
/// read: what cannot be read is what abo alone writes, and no change is
/// there not committed (§8, P3).
fn rescues(root: &Path, last: Option<&str>) -> bool {
    if !repo::git_in(root, &["status", "--porcelain", "--untracked-files=no"]).is_ok_and(|s| s.trim().is_empty()) || !untracked(root).is_empty() {
        return false;
    }
    let Some(h) = last.and_then(|l| last::held(root, l)) else { return false };
    last::rescued(root, &h).is_ok_and(|((puts, gone), _, files, _)| !(puts.is_empty() && gone.is_empty()) && read_files(root, &files, None).0.is_some())
}

/// `msg`, with `tree` and `parent`, the tree and the parent of the commit
/// it is the message of, none for a root commit, on a line after its
/// commands that the shell running them does nothing with, `:`, and that
/// git keeps where it strips its comments: a commit made by hand with abo's
/// message, amended, made again or rebased, has another tree or another
/// parent, and is not abo's (MODEL.md §5.4).
fn treed(msg: &str, tree: &str, parent: Option<&str>) -> String {
    let line = match parent {
        Some(p) => format!(": abo-tree {} {}\n", tree.trim(), p.trim()),
        None => format!(": abo-tree {}\n", tree.trim()),
    };
    // Before the gateway's trailer, which ends the message.
    match msg.find("\nGateway-User: ") {
        Some(at) => format!("{}{line}{}", &msg[..at], &msg[at..]),
        None => format!("{msg}{line}"),
    }
}

/// The tree HEAD with `paths` as they are in the working tree makes: the
/// commit's that takes only them, whatever else is staged.
fn paths_tree(root: &Path, paths: &[String]) -> Result<String> {
    let index = root.join(repo::git_in(root, &["rev-parse", "--git-path", "abo-index"])?.trim());
    let env = [("GIT_INDEX_FILE", index.display().to_string())];
    let r = (|| {
        repo::git_env(root, &["read-tree", "HEAD"], &env)?;
        let mut add = vec!["--literal-pathspecs", "add", "-A", "--force", "--"];
        add.extend(paths.iter().map(String::as_str));
        repo::git_env(root, &add, &env)?;
        repo::git_env(root, &["write-tree"], &env)
    })();
    let _ = std::fs::remove_file(&index);
    Ok(r?.trim().to_string())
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

/// Whether a commit with `body`, tree `tree` and first parent `parent`
/// names another tree or another parent: one made by hand with abo's
/// message.
fn retreed(body: &str, tree: &str, parent: Option<&str>) -> bool {
    named(body).is_some() && !abos(body, tree, parent)
}

/// The log's lines, oldest first: who, when, the command, what it did, its
/// commit. Read from the commits abo made, so the books' history carries it
/// wherever they go. A record of what was done, not a source of the books
/// (MODEL.md §5.4).
pub fn lines(root: &Path) -> Vec<serde_json::Value> {
    lines_at(root, "HEAD")
}

/// abo's last commit, kept where git keeps a branch, in `.git` alone: HEAD
/// amended, reset or rebased by hand past it, it is kept, and what it gave
/// with it (MODEL.md §5.4).
pub const LAST: &str = "refs/abo/last";

/// HEAD recorded as abo's last commit, once abo has made it.
fn mark(root: &Path) -> Result<()> {
    repo::git_in(root, &["update-ref", LAST, "HEAD"]).map(drop)
}

/// The log's lines of the history up to `rev`, as `lines` reads HEAD's.
pub fn lines_at(root: &Path, rev: &str) -> Vec<serde_json::Value> {
    // ponytail: books from before commits carried their lines kept them in
    // .abo/log.jsonl; read first, as every one is older than any commit's.
    let mut all: Vec<serde_json::Value> = std::fs::read_to_string(root.join(".abo/log.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let out = repo::git_in(root, &["log", "--reverse", "--format=%h%x1f%an%x1f%ae%x1f%aI%x1f%cI%x1f%T%x1f%P%x1f%B%x1e", rev, "--"]).unwrap_or_default();
    let mut before: Option<(String, String)> = None;
    for c in out.split('\x1e') {
        let [commit, who, email, at, committed, tree, parents, body] = c.trim_start().splitn(8, '\x1f').collect::<Vec<_>>()[..] else { continue };
        let parent = parents.split_whitespace().next();
        // A commit made again by hand with the one before's message and
        // date, `git commit -C HEAD`: no change of abo's, and none twice.
        // Or with its commands, made again by hand, `-c`, `-C` or
        // `--reset-author`: another tree than abo named, its dates apart, or
        // nothing changed, which no change of abo's is.
        let commands = |b: &str| b.lines().filter(|l| !l.starts_with(": abo-tree ")).collect::<Vec<_>>().join("\n");
        // And one that changes nothing, which abo makes none of, wherever
        // it stands: no change was made.
        let copy = before.as_ref().is_some_and(|(b, t)| t == tree || (commands(b) == commands(body) && (at != committed || retreed(body, tree, parent))));
        before = Some((body.to_string(), tree.to_string()));
        if copy {
            continue;
        }
        let Some((subject, changes)) = body.split_once("\n\n") else { continue };
        let mut said = None;
        // A command whose quote is still open at the end of its line goes on
        // in the next: commits made before `shell` wrote a newline as `\n`
        // held the newline itself. Read back as git kept it, which took
        // spaces off each line's end and made two blank lines one.
        let mut open: Option<String> = None;
        for l in changes.lines() {
            let l = match open.take() {
                Some(start) => format!("{start}\n{l}"),
                None => l.to_string(),
            };
            if let Some(w) = l.strip_prefix("# ") {
                said = Some(w.to_string());
            } else if let Some(argv) = crate::command::unshell(&l) {
                let what = said.take().unwrap_or_else(|| subject.to_string());
                // Its commit holds another tree than abo made: amended by
                // hand, or rebased; what the command made, and more.
                all.push(serde_json::json!({ "at": at, "who": who, "email": email, "argv": argv, "what": what, "commit": commit, "changed_by_hand": retreed(body, tree, parent) }));
            } else if l.starts_with("abo ") {
                open = Some(l);
            }
        }
    }
    all
}

/// Open new books in `dir`: the configuration, the accounts it names and a
/// few to start with, its currency of 2 places.
pub fn init(dir: &Path, config: model::Config, author: Option<(String, String)>, argv: Vec<String>) -> Result<String> {
    // In an empty directory, as the web's opening form opens them; else in a new one.
    let made = !dir.exists();
    if !made && std::fs::read_dir(dir)?.next().is_some() {
        bail!("{} already exists; choose another name, or move it out of the way", dir.display());
    }
    let mut b = Books::new(config);
    b.commodities.insert(b.config.company.currency.clone(), 2);
    let start = ["Assets:Bank", "Assets:Cash", "Assets:Receivable", "Expenses:General", "Income:Sales", "Liabilities:Payable", "Equity:Opening"];
    b.accounts.extend(start.iter().map(|a| a.to_string()));
    b.accounts.extend(b.config_accounts());
    let v = model::check(&b);
    if !v.is_empty() {
        return Err(Refused(v).into());
    }
    let r = (|| -> Result<String> {
        for (rel, text) in model::render(&b) {
            put(dir, &rel, text.as_bytes())?;
        }
        put(dir, ".gitignore", b".abo/\n*~\n.DS_Store\n")?;
        for d in crate::corporate::LAYOUT {
            put(dir, &format!("corporate/{d}/.keep"), b"")?;
        }
        repo::git_in(dir, &["init", "-q", "-b", "master"])?;
        if let Some((name, email)) = &author {
            for (key, value) in [("user.name", name), ("user.email", email)] {
                if !value.is_empty() {
                    repo::git_in(dir, &["config", key, value])?;
                }
            }
        }
        let stamp = Stamp::now(dir).map_err(|_| NoIdentity)?;
        repo::git_in(dir, &["add", "-A"])?;
        let what = format!("Open the books for {}", b.config.company.name);
        repo::git_env(dir, &["commit", "-q", "-m", &treed(&message(&what, &[(&argv, &what)]), &repo::git_in(dir, &["write-tree"])?, None)], &stamp.env())?;
        mark(dir)?;
        Ok(repo::git_in(dir, &["rev-parse", "--short", "HEAD"])?.trim().to_string())
    })();
    if r.is_err() {
        as_it_was(dir, made);
    }
    r
}

/// A directory books were refused in, as it was: gone if made for them,
/// else empty again.
fn as_it_was(dir: &Path, made: bool) {
    if made {
        let _ = std::fs::remove_dir_all(dir);
    } else if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            let _ = if p.is_dir() && !p.is_symlink() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }
}

/// Whether the books at `root` may be taken in from elsewhere: read with no
/// problem, and hledger reads their journal. Nothing in a file is taken on
/// trust.
fn sound(root: &Path) -> Result<()> {
    let s = Store::open(root)?;
    if !s.problems.is_empty() {
        bail!("the books in the file hold problems:\n  {}", s.problems.join("\n  "));
    }
    if !s.reportable() {
        bail!("hledger cannot read the journal of the books in the file");
    }
    Ok(())
}

/// Whether commit `rev` holds only plain files: a link could have the books
/// serve a file outside them, and a submodule fetch from elsewhere.
fn plain(root: &Path, rev: &str) -> Result<()> {
    let tree = repo::git_in(root, &["ls-tree", "-r", "-z", rev])?;
    if let Some(e) = tree.split('\0').find(|e| e.starts_with("120000 ") || e.starts_with("160000 ")) {
        bail!("the file's books hold {}, which is a link or a submodule, not a file", e.split('\t').nth(1).unwrap_or(e));
    }
    Ok(())
}

/// Open the books in the empty directory `dir` from `bundle`, a file
/// Download the books gave (`git bundle`): cloned, and checked as any books
/// are, with `author` set in the clone as `init` sets it, for whoever
/// changes them here. Refused, the directory is left as it was.
pub fn import(dir: &Path, bundle: &Path, author: Option<(String, String)>) -> Result<()> {
    let made = !dir.exists();
    if !made && std::fs::read_dir(dir)?.next().is_some() {
        bail!("{} already holds something; books are opened from a file only in an empty directory", dir.display());
    }
    let r = (|| -> Result<()> {
        let to = dir.to_str().context("the directory's name is not text")?;
        repo::git_in(dir.parent().unwrap_or(Path::new(".")), &["clone", "-q", "--", &bundle.display().to_string(), to])
            .map_err(|_| anyhow::anyhow!("the file is not a copy of books, as Download the books makes one; books are brought up to date only from such a file"))?;
        // Where it came from is a file gone by now.
        repo::git_in(dir, &["remote", "remove", "origin"])?;
        plain(dir, "HEAD")?;
        for (key, value) in author.iter().flat_map(|(n, e)| [("user.name", n), ("user.email", e)]) {
            if !value.is_empty() {
                repo::git_in(dir, &["config", key, value])?;
            }
        }
        Stamp::now(dir).map_err(|_| NoIdentity)?;
        sound(dir)
    })();
    if r.is_err() {
        as_it_was(dir, made);
    }
    r
}

/// What a newer copy of the books made of these (`Store::update`).
#[derive(Debug, PartialEq)]
pub enum Update {
    /// The file holds what these do.
    Same,
    /// These hold all the file does, and more since: nothing taken in.
    Older,
    /// Brought forward by this many changes.
    Newer(usize),
    /// Each holds changes the other does not: nothing taken in. The file's
    /// are kept at `IMPORTED`, to merge on the command line.
    Diverged(Diverged),
}

/// These books and a file of them went apart (`Update::Diverged`): merged by
/// hand, on the command line, in the books' directory. With the changes
/// each holds that the other does not, oldest first, each as `day · who ·
/// what`, so whoever looks can judge what merging means.
#[derive(Debug, PartialEq)]
pub struct Diverged {
    pub root: PathBuf,
    pub here: Vec<String>,
    pub file: Vec<String>,
}

impl Diverged {
    /// The commands that merge them.
    pub fn commands(&self) -> String {
        format!("cd {}\ngit merge {IMPORTED}\n# mend what clashes, then\ngit commit\nabo check", crate::command::shell(&[self.root.to_str().unwrap_or_default()]).trim_start_matches("abo "))
    }
}

impl std::fmt::Display for Diverged {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "these books and the file each hold changes the other does not, so nothing was taken in; merge them on the command line:\n{}", self.commands())
    }
}

impl std::error::Error for Diverged {}

/// Where a copy of the books taken in is kept, to merge by hand when it
/// and these went apart.
pub const IMPORTED: &str = "refs/abo/imported";

impl Store {
    /// Bring the books forward to those in `bundle`: taken in only when the
    /// file holds every change these do and more after them, so that
    /// nothing here is lost, and then checked as any books are. Anything
    /// else changes nothing.
    pub fn update(&mut self, bundle: &Path) -> Result<Update> {
        self.changeable()?;
        let git = |args: &[&str]| repo::git_in(&self.root, args);
        let fetched = format!("+HEAD:{IMPORTED}");
        git(&["fetch", "-q", "--no-tags", "--", &bundle.display().to_string(), &fetched]).map_err(|_| anyhow::anyhow!("the file is not a copy of books, as Download the books makes one; books are brought up to date only from such a file"))?;
        let rev = |r: &str| git(&["rev-parse", "--verify", "-q", r]).map(|h| h.trim().to_string());
        let (head, new) = (rev("HEAD")?, rev(IMPORTED)?);
        let below = |a: &str, b: &str| git(&["merge-base", "--is-ancestor", a, b]).is_ok();
        if head == new {
            return Ok(Update::Same);
        }
        if below(&new, &head) {
            return Ok(Update::Older);
        }
        if !below(&head, &new) {
            let only = |range: String| -> Result<Vec<String>> {
                Ok(git(&["log", "--reverse", "--date=short", "--format=%ad · %an · %s", &range])?.lines().map(String::from).collect())
            };
            return Ok(Update::Diverged(Diverged { root: self.root.clone(), here: only(format!("{new}..{head}"))?, file: only(format!("{head}..{new}"))? }));
        }
        plain(&self.root, &new)?;
        let n = git(&["rev-list", "--count", &format!("{head}..{new}")])?.trim().parse().unwrap_or(0);
        git(&["merge", "-q", "--ff-only", IMPORTED])?;
        if let Err(e) = sound(&self.root) {
            git(&["reset", "-q", "--hard", &head])?;
            return Err(e);
        }
        *self = Store::open(&self.root)?;
        Ok(Update::Newer(n))
    }
}

impl Store {
    /// Whether hledger reads the books as they now are, so that reports can
    /// be made: asked only of books that hold a problem or a change abo did
    /// not make, as it runs hledger.
    pub fn reportable(&self) -> bool {
        self.hledger(&["accounts"]).is_ok()
    }

    /// hledger over the books' journal, without a config of its own.
    pub fn hledger(&self, args: &[&str]) -> Result<String> {
        // A file included twice is read twice by hledger and once by abo:
        // no report mixes the two.
        let mut seen = std::collections::BTreeSet::new();
        if let Some(f) = hledger_reads(&self.root).into_iter().flatten().find(|f| !seen.insert(f.clone())) {
            // tidy, where it runs; where it waits, what it waits on first.
            let mend = if self.problems.iter().any(|p| waits(p)) { "`abo tidy` writes it once, run after what `abo check` says to mend by hand" } else { "`abo tidy` writes it once" };
            return Err(amiss(AmissKind::Unreportable, format!("journal/main.journal includes {} twice, which hledger reads twice and abo once: {mend}", f.strip_prefix("journal/").unwrap_or(&f))));
        }
        let out = crate::hledger()
            .arg("--no-conf")
            .arg("-f")
            .arg(self.root.join("journal/main.journal"))
            // A balance assertion that fails is read past, as abo reads it,
            // and said by check: no report stops on it.
            .arg("-I")
            .args(args)
            .output()
            .context("running hledger")?;
        if !out.status.success() {
            if !self.problems.is_empty() {
                // A change not committed is the cause, and its remedy the one
                // every other page gives: taken out, or mended and committed.
                if let Ok(Some(edit)) = self.hand_edit() {
                    return Err(amiss(AmissKind::Unreportable, format!("hledger cannot report on the books as they now are.\n{edit}")));
                }
                return Err(amiss(AmissKind::Unreportable, format!("the books hold problems, so hledger cannot report on them:\n  {}\n`abo check` says how each is mended", self.problems.join("\n  "))));
            }
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// How what an entry typed by hand breaks is mended, by hand too: while it
/// is there abo changes nothing, `abo account add` included, so what it
/// names is declared where abo declares it, in journal/accounts.journal.
pub fn by_hand_first(m: &Books, broken: &[model::Violation]) -> String {
    // Not under an account entries post to, which takes none (I-A2).
    let posted: std::collections::BTreeSet<String> = m.all_postings().into_iter().map(|(_, _, p)| p.account).collect();
    // An account in a declared commodity sits under one posted to (N12).
    let above = |a: &str| a.match_indices(':').map(|(i, _)| a[..i].to_string()).find(|b| posted.contains(b)).filter(|_| !a.rsplit_once(':').is_some_and(|(_, c)| m.commodities.contains_key(c)));
    let mut lines: Vec<String> = broken
        .iter()
        .filter_map(|v| match (&v.of, v.code) {
            (model::Subject::Account(a), "I-A1") if model::account_ok(a) && above(a).is_none() => Some(format!("account {a}")),
            // One not as a commodity is named, in capitals, as `usd` is USD.
            // A currency's sign, `€`: written as its code, not declared apart.
            (model::Subject::Commodity(c), "I-A1") if crate::input::sign_code(c).is_some() => None,
            (model::Subject::Commodity(c), "I-A1") if model::commodity_ok(c) => Some(format!("commodity 1000.00 {c}")),
            (model::Subject::Commodity(c), "I-A1") if model::commodity_ok(&c.to_uppercase()) && !m.commodities.contains_key(&c.to_uppercase()) => Some(format!("commodity 1000.00 {}", c.to_uppercase())),
            _ => None,
        })
        .collect();
    lines.dedup();
    let declare = if lines.is_empty() { String::new() } else { format!("declare what they name by adding to journal/accounts.journal the line{} {}; ", if lines.len() == 1 { "" } else { "s" }, lines.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(", ")) };
    let under: Vec<String> = broken.iter().filter_map(|v| match (&v.of, v.code) {
        (model::Subject::Account(a), "I-A1") if model::account_ok(a) => above(a).map(|b| format!("{a} cannot be declared, as entries post to {b}, which so takes no account under it")),
        _ => None,
    }).collect();
    let beside = if under.is_empty() { String::new() } else { format!("{}: post to another account; ", under.join("; ")) };
    // A name not as abo writes one is not declared, but written so where
    // it is posted to: `expenses:general` as Expenses:General.
    let misnamed: Vec<String> = broken.iter().filter_map(|v| match (&v.of, v.code) {
        (model::Subject::Account(a), "I-A1") if !model::account_ok(a) => Some(format!("{a} as {}", model::canonical_account(a))),
        (model::Subject::Commodity(c), "I-A1") if crate::input::sign_code(c).is_some() => Some(format!("an amount in {c} as one in {}, `20.00 {0}`", crate::input::sign_code(c).unwrap_or_default())),
        (model::Subject::Commodity(c), "I-A1") if !model::commodity_ok(c) && model::commodity_ok(&c.to_uppercase()) => Some(format!("{c} as {}", c.to_uppercase())),
        _ => None,
    }).collect();
    let rename = if misnamed.is_empty() { String::new() } else { format!("write {} where it is posted to; ", misnamed.join(", ")) };
    format!("Mend them by hand, as abo changes nothing while they are there: {declare}{beside}{rename}put right at the line named what else is broken; commit that; then `abo tidy` takes in what is left.")
}

/// Where a change says what it is changing until it is made — its kind,
/// the commit it began on, its paths — so that one stopped half way, a
/// process killed, is taken back by the next abo to hold the books
/// (`repo::lock`). In git's own directory: a commit writes there, `.abo`
/// may not be writable.
fn changing(root: &Path) -> Result<PathBuf> {
    let git = root.join(".git");
    Ok(if git.is_dir() { git.join("abo-changing") } else { root.join(repo::git_in(root, &["rev-parse", "--git-path", "abo-changing"])?.trim()) })
}

/// Records that `paths` are being changed, as `kind`: `aside` while what is
/// there is moved aside, `put` once all is and what comes is written, with
/// the directories it `made`; `undo` for a revert. Written whole or not at
/// all: the kind, the commit, each path, then after an empty one, which no
/// path is, each directory made.
fn begin(root: &Path, kind: &str, head: &str, paths: &[String], made: &[String]) -> Result<()> {
    let at = changing(root)?;
    let tmp = at.with_extension("tmp");
    let mut s = format!("{kind}\0{head}");
    for p in paths {
        s.push('\0');
        s.push_str(p);
    }
    if !made.is_empty() {
        s.push('\0');
        for d in made {
            s.push('\0');
            s.push_str(d);
        }
    }
    std::fs::write(&tmp, s).context("abo could not record the change it begins")?;
    std::fs::rename(&tmp, &at).context("abo could not record the change it begins")?;
    Ok(())
}

/// Where `paths[i]` is moved aside, if it is (`Store::commit`).
fn aside_of(root: &Path, i: usize, rel: &str) -> Option<PathBuf> {
    let at = root.join(rel);
    let name = at.file_name()?.to_string_lossy().into_owned();
    [root.join(".abo/aside").join(i.to_string()), at.with_file_name(format!(".{name}.abo-aside-{i}~"))].into_iter().find(|a| std::fs::symlink_metadata(a).is_ok())
}

/// The change recorded by `begin` taken back, or only tidied away where it
/// was committed; nothing recorded, nothing done. Each file put back as it
/// was: what was moved aside put back, and what was written in its place
/// taken out; an undo called off as git calls a revert off, each path it
/// touched as the last commit has it. True when something was taken back.
/// Failed — another git holding the index, say — the record stays, for the
/// next abo to try again.
pub(crate) fn recover(root: &Path) -> Result<bool> {
    let at = changing(root)?;
    let Ok(s) = std::fs::read_to_string(&at) else { return Ok(false) };
    let mut parts = s.split('\0');
    let (kind, head) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let rest: Vec<String> = parts.map(String::from).collect();
    let (paths, made) = match rest.iter().position(String::is_empty) {
        Some(i) => (rest[..i].to_vec(), rest[i + 1..].to_vec()),
        None => (rest, vec![]),
    };
    let now = repo::git_in(root, &["rev-parse", "HEAD"])?.trim().to_string();
    let undone = now == head;
    if undone && kind == "undo" {
        let _ = repo::git_in(root, &["revert", "--abort"]);
        let held: Vec<&str> = paths.iter().map(String::as_str).filter(|p| repo::git_in(root, &["cat-file", "-e", &format!("HEAD:{p}")]).is_ok()).collect();
        if !held.is_empty() {
            let mut restore = vec!["--literal-pathspecs", "restore", "--source=HEAD", "--staged", "--worktree", "--"];
            restore.extend(held.iter().copied());
            repo::git_in(root, &restore)?;
        }
        for p in paths.iter().filter(|p| !held.contains(&p.as_str())) {
            repo::git_in(root, &["--literal-pathspecs", "rm", "-q", "--cached", "--ignore-unmatch", "--", p])?;
            let _ = std::fs::remove_file(root.join(p));
        }
    } else if undone && !paths.is_empty() {
        let mut reset = vec!["--literal-pathspecs", "reset", "-q", "--"];
        reset.extend(paths.iter().map(String::as_str));
        repo::git_in(root, &reset)?;
        for (i, p) in paths.iter().enumerate() {
            let here = root.join(p);
            // Once all is aside, what is at a path was written there.
            if kind == "put" && std::fs::symlink_metadata(&here).is_ok_and(|m| !m.is_dir()) {
                std::fs::remove_file(&here)?;
            }
            if let Some(a) = aside_of(root, i, p) {
                // A directory a put made where a file was, emptied above.
                let _ = std::fs::remove_dir(&here);
                if let Some(d) = here.parent() {
                    std::fs::create_dir_all(d)?;
                }
                std::fs::rename(&a, &here)?;
            }
        }
        // The directories writing made, emptied above, deepest first.
        let mut made = made;
        made.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
        for d in &made {
            let _ = std::fs::remove_dir(root.join(d));
        }
    }
    end(root, &paths)?;
    Ok(undone)
}

/// The change recorded by `begin` done with: what is aside, the last
/// commit's or put back by `recover`, taken out, and the record.
fn end(root: &Path, paths: &[String]) -> Result<()> {
    for (i, p) in paths.iter().enumerate() {
        if let Some(a) = aside_of(root, i, p) {
            let _ = std::fs::remove_file(a);
        }
    }
    let _ = std::fs::remove_dir_all(root.join(".abo/aside"));
    std::fs::remove_file(changing(root)?)?;
    Ok(())
}
