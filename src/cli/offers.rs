//! What abo offers, tried first (MODEL.md §8): every `abo` command a text
//! abo says offers in backticks — a line of `abo check`, a refusal, at a
//! line's head or within it — is run on a copy of the books before it is
//! named. One that would not run is named with what it runs after, where
//! that was tried and runs; otherwise the line ends without it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// What is not committed, committed on the copy as a person would: the
/// step said "once committed".
const COMMIT: &[String] = &[];

/// Whether the abo command `line` begins with, in backticks, runs on the
/// books at `root` as they are: tried on a copy of them, as `trial` says.
/// A line that begins with none, or with one not tried, runs.
pub(crate) fn runs(root: &Path, line: &str) -> bool {
    let Some(cmd) = line.trim_start().strip_prefix('`').and_then(|r| r.split_once('`')).map(|(c, _)| c) else { return true };
    trial(cmd).is_none_or(|argv| changes(root, &[argv]))
}

/// The arguments `cmd`, an `abo` command named in backticks, is tried
/// with; none where it is not tried: where abo is trying already; a
/// placeholder no number stands for, `<date>` say; `abo check`, which says
/// the text and is no offer; and a command named, not given, as `abo post`
/// with none of what it takes, or one clap does not read.
fn trial(cmd: &str) -> Option<Vec<String>> {
    if std::env::var_os("ABO_TRYING").is_some() {
        return None;
    }
    let words = crate::command::unshell(cmd)?;
    // A number in place of one a placeholder asks for: what it is does not
    // change whether the command runs.
    let words: Vec<String> = words.iter().map(|w| w.replace("<places>", "2").replace("<price>", "1").replace("<amount>", "1")).collect();
    if words.iter().any(|w| w.contains('<') || w.contains("...")) || words.first().is_none_or(|w| w == "check") {
        return None;
    }
    let mut clap = super::command();
    let m = clap.try_get_matches_from_mut(std::iter::once("abo".to_string()).chain(words.iter().cloned())).ok()?;
    // The command named, its subcommands followed down: given nothing,
    // where it takes something, it is named, not given.
    let (mut at, mut m, mut depth) = (&clap, &m, 0);
    while let Some((name, sub)) = m.subcommand() {
        at = at.find_subcommand(name)?;
        (m, depth) = (sub, depth + 1);
    }
    (words.len() > depth || at.get_positionals().next().is_none()).then_some(words)
}

/// Whether abo, given `argv`, runs on a copy of the books at `root`.
pub(crate) fn tried(root: &Path, argv: &[String]) -> bool {
    tried_all(root, &[argv.to_vec()])
}

/// Whether abo, given each of `argvs` in turn, runs each on one copy of
/// the books at `root`, refused by none. `COMMIT` commits what is not
/// committed. Books that cannot be copied are not tried: what is offered
/// on them is offered by hand.
pub(crate) fn tried_all(root: &Path, argvs: &[Vec<String>]) -> bool {
    Ran::new(root).runs(argvs, false)
}

/// The same, and none that changes the books changing nothing: an offer
/// to change what is so already is none.
fn changes(root: &Path, argvs: &[Vec<String>]) -> bool {
    Ran::new(root).runs(argvs, true)
}

/// Sequences tried on copies of the books at `root`: each copy a sequence
/// ran on kept while this is, so that a longer one runs on from it, and
/// taken out with it. What each said is kept for the process: each
/// sequence is tried once.
struct Ran {
    root: PathBuf,
    at: Mutex<HashMap<(Vec<Vec<String>>, bool), PathBuf>>,
}

impl Ran {
    fn new(root: &Path) -> Ran {
        Ran { root: root.to_path_buf(), at: Mutex::default() }
    }

    fn runs(&self, argvs: &[Vec<String>], changing: bool) -> bool {
        if std::env::var_os("ABO_TRYING").is_some() {
            return true;
        }
        static SAID: OnceLock<Mutex<HashMap<(PathBuf, Vec<Vec<String>>, bool), bool>>> = OnceLock::new();
        let key = (self.root.clone(), argvs.to_vec(), changing);
        if let Some(r) = SAID.get_or_init(Default::default).lock().ok().and_then(|m| m.get(&key).copied()) {
            return r;
        }
        let r = self.run(argvs, changing);
        if let Ok(mut m) = SAID.get_or_init(Default::default).lock() {
            m.insert(key, r);
        }
        r
    }

