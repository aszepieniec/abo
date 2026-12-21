//! The books on disk, read and changed through the model (MODEL.md): a
//! change is an `Op`, applied by `model::apply`, written as `render` writes
//! it, and committed with the line of the log that says what made it.

use crate::mend::{listed, Problem};
use crate::model::{self, Books, Files, Violation};
use crate::making::{Change, Plan, Who, Work};
use crate::repo::{self, Stamp};
use anyhow::{bail, Context as _, Result};
use sha2::{Digest as _, Sha256};
use std::path::{Path, PathBuf};

/// Who wrote a comment, and when: its line of the log's writer (§2.10).
pub use crate::model::Writer as Written;

#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
    /// The state: the replay of the log (MODEL.md §5.4).
    pub books: Books,
    /// What is wrong in the books, each at its file and line (MODEL.md §8).
    pub problems: Vec<Problem>,
    /// The log as it reads, and what each line did.
    log: Log,
    /// The commit these books were read from. Whether it is the books' last
    /// is asked of git, as a change is made (`Store::last`).
    at: String,
    /// The files that commit holds.
    pub(crate) held: crate::files::Held,
    /// Why abo makes no change in these books as they are set up, or as
    /// they stand to their home, if so; with its mend (MODEL.md §8).
    pub(crate) apart: Option<Problem>,
    /// Whether the first of `problems` is one the next change mends of
    /// itself: the books behind their home, or a change that waits.
    pub behind: bool,
    told: Option<crate::home::Told>,
    did: Vec<String>,
    /// What to warn of in the PDF the last change made.
    pub(crate) warned: Vec<String>,
}

/// The log, read: its text, as the books' commit holds it, what each line
/// read did, the state before its last line, and why abo makes no change, if
/// it makes none (MODEL.md §8).
#[derive(Clone, Debug, Default)]
struct Log {
    text: String,
    whats: Vec<String>,
    before: Option<serde_json::Value>,
    broken: Option<Problem>,
}

impl Log {
    /// The books before the last line; none where that opened them.
    fn before(&self) -> Result<Option<Books>> {
        self.before.as_ref().map(model::object::books).transpose().map_err(anyhow::Error::msg)
    }
}

thread_local! {
    /// The books a command is tried on (MODEL.md §5.7): opened in place of
    /// those on disk, and changed in memory alone.
    static TRIED: std::cell::RefCell<Option<Store>> = const { std::cell::RefCell::new(None) };
}

/// Whether what runs is only tried: nothing is written, and nothing said.
pub(crate) fn trying() -> bool {
    TRIED.with(|t| t.borrow().is_some())
}

/// `f` on books `s`, in memory: what it changes is gone when it is done.
pub(crate) fn on_trial<T>(s: Store, f: impl FnOnce() -> T) -> T {
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            TRIED.with(|t| *t.borrow_mut() = None);
        }
    }
    TRIED.with(|t| *t.borrow_mut() = Some(s));
    let _done = Done;
    f()
}

/// A change made (`Store::make`).
pub struct Made {
    /// Its commit; none where it changes nothing the books say.
    pub commit: Option<String>,
    /// What its words asked for, in turn.
    pub ops: Vec<model::Op>,
}

/// A change the rules refuse, with the rules it would break.
#[derive(Debug)]
pub struct Refused(pub Vec<Violation>, pub crate::cli::offer::Ways);

impl Refused {
    pub fn of(v: Vec<Violation>) -> Refused {
        Refused(v, Default::default())
    }
}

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
        write!(f, "git has no name and email to put on commits: give --git-name and --git-email, or give git its user.name and user.email")
    }
}

impl std::error::Error for NoIdentity {}

