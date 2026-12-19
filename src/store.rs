//! The books on disk, read and changed through the model (MODEL.md): a
//! change is an `Op`, applied by `model::apply`, written as `render` writes
//! it, and committed with the line of the log that says what made it.

use crate::mend::{listed, Mend, Problem};
use crate::model::{self, Books, Files, Op, Violation};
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
    /// abo's files whose text on disk is not as `render` writes it.
    differ: Vec<String>,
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
    /// HEAD as the books were read from it, or as abo's change since left it.
    at: std::cell::RefCell<String>,
}

/// The log, read: its text, as the commit of abo's it is read from holds
/// it, what each line read did, the state before its last line, why abo
/// makes no change but `abo restore`, if it does, and where it was read
/// from (MODEL.md §8).
#[derive(Clone, Debug, Default)]
struct Log {
    text: String,
    whats: Vec<String>,
    before: Option<Books>,
    broken: Option<Problem>,
    source: Source,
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
        write!(f, "git has no name and email to put on commits: give --git-name and --git-email, or set them with `git config --global`")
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
    /// Files changed, not committed.
    HandEdit,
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

/// The opening an `abo upgrade` wrote (MODEL.md §9).
pub const OPENING: &str = "opening.json";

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

/// The paths of abo's files git is asked of: the log, the opening, what
/// `render` writes, the documents and PDFs (MODEL.md §7.1).
const OURS: [&str; 8] = ["abo.log", "opening.json", "abo.toml", "partners.toml", "journal", "invoices", "bills", "contracts"];

/// The state kept in `.abo/`, keyed by the log it is the replay of
/// (MODEL.md §5.4): working state, never committed.
#[derive(serde::Serialize, serde::Deserialize)]
struct Cached {
    /// The SHA-256 of the log's first `len` bytes, which it replays.
    key: String,
    len: usize,
    /// Its lines.
    lines: usize,
    /// The state, as `render_signed` writes it; and the one before its last line.
    files: Files,
    before: Option<Files>,
    whats: Vec<String>,
}

const CACHE: &str = ".abo/state.json";

/// The log `text` of the books at `root` replayed: from the state kept in
/// `.abo/` where that replays a part of it, which is kept anew.
fn replayed(root: &Path, from: &str, text: &str) -> std::result::Result<crate::log::Replayed, String> {
    let opening = |h: &str| bytes_of(root, from, OPENING, h);
    let cached: Option<Cached> = std::fs::read(root.join(CACHE)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let from = cached.filter(|c| text.len() >= c.len && text.is_char_boundary(c.len) && sha256(text[..c.len].as_bytes()) == c.key && c.lines > 0);
    let (lines, stopped) = crate::log::read(text);
    let mut cached_lines = None;
    let mut r = match from.and_then(|c| {
        let books = model::parse(&c.files).ok()?;
        // The state before its last line, wanted only where an undo follows.
        let before = match lines.get(c.lines).is_some_and(|l| l.argv().is_some_and(|a| crate::log::undoes(&a))) {
            true => Some(model::parse(c.before.as_ref()?).ok()?),
            false => c.before.as_ref().and_then(|f| model::parse(f).ok()),
        };
        Some(crate::log::Replayed { books, before, whats: c.whats, read: c.lines, stopped: None })
    }) {
        Some(mut r) if r.read <= lines.len() => {
            let n = r.read;
            cached_lines = Some(n);
            r.on(&lines, n);
            if r.stopped.is_none() {
                r.stopped = stopped;
            }
            r
        }
        _ => crate::log::Replayed::of(text, &opening)?,
    };
    // Kept for the next command: the part of the log read, where it is
    // more than the state kept already.
    if cached_lines == Some(r.read) {
        r.whats.truncate(r.read);
        return Ok(r);
    }
    let len: usize = text.split_inclusive('\n').take(r.read).map(str::len).sum();
    let keep = Cached { key: sha256(text[..len].as_bytes()), len, lines: r.read, files: model::render_signed(&r.books), before: r.before.as_ref().map(model::render_signed), whats: r.whats.clone() };
    if let Ok(json) = serde_json::to_vec(&keep) {
        // Ignored: without the cache the log is replayed whole.
        let _ = std::fs::create_dir_all(root.join(".abo")).and_then(|()| write_whole(&root.join(CACHE), &json, false));
    }
    r.whats.truncate(r.read);
    Ok(r)
}

/// The bytes of `rel`, a file whose hash the state holds, `hash`: on disk,
/// else as HEAD holds it, else as the commit the log is read from does,
/// else as abo's last commit does (MODEL.md §5.4, §8).
pub(crate) fn bytes_of(root: &Path, from: &str, rel: &str, hash: &str) -> Option<Vec<u8>> {
    if let Ok(b) = std::fs::read(root.join(rel)) {
        if sha256(&b) == hash {
            return Some(b);
        }
    }
    ["HEAD", from, LAST].iter().filter(|r| !r.is_empty()).find_map(|rev| repo::git_bytes(root, &format!("{rev}:{rel}")).ok().filter(|b| sha256(b) == hash))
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

/// The last commit of abo's from `rev` back, along first parents, and its
/// log; a commit whose log is `known`, a log abo wrote, counts as abo's.
fn walk(root: &Path, rev: &str, known: Option<&str>) -> Option<(String, String)> {
    let out = repo::git_in(root, &["log", "--first-parent", "-z", "--format=%H%x01%B", rev, "--"]).ok()?;
    for rec in out.split('\0') {
        let Some((h, msg)) = rec.split_once('\x01') else { continue };
        let h = h.trim();
        if let Some(l) = log_at(root, h).filter(|l| holds_last(msg, l) || known == Some(l.as_str())) {
            return Some((h.to_string(), l));
        }
    }
    None
}

/// Whether abo.toml, on disk or in HEAD, holds the log's key, as books with
/// a log do (MODEL.md §9).
fn upgraded(root: &Path) -> bool {
    let key = |t: &str| t.lines().any(|l| l.trim_start().starts_with("log ="));
    std::fs::read_to_string(root.join("abo.toml")).is_ok_and(|t| key(&t)) || repo::git_bytes(root, "HEAD:abo.toml").is_ok_and(|b| key(&String::from_utf8_lossy(&b)))
}

/// The log of the last commit of abo's from `rev` back, if any.
pub(crate) fn abos_log(root: &Path, rev: &str) -> Option<String> {
    walk(root, rev, None).map(|(_, l)| l)
}

/// Whether the log at `rev` is that of the last commit of abo's from it back.
pub(crate) fn abos_last(root: &Path, rev: &str) -> bool {
    walk(root, rev, None).is_some_and(|(_, l)| log_at(root, rev).as_deref() == Some(l.as_str()))
}

/// The log the books are the replay of, and where it is read from
/// (MODEL.md §5.4, §8).
#[derive(Clone, Debug, Default)]
struct Source {
    /// The log.
    log: String,
    /// The commit of abo's it is read from: the opening and the documents
    /// come from its tree too. Empty where no commit of abo's holds a log.
    from: String,
    /// HEAD's log, where it is not that one; and why not.
    head: Option<(String, String)>,
    /// Where no commit of abo's holds a log, so that HEAD's is read: why,
    /// with its mend.
    taken: Option<Problem>,
}

/// The log of the books at `root`: that of the last commit of abo's, from
/// HEAD back; or, in books that are their own home, where HEAD's history
/// does not hold abo's last commit and that log does not extend its log,
/// as a reset takes lines out, abo's last commit's. None where no commit
/// of abo's holds one.
fn source(root: &Path, own: bool) -> Option<Source> {
    let last = own.then(|| repo::git_in(root, &["rev-parse", "--verify", "-q", &format!("{LAST}^{{commit}}")]).ok()).flatten().map(|h| h.trim().to_string());
    let last = last.and_then(|h| Some((log_at(root, &h)?, h)));
    // Books from before the log (MODEL.md §9): no log on disk, in HEAD,
    // nor in abo's last commit, and abo.toml without its log key.
    if last.is_none() && !root.join(crate::log::PATH).exists() && log_at(root, "HEAD").is_none() && !upgraded(root) {
        return None;
    }
    let found = walk(root, "HEAD", last.as_ref().map(|(l, _)| l.as_str()));
    // Books that are their own home and keep no last commit of abo's yet,
    // a clone made its own home say: the last commit of abo's recorded.
    if let (true, None, Some((h, _))) = (own, &last, &found) {
        // Ignored: not recorded, the next read finds it again.
        let _ = repo::git_in(root, &["update-ref", LAST, h]);
    }
    // History taken in by hand, a pull say: its log, extending abo's last
    // commit's, is abo's last now.
    if let (Some((h, l)), Some((ll, _))) = (&found, &last) {
        if l.len() > ll.len() && extends(l, ll) {
            // Ignored: not recorded, the next read finds it again.
            let _ = repo::git_in(root, &["update-ref", LAST, h]);
        }
    }
    // Read where the log found does not extend its log: HEAD's history
    // does not hold it, or holds it only past a merge's first parent.
    let unreached = last.filter(|(ll, _)| found.as_ref().is_none_or(|(_, l)| !extends(l, ll)));
    let head_log = log_at(root, "HEAD").unwrap_or_default();
    let (log, from, why) = match (found, unreached) {
        (_, Some((ll, h))) => {
            let what = match head_log.is_empty() {
                true => "is in no commit of HEAD's",
                false => "does not extend the log of abo's last commit: a line of it was changed or taken out, as a reset of HEAD takes the last ones out",
            };
            (ll, h, format!("{}: {what}", crate::log::PATH))
        }
        // Why is said only where they differ, and found only then.
        (Some((h, l)), _) if l == head_log => (l, h, String::new()),
        (Some((h, l)), _) => {
            let c = repo::git_in(root, &["log", "-1", "--format=%h", "HEAD", "--", crate::log::PATH]).map(|c| c.trim().to_string()).unwrap_or_default();
            (l, h.clone(), format!("{}: {c}, the last commit that changed it, is not abo's: its message does not hold the log's last line, as abo's commits do; the books are the log as abo's commit {} holds it", crate::log::PATH, short(root, &h)))
        }
        (None, _) => return None,
    };
    let head = (head_log != log).then_some((head_log, why));
    Some(Source { log, from, head, taken: None })
}

/// Where no commit of abo's holds a log (MODEL.md §8): HEAD's, or else the
/// disk's, read as it stands, with the mend that makes it abo's; or none
/// to read, books from before the log among them.
fn taken(root: &Path, home: Option<&crate::home::Home>) -> Result<Source> {
    let path = crate::log::PATH;
    let committed = repo::git_in(root, &["log", "-1", "--format=%h", "HEAD", "--", path]).map(|c| c.trim().to_string()).unwrap_or_default();
    let head = log_at(root, "HEAD");
    let disk = std::fs::read_to_string(root.join(path)).ok();
    let other = match home {
        Some(h) => Problem::new("take the books as their home holds them: ").with(Mend::TakeHome(h.short()), Mend::to_string),
        None => Problem::new("take the history of a copy that holds them (`git fetch <copy> && git reset --hard FETCH_HEAD`)"),
    };
    let Some(text) = head.clone().or(disk) else {
        return Err(amiss(AmissKind::Unreadable, match committed.is_empty() || !upgraded(root) {
            true => "these books have no log, abo.log: an abo before the log kept them. `abo upgrade` gives them one, once, and every command reads them after (MODEL §9)".into(),
            false => format!("{path} is in no commit of abo's, and neither HEAD nor the disk holds it: {other}"),
        }));
    };
    if let Some(e) = crate::log::read(&text).1 {
        return Err(amiss(AmissKind::Unreadable, format!("{path} is in no commit of abo's, and does not read: {e}. Mend it there by hand, so that each line holds the hash of the line above; or {other}")));
    }
    let said = match head.is_some() {
        true => Problem::new(format!("{path} is in no commit of abo's: no commit holds its last line in its message, as abo's do, so the books are read from HEAD's log as it stands; abo makes no change but "))
            .with(Mend::Restore, |c| format!("{c}, which, once you have read its lines (`abo log`), takes it as the books and commits it as abo's"))
            .joined("; or ", other),
        false => Problem::new(format!("{path} is in no commit: the books are read from it as it stands on disk; commit the books' files "))
            .with(Mend::CommitAll, |c| format!("({c})"))
            .with(Mend::Restore, |c| format!(", then {c} takes it as the books and commits it as abo's")),
    };
    Ok(Source { log: text, from: if head.is_some() { "HEAD".into() } else { String::new() }, head: None, taken: Some(said) })
}

/// A commit's short hash.
fn short(root: &Path, rev: &str) -> String {
    repo::git_in(root, &["rev-parse", "--short", rev]).map_or_else(|_| rev.to_string(), |h| h.trim().to_string())
}

/// Whether the log `text` extends `last`: holds each of its lines, as it
/// holds them, first.
fn extends(text: &str, last: &str) -> bool {
    let mut on = text.lines();
    last.lines().all(|l| on.next() == Some(l))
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
        // A change stopped half way, where no abo holds the books now: taken
        // back before anything is read — by a page abo-web shows, or read
        // for a change before its lock is taken. Held, it is the holder's.
        repo::no_links(&root)?;
        if changing(&root)?.exists() {
            // Ignored: held, it is the holder's to end; what is left is said by the change.
            let _ = repo::lock(&root, false);
        }
        let head = head_of(&root);
        // The log of the last commit of abo's that changed it (§8): the
        // log on disk is abo's file as any other, and a difference from it
        // one restore mends.
        let setup = crate::home::setup(&root);
        let own = crate::home::is_own(&root);
        let home = match &setup {
            Ok(crate::home::Setup::Clone(_)) => crate::home::of(&root),
            _ => None,
        };
        let source = match source(&root, own) {
            Some(s) => s,
            None => taken(&root, home.as_ref())?,
        };
        let text = source.log.clone();
        let mut problems = vec![];
        let mut broken = None;
        if let Some((_, why)) = &source.head {
            let said = Problem::new(format!("{why}; abo makes no change but ")).with(Mend::Restore, |c| format!("{c}, which writes it back so, with every file from it, and says each line it takes out"));
            problems.push(said.clone());
            broken = Some(said);
        }
        if let Some(why) = &source.taken {
            problems.push(why.clone());
            broken = Some(why.clone());
        }
        // HEAD holding what the home does not: said first, as abo makes no
        // change until it is mended.
        let apart = match setup {
            // A setup abo does not work in: said first of all.
            Err(why) => Some(why),
            Ok(_) => home.as_ref().and_then(|h| crate::home::apart(&root, h)),
        };
        if let Some(why) = &apart {
            problems.insert(0, why.clone());
        }
        let r = replayed(&root, &source.from, &text).map_err(|e| amiss(AmissKind::Unreadable, format!("the books cannot be read:\n  {e}")))?;
        if let Some(e) = &r.stopped {
            // In its chain, as abo's commits hold it, and not read: a newer
            // abo's (§7.5).
            let said = Problem::new(format!("{e}; a newer abo may have written it: update abo, as this one changes nothing until then"));
            problems.push(said.clone());
            broken.get_or_insert(said);
        }
        let books = r.books;
        let log = Log { text, whats: r.whats, before: r.before, broken, source };
        // The state's own problems, each where the files say it (§8, kind 4).
        let rendered = model::render(&books);
        let violations = model::check(&books);
        problems.extend(violations.iter().map(|v| Problem::new(place(&rendered, &v.of).map_or_else(|| v.to_string(), |at| format!("{at}: {v}"))).of(v)));
        // abo's files as `render` writes them (kind 1).
        let disk = text_files(&root)?;
        let mut differ = vec![];
        for name in rendered.keys().chain(disk.keys().filter(|k| !rendered.contains_key(*k))) {
            let said = match (disk.get(name), rendered.get(name)) {
                (Some(a), Some(b)) if a == b => continue,
                (Some(a), Some(b)) => {
                    let at = a.lines().zip(b.lines()).position(|(x, y)| x != y).or_else(|| a.split('\n').position(|l| l.ends_with('\r'))).unwrap_or(a.lines().count().min(b.lines().count()));
                    let line = (at + 1).min(a.lines().count().max(1));
                    format!("{name}:{line}: not as abo writes it{}", differs(a, b, at))
                }
                (None, _) => format!("{name}: missing"),
                (Some(_), None) => format!("{name}: abo writes no such file"),
            };
            differ.push(name.clone());
            problems.push(Problem::new(format!("{said}; it changes nothing in the books, and ")).with(Mend::Restore, |c| format!("{c} writes it again as abo writes it, as does abo's next change")));
        }
        // The log on disk, a file of abo's as any other: as the commit it
        // is read from holds it (kind 1).
        match std::fs::read(root.join(crate::log::PATH)) {
            Ok(b) if b == log.text.as_bytes() => {}
            Ok(b) => {
                let a = String::from_utf8_lossy(&b);
                let at = a.lines().zip(log.text.lines()).position(|(x, y)| x != y).unwrap_or(a.lines().count().min(log.text.lines().count()));
                let why = format!("{}:{}: not as abo's commit {} holds it{}; ", crate::log::PATH, (at + 1).min(a.lines().count().max(1)), short(&root, &log.source.from), differs(&a, &log.text, at));
                problems.push(Problem::new(why).with(Mend::Restore, |c| format!("{c} writes it again so")));
            }
            Err(_) => problems.push(Problem::new(format!("{}: missing; ", crate::log::PATH)).with(Mend::Restore, |c| format!("{c} writes it again as abo's commit {} holds it", short(&root, &log.source.from)))),
        }
        // A merge or the like git stopped in: its own two ways out, before
        // anything abo does.
        if let Some(w) = under_way(&root) {
            problems.insert(0, Problem::new(UNDER_WAY).joined("", w));
        }
        // The hashes the books hold are checks: the files must have them (kind 2).
        problems.extend(documents(&root, &log.text, &books));
        // A git that converts line endings writes abo's files otherwise
        // than their commits hold them: said, whether or not it has yet.
        if let Some((what, mend)) = converts(&root) {
            problems.push(Problem::new(format!("{what}; ")).joined("", mend));
        }
        Ok(Store { root, books, problems, log, differ, apart, behind: false, told: None, did: vec![], warned: vec![], at: head.into() })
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

    /// abo's files not as it writes them, which a change writes again.
    pub fn differ(&self) -> &[String] {
        &self.differ
    }

    /// Apply `op`, write what changed, with `also` — documents and PDFs, by
    /// their path — and commit, logged as the command that makes it.
    /// Refused, nothing is written. None where the change changes nothing:
    /// no commit, no line.
    pub fn change(&mut self, op: &Op, also: &[(String, Vec<u8>)]) -> Result<Option<String>> {
        self.make(Change::new(Work::Ops(vec![op.clone()], None), also.to_vec())?)
    }

    /// Operations as one change, logged as the one command `argv` that makes
    /// them all, so that the log, run again, makes it as one change, which
    /// one undo takes back (G-O8): a bill paid when it came, a bill filed
    /// with its scan. With what each operation did, in turn.
    pub fn change_as(&mut self, ops: &[&Op], also: &[(String, Vec<u8>)], one: Vec<String>) -> Result<(Option<String>, Vec<String>)> {
        if ops.is_empty() {
            return Ok((None, vec![]));
        }
        let commit = self.make(Change::new(Work::Ops(ops.iter().map(|o| (*o).clone()).collect(), Some(one)), also.to_vec())?)?;
        Ok((commit, self.did.clone()))
    }

    /// A change as `make` would make it, on the books on trial.
    pub(crate) fn tried(&mut self, p: Plan) -> Option<String> {
        self.log.whats.push(p.whats.join("; "));
        self.log.before = Some(std::mem::replace(&mut self.books, p.after));
        self.did = p.whats;
        TRIED.with(|t| *t.borrow_mut() = Some(self.clone()));
        Some(String::new())
    }

    /// What each operation of the last change made did, in turn.
    pub fn did(&self) -> &[String] {
        &self.did
    }

    pub fn warned(&self) -> &[String] {
        &self.warned
    }

    /// How many entries the books held before the last change made.
    pub fn entries_before(&self) -> usize {
        self.log.before.as_ref().map_or(0, |b| b.entries.len())
    }

    /// The commit these books were read from, or left at by abo's change.
    pub(crate) fn at(&self) -> String {
        self.at.borrow().clone()
    }

    pub(crate) fn log_text(&self) -> &str {
        &self.log.text
    }

    /// The line of the log, from 0, that holds the change `id`.
    pub(crate) fn line_of(&self, id: &str) -> Option<usize> {
        self.log.text.lines().position(|l| crate::log::Line::read(l).is_some_and(|l| l.id.as_deref() == Some(id)))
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
        let s = self.as_read(text)?;
        s.at.replace(c);
        Ok(s)
    }

    /// These books as the first `n` lines of their log make them.
    pub(crate) fn as_of_line(&self, n: usize) -> Result<Store> {
        self.as_read(self.log.text.split_inclusive('\n').take(n).collect())
    }

    fn as_read(&self, text: String) -> Result<Store> {
        let opening = |h: &str| bytes_of(&self.root, &self.log.source.from, OPENING, h);
        let r = crate::log::Replayed::of(&text, &opening).map_err(anyhow::Error::msg)?;
        if let Some(e) = r.stopped {
            bail!("{e}");
        }
        let mut s = self.clone();
        s.books = r.books;
        s.log = Log { text, whats: r.whats, before: r.before, ..s.log };
        Ok(s)
    }

    /// Whether the books may be changed: not while the log does not read,
    /// nor while a file holds a change not committed, which abo's commit
    /// would drop or take in unseen. Problems the books hold do not stop a
    /// change; one it would bring does (`apply`).
    pub fn changeable(&self) -> Result<()> {
        if let Some(w) = under_way(&self.root) {
            return Err(amiss(AmissKind::Problems, Problem::new(UNDER_WAY).joined("", w)));
        }
        if let Some(why) = &self.log.broken {
            return Err(amiss(AmissKind::Problems, why));
        }
        if let Some(why) = self.hand_edit()? {
            return Err(amiss(AmissKind::HandEdit, why));
        }
        Ok(())
    }

    /// What holds every change up but `abo restore`, if anything: a log
    /// that does not read, or does not extend abo's last commit's (§8).
    pub fn held_up(&self) -> Option<&Problem> {
        self.log.broken.as_ref()
    }

    /// The problems mended first: how the books are set up, or stand to
    /// their home, where that is one, as no command but its own mend is
    /// taken until then; else all.
    pub fn first(&self) -> &[Problem] {
        match &self.apart {
            Some(p) => std::slice::from_ref(p),
            None => &self.problems,
        }
    }

    /// Whether `abo restore` mends any problem the books hold, as they are.
    pub fn restorable(&self) -> bool {
        self.first().iter().any(|p| p.mends().contains(&Mend::Restore))
    }

    /// `abo restore`: abo's files written again from the log, and each
    /// document put back as HEAD or abo's last commit holds it, committed;
    /// no line of the log, as the state is as it was (MODEL.md §8). The
    /// commit, and what it wrote again.
    pub fn restore(&mut self) -> Result<(String, Vec<String>)> {
        self.home()?;
        if let (Some(why), Err(_)) = (&self.log.source.taken, repo::git_in(&self.root, &["rev-parse", "--verify", "-q", "HEAD"])) {
            bail!("{why}");
        }
        if let Some(w) = under_way(&self.root) {
            return Err(Problem::new(UNDER_WAY).joined("", w).into());
        }
        // What abo writes, a git that converts line endings writes back
        // otherwise at its next checkout: that is mended first.
        if let Some((what, mend)) = converts(&self.root) {
            bail!("{what}: abo writes its files again once it does not; first {mend}");
        }
        // The log written back as the commit of abo's it is read from holds
        // it (§8): whole, as no line of it is cut.
        let text = self.log.text.clone();
        let from = self.log.source.from.clone();
        let r = replayed(&self.root, &from, &text).map_err(anyhow::Error::msg)?;
        if let Some(e) = &r.stopped {
            bail!("{e}; a newer abo may have written it: update abo, as this one writes nothing of these books until then");
        }
        let books = r.books;
        let new = model::render(&books);
        let disk = text_files(&self.root)?;
        let mut puts: Vec<(String, Vec<u8>)> = new.iter().filter(|(k, v)| disk.get(*k) != Some(v) || std::fs::read(self.root.join(k)).ok().as_deref() != Some(v.as_bytes())).map(|(k, v)| (k.clone(), v.as_bytes().to_vec())).collect();
        let mut gone: Vec<String> = disk.keys().filter(|k| !new.contains_key(*k)).cloned().collect();
        if std::fs::read(self.root.join(crate::log::PATH)).ok().as_deref() != Some(text.as_bytes()) {
            puts.push((crate::log::PATH.into(), text.as_bytes().to_vec()));
        }
        // Each file beside the state put back where it is not as its hash says.
        let mut lost = vec![];
        for (rel, hash) in hashed(&text, &books) {
            if let Ok(b) = std::fs::read(self.root.join(&rel)).map_err(drop).and_then(|b| if sha256(&b) == hash { Ok(b) } else { Err(()) }) {
                // As its hash says, and committed, or to be: one git does
                // not track yet, where the books are taken from a log.
                if self.log.source.taken.is_some() && repo::git_in(&self.root, &["ls-files", "--error-unmatch", "--literal-pathspecs", "--", &rel]).is_err() {
                    puts.push((rel, b));
                }
                continue;
            }
            match bytes_of(&self.root, &from, &rel, &hash) {
                Some(b) => puts.push((rel, b)),
                None => lost.push(rel),
            }
        }
        // And a file under bills/, contracts/ or invoices/ the state does
        // not name, taken out: one git tracks.
        let named: std::collections::BTreeSet<String> = hashed(&text, &books).into_iter().map(|(p, _)| p).chain(new.keys().cloned()).collect();
        let tracked = repo::git_in(&self.root, &["ls-files", "-z", "--", "bills", "contracts", "invoices", OPENING])?;
        for f in tracked.split('\0').filter(|f| !f.is_empty() && !named.contains(*f) && !rendered(f)) {
            gone.push(f.to_string());
        }
        let tracked_all = repo::git_in(&self.root, &["ls-files", "-z"])?;
        let tracked_all: std::collections::BTreeSet<&str> = tracked_all.split('\0').filter(|f| !f.is_empty()).collect();
        gone.retain(|f| tracked_all.contains(f.as_str()) || self.root.join(f).exists());
        if let Some(f) = gone.iter().find(|f| !tracked_all.contains(f.as_str())) {
            bail!("{f} is a file git does not track, where `abo restore` takes one out: abo takes out no file it did not commit, so move it out of the books first");
        }
        let mut paths: Vec<String> = puts.iter().map(|(p, _)| p.clone()).chain(gone.iter().cloned()).collect();
        // And those of abo's staged otherwise than on disk: staged again.
        paths.extend(self.edited()?.into_iter().filter(|f| OURS.iter().any(|o| f == o || f.starts_with(&format!("{o}/")))));
        paths.sort();
        paths.dedup();
        // Each path not taken out is written, as it is to be: one only
        // staged otherwise, as it is on disk already.
        let unput: Vec<String> = paths.iter().filter(|p| !gone.contains(p) && !puts.iter().any(|(q, _)| q == *p)).cloned().collect();
        for p in &unput {
            if let Some(v) = new.get(p) {
                puts.push((p.clone(), v.as_bytes().to_vec()));
            } else if let Ok(b) = std::fs::read(self.root.join(p)) {
                puts.push((p.clone(), b));
            } else {
                gone.push(p.clone());
            }
        }
        if paths.is_empty() && self.log.source.taken.is_none() {
            if !lost.is_empty() {
                bail!("{} {} in no commit of abo's as the books hold {}: put {} back by hand", lost.join(", "), if lost.len() == 1 { "is" } else { "are" }, if lost.len() == 1 { "it" } else { "them" }, if lost.len() == 1 { "it" } else { "them" });
            }
            return Ok((String::new(), vec![]));
        }
        // What it takes out that was never committed, shown: git holds the rest.
        // A file a commit not abo's holds, said with what it held, as a
        // change says it (§8).
        let over = self.over(&paths, &new, &puts);
        let said_of = |p: &String| over.iter().find(|o| o.starts_with(&format!("{p}: "))).cloned();
        let mut said: Vec<String> = paths.iter().map(|p| said_of(p).unwrap_or_else(|| if gone.contains(p) { format!("{p}: taken out") } else { format!("{p}: written again") })).collect();
        said.extend(self.log_taken());
        let mut diff = vec!["--literal-pathspecs", "diff", "--no-ext-diff", "-U0", "--no-color", "HEAD", "--"];
        diff.extend(paths.iter().map(String::as_str));
        let uncommitted: Vec<String> = repo::git_in(&self.root, &diff).unwrap_or_default().lines().filter(|l| l.starts_with('+') && !l.starts_with("+++")).map(|l| format!("took out, not committed: {}", &l[1..])).collect();
        said.extend(uncommitted.iter().take(12).cloned());
        if uncommitted.len() > 12 {
            said.push(format!("... and {} lines more", uncommitted.len() - 12));
        }
        said.extend(lost.iter().map(|l| format!("{l}: in no commit of abo's as the books hold it; put it back by hand")));
        // The hand journal, which abo never writes but in the upgrade (MODEL
        // §2.11): one the commit read holds, and neither the disk nor HEAD
        // does, said with how it is put back, as after a reset past the
        // upgrade.
        let at = |rev: &str| repo::git_in(&self.root, &["cat-file", "-e", &format!("{rev}:{HAND}")]).is_ok();
        if !self.root.join(HAND).exists() && !at("HEAD") && at(&from) {
            let c = short(&self.root, &from);
            said.push(format!("{HAND}: not here, and abo's commit {c} holds it, the person's: {} puts it back", Mend::From { commit: c.to_string(), file: HAND.into() }));
        }
        let what = "Write abo's files again";
        let argv = vec!["restore".to_string()];
        let puts: Vec<(&str, &[u8])> = puts.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        // Its message holds the log's last line too, as every commit of
        // abo's that changes the log does (§8).
        let last = crate::log::read(&text).0.last().map(|l| l.command.clone()).unwrap_or_default();
        let restore = crate::command::shell(&["restore"]);
        let msg = message(what, &argv, repo::user().as_deref()).replacen(&format!("{restore}\n"), &format!("{restore}\nThe log's last line:\n{last}\n"), 1);
        let commit = match paths.is_empty() {
            // The log taken as it stands, every file as abo writes it
            // already: a commit of abo's that holds its last line.
            true => self.commit_empty(&msg)?,
            false => self.commit(&paths, &puts, &gone, &[], &msg)?,
        };
        made(&commit);
        *self = Store::open(&self.root)?;
        Ok((commit, said))
    }

    /// The lines of HEAD's log that the log abo reads does not hold, each
    /// said; and those it holds that HEAD's does not, put back (§8).
    fn log_taken(&self) -> Vec<String> {
        let src = &self.log.source;
        if src.taken.is_some() {
            let (lines, _) = crate::log::read(&src.log);
            let last = lines.last().map(|l| l.command.clone()).unwrap_or_default();
            return vec![format!("{}: its {} lines taken as the books, as no commit of abo's held a log; the last: {last}", crate::log::PATH, lines.len())];
        }
        let Some((head, _)) = &src.head else { return vec![] };
        let ours: std::collections::BTreeSet<&str> = src.log.lines().collect();
        let committed = head.lines().collect::<std::collections::BTreeSet<_>>();
        let c = repo::git_in(&self.root, &["log", "-1", "--format=%h", "HEAD", "--", crate::log::PATH]).map(|h| h.trim().to_string()).unwrap_or_default();
        let mut said = vec![];
        let mut seen = std::collections::BTreeSet::new();
        for (i, raw) in head.lines().enumerate().filter(|(_, l)| !ours.contains(l)) {
            if !seen.insert(raw) {
                continue;
            }
            let cmd = crate::log::Line::read(raw).map_or(raw.to_string(), |l| l.command);
            said.push(format!("{}:{}: taken out, a line {c} holds and no commit of abo's does: {cmd}", crate::log::PATH, i + 1));
        }
        for (i, raw) in src.log.lines().enumerate().filter(|(_, l)| !committed.contains(l)) {
            let cmd = crate::log::Line::read(raw).map_or(raw.to_string(), |l| l.command);
            said.push(format!("{}:{}: put back, as abo's commit {} holds it: {cmd}", crate::log::PATH, i + 1, short(&self.root, &src.from)));
        }
        said
    }

    /// `abo restore` in the books at `dir`.
    pub fn restore_at(dir: &Path) -> Result<(String, Vec<String>)> {
        Store::open(dir)?.restore()
    }

    /// What is to be said of changes not committed in the books, if there
    /// are any: in abo's files, which `abo restore` writes again, showing
    /// what it takes out; elsewhere, under `corporate/` or `templates/`,
    /// which whoever made them settles (MODEL.md §8). One text, for every
    /// command refused for it and for `abo check`.
    pub fn hand_edit(&self) -> Result<Option<Problem>> {
        self.hand_edit_as(false)
    }

    /// The same, for `undo` when `undo` is true: committing is not offered,
    /// as abo's last change could no longer be undone after it.
    fn hand_edit_as(&self, undo: bool) -> Result<Option<Problem>> {
        // Nothing committed yet: nothing is changed since.
        if repo::git_in(&self.root, &["rev-parse", "--verify", "-q", "HEAD"]).is_err() {
            return Ok(None);
        }
        let files = self.edited()?;
        if files.is_empty() {
            return Ok(None);
        }
        let (ours, theirs): (Vec<String>, Vec<String>) = files.into_iter().partition(|f| OURS.iter().any(|o| f == o || f.starts_with(&format!("{o}/"))));
        let q = |fs: &[String]| fs.iter().map(|f| crate::command::quoted(f)).collect::<Vec<_>>().join(" ");
        // Against the last commit: what is staged, `git mv` say, too.
        let shown = |fs: &[String]| -> Result<String> {
            let mut diff = vec!["--literal-pathspecs", "diff", "--no-ext-diff", "-U0", "--no-color", "HEAD", "--"];
            diff.extend(fs.iter().map(String::as_str));
            let lines: Vec<String> = repo::git_in(&self.root, &diff)?.lines().filter(|l| (l.starts_with('+') || l.starts_with('-')) && !l.starts_with("+++") && !l.starts_with("---")).map(String::from).collect();
            Ok(match lines.len() {
                0 => String::new(),
                n if n <= 12 => format!("\n  {}", lines.join("\n  ")),
                n => format!("\n  {}\n  ... and {} lines more (git diff shows them all)", lines[..12].join("\n  "), n - 12),
            })
        };
        let mut said = vec![];
        if !ours.is_empty() {
            let it = if ours.len() == 1 { "it" } else { "them" };
            let why = format!(
                "{} {} a change abo did not make, in abo's own files:{}\nabo writes them from its log alone, and its commit would drop the change unseen: abo makes no change until ",
                q(&ours),
                if ours.len() == 1 { "holds" } else { "hold" },
                shown(&ours)?
            );
            said.push(Problem::new(why).with(Mend::Restore, |c| format!("{c} writes {it} again as abo writes {it}, and shows what it took out.")));
        }
        if !theirs.is_empty() {
            let ways = match under_way(&self.root) {
                Some(w) => w,
                None if undo => taken_out(&self.root, &theirs),
                None => Problem::new("commit it yourself ").with(commit_command(&self.root, &theirs), |c| format!("({})", c.run())).joined("; or ", taken_out(&self.root, &theirs)),
            };
            let why = format!(
                "{} {} a change abo did not make:{}\nabo runs no command while it is there: abo commits every change it makes, and its commit would take this one in as abo's own. Please ",
                q(&theirs),
                if theirs.len() == 1 { "holds" } else { "hold" },
                shown(&theirs)?
            );
            said.push(Problem::new(why).joined("", ways).and("."));
        }
        Ok(said.into_iter().reduce(|a, b| a.joined("\n", b)))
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

    /// The books' files that hold a change not committed: another file is
    /// not abo's to sign or to hold up.
    pub fn edited(&self) -> Result<Vec<String>> {
        edited(&self.root)
    }

    /// `p` written and committed, with its line of the log, by `who`, as the
    /// change `id`. Every file of abo's is written whole, as `render` writes
    /// it: one not so on disk is written again with the change (§8).
    pub(crate) fn write(&mut self, p: Plan, id: &str, who: &Who) -> Result<Option<String>> {
        let Plan { after: mut n, argv, file, whats, puts: also, gone: removed, exec } = p;
        let Who { stamp, user } = who;
        // A comment added is signed with the line's writer (MODEL.md §2.10).
        for (_, c) in n.comments.iter_mut().filter(|(id, c)| c.by.is_none() && !self.books.comments.contains_key(id)) {
            c.by = Some(Written { name: stamp.name.clone(), email: stamp.email.clone(), user: user.clone(), time: stamp.time, tz: stamp.tz.clone() });
        }
        // The commit's subject says all it did.
        let subject = crate::log::joined(&whats);
        let new = model::render(&n);
        let on_disk = text_files(&self.root)?;
        let mut paths: Vec<String> = new.iter().filter(|(k, v)| on_disk.get(*k) != Some(v)).map(|(k, _)| k.clone()).collect();
        let gone: Vec<String> = on_disk.keys().filter(|k| !new.contains_key(*k)).cloned().collect();
        paths.extend(gone.iter().cloned());
        paths.extend(also.iter().map(|(p, _)| p.clone()));
        paths.extend(removed.iter().cloned());
        paths.sort();
        paths.dedup();
        // What is to go, by what git holds: a file it does not track is not
        // abo's to take out; one gone already, and not tracked, has nothing
        // to commit, and git would refuse its name.
        let tracked: std::collections::BTreeSet<String> = repo::git_in(&self.root, &["ls-files", "-z"])?.split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
        let written: std::collections::BTreeSet<&String> = new.keys().chain(also.iter().map(|(p, _)| p)).collect();
        if let Some(p) = paths.iter().find(|p| !written.contains(p) && !tracked.contains(*p) && self.root.join(p).exists()) {
            bail!("{p} is a file git does not track, where this change takes one out: abo takes out no file it did not commit, so move it out of the books first");
        }
        paths.retain(|p| written.contains(p) || tracked.contains(p) || self.root.join(p).exists());
        // Nor is one written over: a document or a PDF put where a file git
        // does not track already lies, other than it, would lose it.
        let in_way = |p: &str, b: &[u8]| self.root.join(p).exists() && std::fs::read(self.root.join(p)).map_or(true, |was| was != b);
        if let Some((p, _)) = also.iter().find(|(p, b)| !tracked.contains(p) && in_way(p, b)) {
            bail!("{p} is a file git does not track, where this change writes one: abo writes over no file it did not commit, so move it out of the books first");
        }
        let over = self.over(&paths, &new, &also);
        // Its line of the log, from the command its message holds: the one
        // value both are written from (MODEL.md §5.4).
        let log = crate::log::appended(&self.log.text, stamp, user.as_deref(), file.as_deref(), id, &argv).map_err(anyhow::Error::msg)?;
        let mut puts: Vec<(&str, &[u8])> = new.iter().filter(|(k, _)| paths.contains(k)).map(|(k, v)| (k.as_str(), v.as_bytes())).collect();
        puts.extend(also.iter().map(|(p, b)| (p.as_str(), b.as_slice())));
        puts.push((crate::log::PATH, log.as_bytes()));
        paths.push(crate::log::PATH.into());
        let removes: Vec<String> = gone.into_iter().chain(removed).collect();
        let commit = self.commit_as(true, stamp, &paths, &puts, &removes, &exec, &message(&subject, &argv, user.as_deref()))?;
        if commit.is_empty() {
            return Ok(None);
        }
        self.log.before = Some(std::mem::replace(&mut self.books, n));
        self.log.text = log;
        self.log.whats.push(subject);
        self.did = whats;
        self.differ.clear();
        over.into_iter().for_each(note);
        Ok(Some(commit))
    }

    /// Each of `paths` whose committed bytes are not abo's, that a change
    /// writing `new` and `also` writes over or takes out: a commit made by
    /// hand, or by an abo before the log, said with what it held (§8).
    fn over(&self, paths: &[String], new: &Files, also: &[(String, Vec<u8>)]) -> Vec<String> {
        let old = model::render(&self.books);
        let named: std::collections::BTreeMap<String, String> = hashed(&self.log.text, &self.books).into_iter().collect();
        let mut said = vec![];
        for p in paths.iter().filter(|p| ours(p) && *p != crate::log::PATH) {
            let Ok(held) = repo::git_bytes(&self.root, &format!("HEAD:{p}")) else { continue };
            let abos = match old.get(p) {
                Some(t) => t.as_bytes() == held,
                None => named.get(p) == Some(&sha256(&held)),
            };
            let now = new.get(p).map(|t| t.as_bytes().to_vec()).or_else(|| also.iter().find(|(q, _)| q == p).map(|(_, b)| b.clone()));
            if abos || now.as_deref() == Some(held.as_slice()) {
                continue;
            }
            let c = repo::git_in(&self.root, &["log", "-1", "--format=%h", "HEAD", "--", p]).map(|c| c.trim().to_string()).unwrap_or_default();
            let done = if now.is_some() { "written again" } else { "taken out" };
            let what = match String::from_utf8(held.clone()) {
                Ok(t) => {
                    // Each line it held that abo does not write, `+`; each
                    // abo writes that it did not hold, `-`.
                    let ours = old.get(p).map(String::as_str).unwrap_or_default();
                    let (a, b): (std::collections::BTreeSet<&str>, std::collections::BTreeSet<&str>) = (ours.lines().collect(), t.lines().collect());
                    let mut lines: Vec<String> = t.lines().filter(|l| !a.contains(l)).map(|l| format!("+{l}")).collect();
                    lines.extend(ours.lines().filter(|l| !b.contains(l)).map(|l| format!("-{l}")));
                    let more = if lines.len() > 12 { format!("\n    ... and {} lines more (git show {c}:{p})", lines.len() - 12) } else { String::new() };
                    format!(", where it held, as abo writes it otherwise:\n    {}{more}", lines[..lines.len().min(12)].join("\n    "))
                }
                Err(_) => format!(", which held a file of {} bytes abo's books do not name (git show {c}:{p})", held.len()),
            };
            said.push(format!("{p}: {done} over commit {c}, not abo's{what}"));
        }
        said
    }



    /// `paths`, each written as `puts` has it, those in `exec` executable, or
    /// removed as `removes` has it, committed with `msg`; empty where it
    /// changes nothing. Failed, the files are as they were, nothing staged.
    pub(crate) fn commit(&self, paths: &[String], puts: &[(&str, &[u8])], removes: &[String], exec: &[String], msg: &str) -> Result<String> {
        self.commit_as(false, &Stamp::now(&self.root)?, paths, puts, removes, exec, msg)
    }

    /// The books on their home's last commit, a change that waits made
    /// first, for what is no change of the log's: files written again, a
    /// file of books taken in (MODEL.md §5.6, §8).
    fn home(&mut self) -> Result<()> {
        if let (Some(why), Err(_)) = (&self.apart, crate::home::setup(&self.root)) {
            bail!("{why}");
        }
        crate::making::before_this(&self.root, "")?;
        if self.at() != head_of(&self.root) {
            *self = Store::open(&self.root)?;
        }
        Ok(())
    }

    /// Whether a commit can be made here: on the commit these books were
    /// read from, and with git's index free.
    fn ready(&self) -> Result<()> {
        if let Some(why) = &self.apart {
            bail!("{why}");
        }
        anyhow::ensure!(self.at() == head_of(&self.root), "the books' last commit changed as abo made this change, which is not made: another program moved it");
        free(&self.root)
    }

    /// A commit that changes no file, with `msg`: `abo restore`'s, where the
    /// log is taken as the books as it stands (MODEL.md §8).
    fn commit_empty(&self, msg: &str) -> Result<String> {
        self.ready()?;
        let stamp = Stamp::now(&self.root)?;
        let head = repo::git_in(&self.root, &["rev-parse", "HEAD"])?.trim().to_string();
        let tree = repo::git_in(&self.root, &["rev-parse", "HEAD^{tree}"])?;
        let _held = repo::Unstopped::new();
        begin(&self.root, "put", &Began::at(&self.root, &head), &[], &[])?;
        let r = commit_tree(&self.root, &stamp, &head, tree.trim(), msg, &[], |began| begin(&self.root, "put", began, &[], &[]));
        let after = recover(&self.root);
        let commit = r?;
        if let Err(e) = after {
            unfinished(&e);
        }
        self.at.replace(head_of(&self.root));
        Ok(commit)
    }

    /// `commit`, signed with `stamp`; with a `line` added to the log, or not.
    #[allow(clippy::too_many_arguments)]
    fn commit_as(&self, line: bool, stamp: &Stamp, paths: &[String], puts: &[(&str, &[u8])], removes: &[String], exec: &[String], msg: &str) -> Result<String> {
        // No paths given to git is every path to git: the whole tree
        // added and committed, what it ignores too.
        anyhow::ensure!(!paths.is_empty(), "abo has nothing to commit; this is a bug in abo");
        self.ready()?;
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
        let head = repo::git_in(&self.root, &["rev-parse", "HEAD"])?.trim().to_string();
        // Not stopped from here until the commit is made, or taken back
        // (MODEL.md §8).
        let _held = repo::Unstopped::new();
        let began = Began::at(&self.root, &head);
        begin(&self.root, "aside", &began, paths, &[])?;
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
            // And the files where there was none.
            made.extend(puts.iter().map(|(p, _)| p.to_string()).filter(|p| !aside.iter().any(|(at, _)| *at == self.root.join(p))));
            made.sort();
            made.dedup();
            begin(&self.root, "put", &began, paths, &made)?;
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
            // HEAD's tree with these paths as the disk holds them, in an
            // index of abo's own: what else is staged stays so, as `git
            // commit -- <paths>` leaves it.
            let index = in_git(&self.root, "abo-index").context("git names no place for abo's index")?;
            cleared(&index);
            let env = [("GIT_INDEX_FILE", index.to_string_lossy().into_owned())];
            let r = (|| -> Result<String> {
                repo::git_env(&self.root, &["read-tree", &head], &env)?;
                // Each path as it is, never a pattern: a name may hold `*` or
                // `[`; and added though .gitignore names it, as `contract~`.
                let mut add = vec!["--literal-pathspecs", "add", "-A", "--force", "--"];
                add.extend(paths.iter().map(String::as_str));
                repo::git_env(&self.root, &add, &env)?;
                let tree = repo::git_env(&self.root, &["write-tree"], &env)?;
                // Written back as the last commit has it, there is nothing to
                // commit; its line of the log alone is no change.
                // Not so `abo restore`, which adds no line: the log is what it
                // may have to write.
                let changed = repo::git_in(&self.root, &["diff-tree", "--name-only", "-r", "-z", &head, tree.trim()])?;
                if changed.split('\0').all(|p| p.is_empty() || (line && p == crate::log::PATH)) {
                    if !changed.is_empty() {
                        match repo::git_bytes(&self.root, &format!("HEAD:{}", crate::log::PATH)) {
                            Ok(b) => put(&self.root, crate::log::PATH, &b)?,
                            Err(_) => std::fs::remove_file(self.root.join(crate::log::PATH))?,
                        }
                    }
                    // Its files are as they are to be: kept.
                    begin(&self.root, "kept", &began, paths, &[])?;
                    return Ok(String::new());
                }
                commit_tree(&self.root, stamp, &head, tree.trim(), msg, &env, |began| begin(&self.root, "put", began, paths, &made))
            })();
            cleared(&index);
            r
        })();
        // The change is made once HEAD is moved to its commit: what is left is
        // git's index, and what was moved aside, which `recover` does after
        // a kill too. Not made, the files are put back as they were; where
        // that fails, the next abo does it.
        let after = recover(&self.root);
        let commit = match r {
            Ok(c) => {
                if let (false, Err(e)) = (c.is_empty(), after) {
                    unfinished(&e);
                }
                c
            }
            Err(e) => {
                return Err(match after {
                    Err(r) => e.context(format!("and abo could not yet put the files back as they were ({r:#}); the next abo command does")),
                    Ok(_) => e,
                })
            }
        };
        self.at.replace(head_of(&self.root));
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
    pub fn git_holds_undo_up(&self) -> Result<Option<Problem>> {
        if let Some(f) = repo::git_in(&self.root, &["diff", "--cached", "--name-only", "-z"])?.split('\0').find(|f| !f.is_empty()) {
            // Not committed: a commit of it would be the last, and abo's own
            // change could no longer be taken back.
            let why = Problem::new(format!("{f} is staged and not committed, and `abo undo` takes nothing back while anything is: unstage it "));
            return Ok(Some(why.with(Mend::Unstage(f.into()), |c| format!("({}); committed, it would be the last change, and abo's could not be undone", c.run()))));
        }
        let touched = repo::git_in(&self.root, &["diff-tree", "--no-commit-id", "--name-only", "-z", "-r", "HEAD"]).unwrap_or_default();
        let touched: Vec<&str> = touched.split('\0').filter(|f| !f.is_empty()).collect();
        if !touched.is_empty() {
            // Ignored too: git writes over what .gitignore names, `a~` say.
            // Every file not tracked, whatever status.showUntrackedFiles says.
            let mut status = vec!["--literal-pathspecs", "status", "--porcelain", "-z", "--ignored", "--untracked-files=all", "--"];
            status.extend(touched.iter().copied());
            if let Some(f) = porcelain(&repo::git_in(&self.root, &status)?).into_iter().find(|f| !self.as_before(f)) {
                return Ok(Some(Problem::new(format!("{f} is where the last change wrote, and holds something not committed, which `abo undo` would write over: move it elsewhere first; committed, it would be the last change, and not abo's to undo"))));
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
                        return Ok(Some(Problem::new(format!("{} is not writable, and `abo undo` would change what is in it: make it writable first", d.strip_prefix(&self.root).unwrap_or(&d).display()))));
                    }
                }
            }
            // A file not committed where the change has a directory.
            for p in &touched {
                for a in Path::new(p).ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()) {
                    if std::fs::symlink_metadata(self.root.join(a)).is_ok_and(|m| !m.is_dir()) {
                        let a = a.display();
                        return Ok(Some(Problem::new(format!("{a} is where the last change has a directory, and is a file or a link not committed, which `abo undo` would write over: move it elsewhere"))));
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
    /// Undo is defined while HEAD is abo's last commit and appended the
    /// log's last line (MODEL.md §5.3).
    pub fn undo_refused(&self) -> Result<Option<Problem>> {
        if let Some(why) = &self.log.broken {
            return Ok(Some(why.clone()));
        }
        let head = repo::git_in(&self.root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
        let full = repo::git_in(&self.root, &["rev-parse", "HEAD"])?;
        // Not abo's last commit: a commit by hand, or HEAD reset past it.
        let passed = crate::home::is_own(&self.root) && repo::git_in(&self.root, &["rev-parse", "--verify", "-q", &format!("{LAST}^{{commit}}")]).is_ok_and(|m| m.trim() != full.trim());
        if passed {
            let after = if self.problems.is_empty() { "" } else { ", once what `abo check` lists is mended" };
            return Ok(Some(Problem::new(format!("the last commit, {head}, is not a change abo made, and `abo undo` takes back only abo's own last change: abo's before it can no longer be undone so. Yours is taken back with git as you see fit; what abo booked, as any entry, by `abo revert`{after}"))));
        }
        if repo::git_in(&self.root, &["rev-parse", "--verify", "-q", "HEAD~1"]).is_err() {
            return Ok(Some(Problem::new("the last change opened the books; there is nothing before it to go back to")));
        }
        // A restore appends no line, though it may write lines back: the
        // change undo would take back is not its (§5.3).
        if repo::git_in(&self.root, &["log", "-1", "--format=%B", "HEAD"])?.lines().any(|l| l == crate::command::shell(&["restore"])) {
            return Ok(Some(Problem::new(format!("the last change, {head}, is `abo restore`, which wrote abo's files again and added no line to the log: `abo undo` takes back only a change of the books' own, and none is the last; take one back by `abo revert`"))));
        }
        // HEAD appended the log's last line, and no other.
        let at = |rev: &str| repo::git_bytes(&self.root, &format!("{rev}:{}", crate::log::PATH)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let (now, was) = (at("HEAD"), at("HEAD~1"));
        let appended = now.strip_prefix(was.as_str()).is_some_and(|l| l.lines().count() == 1);
        if !appended || now != self.log.text {
            return Ok(Some(Problem::new(match now == was {
                true => format!("the last change, {head}, wrote abo's files again and added no line to the log: `abo undo` takes back only a change of the books' own, and none is the last"),
                false => format!("the last commit, {head}, is not a change abo made, and `abo undo` takes back only abo's own last change"),
            })));
        }
        // A change not committed: taken out, which would be the last
        // change, and abo's could not be undone.
        if let Some(why) = self.hand_edit_as(true)? {
            return Ok(Some(why));
        }
        if let Some(why) = self.git_holds_undo_up()? {
            return Ok(Some(why));
        }
        // What the model's undo refuses: an issued invoice taken back.
        let Some(before) = &self.log.before else { return Ok(Some(Problem::new("the last line of the log has nothing before it to go back to"))) };
        if let Err(why) = model::undo(&self.books, before) {
            return Ok(Some(Problem::new(why)));
        }
        Ok(None)
    }

    /// The PDF of invoice or credit note `id`, if the books have it.
    pub fn pdf(&self, id: model::EntryId) -> Option<Vec<u8>> {
        std::fs::read(self.pdf_path(id)?).ok()
    }

    /// Where that is: of an invoice written elsewhere, or its credit note,
    /// the PDF filed with it.
    fn pdf_path(&self, id: model::EntryId) -> Option<PathBuf> {
        Some(self.root.join(match self.books.documents.iter().find(|(_, d)| d.invoice() == Some(id)) {
            Some((hash, d)) => d.path(hash),
            None => model::invoice_path(&self.books.number_text(id)?, "pdf"),
        }))
    }

    /// Whether the books have that PDF, without reading it.
    pub fn has_pdf(&self, id: model::EntryId) -> bool {
        self.pdf_path(id).is_some_and(|p| p.is_file())
    }

    /// A filed document's bytes, by the path it is filed at: only a document
    /// the books name, never another file.
    pub fn document(&self, path: &str) -> Option<Vec<u8>> {
        self.books.documents.iter().any(|(h, d)| d.path(h) == path).then(|| std::fs::read(self.root.join(path)).ok()).flatten()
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
        let last = self.log.text.lines().last().and_then(crate::log::Line::read).context("the log holds no change to take back")?;
        self.undo_of(&last.name())
    }

    /// Take back the change of this name, while it is the last.
    pub fn undo_of(&mut self, name: &str) -> Result<String> {
        self.make(Change::new(Work::Undo(name.into()), vec![])?)?.context("the undo changed nothing; this is a bug in abo")
    }

    /// The undo of the change `name`, worked out: abo's files from the state
    /// it gives; every other file the change wrote, as the commit before it
    /// holds it.
    pub(crate) fn plan_undo(&self, name: &str) -> Result<Plan> {
        let refused_for = |why: String, of: model::Subject| anyhow::Error::from(Refused::of(vec![Violation { of, ..Violation::new("OP", why) }]));
        let refused = |why: String| refused_for(why, model::Subject::None);
        let instead = |words: &[&str]| model::Subject::Do(vec![words.iter().map(|w| w.to_string()).collect()]);
        let last = self.log.text.lines().last().and_then(crate::log::Line::read).context("the log holds no change to take back")?;
        if last.name() != name {
            let what = self.log.whats.last().cloned().unwrap_or_default();
            return Err(refused_for(format!("the change to take back is not the last one, which is now \"{what}\", by {} <{}>: an undo takes back the last change alone, and nothing is undone", last.name, last.email), instead(&["undo"])));
        }
        // An invoice issued is cancelled, whatever else holds the undo up.
        let issued = self.books.number_text(self.books.entries.len()).filter(|_| matches!(self.books.entries.last().map(|e| &e.kind), Some(model::Kind::Invoice { .. })));
        let after = self.log.before.as_ref().map(|b| model::undo(&self.books, b)).transpose().map_err(|why| refused_for(why, issued.map_or(model::Subject::None, |n| instead(&["credit", &n]))))?;
        // Of these books as they were, where it was made before: made, it
        // was not refused.
        let at = self.at();
        if at == head_of(&self.root) {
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
        let out = repo::git_in(&self.root, &["blame", "--porcelain", "-L", &format!("{from},{to}"), "--", crate::log::PATH]).unwrap_or_default();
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
/// document, every PDF abo issued, and the opening.
fn hashed(log: &str, m: &Books) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = m.documents.iter().map(|(h, d)| (d.path(h), h.clone())).collect();
    for id in 1..=m.entries.len() {
        if let (Some(n), model::Kind::Invoice { pdf, .. } | model::Kind::CreditNote { pdf, .. }) = (m.number_text(id), &m.entries[id - 1].kind) {
            v.push((model::invoice_path(&n, "pdf"), pdf.clone()));
        }
    }
    if let Some(l) = log.lines().next().and_then(crate::log::Line::read) {
        if l.command.contains("--from=") && !l.file.is_empty() {
            v.push((OPENING.into(), l.file));
        }
    }
    v
}

/// What is wrong with the files beside the state (MODEL.md §8, kind 2):
/// one not as its hash says, missing, or, under `bills/`, `contracts/` or
/// `invoices/`, one the state does not name.
fn documents(root: &Path, log: &str, m: &Books) -> Vec<Problem> {
    let mut problems = vec![];
    let binaries = hashed(log, m);
    let named: std::collections::HashSet<&str> = binaries.iter().map(|(p, _)| p.as_str()).collect();
    let kept = repo::git_in(root, &["ls-files", "-z", "--", "bills", "contracts", "invoices"]).unwrap_or_default();
    for f in kept.split('\0').filter(|f| !f.is_empty() && !named.contains(f) && !rendered(f)) {
        problems.push(Problem::new(format!("{f}: a file the books do not name, where abo keeps their documents; ")).with(Mend::Restore, |c| format!("{c} takes it out")));
    }
    // What HEAD holds: a document on disk alone is in no clone (G-O1).
    let committed: std::collections::BTreeSet<String> = repo::git_in(root, &["ls-tree", "-r", "--name-only", "HEAD", "--", "bills", "contracts", "invoices", OPENING]).unwrap_or_default().lines().map(str::to_string).collect();
    let back = |c: &Mend| format!("{c} puts it back as abo's commits hold it");
    for (rel, hash) in binaries {
        match std::fs::read(root.join(&rel)) {
            Ok(bytes) if sha256(&bytes) == hash && !committed.is_empty() && !committed.contains(&rel) => {
                let commit = Mend::Commit { files: vec![rel.clone()], loose: vec![rel.clone()] };
                problems.push(Problem::new(format!("{rel}: not committed: commit it ")).with(commit, |c| format!("({})", c.run())))
            }
            Ok(bytes) if sha256(&bytes) == hash => {}
            Ok(_) => problems.push(Problem::new(format!("{rel}: changed since it was filed: its hash is not the one the books hold; ")).with(Mend::Restore, back)),
            Err(_) => problems.push(Problem::new(format!("{rel}: missing; ")).with(Mend::Restore, back)),
        }
    }
    problems
}

/// How a file's text differs from abo's at line `at` (from 0), the first
/// where they differ, or past the end of the shorter: what each says there.
fn differs(a: &str, b: &str, at: usize) -> String {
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

const UNDER_WAY: &str = "git is in the middle of something in the books: ";

/// What git is in the middle of in the books, if anything, said with its
/// own two ways out of it.
fn under_way(root: &Path) -> Option<Problem> {
    let git = root.join(repo::git_in(root, &["rev-parse", "--git-dir"]).ok()?.trim());
    let (what, go_on) = if git.join("MERGE_HEAD").exists() {
        ("merge", "git commit")
    } else if git.join("rebase-merge").exists() || git.join("rebase-apply").exists() {
        ("rebase", "git rebase --continue")
    } else if git.join("CHERRY_PICK_HEAD").exists() {
        ("cherry-pick", "git cherry-pick --continue")
    } else if git.join("REVERT_HEAD").exists() {
        ("revert", "git revert --continue")
    } else {
        return None;
    };
    Some(Problem::new(format!("finish the {what} git is in the middle of — settle each file it names, git add it, then {go_on} — or call it off ")).with(Mend::CallOff(what), |c| format!("({}), which puts the books back as they were before it", c.run())))
}

/// The books' files that hold a change not committed: abo's own, which
/// `abo restore` writes again, and those under `templates/` and
/// `corporate/`, which abo would commit as its own. The hand journal is the
/// person's, and nothing there holds anything up (MODEL.md §8).
fn edited(root: &Path) -> Result<Vec<String>> {
    let mut paths: Vec<&str> = OURS.to_vec();
    paths.extend(["templates", "corporate"]);
    let mut status = vec!["status", "--porcelain", "-z", "--untracked-files=no", "--"];
    status.extend(&paths);
    let mut files = porcelain(&repo::git_in(root, &status)?);
    // Not committed, and abo's all the same: written by `render`, or a
    // file beside the state. Taken out by `abo restore`.
    let mut read = vec!["status", "--porcelain", "-z", "--untracked-files=all", "--"];
    read.extend(OURS);
    let untracked = repo::git_in(root, &read)?;
    for f in porcelain(&untracked).into_iter().filter(|f| rendered(f) || f == OPENING || f == crate::log::PATH) {
        if !files.contains(&f) && repo::git_in(root, &["--literal-pathspecs", "ls-files", "--error-unmatch", "--", &f]).is_err() {
            files.push(f);
        }
    }
    // The bytes on disk, compared by abo: a file git's stat cache or its
    // line-ending conversion calls unchanged may not be (MODEL §8).
    for f in unlike(root, "HEAD", &paths) {
        if !files.contains(&f) {
            files.push(f);
        }
    }
    files.retain(|f| f != HAND);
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
            let out = crate::gixed::hashes(root, &on_disk).or_else(|| {
                use std::io::Write as _;
                let mut c = repo::git().current_dir(root).args(["hash-object", "--no-filters", "--stdin-paths"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
                let mut stdin = c.stdin.take()?;
                let list: String = on_disk.iter().map(|p| format!("{p}\n")).collect();
                let writer = std::thread::spawn(move || stdin.write_all(list.as_bytes()));
                let out = c.wait_with_output().ok()?;
                writer.join().ok()?.ok()?;
                out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect::<Vec<_>>())
            });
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

/// core.autocrlf as the copy's git is set, among the settings a command
/// keeps: the value before the one abo runs git with, which stands last.
fn converting(root: &Path) -> Option<String> {
    let mut all = repo::settings(root, "core.autocrlf")?;
    all.pop()?;
    Some(all.pop().unwrap_or_default().trim().to_lowercase())
}

/// What makes this copy's git write abo's files otherwise than HEAD holds
/// them, or read them otherwise than they are: `core.autocrlf` true or
/// input, or a `text`, `eol` or `crlf` attribute on one of them. Said with
/// how it is turned off (MODEL §8): what, and the mend.
pub(crate) fn converts(root: &Path) -> Option<(String, Problem)> {
    // As the copy's git is set, not as abo runs it.
    let autocrlf = converting(root).unwrap_or_else(|| std::process::Command::new(repo::git_path()).current_dir(root).args(["config", "--get", "core.autocrlf"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase()).unwrap_or_default());
    if ["true", "input", "yes", "on", "1"].contains(&autocrlf.as_str()) {
        return Some((format!("this copy's git converts line endings, as core.autocrlf is {autocrlf}: it writes a carriage return into each line of a file it checks out, or reads past one written, where abo reads the bytes"), Problem::new("turn off git's conversion of line endings in the books ").with(Mend::NoConversion, |c| format!("({})", c.run()))));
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
        Problem::new(format!("take `{said}`, which makes git convert line endings, out of .gitattributes, or .git/info/attributes, where it is given, and commit that")),
    ))
}

/// How `files` are committed by hand: those git does not track added
/// first; those deleted or renamed, already staged, committed as they are.
fn commit_command(root: &Path, files: &[String]) -> Mend {
    let loose = files.iter().filter(|f| repo::git_in(root, &["--literal-pathspecs", "ls-files", "--error-unmatch", "--", f]).is_err() && root.join(f).symlink_metadata().is_ok()).cloned().collect();
    Mend::Commit { files: files.to_vec(), loose }
}

/// How each of `files` is taken out, by what git holds of it: one the last
/// commit lacks, moved out of the books, unstaged first if staged; one it
/// holds otherwise, put back as it holds it; one as it holds it, index and
/// all, its edit committed already by hand, by reverting the commits made
/// by hand that changed it, named; none such, by hand alone.
fn taken_out(root: &Path, files: &[String]) -> Problem {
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
    let owned = |fs: &[&String]| fs.iter().map(|f| f.to_string()).collect::<Vec<_>>();
    let mut ways = vec![];
    if !changed.is_empty() {
        ways.push(Problem::new("take it out ").with(Mend::PutBack(owned(&changed)), |c| format!("({}), which puts back what the last commit holds", c.run())));
    }
    if !new_staged.is_empty() {
        ways.push(Problem::new(format!("unstage {} ", q(&new_staged))).with(Mend::Untrack(owned(&new_staged)), |c| format!("({}, which keeps the file) and move it out of the books, as the last commit holds none of it", c.run())));
    }
    if !new_loose.is_empty() {
        ways.push(Problem::new(format!("move {} out of the books, as the last commit holds none of it", q(&new_loose))));
    }
    // Committed as it is: no commit is named to revert, as which one brought
    // what is amiss, and what later commits stand on it, git alone cannot
    // say. It is mended by hand, and committed; git log shows what changed.
    if !committed.is_empty() {
        ways.push(Problem::new(format!("{} is committed as it is: mend it by hand and commit it yourself (git log -p -- {0} shows each change to it)", q(&committed))));
    }
    ways.into_iter().reduce(|a, b| a.joined("; ", b)).unwrap_or_else(|| Problem::new("nothing git holds to put back: it is mended by hand"))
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

fn put(root: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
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
    if let Some(u) = user {
        m += &format!("\nGateway-User: {}\n", one(u));
    }
    m
}

/// A directory taken out when it goes out of use.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `name` in the books' git directory, as git finds it: in a worktree's
/// too, where `.git` is a file.
fn in_git(root: &Path, name: &str) -> Option<std::path::PathBuf> {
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
    OVER.with(|o| o.borrow_mut().push(said));
}

/// A change is made, and abo could not end it: the next one does.
pub(crate) fn unfinished(e: &anyhow::Error) {
    note(format!("the change is made; what abo does after it failed ({e:#}), and the next abo command does it"));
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

/// The tree `tree` committed on `head` with `msg`, as `git commit` commits
/// it: its pre-commit hook run first, with the index `env` names, which may
/// refuse it, and its post-commit hook after. `record` is given what
/// `recover` needs, the commit among it, before any ref moves.
///
/// The change is made at one instant. In books that are their own home, git
/// moves HEAD and abo's last commit together (MODEL.md §5.4). In a clone,
/// the home takes the commit (`home::send`), and HEAD follows it: stopped
/// between, these books are behind their home, as after a teammate's change.
/// Its short hash.
fn commit_tree(root: &Path, stamp: &Stamp, head: &str, tree: &str, msg: &str, env: &[(&str, String)], record: impl FnOnce(&Began) -> Result<()>) -> Result<String> {
    repo::git_env(root, &["hook", "run", "--ignore-missing", "pre-commit"], env)?;
    // As `git commit -m` writes it: each line without the blanks it ends
    // in, no blank line first or last, nor two in a row.
    let mut lines: Vec<&str> = vec![];
    for l in msg.lines().map(str::trim_end) {
        if !(l.is_empty() && lines.last().is_none_or(|p| p.is_empty())) {
            lines.push(l);
        }
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    let msg = lines.join("\n") + "\n";
    let c = repo::git_env(root, &["commit-tree", tree, "-p", head, "-m", &msg], &stamp.env())?.trim().to_string();
    record(&Began { new: Some(c.clone()), ..Began::at(root, head) })?;
    let sent = crate::home::send(root, &c, false)?;
    if let Err(e) = move_head(root, head, &c, crate::home::is_own(root), &format!("commit: {}", lines.first().copied().unwrap_or_default())) {
        if !sent {
            return Err(e);
        }
        // Made, all the same (MODEL.md §5): the next abo follows the home.
        note(format!("the books' home took the change, and it is made; these books could not follow it yet ({e:#}), and the next command that changes them brings them forward to it"));
    }
    // Ignored: the commit is made, and git ignores this hook's answer too.
    let _ = repo::git_in(root, &["hook", "run", "--ignore-missing", "post-commit"]);
    Ok(repo::git_in(root, &["rev-parse", "--short", &c]).map_or_else(|_| c[..7].to_string(), |s| s.trim().to_string()))
}

/// HEAD moved from `old` to `new`, and with `last` abo's last commit, at one
/// instant: the one place abo moves HEAD of books that are there already
/// (MODEL.md §5.8). What waited, if `new` is it, waits no more.
fn move_head(root: &Path, old: &str, new: &str, last: bool, why: &str) -> Result<()> {
    let mut refs = format!("start\nupdate HEAD {new} {old}\n");
    if last {
        refs += &format!("update {LAST} {new}\n");
    }
    if repo::git_in(root, &["rev-parse", "--verify", "-q", crate::home::SENT]).is_ok_and(|s| s.trim() == new) {
        refs += &format!("delete {}\n", crate::home::SENT);
    }
    refs += "prepare\ncommit\n";
    // A git stopped once it had moved them says it failed: HEAD says.
    repo::git_input(root, &["update-ref", "-m", why, "--stdin"], &[], refs.as_bytes()).map(drop).or_else(|e| if head_of(root) == new { Ok(()) } else { Err(e) })
}

/// HEAD's commit, whole; empty where it has none.
fn head_of(root: &Path) -> String {
    repo::head(root)
}

/// A file of abo's in git's directory taken out, with the lock a git killed
/// over it left: abo's alone, and one abo at a time holds the books.
pub(crate) fn cleared(p: &Path) {
    let _ = std::fs::remove_file(p);
    let mut lock = p.as_os_str().to_owned();
    lock.push(".lock");
    let _ = std::fs::remove_file(lock);
}

/// Refused where a git that is not abo's holds the index, before anything is
/// changed: abo could make the change, but not the index after it.
fn free(root: &Path) -> Result<()> {
    match in_git(root, "index.lock").filter(|l| l.exists()) {
        Some(l) => bail!("another git holds the books' index, or one stopped left {}; where no git is running, take that file out", l.display()),
        None => Ok(()),
    }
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

/// git's index made as HEAD holds `paths`.
fn as_head(root: &Path, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    staged(root, |env| {
        // Taken out first, so that git reads each file again: one whose size
        // is another than its entry says, it takes for changed unread.
        for mut git in [vec!["update-index", "--force-remove", "--"], vec!["--literal-pathspecs", "reset", "-q", "--"]] {
            git.extend(paths.iter().map(String::as_str));
            repo::git_env(root, &git, env)?;
        }
        // So that a git that only compares times sees no change in them.
        let _ = repo::git_env(root, &["update-index", "-q", "--refresh"], env);
        Ok(())
    })
}

/// HEAD brought forward from `old` to `new`, which is after it, and the files
/// with it: refused, nothing changed, where a file changed or not committed
/// is in the way. Stopped half way, `recover` ends it.
pub(crate) fn forward(root: &Path, old: &str, new: &str) -> Result<()> {
    // What writing the files would meet, before any is written.
    in_copy(root, false, |env| {
        // Ignored: not refreshed, a file only looks changed, and git says so below.
        let _ = repo::git_env(root, &["update-index", "-q", "--refresh"], env);
        repo::git_env(root, &["read-tree", "-n", "-m", "-u", old, new], env).map(drop)
    })?;
    follow(root, old, new, false, "abo: brought forward")
}

/// HEAD moved from `old` to `new`, and with `last` abo's last commit
/// (`move_head`), then the files that differ between them written as `new` holds
/// them, recorded first: stopped anywhere, `recover` writes them as HEAD,
/// moved or not, holds them, and puts the two refs together.
pub(crate) fn follow(root: &Path, old: &str, new: &str, last: bool, why: &str) -> Result<()> {
    free(root)?;
    let paths: Vec<String> = repo::git_in(root, &["diff-tree", "--name-only", "--no-renames", "-r", "-z", old, new])?.split('\0').filter(|p| !p.is_empty()).map(String::from).collect();
    let _held = repo::Unstopped::new();
    begin(root, "forward", &Began { new: last.then(|| new.into()), ..Began::at(root, old) }, &paths, &[])?;
    match (move_head(root, old, new, last, why), recover(root)) {
        (Ok(()), Err(e)) => Err(e.context("it is made, and the files it changes could not be written out yet: the next abo does that, once what stops it is mended")),
        (r, back) => back.and(r),
    }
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
        let log = crate::log::appended("", &stamp, repo::user().as_deref(), None, &change_id()?, &argv).map_err(anyhow::Error::msg)?;
        put(dir, crate::log::PATH, log.as_bytes())?;
        repo::git_in(dir, &["add", "-A"])?;
        // Added though a .gitignore names `*.log`.
        repo::git_in(dir, &["add", "--force", "--", crate::log::PATH])?;
        let what = format!("Open the books for {}", b.config.company.name);
        repo::git_env(dir, &["commit", "-q", "-m", &message(&what, &argv, repo::user().as_deref())], &stamp.env())?;
        // New books are their own home (MODEL.md §8).
        crate::home::own(dir, Some("master"));
        repo::git_in(dir, &["update-ref", LAST, "HEAD"])?;
        Ok(repo::git_in(dir, &["rev-parse", "--short", "HEAD"])?.trim().to_string())
    })
}

/// The start of the name of the directory new books are made in, within the
/// one they are opened in.
const NEW: &str = ".abo-new-";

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
        begin(&new, "opened", &Began::at(&new, &head_of(&new)), &[], &[])?;
        let _held = repo::Unstopped::new();
        std::fs::rename(new.join(".git"), dir.join(".git")).context("the books could not be moved into place")?;
        recover(dir)?;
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
        self.home()?;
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
        // Checked in a directory of their own, before these are changed.
        let tried = Gone(self.root.join(".abo/incoming"));
        let _ = std::fs::remove_dir_all(&tried.0);
        let who = Stamp::now(&self.root).map_err(|_| NoIdentity)?;
        import(&tried.0, &bundle.canonicalize()?, Some((who.name, who.email)))?;
        forward(&self.root, &head, &new)?;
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
        if self.differ.iter().any(|f| f.starts_with("journal/")) {
            let dir = in_git(&self.root, "abo-rendered").context("the books' git directory cannot be found")?;
            let _ = std::fs::remove_dir_all(&dir);
            for (k, v) in model::render(&self.books).iter().filter(|(k, _)| k.starts_with("journal/")) {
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

/// Where a change says what it is changing until it is made — its kind,
/// the commit it began on, its paths — so that one stopped half way, a
/// process killed, is taken back by the next abo to hold the books
/// (`repo::lock`). In git's own directory: a commit writes there, `.abo`
/// may not be writable.
/// Whether a change stopped half way in the books at `root`: its record is
/// there, for whoever takes the books' lock next to take it back.
pub fn stopped(root: &Path) -> bool {
    changing(root).is_ok_and(|p| p.exists())
}

fn changing(root: &Path) -> Result<PathBuf> {
    let git = root.join(".git");
    Ok(if git.is_dir() { git.join("abo-changing") } else { root.join(repo::git_in(root, &["rev-parse", "--git-path", "abo-changing"])?.trim()) })
}

/// Where the refs stood as a change began, and its commit, once there is one.
struct Began {
    head: String,
    /// abo's last commit, in books that are their own home.
    last: Option<String>,
    new: Option<String>,
}

impl Began {
    fn at(root: &Path, head: &str) -> Began {
        let last = repo::git_in(root, &["rev-parse", "--verify", "-q", LAST]).ok().map(|h| h.trim().to_string());
        Began { head: head.into(), last, new: None }
    }
}

/// Records that `paths` are being changed, as `kind`: `aside` while what is
/// there is moved aside, `put` once all is and what comes is written, with
/// what it `made`, files and directories that were not there; `kept` where what was written is to stay though
/// nothing is committed; `forward` where HEAD moves to a commit there
/// already; `opened` for new books. Written whole or not at all: the kind,
/// where the refs stood, each path, then after an empty one, which no path
/// is, each file and directory made.
fn begin(root: &Path, kind: &str, began: &Began, paths: &[String], made: &[String]) -> Result<()> {
    anyhow::ensure!(!trying(), "a command that is only tried writes nothing");
    let at = changing(root)?;
    let or = |o: &Option<String>| o.clone().unwrap_or_else(|| "-".into());
    let mut s = format!("{kind}\0{} {} {}", began.head, or(&began.last), or(&began.new));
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
    write_whole(&at, s.as_bytes(), false).context("abo could not record the change it begins")
}

/// Where `paths[i]` is moved aside, if it is (`Store::commit`).
fn aside_of(root: &Path, i: usize, rel: &str) -> Option<PathBuf> {
    let at = root.join(rel);
    let name = at.file_name()?.to_string_lossy().into_owned();
    [root.join(".abo/aside").join(i.to_string()), at.with_file_name(format!(".{name}.abo-aside-{i}~"))].into_iter().find(|a| std::fs::symlink_metadata(a).is_ok())
}

/// Those of `paths` the last commit holds. Git failing is an error, never
/// taken for a file it does not hold, which would be taken out.
fn in_head(root: &Path, paths: &[String]) -> Result<std::collections::BTreeSet<String>> {
    if paths.is_empty() {
        return Ok(Default::default());
    }
    let mut args = vec!["ls-tree", "-r", "-z", "--name-only", "HEAD", "--"];
    args.extend(paths.iter().map(String::as_str));
    Ok(repo::git_in(root, &args)?.split('\0').filter(|p| !p.is_empty()).map(String::from).collect())
}

/// The change recorded by `begin` ended: taken back where HEAD is the commit
/// it began on, else what was left of it done; nothing recorded, nothing
/// done. Taken back, each file is as it was: what was moved aside put back,
/// what was written in its place taken out, and abo's last commit as it
/// stood. Made, git's index is as HEAD has its paths. True when something
/// was taken back. Failed, the record stays, for the next abo to try again;
/// stopped, what it did is done again.
pub(crate) fn recover(root: &Path) -> Result<bool> {
    let at = changing(root)?;
    let Ok(s) = std::fs::read_to_string(&at) else { return Ok(false) };
    let mut parts = s.split('\0');
    let (kind, refs) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let rest: Vec<String> = parts.map(String::from).collect();
    let (paths, made) = match rest.iter().position(String::is_empty) {
        Some(i) => (rest[..i].to_vec(), rest[i + 1..].to_vec()),
        None => (rest, vec![]),
    };
    // An abo before this one recorded HEAD alone.
    let mut refs = refs.split(' ').map(|r| Some(r).filter(|r| *r != "-"));
    let before = refs.clone().count() == 1;
    let (head, last, new) = (refs.next().flatten().unwrap_or_default(), refs.next().flatten(), refs.next().flatten());
    let now = head_of(root);
    anyhow::ensure!(!now.is_empty() || head.is_empty() || kind == "opened", "git does not say which commit the books are at, so a change stopped half way is left as it is for the next abo to end");
    if kind == "opened" {
        // The books are there, in `.git`: their files written out of it.
        repo::git_in(root, &["checkout-index", "-q", "-a", "-f"])?;
        staged(root, |env| {
            // Ignored: not refreshed, a file only looks changed, and git says so below.
            let _ = repo::git_env(root, &["update-index", "-q", "--refresh"], env);
            Ok(())
        })?;
        for e in std::fs::read_dir(root)?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(NEW)) {
            let _ = std::fs::remove_dir_all(e.path());
        }
        std::fs::remove_file(&at)?;
        return Ok(false);
    }
    let undone = now == head;
    if let Some(new) = new {
        // The two refs move together; a kill between them parts them.
        let held = repo::git_in(root, &["rev-parse", "--verify", "-q", LAST]).ok().map(|h| h.trim().to_string());
        if undone && held.as_deref() == Some(new) {
            match last {
                Some(l) => repo::git_in(root, &["update-ref", LAST, l])?,
                None => repo::git_in(root, &["update-ref", "-d", LAST])?,
            };
        } else if now == new && last.is_some() && held.as_deref() == last {
            repo::git_in(root, &["update-ref", LAST, new])?;
        }
    }
    if kind == "undo" || kind == "forward" {
        // Each path as HEAD has it, whichever of the two it is. `undo`, of an
        // abo before this one, reverted with git.
        if kind == "undo" && undone {
            // Ignored: none under way, there is nothing to call off.
            let _ = repo::git_in(root, &["revert", "--abort"]).or_else(|_| repo::git_in(root, &["revert", "--quit"]));
        }
        if kind == "forward" || undone {
            let held = in_head(root, &paths)?;
            let held: Vec<&str> = paths.iter().map(String::as_str).filter(|p| held.contains(*p)).collect();
            // What goes before what comes: a file may take a directory's place.
            for p in paths.iter().filter(|p| !held.contains(&p.as_str())) {
                let _ = std::fs::remove_file(root.join(p));
                for d in Path::new(p).ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()) {
                    if std::fs::remove_dir(root.join(d)).is_err() {
                        break;
                    }
                }
            }
            as_head(root, &paths)?;
            if !held.is_empty() {
                let mut out = vec!["checkout-index", "-q", "-f", "--"];
                out.extend(held.iter().copied());
                repo::git_in(root, &out)?;
                as_head(root, &paths)?;
            }
        }
    } else if undone && kind != "kept" && !paths.is_empty() {
        // What writing made, each file where there was none and each
        // directory, deepest first; then what was there, in its place at once.
        let mut made = made;
        if before && kind == "put" {
            let held = in_head(root, &paths)?;
            made.extend(paths.iter().enumerate().filter(|(i, p)| aside_of(root, *i, p).is_none() && !held.contains(*p)).map(|(_, p)| p.clone()));
        }
        made.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
        // One being written as abo was stopped.
        for p in &paths {
            let _ = std::fs::remove_file(part_of(&root.join(p)));
        }
        for d in made.iter().map(|d| root.join(d)) {
            let _ = std::fs::remove_file(&d).or_else(|_| std::fs::remove_dir(&d));
        }
        for (i, p) in paths.iter().enumerate() {
            let Some(a) = aside_of(root, i, p) else { continue };
            let here = root.join(p);
            if let Some(d) = here.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::rename(&a, &here)?;
        }
        as_head(root, &paths)?;
    } else {
        as_head(root, &paths)?;
    }
    end(root, &paths)?;
    Ok(undone && kind != "kept" && kind != "forward")
}

/// `recover`, of a change whose abo was killed: what it ran may still be
/// ending, or have left its locks.
pub(crate) fn recover_killed(root: &Path) -> Result<bool> {
    let at = changing(root)?;
    let Ok(began) = std::fs::metadata(&at).and_then(|m| m.modified()) else { return Ok(false) };
    // ponytail: a moment, not a wait on the git itself, whose number is not
    // kept; hold the books' lock in it too if one ever outlives this.
    std::thread::sleep(std::time::Duration::from_millis(100));
    let branch = repo::git_in(root, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
    let refs = ["HEAD", branch.trim(), LAST, crate::home::SENT, "packed-refs"];
    // A ref's lock made since the change began, and held for longer than git
    // holds one.
    let locks: Vec<PathBuf> = refs.iter().filter(|r| !r.is_empty()).filter_map(|r| in_git(root, &format!("{r}.lock"))).collect();
    let left = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|m| m >= began);
    for _ in 0..20 {
        if !locks.iter().any(left) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for p in locks.iter().filter(|p| left(p)) {
        let _ = std::fs::remove_file(p);
    }
    // The index's, where it is abo's copy (`staged`).
    if let (Some(mine), Some(lock)) = (in_git(root, "abo-staging"), in_git(root, "index.lock")) {
        if std::fs::read(&mine).is_ok_and(|m| std::fs::read(&lock).is_ok_and(|l| l == m)) {
            let _ = std::fs::remove_file(&lock);
        }
    }
    for p in ["abo-index", "abo-staging"].iter().filter_map(|n| in_git(root, n)) {
        cleared(&p);
    }
    recover(root)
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