    /// The copy `argvs` ran on, each changing the books, kept: run on one
    /// now where none is kept.
    fn copy(&self, argvs: &[Vec<String>]) -> Option<PathBuf> {
        let kept = |at: &HashMap<_, PathBuf>| at.get(&(argvs.to_vec(), true)).cloned();
        if let Some(p) = self.at.lock().ok().and_then(|at| kept(&at)) {
            return Some(p);
        }
        self.run(argvs, true);
        self.at.lock().ok().and_then(|at| kept(&at))
    }

    /// `runs`, tried now: the copy kept where each ran.
    fn run(&self, argvs: &[Vec<String>], changing: bool) -> bool {
        // From the copy the longest part of it ran on, if one is kept.
        let (from, done) = self.at.lock().ok().and_then(|at| (1..argvs.len()).rev().find_map(|k| at.get(&(argvs[..k].to_vec(), changing)).map(|p| (p.clone(), k)))).unwrap_or((self.root.clone(), 0));
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let copy = std::env::temp_dir().join(format!("abo-try-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&copy);
        let r = copy_books(&from, &copy).is_ok() && argvs[done..].iter().all(|a| step(&copy, a, changing));
        match (r, self.at.lock()) {
            (true, Ok(mut at)) => drop(at.insert((argvs.to_vec(), changing), copy)),
            _ => {
                writable(&copy);
                let _ = std::fs::remove_dir_all(&copy);
            }
        }
        r
    }
}

impl Drop for Ran {
    fn drop(&mut self) {
        for copy in self.at.get_mut().map(|at| at.drain().map(|(_, p)| p).collect::<Vec<_>>()).unwrap_or_default() {
            writable(&copy);
            let _ = std::fs::remove_dir_all(&copy);
        }
    }
}

/// `c`, run on a copy: no input, nothing said on stderr, and none of a
/// hook's GIT_DIR, GIT_INDEX_FILE and the like, which name the books' own.
fn quiet(c: &mut std::process::Command) {
    for (k, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("GIT_") && !k.to_string_lossy().contains("_NAME") && !k.to_string_lossy().contains("_EMAIL") && !k.to_string_lossy().contains("_DATE")) {
        c.env_remove(k);
    }
    c.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
}

/// Whether `argv` runs on the copy of the books at `copy`: abo given it,
/// taken, and, where `changing` and it changes the books, changing
/// something; `COMMIT`, what is not committed committed as a person
/// commits, all of it, no hook run.
fn step(copy: &Path, argv: &[String], changing: bool) -> bool {
    if argv.is_empty() {
        let hooks = copy.join(".git").join("abo-no-hooks");
        let git = |args: &[&str]| {
            let mut c = std::process::Command::new("git");
            c.current_dir(copy).arg("-c").arg(format!("core.hooksPath={}", hooks.display()));
            c.args(["-c", "commit.gpgsign=false", "-c", "user.name=abo", "-c", "user.email=abo@example.invalid", "-c", "core.autocrlf=false"]).args(args);
            quiet(&mut c);
            c.stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
        };
        return git(&["add", "-A"]) && git(&["commit", "-q", "--no-verify", "-m", "Committed by hand"]);
    }
    // abo itself; from another program, as abo-web, the abo `ABO_BIN` names.
    let Some(exe) = std::env::var_os("ABO_BIN").map(PathBuf::from).or_else(|| std::env::current_exe().ok()) else { return false };
    // The books are the copy, whatever --dir was typed, before the command or after it.
    let mut args = vec![];
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if a == "--dir" {
            it.next();
        } else if !a.starts_with("--dir=") && a != "--json" && a != "--ni" {
            args.push(a);
        }
    }
    let mut c = std::process::Command::new(&exe);
    c.arg("--dir").arg(copy).args(["--json", "--ni"]).args(args).env("ABO_TRYING", copy);
    quiet(&mut c);
    let Ok(o) = c.stdout(std::process::Stdio::piped()).output() else { return false };
    // Under --json a change says its commit: none, it changed nothing.
    let nothing = serde_json::from_slice::<serde_json::Value>(&o.stdout).is_ok_and(|v| v.get("commit").is_some_and(|c| c.is_null()));
    o.status.success() && !(changing && nothing)
}

/// `texts`, which abo says on the books at `root`, each offer in them
/// tried first, as one gate over all. An offer is an `abo` command named
/// in backticks that `trial` tries, standing where abo writes one: in a
/// clause of its own, after the `; `, `: ` or `, or ` that begins it, or
/// heading a line, alone or set off by a comma or a bracket. Where it
/// heads a sentence that says what it does, or stands in a line's first
/// clause, it is what the line says, and no offer. One that would not run
/// alone is named with what it runs after — what is not committed
/// committed, "once committed"; a command the same texts name, "after" it;
/// or both — where that was tried and runs; otherwise the line ends before
/// its clause, or, one it heads, is left out. `own`, the command run, is
/// what its own messages say of it, and no offer there.
pub fn gated(root: &Path, texts: &[String], own: &[String]) -> Vec<String> {
    if std::env::var_os("ABO_TRYING").is_some() || !texts.iter().any(|t| t.contains("`abo ")) {
        return texts.to_vec();
    }
    // Every command offered, in order, once.
    let mut named: Vec<(String, Vec<String>)> = vec![];
    for t in texts {
        for line in t.split('\n') {
            for (start, end) in spans(line) {
                let cmd = &line[start + 1..end - 1];
                if !cmd.starts_with("abo ") || offer(line, start, end).is_none() || named.iter().any(|(c, _)| c == cmd) {
                    continue;
                }
                if let Some(argv) = trial(cmd).filter(|a| a != own) {
                    named.push((cmd.to_string(), argv));
                }
            }
        }
    }
    if named.is_empty() {
        return texts.to_vec();
    }
    // Each tried alone, at once; then, for each that does not run, what it
    // may run after, at once; a sequence runs on from the copy its first
    // part ran on.
    let ran = Ran::new(root);
    let all = |seqs: Vec<Vec<Vec<String>>>| std::thread::scope(|s| seqs.iter().map(|q| s.spawn(|| ran.runs(q, true))).collect::<Vec<_>>().into_iter().for_each(|h| drop(h.join())));
    all(named.iter().map(|(_, a)| vec![a.clone()]).collect());
    let alone: Vec<bool> = named.iter().map(|(_, a)| ran.runs(std::slice::from_ref(a), true)).collect();
    let uncommitted = crate::repo::git_in(root, &["status", "--porcelain"]).is_ok_and(|s| !s.trim().is_empty());
    let mut then: Vec<Vec<Vec<String>>> = vec![];
    for (x, (_, a)) in named.iter().enumerate().filter(|(i, _)| !alone[*i]) {
        then.extend(uncommitted.then(|| vec![COMMIT.to_vec(), a.clone()]));
        then.extend(named.iter().enumerate().filter(|(p, _)| *p != x && alone[*p]).map(|(_, (_, pa))| vec![pa.clone(), a.clone()]));
    }
    // Meanwhile, what `abo check` says on each copy one ran on alone, for
    // what a line says after an offer that runs after it.
    let pres: Vec<Vec<Vec<String>>> = match alone.iter().all(|a| *a) {
        true => vec![],
        false => named.iter().zip(&alone).filter(|(_, ok)| **ok).map(|((_, a), _)| vec![a.clone()]).collect(),
    };
    let early: HashMap<Vec<Vec<String>>, Option<Vec<String>>> = std::thread::scope(|s| {
        let said: Vec<_> = pres.iter().map(|p| s.spawn(|| (p.clone(), ran.copy(p).and_then(|c| checked(&c))))).collect();
        all(then);
        said.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let committed: Vec<bool> = named.iter().zip(&alone).map(|((_, a), ok)| !ok && uncommitted && ran.runs(&[COMMIT.to_vec(), a.clone()], true)).collect();
    // What each runs after, said; none, struck.
    // And what runs before it, if anything does.
    let mut after: HashMap<&str, Option<String>> = HashMap::new();
    let mut first: HashMap<&str, Vec<Vec<String>>> = HashMap::new();
    for (i, (cmd, argv)) in named.iter().enumerate() {
        let said = if alone[i] {
            Some(String::new())
        } else if committed[i] {
            first.insert(cmd, vec![COMMIT.to_vec()]);
            Some(", once committed".to_string())
        } else {
            let before = |j: usize| {
                let (p, pa) = &named[j];
                if j == i {
                    return None;
                }
                if alone[j] && ran.runs(&[pa.clone(), argv.clone()], true) {
                    return Some((format!(", after `{p}`"), vec![pa.clone()]));
                }
                ((alone[j] || committed[j]) && uncommitted && ran.runs(&[COMMIT.to_vec(), pa.clone(), argv.clone()], true)).then(|| (format!(", once committed and after `{p}`"), vec![COMMIT.to_vec(), pa.clone()]))
            };
            (0..named.len()).find_map(before).map(|(said, pre)| {
                first.insert(cmd, pre);
                said
            })
        };
        after.insert(cmd.as_str(), said);
    }
    // What abo says on the copy where what runs first ran, once each.
    let mut then = early;
    let mut says = |pre: &Vec<Vec<String>>| then.entry(pre.clone()).or_insert_with(|| ran.copy(pre).and_then(|c| checked(&c))).clone();
    texts
        .iter()
        .map(|t| {
            t.split('\n')
                .filter_map(|line| {
                    // An offer of what runs after another, in a line of a
                    // place in the books, is what its line says of it
                    // there: the line's rest as `abo check` says it on the
                    // copy that ran first; none there, struck.
                    let mut line = line.to_string();
                    let mut struck = vec![];
                    let mut n = 0;
                    while let Some(&(start, end)) = spans(&line).get(n) {
                        n += 1;
                        let Some(pre) = first.get(&line[start + 1..end - 1]).filter(|_| offer(&line, start, end).is_some() && of_a_file(&line)) else { continue };
                        let head = format!("{}{}", unplaced(line[..start].trim_start()), &line[start..end]);
                        match says(pre).and_then(|said| said.iter().find_map(|l| unplaced(l).strip_prefix(&head).map(str::to_string))) {
                            Some(rest) => line = format!("{}{rest}", &line[..end]),
                            None => struck.push(start),
                        }
                    }
                    let line = line.as_str();
                    let mut out = String::new();
                    let mut at = 0;
                    for (start, end) in spans(line) {
                        let cmd = &line[start + 1..end - 1];
                        let (Some(said), Some(cut)) = (after.get(cmd), offer(line, start, end)) else { continue };
                        out.push_str(&line[at..start]);
                        let Some(s) = said.as_ref().filter(|_| !struck.contains(&start)) else {
                            // Struck: the line ends before its clause; one
                            // it heads is left out.
                            let full = line.trim_end().ends_with('.');
                            if cut == 0 {
                                return None;
                            }
                            out.truncate(clause(&out)?);
                            if full && !out.ends_with('.') {
                                out.push('.');
                            }
                            return Some(out);
                        };
                        out.push_str(&line[start..end]);
                        out.push_str(s);
                        // Within a sentence, set off as a clause.
                        if !s.is_empty() && line[end..].starts_with(' ') && line[end..].chars().nth(1).is_some_and(char::is_alphanumeric) {
                            out.push(',');
                        }
                        at = end;
                    }
                    out.push_str(&line[at..]);
                    Some(out)
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

/// `l`, a line abo says, without the file and line number it begins with:
/// a line moves when what is before it changes.
fn unplaced(l: &str) -> &str {
    let mut w = l.splitn(3, ':');
    match (w.next(), w.next(), w.next()) {
        (Some(_), Some(n), Some(rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest.strip_prefix(' ').unwrap_or(rest),
        _ => l,
    }
}

/// What `abo check` says on the books at `copy`, offers not tried: its
/// lines, or those of what it refuses with; none where it says neither.
fn checked(copy: &Path) -> Option<Vec<String>> {
    let exe = std::env::var_os("ABO_BIN").map(PathBuf::from).or_else(|| std::env::current_exe().ok())?;
    let mut c = std::process::Command::new(exe);
    c.arg("--dir").arg(copy).args(["--json", "check"]).env("ABO_TRYING", copy);
    quiet(&mut c);
    let said: Vec<String> = match serde_json::from_slice(&c.output().ok()?.stdout).ok()? {
        serde_json::Value::Object(o) => vec![o.get("error")?.as_str()?.to_string()],
        v => serde_json::from_value(v).ok()?,
    };
    Some(said.iter().flat_map(|t| t.lines().map(|l| l.trim_start().to_string())).collect())
}

/// Whether `line` is said of a place in the books: it begins with a file's
/// path and a colon, `journal/2027.journal:7:` or `abo.toml:`.
fn of_a_file(line: &str) -> bool {
    line.trim_start().split_once(':').is_some_and(|(f, _)| !f.is_empty() && !f.contains(' ') && (f.contains('/') || f.contains('.')))
}

/// `text`, which abo says on the books at `root`, gated as `gated` says;
/// where it is what `own`, the command run, says of itself, that command
/// named in it is what it says, and no offer.
pub fn gate(root: &Path, text: &str, own: &[String]) -> String {
    gated(root, &[text.to_string()], own).swap_remove(0)
}

/// Whether the command in backticks at `start..end` of `line` stands as an
/// offer, as `gated` says: where its clause begins, if so; at the line's
/// head, 0.
fn offer(line: &str, start: usize, end: usize) -> Option<usize> {
    let before = &line[..start];
    if before.trim().is_empty() {
        let next = line[end..].chars().next();
        return next.is_none_or(|c| c == ',' || c == ' ' && line[end..].trim_start().starts_with('(') || c == '.').then_some(0);
    }
    // Its clause begun by it, or by `then`, or a phrase set off by a comma.
    let at = clause(before)?;
    let lead = before[at..].trim_start_matches([';', ':', ',', ' ']).trim_start_matches("or ").trim();
    (lead.is_empty() || lead == "then" || lead.ends_with(',')).then_some(at)
}

/// The byte ranges of `line` in backticks, the backticks with them.
fn spans(line: &str) -> Vec<(usize, usize)> {
    let ticks: Vec<usize> = line.match_indices('`').map(|(i, _)| i).collect();
    ticks.chunks_exact(2).map(|p| (p[0], p[1] + 1)).collect()
}

/// Where the clause `out` ends in begins: the last `; `, `: ` or `, or `
/// in it outside backticks, with something before it; none, where the
/// clause is the line's.
fn clause(out: &str) -> Option<usize> {
    let outside = |i: usize| out[..i].matches('`').count() % 2 == 0;
    ["; ", ": ", ", or "]
        .iter()
        .flat_map(|s| out.match_indices(s).map(|(i, _)| i))
        .filter(|&i| outside(i) && !out[..i].trim().is_empty())
        .max()
}

/// What `from` holds, copied into `to`, which is there, over what it holds;
/// the names in `skip` left out at the top. A file or directory that cannot
/// be read is made, empty, with its permissions, as abo would find it; a
/// fifo or a socket is left out, as nothing abo reads.
fn copy_into(from: &Path, to: &Path, skip: &[&str]) -> std::io::Result<()> {
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if skip.iter().any(|s| e.file_name() == *s) {
            continue;
        }
        let (kind, target) = (e.file_type()?, to.join(e.file_name()));
        if kind.is_dir() {
            if !target.is_dir() {
                std::fs::create_dir(&target)?;
            }
            if let Err(err) = copy_into(&e.path(), &target, &[]) {
                if err.kind() != std::io::ErrorKind::PermissionDenied {
                    return Err(err);
                }
            }
            std::fs::set_permissions(&target, e.metadata()?.permissions())?;
        } else if kind.is_file() {
            if std::fs::copy(e.path(), &target).is_err_and(|err| err.kind() == std::io::ErrorKind::PermissionDenied) {
                std::fs::File::create(&target)?;
                std::fs::set_permissions(&target, e.metadata()?.permissions())?;
            }
        } else if kind.is_symlink() {
            return Err(std::io::Error::other(format!("{} is a link", e.path().display())));
        }
    }
    Ok(())
}

/// The books at `root` copied to `to`, made new and private, with a git
/// repository of their own: where `.git` names one elsewhere, as a
/// worktree's does, that one is copied, so that nothing done to the copy
/// reaches the books' history. Its objects are the books' own, read where
/// they are (git's alternates), never written: what the copy writes is its
/// own, and a copy is made in the time its files take, not its history's.
pub(crate) fn copy_books(root: &Path, to: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(to)?;
    copy_into(root, to, &[".git"])?;
    let at = |flag: &str| crate::repo::git_in(root, &["rev-parse", "--path-format=absolute", flag]).map(|p| PathBuf::from(p.trim())).map_err(std::io::Error::other);
    let (own, common) = (at("--git-dir")?, at("--git-common-dir")?);
    let git = to.join(".git");
    std::fs::create_dir(&git)?;
    // The other worktrees are none of the copy's.
    copy_into(&common, &git, &["worktrees", "objects"])?;
    std::fs::create_dir_all(git.join("objects").join("info"))?;
    std::fs::write(git.join("objects").join("info").join("alternates"), format!("{}\n", common.join("objects").display()))?;
    if own != common {
        copy_into(&own, &git, &["commondir", "gitdir"])?;
    }
    // A submodule's names its work tree elsewhere: the copy is its own.
    let _ = std::process::Command::new("git").args(["config", "--file"]).arg(git.join("config")).args(["--unset", "core.worktree"]).status();
    Ok(())
}

/// Every directory under `dir` made writable, so that the copy, made with
/// the books' modes, can be taken out.
fn writable(dir: &Path) {
    #[cfg(unix)]
    if let Some(m) = std::fs::symlink_metadata(dir).ok().filter(|m| m.is_dir()) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(m.permissions().mode() | 0o700));
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            writable(&e.path());
        }
    }
}

#[test]
fn a_clause_ends_where_its_offer_begins() {
    assert_eq!(clause("a: b; what abo writes, abo alone changes: "), Some(40));
    assert_eq!(clause("  "), None);
    assert_eq!(clause("x `a; b` "), None);
    assert_eq!(spans("a `b` c `abo d`"), vec![(2, 5), (8, 15)]);
}