/// The books, in a state no change is made in: a change not committed in
/// their files, a log that does not read, problems they hold, files that
/// cannot be read. Its text is for whoever keeps the files; a page says it
/// otherwise, to whoever keeps the books, from what kind it is.
#[derive(Debug)]
pub struct Amiss {
    pub kind: AmissKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AmissKind {
    /// Problems the books hold, which this change does not mend: abo's
    /// files not as it writes them among them, which `abo restore` mends.
    Problems,
    /// Books that cannot be read at all: no log, or none that opens them.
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

fn amiss(kind: AmissKind, text: impl ToString) -> anyhow::Error {
    anyhow::Error::new(Amiss { kind, text: text.to_string() })
}

/// The id of the change being made: the form's that gives it, else drawn.
pub(crate) fn change_id() -> Result<String> {
    match repo::GIVEN.try_with(|g| g.id.clone()) {
        Ok(id) if !id.is_empty() => Ok(id),
        _ => crate::log::drawn().context("no id could be drawn for the change"),
    }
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

/// The hand journal, the person's own (MODEL.md §2.11): none of abo's files.
pub const HAND: &str = "journal/hand.journal";

/// Whether `rel` is a text file of abo's that `render` may write: the
/// settings, the partners, a journal but the hand journal, an index, an
/// invoice's `.json`, an agreement (MODEL.md §7.1).
pub fn rendered(rel: &str) -> bool {
    ["abo.toml", "partners.toml", "bills/index", "contracts/index", "invoices/index"].contains(&rel)
        || (rel.starts_with("journal/") && rel != HAND && !rel["journal/".len()..].contains('/'))
        || (rel.starts_with("invoices/") && rel.ends_with(".json") && rel.matches('/').count() == 2)
        || rel.strip_prefix("contracts/").is_some_and(|r| !r.contains('/') && r.ends_with(".toml"))
}

/// The text files of abo's that `render` may write, as they are under
/// `root`: any of `rendered`'s there, whatever `render` writes now. A file
/// that is no text is read as what text it holds.
pub fn text_files(root: &Path) -> Result<Files> {
    let mut f = Files::new();
    let mut add = |rel: String| -> Result<()> {
        if !std::fs::symlink_metadata(root.join(&rel)).is_ok_and(|m| m.is_file()) {
            return Ok(());
        }
        let bytes = std::fs::read(root.join(&rel)).with_context(|| rel.clone())?;
        f.insert(rel, String::from_utf8_lossy(&bytes).into_owned());
        Ok(())
    };
    let list = |dir: &str| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    for rel in ["abo.toml", "partners.toml", "bills/index", "contracts/index", "invoices/index"] {
        add(rel.into())?;
    }
    for name in list("journal") {
        let rel = format!("journal/{name}");
        if rendered(&rel) {
            add(rel)?;
        }
    }
    for year in list("invoices") {
        for name in list(&format!("invoices/{year}")).into_iter().filter(|n| n.ends_with(".json")) {
            add(format!("invoices/{year}/{name}"))?;
        }
    }
    for name in list("contracts").into_iter().filter(|n| n.ends_with(".toml")) {
        add(format!("contracts/{name}"))?;
    }
    Ok(f)
}

/// The paths of abo's files git is asked of: the log, what
/// `render` writes, the documents and PDFs (MODEL.md §7.1).
pub(crate) const OURS: [&str; 7] = ["abo.log", "abo.toml", "partners.toml", "journal", "invoices", "bills", "contracts"];

/// The state kept in `.abo/`, keyed by the log it is the replay of
/// (MODEL.md §5.4): working state, never committed.
#[derive(serde::Serialize, serde::Deserialize)]
struct Cached {
    /// The SHA-256 of the log's first `len` bytes, which it replays.
    key: String,
    len: usize,
    /// Its lines.
    lines: usize,
    /// The state, and the one before its last line, as `object::obj` writes
    /// them: the same whichever abo wrote it.
    now: serde_json::Value,
    before: Option<serde_json::Value>,
    whats: Vec<String>,
}

const CACHE: &str = ".abo/state.json";

/// The log `text` of the books at `root` replayed: from the state kept in
/// `.abo/` where that replays a part of it, which is kept anew.
fn replayed(root: &Path, text: &str) -> std::result::Result<crate::log::Replayed, String> {
    let cached: Option<Cached> = std::fs::read(root.join(CACHE)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let from = cached.filter(|c| text.len() >= c.len && text.is_char_boundary(c.len) && sha256(text[..c.len].as_bytes()) == c.key && c.lines > 0);
    let (lines, stopped) = crate::log::read(text);
    let kept = from.as_ref().map_or(0, |c| c.lines);
    let mut r = match from.filter(|c| c.lines <= lines.len() && c.whats.len() == c.lines) {
        Some(c) => crate::log::Replayed::on(&lines, c.now, c.lines, c.before, c.whats)?,
        None => crate::log::Replayed::of(text)?,
    };
    if r.stopped.is_none() {
        r.stopped = stopped;
    }
    // Kept for the next command: the part of the log read, where it is
    // more than the state kept already.
    if kept != r.read {
        let len: usize = text.split_inclusive('\n').take(r.read).map(str::len).sum();
        let keep = Cached { key: sha256(text[..len].as_bytes()), len, lines: r.read, now: r.now.clone(), before: r.before.clone(), whats: r.whats.clone() };
        if let Ok(json) = serde_json::to_vec(&keep) {
            // Ignored: without the cache the log is replayed whole.
            let _ = std::fs::create_dir_all(root.join(".abo")).and_then(|()| write_whole(&root.join(CACHE), &json, false));
        }
    }
    Ok(r)
}

/// The bytes of `rel`, a file whose hash the state holds, `hash`, as commit
/// `at` holds them.
pub(crate) fn bytes_of(root: &Path, at: &str, rel: &str, hash: &str) -> Option<Vec<u8>> {
    repo::git_bytes(root, &format!("{at}:{rel}")).ok().filter(|b| sha256(b) == hash)
}

/// The log at `rev`, as its tree holds it.
pub(crate) fn log_at(root: &Path, rev: &str) -> Option<String> {
    // HEAD by its commit, whose log is the same all through a command.
    let head = (rev == "HEAD").then(|| repo::head(root)).filter(|h| !h.is_empty());
    repo::git_bytes(root, &format!("{}:{}", head.as_deref().unwrap_or(rev), crate::log::PATH)).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Whether a commit whose message is `msg` and whose log is `log` is abo's:
/// its message holds, as a line of its own, the command of the log's last
/// line, and the log holds its chain, as abo commits no other (MODEL.md §8).
fn holds_last(msg: &str, log: &str) -> bool {
    let (lines, stopped) = crate::log::read(log);
    stopped.is_none() && lines.last().is_some_and(|l| msg.lines().any(|m| m == l.command))
}

/// Whether `p`, a path from the books' root, is one of abo's files.
pub(crate) fn ours(p: &str) -> bool {
    OURS.iter().any(|o| p == *o || p.starts_with(&format!("{o}/")))
}

/// Whether commit `c` is abo's (MODEL.md §5.4).
pub(crate) fn is_abos(root: &Path, c: &str) -> bool {
    let msg = repo::git_in(root, &["log", "-1", "--format=%B", c]).unwrap_or_default();
    log_at(root, c).is_some_and(|l| holds_last(&msg, &l))
}

/// The last commit of abo's from `rev` back, along first parents, and its log.
fn walk(root: &Path, rev: &str) -> Option<(String, String)> {
    let out = repo::git_in(root, &["log", "--first-parent", "-z", "--format=%H%x01%B", rev, "--"]).ok()?;
    for rec in out.split('\0') {
        let Some((h, msg)) = rec.split_once('\x01') else { continue };
        let h = h.trim();
        if let Some(l) = log_at(root, h).filter(|l| holds_last(msg, l)) {
            return Some((h.to_string(), l));
        }
    }
    None
}

/// Whether abo.toml, in commit `at`, holds the log's key, as books with a log
/// do (MODEL.md §9).
fn keyed(root: &Path, at: &str) -> bool {
    repo::git_bytes(root, &format!("{at}:abo.toml")).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(|l| l.trim_start().starts_with("log =")))
}

/// The log of the last commit of abo's from `rev` back, if any.
pub(crate) fn abos_log(root: &Path, rev: &str) -> Option<String> {
    walk(root, rev).map(|(_, l)| l)
}

/// The last commit of abo's from `rev` back, if any.
pub(crate) fn abos_commit(root: &Path, rev: &str) -> Option<String> {
    walk(root, rev).map(|(h, _)| h)
}

/// Whether the log at `rev` is that of the last commit of abo's from it back.
pub(crate) fn abos_last(root: &Path, rev: &str) -> bool {
    walk(root, rev).is_some_and(|(_, l)| log_at(root, rev).as_deref() == Some(l.as_str()))
}

impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
        if let Some(s) = TRIED.with(|t| t.borrow().clone()) {
            return Ok(s);
        }
        if !dir.is_dir() {
            bail!("there is no directory {}: --dir names the directory of the books", dir.display());
        }
        let root = repo::books_root(dir)?.with_context(|| {
            format!("there are no books here: no abo.toml in {} or any directory above it. Run abo in the directory of your books, or give it with --dir; `abo init` opens new ones", dir.display())
        })?;
        repo::no_links(&root)?;
        // Everything the books say is read from this commit, and nothing of
        // it from a file on disk (MODEL.md §8).
        let base = crate::files::base(&root)?;
        let path = crate::log::PATH;
        let Some(text) = log_at(&root, &base.at) else {
            return Err(amiss(AmissKind::Unreadable, match keyed(&root, &base.at) {
                false => "these books have no log, abo.log: an abo before the log kept them, and this one does not read them (MODEL §9)".to_string(),
                true => format!("{path} is in no commit of abo's: take the history of a copy that holds the books"),
            }));
        };
        if let Some(e) = crate::log::read(&text).1 {
            return Err(amiss(AmissKind::Unreadable, format!("{path} does not read as commit {} holds it: {e}. Take the history of a copy that holds the books", &base.at[..7])));
        }
        let held = std::sync::Arc::new(crate::files::tree(&root, &base.at)?);
        let mut problems: Vec<Problem> = base.apart.iter().cloned().collect();
        let r = replayed(&root, &text).map_err(|e| amiss(AmissKind::Unreadable, format!("the books cannot be read:\n  {e}")))?;
        let mut broken = r.stopped.as_ref().map(|e| {
            // In its chain, as abo's commits hold it, and not read: a newer
            // abo's (§7.5).
            Problem::new(format!("{e}; a newer abo may have written it: update abo, as this one changes nothing until then"))
        });
        problems.extend(broken.clone());
        let books = r.books;
        // The state's own problems, each where the files say it.
        let rendered = model::render(&books);
        let violations = model::check(&books);
        problems.extend(violations.iter().map(|v| Problem::new(place(&rendered, &v.of).map_or_else(|| v.to_string(), |at| format!("{at}: {v}"))).of(v)));
        // Each document and PDF as the hash the state holds says.
        for p in documents(&root, &books, &base.at, &held)? {
            problems.push(p.clone());
            broken.get_or_insert(p);
        }
        let log = Log { text, whats: r.whats, before: r.before, broken };
        Ok(Store { root, books, problems, log, apart: base.apart, at: base.at, held, behind: false, told: None, did: vec![], warned: vec![] })
    }

    /// The books as their home was found before they were read
    /// (`making::pull`, `home::compared`): not reached, or taking no change of theirs, said first
    /// of what is wrong.
    pub fn found(mut self, pulled: Option<crate::home::Pulled>) -> Store {
        match pulled {
            Some(crate::home::Pulled::Apart(why)) => {
                match self.apart.is_some() {
                    true => self.problems[0] = why.clone(),
                    false => self.problems.insert(0, why.clone()),
                }
                self.apart = Some(why);
            }
            Some(crate::home::Pulled::Behind(why)) => {
                self.behind = true;
                self.problems.insert(0, why);
            }
            Some(crate::home::Pulled::Settled(told)) => self.told = Some(told),
            None => {}
        }
        self
    }

    /// What became of a change whose answer their home was not heard to give.
    pub fn taken(&self) -> Option<&crate::home::Told> {
        self.told.as_ref()
    }

    /// The entries of the hand journal, each with what abo says of it: the
    /// command that books it, or that abo's books hold it already
    /// (MODEL.md §2.11). No problem of the books.
    pub fn hand(&self) -> std::result::Result<Vec<crate::hand::Entry>, String> {
        crate::hand::read(&self.root, &self.books)
    }

    /// What each line of the log did, as its commit's subject said it.
    pub fn whats(&self) -> &[String] {
        &self.log.whats
    }

    /// Why abo makes no change in these books as they are set up, or as
    /// they stand to their home, if so: said with its mend.
    pub fn apart(&self) -> Option<&Problem> {
        self.apart.as_ref()
    }

    /// What in the files on disk is not as the books have it: nothing the
    /// books say, and no problem of theirs (MODEL.md §8).
    pub fn notes_on_disk(&self) -> Vec<Problem> {
        crate::files::base(&self.root).map(|b| crate::files::notes(&self.root, &b, &self.held)).unwrap_or_default()
    }

    /// Whether the books may be changed: not while the log, or a document,
    /// is not whole. Problems the state holds do not stop a change; one it
    /// would bring does (`apply`).
    pub fn changeable(&self) -> Result<()> {
        match &self.log.broken {
            Some(why) => Err(amiss(AmissKind::Problems, why)),
            None => Ok(()),
        }
    }

    /// `abo restore`: the files on disk written out of the books again, and
    /// the books' branch where abo left it. It makes no commit, and changes
    /// nothing the books say. What it wrote, and what there is to say.
    pub fn restore(&mut self) -> Result<Vec<String>> {
        let was = self.at();
        let base = self.home()?;
        let mut said: Vec<String> = crate::making::brought(&self.root, &was).into_iter().collect();
        if base.own {
            said.extend(crate::files::moved(&self.root, &base, &base.at, "abo: the branch put back")?);
        }
        let p = crate::files::print(&self.root, &base.at, &[&base.at, &base.refs.2]);
        said.extend(p.did);
        said.extend(p.said);
        *self = Store::open(&self.root)?;
        Ok(said)
    }

    /// The books on their home's last commit, a change that waits made
    /// first, for what is no change of the log's: files written again, a
    /// file of books taken in (MODEL.md §5.6, §8).
    pub(crate) fn home(&mut self) -> Result<crate::files::Base> {
        crate::files::changed_here(&self.root)?;
        crate::making::before_this(&self.root, "")?;
        match self.last()? {
            Some(base) => Ok(base),
            None => {
                *self = Store::open(&self.root)?;
                self.last()?.context("the books changed as they were read; run it again")
            }
        }
    }

    /// The books' commit as git has it now, where these books are read from
    /// it; none where they are of another, a page's shown earlier say. The
    /// one way to what moves the books, `Base`, from books read.
    pub(crate) fn last(&self) -> Result<Option<crate::files::Base>> {
        let base = crate::files::changed_here(&self.root)?;
        Ok((base.at == self.at).then_some(base))
    }

    /// A change as `make` would make it, on the books on trial.
    pub(crate) fn tried(&mut self, p: Plan) -> Option<String> {
        self.log.whats.push(p.whats.join("; "));
        self.log.before = Some(model::object::obj(&std::mem::replace(&mut self.books, p.after)));
        self.did = p.whats;
        TRIED.with(|t| *t.borrow_mut() = Some(self.clone()));
        Some(String::new())
    }

    /// What each operation of the last change made did, in turn.
    pub fn did(&self) -> &[String] {
        &self.did
    }

    /// What the change of the log's line `n` (from 1) is answered with, on the
    /// command line and as a page's notice alike (G-W7): worked out from the
    /// log alone, so it is the same whenever it is asked. A line that asks for
    /// no operation this abo reads is said as its subject says it.
    pub fn answered(&self, n: usize) -> Option<String> {
        let what = self.log.whats.get(n.checked_sub(1)?)?;
        if let Some(undone) = crate::command::undid(what) {
            return Some(format!("{undone}."));
        }
        let of = || {
            let (lines, _) = crate::log::read(&self.log.text);
            let l = lines.get(n - 1)?;
            let (was, now) = match n == self.log.whats.len() {
                true => (model::object::books(self.log.before.as_ref()?).ok()?, self.books.clone()),
                // ponytail: the log read twice from its start, for a notice of a change that is not the last.
                false => {
                    let to = |k: usize| crate::log::Replayed::on(&lines[..k], serde_json::json!({}), 0, None, vec![]).ok().filter(|r| r.read == k).map(|r| r.books);
                    (to(n - 1)?, to(n)?)
                }
            };
            let ops = crate::command::ops(&l.argv()?, &was, Some(l.file.as_str()).filter(|f| !f.is_empty())).ok()?;
            crate::cli::run::answer(&was, &now, &ops, what)
        };
        Some(of().unwrap_or_else(|| format!("{}.", crate::command::made(what))))
    }

    pub fn warned(&self) -> &[String] {
        &self.warned
    }

    /// How many entries the books held before the last change made.
    pub fn entries_before(&self) -> usize {
        self.log.before.as_ref().and_then(|b| b["ids"].as_u64()).unwrap_or_default() as usize
    }

    /// The commit these books were read from, or left at by abo's change.
    pub fn at(&self) -> String {
        self.at.clone()
    }

    pub(crate) fn log_text(&self) -> &str {
        &self.log.text
    }

    /// The line of the log, from 0, that holds the change `id`.
    pub(crate) fn line_of(&self, id: &str) -> Option<usize> {
        self.log.text.lines().position(|l| crate::log::Line::read(l).is_some_and(|l| l.id == id))
    }

    /// These books as they were at commit `c`: the state and the log it
    /// holds, for a change given on them (MODEL.md §5.6). What is wrong in
    /// them is said as they are now.
    pub fn as_of(&self, c: &str) -> Result<Store> {
        let c = repo::git_in(&self.root, &["rev-parse", "--verify", "-q", &format!("{c}^{{commit}}")]).map(|h| h.trim().to_string()).with_context(|| format!("the books hold no commit {c}"))?;
        if c == self.at() {
            return Ok(self.clone());
        }
        let text = log_at(&self.root, &c).filter(|l| self.log.text.starts_with(l.as_str())).with_context(|| format!("the books' log does not extend that of commit {c}"))?;
        let mut s = self.as_read(text)?;
        s.held = std::sync::Arc::new(crate::files::tree(&self.root, &c)?);
        s.at = c;
        Ok(s)
    }

    fn as_read(&self, text: String) -> Result<Store> {
        let r = crate::log::Replayed::of(&text).map_err(anyhow::Error::msg)?;
        if let Some(e) = r.stopped {
            bail!("{e}");
        }
        let mut s = self.clone();
        s.books = r.books;
        s.log = Log { text, whats: r.whats, before: r.before, ..s.log };
        Ok(s)
    }

    /// A refusal for violations the books held already, each of them, is
    /// said as theirs, as `mends` says it, not as the change's: a partner
    /// added is not what holds a number too large.
    pub(crate) fn held(&self, v: Vec<model::Violation>) -> anyhow::Error {
        let before = model::check(&self.books);
        if !v.is_empty() && v.iter().all(|x| before.iter().any(|b| b.code == x.code && b.what == x.what)) {
            if let Err(e) = self.mends(&self.books) {
                return e;
            }
        }
        Refused::of(v).into()
    }

    /// While the books break a rule, a change is made only if it mends one
    /// and brings none (`apply` refuses what it would bring): nothing is
    /// booked on top of books that do not hold together (§8, kind 4).
    pub fn mends(&self, n: &Books) -> Result<()> {
        let held = model::check(&self.books);
        if !held.is_empty() && model::check(n).len() >= held.len() {
            let these: Vec<Problem> = self.problems.iter().filter(|p| p.of.is_some()).cloned().collect();
            return Err(amiss(
                AmissKind::Problems,
                format!(
                    "the books hold {} that this change does not mend, and abo adds nothing to them until they are mended:\n  {}\n`abo check` says how each is mended",
                    if held.len() == 1 { "a problem" } else { "problems" },
                    listed(&these, "\n  ")
                ),
            ));
        }
        Ok(())
    }

    /// `p` committed, with its line of the log, by `who`, as the change `id`.
    /// Every file of abo's is whole in the commit, as `render` writes it: one
    /// an abo before wrote otherwise is written again with the change.
    pub(crate) fn write(&mut self, p: Plan, id: &str, who: &Who) -> Result<Option<String>> {
        let Plan { after: mut n, argv, file, whats, puts: also, gone: removed, exec } = p;
        let Who { stamp, user } = who;
        // Made on the books' last commit alone, whatever these are of.
        let Some(base) = self.last()? else { return Err(crate::home::NotTaken::Moved.into()) };
        // A comment added is signed with the line's writer (MODEL.md §2.10).
        for (_, c) in n.comments.iter_mut().filter(|(id, c)| c.by.is_none() && !self.books.comments.contains_key(id)) {
            c.by = Some(Written { name: stamp.name.clone(), email: stamp.email.clone(), user: user.clone(), time: stamp.time, tz: stamp.tz.clone() });
        }
        let mine = |gone: &String| !ours(gone);
        crate::files::committed(&self.root, &self.held, also.iter().map(|(p, b)| (p, Some(b))).chain(removed.iter().filter(|p| mine(p)).map(|p| (p, None))))?;
        // The commit's subject says all it did.
        let subject = crate::log::joined(&whats);
        let new = model::render(&n);
        let names: Vec<String> = self.held.keys().filter(|p| rendered(p)).cloned().collect();
        let old: std::collections::BTreeMap<String, Vec<u8>> = names.iter().cloned().zip(if names.is_empty() { vec![] } else { crate::corporate::blobs(&self.root, &self.at, &names)? }).collect();
        let gone: Vec<String> = names.into_iter().filter(|k| !new.contains_key(k)).chain(removed).collect();
        // Its line of the log, from the command its message holds: the one
        // value both are written from (MODEL.md §5.4).
        // With what it came to, which is what the books are read from.
        let was = model::object::obj(&self.books);
        let result = model::object::diff(&was, &model::object::obj(&n));
        let mut read = was.clone();
        model::object::patch(&mut read, &result);
        if model::object::books(&read).as_ref() != Ok(&n) {
            bail!("the result the log would hold gives other books than this change, and nothing is made; this is a bug in abo: {result}");
        }
        let log = crate::log::appended(&self.log.text, stamp, user.as_deref(), id, &crate::log::Did { argv: &argv, file: file.as_deref(), what: &subject, result: &result }).map_err(anyhow::Error::msg)?;
        let mut puts: Vec<(String, Vec<u8>)> = new.into_iter().filter(|(k, v)| old.get(k).map(Vec::as_slice) != Some(v.as_bytes())).map(|(k, v)| (k, v.into_bytes())).collect();
        puts.extend(also);
        puts.push((crate::log::PATH.into(), log.clone().into_bytes()));
        let msg = message(&subject, &argv, user.as_deref());
        let Some(commit) = crate::files::commit(&self.root, &base, &self.held, stamp, &crate::files::Made { puts: &puts, gone: &gone, exec: &exec, msg: &msg })? else { return Ok(None) };
        // Of each version it gave an agreement, what stays under another.
        for (a, x) in &n.agreements {
            let had = self.books.agreements.get(a).map_or(x.versions.len(), |x| x.versions.len());
            (had + 1..=x.versions.len()).filter_map(|v| crate::views::stays(&n, a, v)).for_each(note);
        }
        // A period closed over documents no bill books yet: closed all the
        // same, and they are named (MODEL.md §5.2).
        if let Some(c) = n.config.company.closed_through.filter(|c| self.books.config.company.closed_through.is_none_or(|b| b < *c)) {
            let waiting = crate::views::waiting_through(&n, c);
            if !waiting.is_empty() {
                note(format!("filed in the period now closed, and booked by no bill: {}. A bill dated in it is booked no more; a document is taken out still, and filed again on an open day", waiting.join(", ")));
            }
        }
        self.log.before = Some(was);
        self.books = n;
        self.log.text = log;
        self.log.whats.push(subject);
        self.did = whats;
        self.at = commit.clone();
        // It is made: git failing after it is no failure of it.
        if let Ok(held) = crate::files::tree(&self.root, &commit) {
            self.held = std::sync::Arc::new(held);
        }
        Ok(Some(repo::git_in(&self.root, &["rev-parse", "--short", &commit]).map_or_else(|_| commit[..7].to_string(), |s| s.trim().to_string())))
    }



    /// Why the last change cannot be taken back, if it cannot: `undo`
    /// refuses for it, and a page offers Undo only where there is nothing.
    /// Undo is defined while the books' last commit appended the log's last
    /// line (MODEL.md §5.3).
    pub fn undo_refused(&self) -> Result<Option<Problem>> {
        if let Some(why) = &self.log.broken {
            return Ok(Some(why.clone()));
        }
        let (at, c) = (&self.at, &self.at[..7]);
        let Ok(was) = repo::git_in(&self.root, &["rev-parse", "--verify", "-q", &format!("{at}~1")]) else {
            return Ok(Some(Problem::new("the last change opened the books; there is nothing before it to go back to")));
        };
        let was = log_at(&self.root, was.trim()).unwrap_or_default();
        if !self.log.text.strip_prefix(was.as_str()).is_some_and(|l| l.lines().count() == 1) {
            return Ok(Some(Problem::new(format!("the last commit, {c}, is not a change abo made, and `abo undo` takes back only abo's own last change. Yours is taken back with git as you see fit; what abo booked, as any entry, by `abo revert`"))));
        }
        // What the model's undo refuses: an issued invoice taken back.
        let Some(before) = self.log.before()? else { return Ok(Some(Problem::new("the last line of the log has nothing before it to go back to"))) };
        Ok(model::undo(&self.books, &before).err().map(Problem::new))
    }

    /// The PDF of invoice or credit note `id`, if the books have it.
    pub fn pdf(&self, id: model::EntryId) -> Option<Vec<u8>> {
        repo::git_bytes(&self.root, &format!("{}:{}", self.at, self.pdf_path(id)?)).ok()
    }

    /// Where that is: of an invoice written elsewhere, or its credit note,
    /// the PDF filed with it.
    fn pdf_path(&self, id: model::EntryId) -> Option<String> {
        Some(match self.books.documents.iter().find(|(_, d)| d.invoice() == Some(id)) {
            Some((hash, d)) => d.path(hash),
            None => model::invoice_path(&self.books.number_text(id)?, "pdf"),
        })
    }

    /// Whether the books have that PDF, without reading it.
    pub fn has_pdf(&self, id: model::EntryId) -> bool {
        self.pdf_path(id).is_some_and(|p| self.held.contains_key(&p))
    }

    /// A filed document's bytes, by the path it is filed at: only a document
    /// the books name, never another file.
    pub fn document(&self, path: &str) -> Option<Vec<u8>> {
        self.books.documents.iter().any(|(h, d)| d.path(h) == path).then(|| repo::git_bytes(&self.root, &format!("{}:{path}", self.at)).ok()).flatten()
    }

    /// Who wrote each comment and when, from the line of the log that added
    /// it (MODEL.md §2.10): none for an opening's comment that says none.
    pub fn written(&self) -> Result<std::collections::BTreeMap<usize, Written>> {
        Ok(self.books.comments.iter().filter_map(|(id, c)| Some((*id, c.by.clone()?))).collect())
    }

    pub fn diff(&self, commit: &str) -> Result<String> {
        let stat = repo::git_in(&self.root, &["show", "--format=%s%n", "--stat", commit, "--"])?;
        let patch = repo::git_in(&self.root, &["show", "--format=", "--patch", commit, "--", ".", ":(exclude)bills/*/*", ":(exclude)contracts/*/*", ":(exclude)invoices/*/*.pdf"])?;
        Ok(format!("{stat}{patch}"))
    }

    /// Take back the last change: only while it is abo's last, and the files
    /// are as it left them. Undo of an undo is redo. It names the change it
    /// takes back, so that it takes back no other (MODEL.md §5.3, §5.6).
    pub fn undo(&mut self) -> Result<String> {
        self.fresh()?;
        let last = self.log.text.lines().last().and_then(crate::log::Line::read).context("the log holds no change to take back")?;
        self.undo_of(&last.id)
    }

    /// Take back the change of this name, while it is the last.
    pub fn undo_of(&mut self, name: &str) -> Result<String> {
        self.fresh()?;
        let commit = self.make_change(Change::new(Work::Undo(name.into()), vec![])?)?.context("the undo changed nothing; this is a bug in abo")?;
        Ok(commit)
    }

    /// The undo of the change `name`, worked out: abo's files from the state
    /// it gives; every other file the change wrote, as the commit before it
    /// holds it.
    pub(crate) fn plan_undo(&self, name: &str) -> Result<Plan> {
        let refused_for = |why: String, of: model::Subject| anyhow::Error::from(Refused::of(vec![Violation { of, ..Violation::new("OP", why) }]));
        let refused = |why: String| refused_for(why, model::Subject::None);
        let instead = |words: &[&str]| model::Subject::Do(vec![words.iter().map(|w| w.to_string()).collect()]);
        let last = self.log.text.lines().last().and_then(crate::log::Line::read).context("the log holds no change to take back")?;
        if last.id != name {
            let what = self.log.whats.last().cloned().unwrap_or_default();
            return Err(refused_for(format!("the change to take back is not the last one, which is now \"{what}\", by {} <{}>: an undo takes back the last change alone, and nothing is undone", last.name, last.email), instead(&["undo"])));
        }
        // An invoice issued is cancelled, whatever else holds the undo up.
        let issued = self.books.number_text(self.books.entries.len()).filter(|_| self.books.entries.last().is_some_and(|e| e.kind.issued().is_some()));
        let after = self.log.before()?.map(|b| model::undo(&self.books, &b)).transpose().map_err(|why| refused_for(why, issued.map_or(model::Subject::None, |n| instead(&["credit", &n]))))?;
        // Of these books as they were, where it was made before: made, it
        // was not refused.
        let at = self.at();
        if at == crate::files::at(&self.root) {
            if let Some(why) = self.undo_refused()? {
                return Err(refused(why.to_string()));
            }
        }
        let after = after.context("the last line of the log has nothing before it to go back to")?;
        let was = format!("{at}~1");
        let touched: Vec<String> = repo::git_in(&self.root, &["diff-tree", "--no-commit-id", "--name-only", "-z", "-r", &at])?.split('\0').filter(|p| !p.is_empty()).map(String::from).collect();
        let (new, old) = (model::render(&after), model::render(&self.books));
        let (mut puts, mut gone, mut exec) = (vec![], vec![], vec![]);
        for p in touched.iter().filter(|p| !new.contains_key(*p) && !old.contains_key(*p) && *p != crate::log::PATH) {
            match repo::git_bytes(&self.root, &format!("{was}:{p}")) {
                Ok(b) => {
                    puts.push((p.clone(), b));
                    if repo::git_in(&self.root, &["--literal-pathspecs", "ls-tree", &was, "--", p])?.starts_with("100755") {
                        exec.push(p.clone());
                    }
                }
                Err(_) => gone.push(p.clone()),
            }
        }
        let whats = vec![crate::log::undone(self.log.whats.last().map(String::as_str).unwrap_or_default())];
        Ok(Plan { after, argv: vec!["undo".into(), name.into()], file: None, whats, puts, gone, exec })
    }

    /// The log's lines, oldest first, each as JSON: its number, when, who,
    /// the gateway's user, the command's words, and what it did.
    pub fn lines(&self) -> Vec<serde_json::Value> {
        let (lines, _) = crate::log::read(&self.log.text);
        lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                serde_json::json!({
                    "line": i + 1,
                    "at": l.date,
                    "who": l.name,
                    "email": l.email,
                    "user": l.user,
                    "argv": l.argv().unwrap_or_default(),
                    "what": self.log.whats.get(i).cloned().unwrap_or_default(),
                    "file": l.file,
                })
            })
            .collect()
    }

