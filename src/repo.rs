//! Finding the books, git, and checking what a person types.

use anyhow::{bail, Context as _, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Who does an operation and when, as git records it: the author git would
/// name, and the second the operation first needed it. Every commit the
/// operation makes carries it, as author and as committer, and so does its
/// line in the log. The same command under the same stamp makes the same
/// commits, so GIT_AUTHOR_NAME, GIT_AUTHOR_EMAIL and GIT_AUTHOR_DATE set
/// from a log line replay it exactly.
#[derive(Clone, Debug)]
pub struct Stamp {
    pub name: String,
    pub email: String,
    /// Seconds since 1970-01-01 UTC.
    pub time: i64,
    /// The offset from UTC as git writes it: +0200.
    pub tz: String,
}

impl Stamp {
    /// Whoever and whenever git would put on a commit made in `dir` now.
    pub fn now(dir: &Path) -> Result<Stamp> {
        let ident = git_env(dir, &["var", "GIT_AUTHOR_IDENT"], &author_env())?;
        // `Name <email> 1727431200 +0200`
        let parse = || -> Option<Stamp> {
            let (name, rest) = ident.trim().rsplit_once(" <")?;
            let (email, when) = rest.split_once("> ")?;
            let (time, tz) = when.split_once(' ')?;
            Some(Stamp { name: name.into(), email: email.into(), time: time.parse().ok()?, tz: tz.into() })
        };
        parse().with_context(|| format!("git names an author abo cannot read: {}", ident.trim()))
    }

    /// As GIT_AUTHOR_DATE takes it.
    pub fn git_date(&self) -> String {
        format!("{} {}", self.time, self.tz)
    }

    pub(crate) fn env(&self) -> Vec<(&'static str, String)> {
        let (n, e, d) = (&self.name, &self.email, self.git_date());
        vec![
            ("GIT_AUTHOR_NAME", n.clone()),
            ("GIT_AUTHOR_EMAIL", e.clone()),
            ("GIT_AUTHOR_DATE", d.clone()),
            ("GIT_COMMITTER_NAME", n.clone()),
            ("GIT_COMMITTER_EMAIL", e.clone()),
            ("GIT_COMMITTER_DATE", d),
        ]
    }
}

tokio::task_local! {
    /// Who a web request comes from, by the gateway's `X-Gateway-*` headers: a name,
    /// and an email if the gateway gave one. Unset, git's own identity stands.
    pub static AUTHOR: (String, Option<String>);
    /// The gateway's name for that person, `X-Gateway-User`: unique among
    /// its users, where their names and emails may not be. Each commit made
    /// for them says it, as a trailer `Gateway-User:`.
    pub static USER: String;
    /// The change a form of abo-web's gives.
    pub static GIVEN: std::sync::Arc<Given>;
}

/// A change given by a form (MODEL.md §5.6).
#[derive(Debug, Default)]
pub struct Given {
    /// Its id, drawn as the form's page was made.
    pub id: String,
    /// The books' commit its page showed: it is made on those alone.
    pub on: Option<String>,
    /// What became of it.
    pub came: std::sync::Mutex<Came>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Came {
    /// Refused as the form was read, before it was a change; or no change.
    #[default]
    Unread,
    /// Judged by `Store::make`, which said what became of it.
    Judged,
    /// Made, whatever fails after it, which is said here.
    Made(String),
    /// Not known to be in the books: it waits, as said here (MODEL.md §5.6).
    Waits(String),
    /// Refused, as the books changed after its page was shown: why.
    Differs(String),
    /// Made before, by the same form: as the log's last change, or not.
    Before { last: bool },
}

/// The form's change `id`, where one is being made.
pub(crate) fn given(id: &str) -> Option<std::sync::Arc<Given>> {
    GIVEN.try_with(Clone::clone).ok().filter(|g| g.id == id)
}

/// The gateway's name for whoever a change is made for, where there is one.
pub fn user() -> Option<String> {
    USER.try_with(Clone::clone).ok()
}

/// The commit the books are at; blank where there is none.
pub fn head(root: &Path) -> String {
    git_in(root, &["rev-parse", "--verify", "-q", "HEAD"]).map(|h| h.trim().to_string()).unwrap_or_default()
}

/// The author as git takes it from the environment, over its config.
fn author_env() -> Vec<(&'static str, String)> {
    let Ok((name, email)) = AUTHOR.try_with(Clone::clone) else { return vec![] };
    let mut env = vec![("GIT_AUTHOR_NAME", name)];
    env.extend(email.map(|e| ("GIT_AUTHOR_EMAIL", e)));
    env
}

/// The settings `git` fixes.
pub(crate) const FIXED: [&str; 8] = ["color.ui=never", "color.diff=never", "color.status=never", "log.showSignature=false", "core.commentChar=#", "core.commentString=#", "core.quotePath=true", "core.autocrlf=false"];

/// git, with the settings abo reads its output and writes its messages by
/// fixed, whatever the user's config says: no colour, no signatures in the
/// log, `#` the comment character, so that a line of a message abo
/// writes is not stripped as a comment, and files checked out as they are
/// committed, their line ends LF.
pub fn git() -> Command {
    let mut c = Command::new(git_path());
    // No lock git takes only to save work later, as `git status` takes
    // index.lock to write back what it learned: a page read while a change
    // commits would make that change fail. A write takes its locks still.
    c.env("GIT_OPTIONAL_LOCKS", "0");
    for kv in FIXED {
        c.args(["-c", kv]);
    }
    // On a copy of the books, tried: no hook of theirs run, nothing signed.
    if let Some(copy) = std::env::var_os("ABO_TRYING") {
        let hooks = std::path::Path::new(&copy).join(".git").join("abo-no-hooks");
        c.arg("-c").arg(format!("core.hooksPath={}", hooks.display()));
        c.args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"]);
    }
    c
}

/// git, found on PATH once: each run otherwise tries every directory of
/// PATH before it, half a millisecond on a long one.
pub fn git_path() -> &'static std::ffi::OsStr {
    static AT: std::sync::OnceLock<std::ffi::OsString> = std::sync::OnceLock::new();
    // By its whole path alone: git is run in the books, not here.
    AT.get_or_init(|| crate::found("git").filter(|p| p.is_absolute()).map_or_else(|| "git".into(), PathBuf::into_os_string))
}

pub fn git_in(dir: &Path, args: &[&str]) -> Result<String> {
    if let Some(said) = read_ref(dir, args).or_else(|| git_file(dir, args)) {
        return Ok(said);
    }
    if let ["config", "--get" | "--get-all", key] | ["config", key] = args {
        if let Some(all) = settings(dir, key) {
            let said = if args[1] == "--get-all" { all.join("\n") } else { all.last().cloned().unwrap_or_default() };
            anyhow::ensure!(!all.is_empty(), "git config: {key} is not set");
            return Ok(said + "\n");
        }
    }
    if !(ONE_COMMAND.load(std::sync::atomic::Ordering::Relaxed) && fixed(args)) {
        return asked(dir, args);
    }
    let key = (dir.to_path_buf(), args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
    if let Some(said) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(said.clone());
    }
    // A failure is not kept: a fetch may bring the commit asked for.
    let said = asked(dir, args)?;
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).insert(key, said.clone());
    Ok(said)
}