    /// The commit that appended each of the log's lines `from` to `to`
    /// (from 1), as `git blame` finds it: its short hash.
    pub fn commits(&self, from: usize, to: usize) -> Vec<String> {
        if from == 0 || to < from {
            return vec![];
        }
        let out = repo::git_in(&self.root, &["blame", "--porcelain", "-L", &format!("{from},{to}"), &self.at, "--", crate::log::PATH]).unwrap_or_default();
        // A line's header: its commit, its line in that commit, its line now.
        let mut by: std::collections::BTreeMap<usize, String> = Default::default();
        for l in out.lines() {
            let w: Vec<&str> = l.split(' ').collect();
            if w.len() >= 3 && w[0].len() == 40 && w[0].bytes().all(|b| b.is_ascii_hexdigit()) {
                if let Ok(n) = w[2].parse::<usize>() {
                    by.insert(n, w[0][..7].to_string());
                }
            }
        }
        (from..=to).map(|n| by.get(&n).cloned().unwrap_or_default()).collect()
    }
}

/// Each hash the state `m` holds of a file beside it, with its path: every
/// document, and every PDF abo issued.
fn hashed(m: &Books) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = m.documents.iter().map(|(h, d)| (d.path(h), h.clone())).collect();
    for id in 1..=m.entries.len() {
        if let (Some(n), model::Kind::Debt(model::Debt::Issued { pdf, .. }) | model::Kind::Reversal { paper: Some(model::Paper::Issued { pdf, .. }), .. }) = (m.number_text(id), &m.entries[id - 1].kind) {
            v.push((model::invoice_path(&n, "pdf"), pdf.clone()));
        }
    }
    v
}

/// What is wrong with the files beside the state (MODEL.md §8): one the
/// books' commit does not hold, or not as its hash says.
fn documents(root: &Path, m: &Books, at: &str, held: &crate::files::Tree) -> Result<Vec<Problem>> {
    // Those found whole before, by git's name for the bytes and their hash.
    let known = root.join(".abo/whole");
    let mut whole = std::fs::read_to_string(&known).unwrap_or_default();
    let seen: std::collections::HashSet<String> = whole.lines().map(String::from).collect();
    let (mut problems, mut unread) = (vec![], vec![]);
    for (rel, hash) in hashed(m) {
        match held.get(&rel) {
            Some(b) if seen.contains(&format!("{} {hash}", b.oid)) => {}
            Some(b) => unread.push((rel, hash, b.oid.clone())),
            None => problems.push(Problem::new(format!("{rel}: the books name it, and their commit {} does not hold it: take the history of a copy that does", &at[..7]))),
        }
    }
    let paths: Vec<String> = unread.iter().map(|(p, ..)| p.clone()).collect();
    for ((rel, hash, oid), bytes) in unread.iter().zip(if paths.is_empty() { vec![] } else { crate::corporate::blobs(root, at, &paths)? }) {
        match sha256(&bytes) == *hash {
            true => whole += &format!("{oid} {hash}\n"),
            false => problems.push(Problem::new(format!("{rel}: its hash is not the one the books hold, in their commit {}: take the history of a copy that holds it whole", &at[..7]))),
        }
    }
    if whole.lines().count() > seen.len() {
        // Ignored: without it they are read again.
        let _ = std::fs::create_dir_all(root.join(".abo")).and_then(|()| write_whole(&known, whole.as_bytes(), false));
    }
    Ok(problems)
}