/// `args` as git answers it: read by gix where it can be, else by git.
fn asked(dir: &Path, args: &[&str]) -> Result<String> {
    match crate::gixed::read(dir, args) {
        Some(said) => Ok(String::from_utf8_lossy(&said).into_owned()),
        None => git_env(dir, args, &[]),
    }
}

/// Every value git's settings give `key`, the one that stands last, as `git
/// config --get-all` says them: from one list of them all, kept through a
/// command. None, for git itself to say, where it does not list them.
pub(crate) fn settings(dir: &Path, key: &str) -> Option<Vec<String>> {
    // A section and a name in any case; what is between them as written.
    let (section, name) = (key.split_once('.')?.0.to_lowercase(), key.rsplit_once('.')?.1.to_lowercase());
    let key = format!("{section}{}{name}", &key[section.len()..key.len() - name.len()]);
    let list = git_in(dir, &["config", "-z", "--list"]).ok()?;
    Some(list.split_terminator('\0').filter_map(|kv| {
        let (k, v) = kv.split_once('\n').unwrap_or((kv, ""));
        (k == key).then(|| v.to_string())
    }).collect())
}

/// Where git keeps `--git-path` of a name, or its `--git-dir`, where that is
/// plain: `.git` a directory of the books' own, and nothing set elsewhere.
/// None, for git itself to say, otherwise; and for its hooks where a
/// setting moves them.
fn git_file(dir: &Path, args: &[&str]) -> Option<String> {
    let (name, absolute) = match args {
        ["rev-parse", "--git-dir"] => (None, false),
        ["rev-parse", "--git-path", n] => (Some(*n), false),
        ["rev-parse", "--path-format=absolute", "--git-path", n] => (Some(*n), true),
        _ => return None,
    };
    let git = dir.join(".git");
    let own = std::fs::symlink_metadata(&git).is_ok_and(|m| m.is_dir()) && git.join("HEAD").is_file() && !git.join("commondir").exists();
    let moved = ["GIT_DIR", "GIT_COMMON_DIR", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_WORK_TREE"].iter().any(|v| std::env::var_os(v).is_some());
    let hooks = name.is_some_and(|n| n.starts_with("hooks"));
    if !own || moved || hooks && settings(dir, "core.hooksPath").is_none_or(|s| !s.is_empty()) {
        return None;
    }
    let at = if absolute { git.canonicalize().ok()? } else { PathBuf::from(".git") };
    Some(format!("{}\n", name.map_or(at.clone(), |n| at.join(n)).to_str()?))
}

/// Whether this process is one command of the command line, which keeps
/// git's answers of `fixed`. A server runs on while they change.
pub(crate) static ONE_COMMAND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

type Kept = std::collections::BTreeMap<(PathBuf, Vec<String>), String>;

/// git's answers of `fixed`, kept till a git that may change one is run.
static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(Kept::new());

/// Whether git answers `args` the same all through a command: a setting, a
/// path in git's directory, or what a commit named in full holds.
fn fixed(args: &[&str]) -> bool {
    let full = |a: &str| matches!(a.len(), 40 | 64) && a.bytes().all(|b| b.is_ascii_hexdigit());
    match args {
        ["config", "--get", _] | ["config", "-z", "--list"] => true,
        ["rev-parse", "--git-dir"] | ["rev-parse", "--git-path", _] | ["rev-parse", "--path-format=absolute", "--git-path", _] => true,
        ["rev-parse", "--short", c] => full(c),
        ["show", spec] => spec.split_once(':').is_some_and(|(c, _)| full(c)),
        _ => false,
    }
}

/// What git says of HEAD and abo's own refs, read from the files it keeps
/// them in, each time anew. None, for git itself to say, where they are not
/// plain there: packed, in another directory, missing, or kept otherwise; or
/// where a commit is asked for (`^{commit}`) and is not in a file of its own.
pub(crate) fn read_ref(dir: &Path, args: &[&str]) -> Option<String> {
    let name = match args {
        ["rev-parse", "--verify", "-q", r] => r.trim_end_matches("^{commit}"),
        ["rev-parse", "HEAD"] | ["symbolic-ref", "-q", "HEAD"] | ["symbolic-ref", "-q", "--short", "HEAD"] => "HEAD",
        _ => return None,
    };
    let git = dir.join(".git");
    if !(name == "HEAD" || ["refs/abo/", "refs/heads/", "refs/remotes/"].iter().any(|p| name.starts_with(p))) || std::env::var_os("GIT_DIR").is_some() || !git.is_dir() {
        return None;
    }
    let read = |r: &str| std::fs::read_to_string(git.join(r)).ok().and_then(|t| t.strip_suffix('\n').map(String::from));
    let mut held = read(name)?;
    if let Some(to) = held.strip_prefix("ref: ").map(String::from) {
        let branch = to.strip_prefix("refs/heads/").filter(|b| *b != ".invalid")?;
        match args {
            ["symbolic-ref", "-q", "HEAD"] => return Some(format!("{to}\n")),
            ["symbolic-ref", ..] => return Some(format!("{branch}\n")),
            _ => held = read(&to)?,
        }
    } else if args[0] == "symbolic-ref" {
        return None;
    }
    if !matches!(held.len(), 40 | 64) || !held.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let there = || std::fs::metadata(git.join("objects").join(&held[..2]).join(&held[2..])).is_ok_and(|m| m.is_file() && m.len() > 0);
    (!args.iter().any(|a| a.ends_with("^{commit}")) || there()).then(|| held.clone() + "\n")
}

/// What git holds at `spec`, `HEAD~1:corporate/x.pdf`, as bytes, as it holds
/// them: a document is not text.
pub fn git_bytes(dir: &Path, spec: &str) -> Result<Vec<u8>> {
    // Kept as text, so the log alone: a document is not text.
    if spec.split_once(':').is_some_and(|(_, p)| p == crate::log::PATH) && fixed(&["show", spec]) {
        return git_in(dir, &["show", spec]).map(String::into_bytes);
    }
    if let Some(held) = crate::gixed::read(dir, &["show", spec]) {
        return Ok(held);
    }
    let out = git().current_dir(dir).args(["show", spec]).output().context("running git")?;
    anyhow::ensure!(out.status.success(), "git show {spec}: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(out.stdout)
}

pub(crate) fn git_env(dir: &Path, args: &[&str], env: &[(&str, String)]) -> Result<String> {
    if args.first().is_some_and(|a| matches!(*a, "branch" | "init" | "remote" | "checkout") || *a == "config" && !matches!(args, ["config", "--get" | "--get-all", _] | ["config", "-z", "--list"] | ["config", _])) {
        KEPT.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    let run = || git().current_dir(dir).args(args).envs(env.iter().map(|(k, v)| (k, v))).output().context("running git");
    let mut out = run()?;
    // Stopped by a signal, git gave no answer, and none is no "no": asked
    // once more.
    if out.status.code().is_none() {
        out = run()?;
    }
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        // Said as what to do, not as git's dump of the machine's names.
        if err.contains("Author identity unknown") || err.contains("Committer identity unknown") {
            bail!("git has no name and email to sign abo's commits with: give git its user.name and user.email");
        }
        // Said by what git was doing, not by every word abo gave it: a
        // commit's whole message, every path.
        let doing = args.iter().find(|a| !a.starts_with('-')).copied().unwrap_or_default();
        if err.trim().is_empty() {
            bail!("git {doing} failed and said nothing: a hook of the books' git that refuses, perhaps (.git/hooks)");
        }
        bail!("git {doing}: {}", err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `cmd` run with `input` on its standard input: the one place abo writes to
/// a program it runs. One that ends with its input unread is no failure
/// here: how it ended, and what it said, is what it gives. The command line
/// has a closed pipe end abo (`cli_main`), for `abo log | head`; a program
/// that ends early must not, least of all once a change is made, so the
/// thread that writes takes no such signal.
pub(crate) fn fed(cmd: &mut Command, input: Vec<u8>) -> std::io::Result<std::process::Output> {
    use std::{io::Write as _, process::Stdio};
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let stdin = child.stdin.take();
    let writer = std::thread::spawn(move || {
        #[cfg(unix)]
        {
            use nix::sys::signal::{SigSet, Signal};
            if SigSet::from(Signal::SIGPIPE).thread_block().is_err() {
                return;
            }
        }
        // Ignored: the program ended before it read it all, and says why.
        let _ = stdin.map(|mut i| i.write_all(&input));
    });
    let out = child.wait_with_output();
    // Ignored: it only writes, and what came of it is the program's answer.
    let _ = writer.join();
    out
}

/// git run in `root` with `input` on its standard input.
pub(crate) fn git_input(root: &Path, args: &[&str], env: &[(&str, String)], input: &[u8]) -> Result<String> {
    let mut cmd = git();
    cmd.current_dir(root).args(args).envs(env.iter().map(|(k, v)| (k, v)));
    // git sets its own answer to Ctrl-C, whatever it was started with: in a
    // group of its own, none is sent to it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let out = fed(&mut cmd, input.to_vec()).context("running git")?;
    let doing = args.first().copied().unwrap_or_default();
    anyhow::ensure!(out.status.success(), "git {doing}: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A name for a path, a bill document's issuer say: in ASCII, lower case,
/// with every run of anything but letters and digits made one dash. ASCII so
/// that it can be typed on any keyboard; letters outside it are spelled in
/// it, not dropped.
pub fn slug(name: &str) -> String {
    let mut slug = String::new();
    // Whole words up to 60 characters: a file name stays one a system takes.
    for w in deunicode::deunicode(name).to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        if !slug.is_empty() && slug.len() + 1 + w.len() > 60 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&w[..w.len().min(60)]);
    }
    slug
}

#[test]
fn a_slug_is_sixty_characters_at_most() {
    assert_eq!(slug("Smith & Sons, LLC"), "smith-sons-llc");
    assert!(slug(&"Swisscom Schweiz AG ".repeat(20)).len() <= 60);
    assert_eq!(slug(&"x".repeat(300)).len(), 60);
}

/// The books `dir` is in, if any: the nearest of it and its parents that
/// holds an abo.toml or an abo.log, on disk or in HEAD, but for one under another's `corporate/`, which is a
/// file the company keeps there (MODEL.md §10), not books.
pub fn books_root(dir: &Path) -> Result<Option<PathBuf>> {
    let dir = dir.canonicalize().with_context(|| format!("{}", dir.display()))?;
    let mut root: Option<PathBuf> = None;
    // By the disk's files, or HEAD's, or abo's last commit's, where HEAD
    // holds neither: one missing is a difference `abo
    // restore` mends (MODEL.md §8).
    let books = |a: &Path| ["abo.toml", crate::log::PATH].iter().any(|f| a.join(f).is_file()) || (a.join(".git").exists() && ["HEAD", crate::store::LAST].iter().any(|r| ["abo.toml", crate::log::PATH].iter().any(|f| git_in(a, &["cat-file", "-e", &format!("{r}:{f}")]).is_ok())));
    for a in dir.ancestors().filter(|a| books(a)) {
        if root.as_ref().is_none_or(|r| r.starts_with(a.join(crate::corporate::ROOT))) {
            root = Some(a.to_path_buf());
        }
    }
    Ok(root)
}

/// No symbolic link and no file with another name, a hard link, anywhere in
/// the books but git's own directory: abo would read or write through one,
/// out of the books or into another file. Every command is refused until
/// it is gone (MODEL.md §10).
pub fn no_links(root: &Path) -> Result<()> {
    // Its names, where the system says: on Windows stable Rust does not.
    // ponytail: no hard link found on Windows; GetFileInformationByHandle's
    // nNumberOfLinks, through windows-sys, if one is to be.
    #[cfg(unix)]
    let names = |m: &std::fs::Metadata| std::os::unix::fs::MetadataExt::nlink(m);
    #[cfg(not(unix))]
    let names = |_: &std::fs::Metadata| 1u64;
    // A git repository of their own, too: books copied without their .git
    // into another's would be committed there, in part, and undo take out
    // what that never held.
    if !root.join(".git").exists() {
        bail!("the books in {} have no .git of their own: abo keeps books in a git repository of their own. Copied without it, copy them again with it, or open new books with `abo init` and bring the old ones' text in by hand", root.display());
    }
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for e in std::fs::read_dir(&dir)? {
            let e = e?;
            let path = e.path();
            if dir == root && e.file_name() == ".git" {
                continue;
            }
            let m = std::fs::symlink_metadata(&path)?;
            let rel = path.strip_prefix(root).unwrap_or(&path).display();
            if m.is_symlink() {
                bail!("{rel} is a symbolic link; abo works only on books that hold none, as it would read or write through it: take it out");
            } else if m.is_dir() {
                todo.push(path);
            } else if names(&m) > 1 {
                bail!("{rel} has another name, a hard link, and a change to either changes both; abo works only on books that hold none: make it a file of its own (cp {rel} {rel}.copy && mv {rel}.copy {rel})");
            }
        }
    }
    Ok(())
}

/// Hold the books for a read: shared, so that no change is made while it
/// is held, and a read never sees one half written. `Err` while a change
/// holds them, to try again in a moment. Released when the file it returns is
/// dropped.
pub fn read_hold(root: &Path) -> std::result::Result<Option<std::fs::File>, ()> {
    let lock = root.join(".abo/lock");
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock).or_else(|_| std::fs::File::open(&lock)) else {
        // No .abo/ to hold: no change of abo's has run here, or none can.
        return Ok(None);
    };
    f.try_lock_shared().map_err(|_| ())?;
    Ok(Some(f))
}

/// The books held by another abo, which is changing them.
#[derive(Debug)]
pub struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "another abo is changing these books just now; try again in a moment")
    }
}