/// How a file's text differs from abo's at line `at` (from 0), the first
/// where they differ, or past the end of the shorter: what each says there.
pub(crate) fn differs(a: &str, b: &str, at: usize) -> String {
    // In backquotes, as typed: a tab or another control character is
    // escaped, so that nothing in the line is unseen.
    let q = |l: &str| format!("`{}`", l.chars().map(|c| if c.is_control() { c.escape_debug().to_string() } else { c.to_string() }).collect::<String>());
    // Split at newlines alone, so that a carriage return shows, as `\r`.
    match (a.split('\n').nth(at).filter(|l| !l.is_empty() || at + 1 < a.split('\n').count()), b.split('\n').nth(at).filter(|l| !l.is_empty() || at + 1 < b.split('\n').count())) {
        (Some(x), Some(y)) => format!(": it says {}, where abo writes {}", q(x), q(y)),
        (Some(x), None) => format!(": {} and what follows it abo does not write", q(x)),
        (None, Some(y)) => format!(": abo writes {} after it", q(y)),
        (None, None) => ": its line endings are not abo's (a newline at the end, or a carriage return)".into(),
    }
}

/// Where in the files `render` writes a violation is: an entry's date
/// line, or the first line that posts to an account, records a statement
/// of it, or names it in abo.toml.
fn place(f: &Files, of: &model::Subject) -> Option<String> {
    use model::Subject;
    let journals = || f.iter().filter(|(k, _)| k.starts_with("journal/") && *k != "journal/accounts.journal" && *k != "journal/main.journal");
    match of {
        Subject::Entry(id) => {
            let tag = format!("    ; id: {id}");
            journals().find_map(|(name, text)| {
                let lines: Vec<&str> = text.lines().collect();
                let at = lines.iter().position(|l| *l == tag)?;
                let start = (0..at).rev().find(|&i| !lines[i].starts_with(' ')).unwrap_or(at);
                Some(format!("{name}:{}", start + 1))
            })
        }
        Subject::Account(a) => journals()
            .find_map(|(name, text)| {
                let i = text.lines().position(|l| l.strip_prefix("    ").and_then(|l| l.strip_prefix(a.as_str())).is_some_and(|rest| rest.starts_with("  ") || rest.is_empty()))?;
                Some(format!("{name}:{}", i + 1))
            })
            .or_else(|| {
                let i = f.get("abo.toml")?.lines().position(|l| l.contains(&format!("\"{a}\"")))?;
                Some(format!("abo.toml:{}", i + 1))
            })
            .or_else(|| {
                let i = f.get("journal/accounts.journal")?.lines().position(|l| l.strip_prefix("account ").is_some_and(|r| r.split("  ;").next() == Some(a.as_str())))?;
                Some(format!("journal/accounts.journal:{}", i + 1))
            }),
        Subject::Mark(a) => {
            let i = f.get("journal/accounts.journal")?.lines().position(|l| l.strip_prefix("account ").and_then(|r| r.strip_prefix(a.as_str())).is_some_and(|r| r.is_empty() || r.starts_with(char::is_whitespace)))?;
            Some(format!("journal/accounts.journal:{}", i + 1))
        }
        Subject::Statement(a, d) => {
            let head = format!("{d} Statement of {a}");
            journals().find_map(|(name, text)| Some(format!("{name}:{}", text.lines().position(|l| l == head)? + 1)))
        }
        _ => None,
    }
}

/// What git is in the middle of in the books, if anything, said with its
/// own two ways out of it.
pub(crate) fn under_way(root: &Path) -> Option<Problem> {
    let git = root.join(repo::git_in(root, &["rev-parse", "--git-dir"]).ok()?.trim());
    let what = if git.join("MERGE_HEAD").exists() {
        "merge"
    } else if git.join("rebase-merge").exists() || git.join("rebase-apply").exists() {
        "rebase"
    } else if git.join("CHERRY_PICK_HEAD").exists() {
        "cherry-pick"
    } else if git.join("REVERT_HEAD").exists() {
        "revert"
    } else {
        return None;
    };
    Some(Problem::new(format!("git is in the middle of a {what}: finish it, or call it off")))
}

pub(crate) fn put(root: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap())?;
    write_whole(&p, bytes, false).with_context(|| rel.to_string())
}

/// Where a file is written before it takes its place: beside it, by a name
/// ending in `~`, which the books' .gitignore names.
pub(crate) fn part_of(to: &Path) -> PathBuf {
    to.with_file_name(format!(".{}.abo-part~", to.file_name().unwrap_or_default().to_string_lossy()))
}

/// Every file abo writes (MODEL.md §5): written beside its place, then
/// renamed into it, so that whoever reads it, whenever abo is stopped, finds
/// the old one whole or the new one whole. `exec`: executable from the first.
pub(crate) fn write_whole(to: &Path, bytes: &[u8], exec: bool) -> std::io::Result<()> {
    // No file, as /dev/stdout: there is nothing to put in its place.
    if to.exists() && !to.is_file() {
        return std::fs::write(to, bytes);
    }
    let part = part_of(to);
    let r = std::fs::write(&part, bytes).and_then(|()| {
        #[cfg(unix)]
        if exec {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
        }
        // Windows has no such mode: nothing to set.
        #[cfg(not(unix))]
        let _ = exec;
        std::fs::rename(&part, to)
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r
}

/// A commit's message: its subject, then the command of each operation it
/// holds, as it would be typed (`command::shell`), to copy into a terminal.
/// Where it holds more than one, each command has a comment before it that
/// says what it did. Subject and comments are put on one line first, so
/// that no text typed into them makes a line of its own.
pub(crate) fn message(subject: &str, argv: &[String], user: Option<&str>) -> String {
    let one = |t: &str| t.replace(['\n', '\r'], " ");
    let mut m = format!("{}\n\n", one(subject));
    m += &format!("{}\n", crate::command::shell(&argv.iter().map(String::as_str).collect::<Vec<_>>()));
    // Whom the gateway says made it, as git's trailers are written: last,
    // after a blank line. The log reads no command in it.
    let on = repo::GIVEN.try_with(|g| g.on.clone()).ok().flatten();
    if user.is_some() || on.is_some() {
        m += "\n";
    }
    if let Some(u) = user {
        m += &format!("Gateway-User: {}\n", one(u));
    }
    // A form's: the books its page showed, on which alone it is made.
    if let Some(c) = on {
        m += &format!("{FORM_ON}: {c}\n");
    }
    m
}

/// The trailer that names the books a form's page showed.
pub(crate) const FORM_ON: &str = "Abo-Form-On";

/// A directory taken out when it goes out of use.
pub(crate) struct Gone(pub PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `name` in the books' git directory, as git finds it: in a worktree's
/// too, where `.git` is a file.
pub(crate) fn in_git(root: &Path, name: &str) -> Option<std::path::PathBuf> {
    let p = repo::git_in(root, &["rev-parse", "--path-format=absolute", "--git-path", name]).ok()?;
    Some(std::path::PathBuf::from(p.trim()))
}

/// hledger's error, as a problem: at the line it names, in the books'
/// terms, `journal/2026.journal:15`, with the reason it gives, the lines of
/// text it shows and its advice on troubleshooting left out.
pub(crate) fn hledger_cannot(e: &str) -> String {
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

/// The log's lines, oldest first, as `Store::lines` reads them: none where
/// the books cannot be read.
pub fn lines(root: &Path) -> Vec<serde_json::Value> {
    Store::open(root).map(|s| s.lines()).unwrap_or_default()
}

thread_local! {
    /// What the last change made on this thread wrote over that a commit
    /// not abo's held (`Store::over`).
    static OVER: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}

/// What is to be said beside what a command or a form did: what became of a
/// change that waited; what a change wrote over that a commit not abo's held;
/// what failed after one was made. Taken once.
pub fn notes() -> Vec<String> {
    OVER.with(|o| std::mem::take(&mut *o.borrow_mut()))
}

pub(crate) fn note(said: String) {
    // Once, however many steps of one command meet it.
    OVER.with(|o| if !o.borrow().contains(&said) { o.borrow_mut().push(said) });
}

thread_local! {
    /// The commit of the change the command given made, once it is made.
    static MADE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The change given is made, as `commit`: nothing after it is its failure
/// (MODEL.md §5).
pub(crate) fn made(commit: &str) {
    if !commit.is_empty() {
        MADE.with(|m| *m.borrow_mut() = Some(commit.into()));
    }
}

/// The commit of the change the command given made, if it made one.
pub(crate) fn was_made() -> Option<String> {
    MADE.with(|m| m.borrow().clone())
}

/// abo's last commit, kept where git keeps a branch, in `.git` alone: HEAD
/// amended, reset or rebased by hand past it, it is kept, and what it gave
/// with it (MODEL.md §5.4).
pub const LAST: &str = "refs/abo/last";

/// A file of abo's in git's directory taken out, with the lock a git killed
/// over it left: abo's alone, and one abo at a time holds the books.
pub(crate) fn cleared(p: &Path) {
    let _ = std::fs::remove_file(p);
    let mut lock = p.as_os_str().to_owned();
    lock.push(".lock");
    let _ = std::fs::remove_file(lock);
}

/// git's index changed by `with`, in a copy of abo's own (the environment it
/// is given), which then takes its place at once. git's lock on it is taken
/// as git takes it, but as a link to abo's copy: left by a kill, `recover`
/// knows it for abo's.
fn staged(root: &Path, with: impl FnOnce(&[(&str, String)]) -> Result<()>) -> Result<()> {
    in_copy(root, true, with)
}

/// `with` run on a copy of git's index, refreshed or changed there, which
/// takes the index's place where `keep`.
pub(crate) fn in_copy(root: &Path, keep: bool, with: impl FnOnce(&[(&str, String)]) -> Result<()>) -> Result<()> {
    let at = |n: &str| in_git(root, n).context("git names no place for its index");
    let (index, mine, lock) = (at("index")?, at("abo-staging")?, at("index.lock")?);
    cleared(&mine);
    if index.exists() {
        std::fs::copy(&index, &mine)?;
        // Its time too: by it git tells which files it has to read again.
        std::fs::File::options().write(true).open(&mine)?.set_modified(std::fs::metadata(&index)?.modified()?)?;
    }
    let r = with(&[("GIT_INDEX_FILE", mine.to_string_lossy().into_owned())]).and_then(|()| {
        if !keep {
            return Ok(());
        }
        std::fs::hard_link(&mine, &lock).with_context(|| format!("another git holds the books' index, or one stopped left {}; where no git is running, take that file out", lock.display()))?;
        std::fs::rename(&lock, &index).context("git's index could not be written")
    });
    cleared(&mine);
    r
}

/// git's index made as commit `at` holds `paths`.
pub(crate) fn indexed(root: &Path, at: &str, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    staged(root, |env| {
        // Taken out first, so that git reads each file again: one whose size
        // is another than its entry says, it takes for changed unread.
        for mut git in [vec!["update-index", "--force-remove", "--"], vec!["--literal-pathspecs", "reset", "-q", at, "--"]] {
            git.extend(paths.iter().map(String::as_str));
            repo::git_env(root, &git, env)?;
        }
        // So that a git that only compares times sees no change in them.
        let _ = repo::git_env(root, &["update-index", "-q", "--refresh"], env);
        Ok(())
    })
}

/// The books `init` opens: the configuration, the accounts it names and a
/// few to start with, its currency of 2 places.
pub fn opening(config: model::Config) -> Books {
    let mut b = Books::new(config);
    b.commodities.insert(b.config.company.currency.clone(), 2);
    let start = ["Assets:Bank", "Assets:Cash", "Assets:Receivable", "Expenses:General", "Income:Sales", "Liabilities:Payable", "Equity:Opening"];
    b.accounts.extend(start.iter().map(|a| a.to_string()));
    b.accounts.extend(b.config_accounts());
    b
}

/// Open new books in `dir`, as `opening`, logged as `argv`.
pub fn init(dir: &Path, config: model::Config, author: Option<(String, String)>, argv: Vec<String>) -> Result<String> {
    let b = opening(config);
    let v = model::check(&b);
    if !v.is_empty() {
        return Err(Refused::of(v).into());
    }
    // In an empty directory, as the web's opening form opens them; else in a new one.
    opened(dir, |dir| {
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
        // The log's first line, which opens the books (MODEL.md §5.4).
        let what = format!("Open the books for {}", b.config.company.name);
        let log = crate::log::appended("", &stamp, repo::user().as_deref(), &change_id()?, &crate::log::Did { argv: &argv, file: None, what: &what, result: &model::object::obj(&b) }).map_err(anyhow::Error::msg)?;
        put(dir, crate::log::PATH, log.as_bytes())?;
        repo::git_in(dir, &["add", "-A"])?;
        // Added though a .gitignore names `*.log`.
        repo::git_in(dir, &["add", "--force", "--", crate::log::PATH])?;
        repo::git_env(dir, &["commit", "-q", "-m", &message(&what, &argv, repo::user().as_deref())], &stamp.env())?;
        // New books are their own home (MODEL.md §8).
        crate::home::own(dir, Some("master"));
        repo::git_in(dir, &["update-ref", LAST, "HEAD"])?;
        Ok(repo::git_in(dir, &["rev-parse", "--short", "HEAD"])?.trim().to_string())
    })
}

use crate::files::NEW;

/// Whether `dir` is there and holds nothing, but for what an abo stopped as
/// it opened books there left.
pub fn vacant(dir: &Path) -> Result<bool> {
    Ok(std::fs::read_dir(dir)?.flatten().all(|e| e.file_name().to_string_lossy().starts_with(NEW)))
}

/// Books opened in `dir`, empty or not yet there, as `make` makes them in the
/// directory it is given, within it. They are there at one instant, when
/// their `.git` is moved to `dir`, which holds every file (`recover` writes
/// them out of it); before it, and refused, there are none.
fn opened<T>(dir: &Path, make: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let made = !dir.exists();
    if !made && !vacant(dir)? {
        bail!("{} holds something already: books are opened in an empty directory, or a new one", dir.display());
    }
    std::fs::create_dir_all(dir)?;
    for e in std::fs::read_dir(dir)?.flatten() {
        let _ = std::fs::remove_dir_all(e.path());
    }
    let new = dir.join(format!("{NEW}{}", std::process::id()));
    let r = (|| -> Result<T> {
        std::fs::create_dir(&new)?;
        let t = make(&new)?;
        let _held = repo::Unstopped::till_answered();
        std::fs::rename(new.join(".git"), dir.join(".git")).context("the books could not be moved into place")?;
        crate::files::print(dir, &repo::head(dir), &[]).said.into_iter().for_each(note);
        Ok(t)
    })();
    if r.is_err() && !dir.join(".git").exists() {
        let _ = std::fs::remove_dir_all(&new);
        if made {
            let _ = std::fs::remove_dir(dir);
        }
    }
    r
}

/// Whether the books at `root` may be taken in from elsewhere: read with no
/// problem, and hledger reads their journal. Nothing in a file is taken on
/// trust.
fn sound(root: &Path) -> Result<()> {
    let s = Store::open(root)?;
    if !s.problems.is_empty() {
        bail!("the books in the file hold problems:\n  {}", listed(&s.problems, "\n  "));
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
    opened(dir, |dir| {
        let to = dir.to_str().context("the directory's name is not text")?;
        repo::git_in(dir.parent().unwrap_or(Path::new(".")), &["clone", "-q", "-o", "origin", "--", &bundle.display().to_string(), to])
            .map_err(|_| anyhow::anyhow!("the file is not a copy of books, as Download the books makes one; books are brought up to date only from such a file"))?;
        // Where it came from is a file gone by now.
        repo::git_in(dir, &["remote", "remove", "origin"])?;
        // So they are their own home, on the branch the file holds.
        let branch = repo::git_in(dir, &["symbolic-ref", "-q", "--short", "HEAD"])?;
        crate::home::own(dir, Some(branch.trim()));
        plain(dir, "HEAD")?;
        for (key, value) in author.iter().flat_map(|(n, e)| [("user.name", n), ("user.email", e)]) {
            if !value.is_empty() {
                repo::git_in(dir, &["config", key, value])?;
            }
        }
        Stamp::now(dir).map_err(|_| NoIdentity)?;
        sound(dir)
    })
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
    /// Each holds changes the other does not: nothing taken in.
    Diverged(Diverged),
}

/// These books and a file of them went apart (`Update::Diverged`): books have
/// one history, and no merge of two is read (MODEL.md §8). With the changes
/// each holds that the other does not, oldest first, each as `day · who ·
/// what`: those the file alone holds are made again here, by whoever knows
/// what they are, each as the books are now.
#[derive(Debug, PartialEq)]
pub struct Diverged {
    pub root: PathBuf,
    pub here: Vec<String>,
    pub file: Vec<String>,
}

impl std::fmt::Display for Diverged {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "these books and the file each hold changes the other does not, so nothing was taken in. Make the changes only the file holds again here, each as these books are now:\n  {}", self.file.join("\n  "))
    }
}

impl std::error::Error for Diverged {}

/// Where a copy of the books taken in is kept.
pub const IMPORTED: &str = "refs/abo/imported";

impl Store {
    /// Bring the books forward to those in `bundle`: taken in only when the
    /// file holds every change these do and more after them, so that
    /// nothing here is lost, and then checked as any books are. Anything
    /// else changes nothing. Only where the books are their own home: to a
    /// clone, every change comes from its home.
    pub fn update(&mut self, bundle: &Path) -> Result<Update> {
        if let Ok(crate::home::Setup::Clone(h)) = crate::home::setup(&self.root) {
            bail!("these books follow a home, {}, and changes come to them from there alone: a file of them is taken in only where the books are their own home", h.url);
        }
        // As any change: on the books' branch, at the home's last commit.
        let base = self.home()?;
        self.changeable()?;
        let git = |args: &[&str]| repo::git_in(&self.root, args);
        let fetched = format!("+HEAD:{IMPORTED}");
        git(&["fetch", "-q", "--no-tags", "--", &bundle.display().to_string(), &fetched]).map_err(|_| anyhow::anyhow!("the file is not a copy of books, as Download the books makes one; books are brought up to date only from such a file"))?;
        let rev = |r: &str| git(&["rev-parse", "--verify", "-q", r]).map(|h| h.trim().to_string());
        let (head, new) = (self.at(), rev(IMPORTED)?);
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
        // Checked in a directory of their own, before these are changed.
        let tried = Gone(self.root.join(".abo/incoming"));
        let _ = std::fs::remove_dir_all(&tried.0);
        let who = Stamp::now(&self.root).map_err(|_| NoIdentity)?;
        import(&tried.0, &bundle.canonicalize()?, Some((who.name, who.email)))?;
        crate::files::moved(&self.root, &base, &new, "abo: a file of the books taken in")?.into_iter().for_each(note);
        crate::files::print(&self.root, &new, &[&head]).said.into_iter().for_each(note);
        made(&new);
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

    /// hledger over the books' journal, without a config of its own: as
    /// abo writes it, where the journals on disk are not (MODEL.md §8).
    pub fn hledger(&self, args: &[&str]) -> Result<String> {
        let mut main = self.root.join("journal/main.journal");
        let mut _written = None;
        let as_abo_writes: Files = model::render(&self.books).into_iter().filter(|(k, _)| k.starts_with("journal/")).collect();
        if as_abo_writes.iter().any(|(k, v)| std::fs::read(self.root.join(k)).ok().as_deref() != Some(v.as_bytes())) {
            let dir = in_git(&self.root, "abo-rendered").context("the books' git directory cannot be found")?;
            let _ = std::fs::remove_dir_all(&dir);
            for (k, v) in &as_abo_writes {
                put(&dir, k, v.as_bytes())?;
            }
            main = dir.join("journal/main.journal");
            _written = Some(Gone(dir));
        }
        let out = crate::hledger()
            .arg("--no-conf")
            .arg("-f")
            .arg(&main)
            // A balance assertion that fails is read past, as abo reads it,
            // and said by check: no report stops on it.
            .arg("-I")
            .args(args)
            .output()
            .context("running hledger")?;
        if !out.status.success() {
            if !self.problems.is_empty() {
                return Err(amiss(AmissKind::Unreportable, format!("the books hold problems, so hledger cannot report on them:\n  {}\n`abo check` says how each is mended", listed(&self.problems, "\n  "))));
            }
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