impl std::error::Error for Busy {}

/// Hold the books for one change at a time, across processes: a terminal's
/// `abo post` and the server's form never write the journal, or git's
/// index, at once. Waits for its turn, or with `wait` false says the books
/// are busy. Released when the file it returns is dropped.
pub fn lock(root: &Path, wait: bool) -> Result<std::fs::File> {
    no_links(root)?;
    std::fs::create_dir_all(root.join(".abo"))?;
    let lock = root.join(".abo/lock");
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock)?;
    if wait {
        f.lock()?;
    } else if f.try_lock().is_err() {
        return Err(Busy.into());
    }
    crate::files::swept(root);
    Ok(f)
}

/// The global git setting `key`, such as user.name, if there is one.
fn git_global(key: &str) -> Option<String> {
    let o = Command::new(git_path()).args(["config", "--global", "--get", key]).output().ok()?;
    Some(String::from_utf8(o.stdout).ok()?.trim().to_string()).filter(|s| !s.is_empty())
}

/// The global git identity, name and email, to offer new books' commits.
pub fn git_identity() -> (String, String) {
    (git_global("user.name").unwrap_or_default(), git_global("user.email").unwrap_or_default())
}

/// While held, Ctrl-C and the signals a terminal or a shutdown sends do not
/// stop abo, nor reach the git that moves the books (`git_input`): a change is
/// not stopped between its commit and abo's answer, but by SIGKILL (MODEL.md
/// §5). Each is counted (`signals`), so that a wait for the home ends on one
/// (`waited`); and the last held, once none is, is raised again, to the
/// action put back: a server stops once its change is answered.
pub(crate) struct Unstopped(#[cfg(unix)] Vec<(nix::sys::signal::Signal, nix::sys::signal::SigAction)>);

static HEARD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LAST: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static HELD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(unix)]
extern "C" fn heard(s: std::ffi::c_int) {
    LAST.store(s, std::sync::atomic::Ordering::SeqCst);
    HEARD.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// How many signals were heard while held, so far.
pub(crate) fn signals() -> usize {
    HEARD.load(std::sync::atomic::Ordering::SeqCst)
}

/// `cmd` run to its end, its output kept; or, where a signal is heard after
/// `since` (`signals`), stopped, and none.
pub(crate) fn waited(cmd: &mut Command, since: usize) -> std::io::Result<Option<std::process::Output>> {
    use std::io::Read;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read as it is written: a pipe left full would stop it for good.
    let read = |p: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut all = vec![];
            p.map_or(Ok(0), |mut p| p.read_to_end(&mut all)).map(|_| all)
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let status = loop {
        if signals() != since {
            let _ = child.kill(); // ended already, it has nothing to kill
            let _ = child.wait(); // reaped only: what it said is not wanted
            return Ok(None);
        }
        match child.try_wait()? {
            Some(status) => break status,
            None => std::thread::sleep(std::time::Duration::from_millis(5)),
        }
    };
    let whole = |t: std::thread::JoinHandle<std::io::Result<Vec<u8>>>| t.join().unwrap_or_else(|_| Ok(vec![]));
    Ok(Some(std::process::Output { status, stdout: whole(out)?, stderr: whole(err)? }))
}

/// `cmd` run to its end, its output kept. A signal that comes meanwhile
/// stops it too, and then does to abo what it would have done: no program
/// runs on that abo began.
pub(crate) fn ended_with(cmd: &mut Command) -> std::io::Result<Option<std::process::Output>> {
    let _held = Unstopped::new();
    waited(cmd, signals())
}

impl Unstopped {
    pub(crate) fn new() -> Unstopped {
        HELD.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        #[cfg(unix)]
        {
            use nix::sys::signal::{sigaction, SaFlags, SigAction, SigHandler, SigSet, Signal};
            let count = SigAction::new(SigHandler::Handler(heard), SaFlags::SA_RESTART, SigSet::empty());
            let held = [Signal::SIGINT, Signal::SIGTERM, Signal::SIGHUP, Signal::SIGQUIT];
            // SAFETY: the handler only stores to atomics.
            Unstopped(held.into_iter().filter_map(|s| unsafe { sigaction(s, &count) }.ok().map(|was| (s, was))).collect())
        }
        #[cfg(not(unix))]
        Unstopped()
    }

    /// As `new`; and, where one command is all this process does, till it
    /// ends, its answer printed.
    pub(crate) fn till_answered() -> Unstopped {
        if ONE_COMMAND.load(std::sync::atomic::Ordering::Relaxed) {
            std::mem::forget(Unstopped::new());
        }
        Unstopped::new()
    }
}

impl Drop for Unstopped {
    fn drop(&mut self) {
        #[cfg(unix)]
        for (s, was) in &self.0 {
            // SAFETY: the action that was there put back.
            let _ = unsafe { nix::sys::signal::sigaction(*s, was) };
        }
        if HELD.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) == 1 {
            let s = LAST.swap(0, std::sync::atomic::Ordering::SeqCst);
            #[cfg(unix)]
            if let Ok(s) = nix::sys::signal::Signal::try_from(s) {
                let _ = nix::sys::signal::raise(s); // a signal that cannot be raised was heard all the same
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// `read_ref` says what git says, or leaves it to git: on a branch with
    /// no commit, with one, detached, packed, and where a ref's commit is gone.
    #[test]
    fn refs_read_as_git_says_them() {
        let dir = std::env::temp_dir().join(format!("abo-refs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| super::git_env(&dir, args, &[]);
        let alike = |read: usize| {
            let mut n = 0;
            for args in [
                &["rev-parse", "HEAD"][..],
                &["rev-parse", "--verify", "-q", "HEAD"],
                &["rev-parse", "--verify", "-q", "HEAD^{commit}"],
                &["rev-parse", "--verify", "-q", "refs/abo/last"],
                &["rev-parse", "--verify", "-q", "refs/abo/last^{commit}"],
                &["symbolic-ref", "-q", "HEAD"],
                &["symbolic-ref", "-q", "--short", "HEAD"],
            ] {
                assert!(super::git_file(&dir, args).is_none());
                if let Some(said) = super::read_ref(&dir, args) {
                    assert_eq!(Some(said), git(args).ok(), "{args:?}");
                    n += 1;
                }
            }
            assert_eq!(n, read);
        };
        git(&["init", "-q", "-b", "some/branch"]).unwrap();
        alike(2);
        git(&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-m", "One"]).unwrap();
        git(&["update-ref", "refs/abo/last", "HEAD"]).unwrap();
        alike(7);
        git(&["checkout", "-q", "--detach"]).unwrap();
        alike(5);
        git(&["checkout", "-q", "some/branch"]).unwrap();
        git(&["pack-refs", "--all"]).unwrap();
        alike(2);
        // A ref whose commit a power cut lost: there, and no commit.
        std::fs::create_dir_all(dir.join(".git/refs/abo")).unwrap();
        std::fs::write(dir.join(".git/refs/abo/last"), format!("{}\n", "1".repeat(40))).unwrap();
        assert!(super::read_ref(&dir, &["rev-parse", "--verify", "-q", "refs/abo/last^{commit}"]).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `git_file` and `settings` say what git says: a path in git's
    /// directory, and in a worktree's nothing; a setting given twice, with a
    /// name between its section and its own, in another case, with a line
    /// end in it, and one not set.
    #[test]
    fn paths_and_settings_read_as_git_says_them() {
        let base = std::env::temp_dir().join(format!("abo-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("books");
        std::fs::create_dir_all(&dir).unwrap();
        let git = |dir: &std::path::Path, args: &[&str]| super::git_env(dir, args, &[]);
        git(&dir, &["init", "-q"]).unwrap();
        let paths: [&[&str]; 5] = [
            &["rev-parse", "--git-dir"],
            &["rev-parse", "--git-path", "abo-changing"],
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
            &["rev-parse", "--path-format=absolute", "--git-path", "refs/heads/a/b.lock"],
            &["rev-parse", "--path-format=absolute", "--git-path", "abo-index"],
        ];
        for args in paths {
            assert_eq!(super::git_file(&dir, args), git(&dir, args).ok(), "{args:?}");
        }
        let hooks = ["rev-parse", "--git-path", "hooks"];
        assert_eq!(super::git_file(&dir, &hooks), git(&dir, &hooks).ok());
        git(&dir, &["config", "core.hooksPath", "elsewhere"]).unwrap();
        assert_eq!(super::git_file(&dir, &hooks), None);
        git(&dir, &["config", "--unset", "core.hooksPath"]).unwrap();
        for (k, v) in [("abo.home", "self"), ("push.pushOption", "one"), ("push.pushOption", "two"), ("branch.Some.Branch.remote", "a\nb"), ("core.autocrlf", "input")] {
            git(&dir, &["config", "--add", k, v]).unwrap();
        }
        for k in ["abo.home", "Abo.HOME", "push.pushOption", "branch.Some.Branch.remote", "branch.some.branch.remote", "abo.branch", "core.autocrlf"] {
            let all = super::settings(&dir, k).unwrap();
            assert_eq!((!all.is_empty()).then(|| all.join("\n") + "\n"), git(&dir, &["config", "--get-all", k]).ok(), "{k}");
            assert_eq!(all.last().map(|v| format!("{v}\n")), git(&dir, &["config", "--get", k]).ok(), "{k}");
        }
        git(&dir, &["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-m", "One"]).unwrap();
        git(&dir, &["worktree", "add", "-q", "../other"]).unwrap();
        for args in paths {
            assert_eq!(super::git_file(&base.join("other"), args), None, "{args:?}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn slug() {
        assert_eq!(super::slug("Smith & Sons, LLC"), "smith-sons-llc");
        assert_eq!(super::slug("  Ünïcode GmbH "), "unicode-gmbh");
        assert_eq!(super::slug("&&"), "");
    }

    /// What deunicode spells, as of the version this was written against.
    /// Directory names are made from it, so a new version that spells
    /// something differently would name a company's directory differently;
    /// this fails first. Japanese read as Chinese and € as EUR are what it
    /// does, not what anyone chose.
    #[test]
    fn deunicode_is_unchanged() {
        for (name, spelled, slug) in [
            ("Café Crème SARL", "Cafe Creme SARL", "cafe-creme-sarl"),
            ("Müller & Söhne GmbH", "Muller & Sohne GmbH", "muller-sohne-gmbh"),
            ("Straße", "Strasse", "strasse"),
            ("Łódź", "Lodz", "lodz"),
            ("Ærøskøbing Å/S", "AEroskobing A/S", "aeroskobing-a-s"),
            ("İstanbul Işık", "Istanbul Isik", "istanbul-isik"),
            ("Ñandú S.L.", "Nandu S.L.", "nandu-s-l"),
            ("Þór ehf.", "Thor ehf.", "thor-ehf"),
            ("Nguyễn Văn", "Nguyen Van", "nguyen-van"),
            ("Ελληνικά Α.Ε.", "Ellenika A.E.", "ellenika-a-e"),
            ("Москва ООО", "Moskva OOO", "moskva-ooo"),
            ("北京公司", "Bei Jing Gong Si", "bei-jing-gong-si"),
            ("東京株式会社", "Dong Jing Zhu Shi Hui She", "dong-jing-zhu-shi-hui-she"),
            ("서울", "seoul", "seoul"),
            ("مصر", "mSr", "msr"),
            ("שלום", "shlvm", "shlvm"),
            ("ﬁnance", "finance", "finance"),
            ("ＡＢＣ", "ABC", "abc"),
            ("€uro Ltd", "EURuro Ltd", "eururo-ltd"),
            ("© ™ ®", "(c) tm (r)", "c-tm-r"),
            ("Smith 😀 Co", "Smith grinning Co", "smith-grinning-co"),
            ("Crème – “quoted” — dash", "Creme - \"quoted\" -- dash", "creme-quoted-dash"),
            ("O'Brien", "O'Brien", "o-brien"),
        ] {
            assert_eq!(deunicode::deunicode(name), spelled, "{name}");
            assert_eq!(super::slug(name), slug, "{name}");
        }
    }
}

