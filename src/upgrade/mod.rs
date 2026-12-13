//! `abo upgrade` (MODEL.md §9): books an abo before the log kept, given a
//! log. The reader of that abo, its store and its comparisons with abo's
//! last commit, is here whole, and called by `upgrade` alone.

pub(crate) mod last;
pub(crate) mod store;
pub(crate) mod text;

use crate::model::{self, Files};
use crate::repo;
use crate::store::{HAND, LAST, OPENING};
use anyhow::{bail, Context as _, Result};
use std::path::Path;

/// `abo upgrade` in the books at `dir`: read as the abo before the log read
/// them, the hand journal written with their entries typed by hand and
/// their notes, the opening and the log's first line written, and abo's
/// files from the log, in one commit. The commit, and what it says to do.
pub fn upgrade(dir: &Path) -> Result<(String, Vec<String>)> {
    let root = repo::books_root(dir)?.with_context(|| format!("there are no books here: no abo.toml in {} or any directory above it", dir.display()))?;
    // A log anywhere: books upgraded once, then reverted or reset by hand,
    // are the replay of that log, and a second would give its numbers again.
    let log = crate::log::PATH;
    let at = |rev: &str| repo::git_in(&root, &["cat-file", "-e", &format!("{rev}:{log}")]).is_ok();
    let since = repo::git_in(&root, &["log", "-1", "--format=%h", "--", log]).unwrap_or_default().trim().to_string();
    let found = match () {
        _ if root.join(log).exists() => Some("on disk".to_string()),
        _ if at("HEAD") => Some("in HEAD".to_string()),
        _ if at(LAST) => Some(format!("in abo's last commit, {LAST}")),
        _ if !since.is_empty() => Some(format!("in the history of HEAD, changed by commit {since}")),
        _ => None,
    };
    if let Some(at) = found {
        bail!("these books have a log, abo.log, already, {at}: `abo upgrade` gives a log once, to books kept before it; `abo restore` writes the books from their log");
    }
    // A clone with a home: the log is given once, in the home, and each
    // clone takes it from there; two clones upgraded give two logs.
    if let Some(h) = crate::home::of(&root).filter(|h| h.remote != "." && !crate::home::is_own(&root)) {
        let b = h.branch.trim_start_matches("refs/heads/");
        bail!(
            "these books are a clone, and their home is {} ({b}): `abo upgrade` gives the books a log once, in their home, and each clone takes it with `git pull`. Upgrade the home; a bare one in a clone of it made its own home, `git config abo.home self`, then sent there with `git push {} HEAD:{b}`, and `abo receive --install` run in the home; then clone the home again, or here `git config --unset abo.home`, so that the books have one home",
            h.url, h.remote
        );
    }
    // A shallow clone holds too little history to sign comments by (§9, 3).
    if repo::git_in(&root, &["rev-parse", "--is-shallow-repository"])?.trim() == "true" {
        bail!("these books are a shallow clone, without the history `abo upgrade` reads who wrote each comment from: fetch it whole with `git fetch --unshallow`, then upgrade");
    }
    // A change not committed: mended first, with the abo that made the books.
    let status = repo::git_in(&root, &["status", "--porcelain", "--untracked-files=no", "--", "abo.toml", "partners.toml", "journal", "invoices", "bills", "contracts"])?;
    if !status.trim().is_empty() {
        bail!("the books hold a change not committed:\n  {}\ncommit it, or take it out, with the abo that kept them, then upgrade", status.trim_end().replace('\n', "\n  "));
    }
    let old = store::Old::open(&root)?;
    // Refused but for text not as that abo writes it, notes and entries
    // typed by hand, which this takes over (§9, 1).
    let held: Vec<&String> = old.problems.iter().filter(|p| !p.contains("not as abo writes it") || p.contains("last commit")).collect();
    if !held.is_empty() {
        bail!("the books hold problems the abo that kept them mends first, with its own check, restore and tidy:\n  {}", held.iter().map(|p| p.as_str()).collect::<Vec<_>>().join("\n  "));
    }
    // The entries typed by hand, last of the entries the old reader read.
    let disk = text::read_files_formed(&root)?;
    let hand = text::hand_entries(&disk);
    let mut books = old.books.books.clone();
    let first = books.entries.len() + 1 - hand.len();
    books.entries.truncate(first - 1);
    // Comments an abo before 2026-12-13 wrote without their writer, signed
    // from its history (§9, 3).
    let unsigned: Vec<usize> = books.comments.iter().filter(|(_, c)| c.by.is_none()).map(|(id, _)| *id).collect();
    for (id, w) in old.from_history(&unsigned)? {
        if let Some(c) = books.comments.get_mut(&id) {
            c.by = Some(w);
        }
    }
    // The hand journal: entries typed by hand, then the notes (§9, 2).
    // Every note is carried, wherever it stood: those the abo before kept,
    // said by what they stood on; then every other line that holds what
    // hledger or TOML reads as a comment and that the abo before would not
    // write back, said by its file and line.
    let kept = text::render(&text::Noted { books: books.clone(), notes: old.books.notes.clone() });
    let mut stray: Vec<(String, usize, Vec<String>)> = vec![];
    let noted = |k: &str| (k.starts_with("journal/") && k.ends_with(".journal")) || k.ends_with(".toml");
    for (name, body) in disk.iter().filter(|(k, _)| noted(k)) {
        let toml = name.ends_with(".toml");
        let mut ours: std::collections::HashMap<&str, usize> = Default::default();
        for l in kept.get(name).into_iter().flat_map(|t| t.lines()) {
            *ours.entry(l.trim_end()).or_default() += 1;
        }
        let typed: std::collections::BTreeSet<usize> = hand.iter().filter(|(n, ..)| n == name).flat_map(|(_, _, b)| b.iter().map(|(at, _)| *at)).collect();
        let c = text::commented(body);
        for (i, l) in body.lines().enumerate() {
            let note = match toml {
                true => text::toml_comment(l),
                false => c.get(i).copied().unwrap_or(false) || l.contains(';'),
            };
            if !note || typed.contains(&(i + 1)) {
                continue;
            }
            match ours.get_mut(l.trim_end()) {
                Some(k) if *k > 0 => *k -= 1,
                _ => match stray.last_mut() {
                    Some((n, at, ls)) if n == name && *at + ls.len() == i + 1 => ls.push(l.trim_end().to_string()),
                    _ => stray.push((name.clone(), i + 1, vec![l.trim_end().to_string()])),
                },
            }
        }
    }
    let mut inbox = String::new();
    let mut notes = 0;
    for (name, at, block) in &hand {
        // A note on the lines just above it goes with it, as it stood.
        let above = stray.iter().position(|(n, from, ls)| n == name && block.first().is_some_and(|(b, _)| *from + ls.len() == *b));
        match above {
            Some(i) => {
                let (_, _, ls) = stray.remove(i);
                notes += 1;
                inbox += &format!("; typed by hand in {name}, at line {at}, with the note above it:\n");
                for l in ls {
                    inbox += &format!("{}\n", if l.starts_with([';', '#']) { l } else { format!("; {}", l.trim_start_matches('*')) });
                }
            }
            None => inbox += &format!("; typed by hand in {name}, at line {at}:\n"),
        }
        for (_, l) in block {
            inbox += l;
            inbox.push('\n');
        }
        inbox.push('\n');
    }
    let mut said = |out: &mut String, head: String, lines: Vec<&str>| {
        if lines.is_empty() {
            return;
        }
        notes += 1;
        *out += &format!("; {head}:\n");
        for l in lines {
            let l = l.trim().trim_start_matches(['#', ';', '*']).trim();
            *out += &if l.is_empty() { ";\n".to_string() } else { format!(";   {l}\n") };
        }
        out.push('\n');
    };
    let notes_of = &old.books.notes;
    for (id, n) in notes_of.entries.iter().filter(|(id, _)| **id < first) {
        said(&mut inbox, format!("above entry {id}"), n.before.iter().map(String::as_str).collect());
        let mut ls: Vec<&str> = n.on.inline.iter().map(String::as_str).collect();
        ls.extend(n.on.lines.iter().map(String::as_str));
        for s in n.postings.values() {
            ls.extend(s.inline.iter().map(String::as_str));
            ls.extend(s.lines.iter().map(String::as_str));
        }
        said(&mut inbox, format!("in entry {id}"), ls);
    }
    for (year, ls) in &notes_of.ends {
        said(&mut inbox, format!("at the end of journal/{year:04}.journal"), ls.iter().map(String::as_str).collect());
    }
    for (d, n) in &notes_of.decls {
        let at = match d {
            text::Decl::Account(a) => format!("on account {a}"),
            text::Decl::Commodity(c) => format!("on commodity {c}"),
            text::Decl::Price(c, day) => format!("on the price of {c} on {day}"),
        };
        let mut ls: Vec<&str> = n.before.iter().map(String::as_str).collect();
        ls.extend(n.inline.iter().map(String::as_str));
        said(&mut inbox, at, ls);
    }
    said(&mut inbox, "at the end of journal/accounts.journal".into(), notes_of.decls_end.iter().map(String::as_str).collect());
    // The rest, by file and line: a comment after what abo wrote on that
    // line, its comment alone.
    for (name, at, ls) in &stray {
        let toml = name.ends_with(".toml");
        let ls: Vec<&str> = ls.iter().map(|l| comment_of(l, toml)).collect();
        said(&mut inbox, format!("in {name}, at line {at}"), ls);
    }
    // The opening: the state read, without notes, as that abo wrote it.
    let opening: Files = text::render(&text::Noted { books: books.clone(), notes: Default::default() });
    let json = serde_json::to_string_pretty(&opening)? + "\n";
    let state = model::parse(&opening).map_err(|e| anyhow::anyhow!("the opening does not read back: {}; this is a bug in abo", e.join("; ")))?;
    let stamp = repo::Stamp::now(&root)?;
    let argv = vec!["init".to_string(), format!("--from={OPENING}")];
    let log_text = crate::log::appended("", &stamp, repo::USER.try_with(Clone::clone).ok().as_deref(), Some(&crate::store::sha256(json.as_bytes())), &argv).map_err(anyhow::Error::msg)?;
    if !inbox.is_empty() && root.join(HAND).exists() {
        bail!("{HAND} is there already; move it out of the books first");
    }
    if root.join(OPENING).exists() {
        bail!("{OPENING} is there already; move it out of the books first");
    }
    let what = "Give the books a log";
    let msg = crate::store::message(what, &[(&argv, what)]);
    // The commit made in git's store alone, the hand journal in it, then
    // HEAD and abo's last commit moved to it at once: stopped before, the
    // books are as they were; after, the commit holds the whole upgrade.
    // The files on disk are written from it last.
    let mut files: Vec<(&str, &[u8])> = vec![];
    let new = model::render(&state);
    files.extend(new.iter().map(|(k, v)| (k.as_str(), v.as_bytes())));
    files.push((OPENING, json.as_bytes()));
    files.push((log, log_text.as_bytes()));
    if !inbox.is_empty() {
        files.push((HAND, inbox.as_bytes()));
    }
    let gone: Vec<String> = crate::store::text_files(&root)?.into_keys().filter(|k| !new.contains_key(k)).collect();
    let old_head = repo::git_in(&root, &["rev-parse", "HEAD"])?.trim().to_string();
    // Books copied with `cp -a` hold files git's index has not seen as
    // they are: refreshed, read-tree takes them as unchanged.
    let _ = repo::git_in(&root, &["update-index", "-q", "--refresh"]);
    let index = repo::git_in(&root, &["rev-parse", "--path-format=absolute", "--git-path", "abo-upgrade-index"])?.trim().to_string();
    let _ = std::fs::remove_file(&index);
    let made = (|| -> Result<String> {
        let env = [("GIT_INDEX_FILE", index.clone())];
        repo::git_env(&root, &["read-tree", "HEAD"], &env)?;
        let mut info = String::new();
        for k in &gone {
            info += &format!("0 {}\t{k}\n", "0".repeat(40));
        }
        for (k, bytes) in &files {
            let blob = git_input(&root, &["hash-object", "-w", "--no-filters", "--stdin"], &[], bytes)?;
            info += &format!("100644 {}\t{k}\n", blob.trim());
        }
        git_input(&root, &["update-index", "--index-info"], &env, info.as_bytes())?;
        let tree = repo::git_env(&root, &["write-tree"], &env)?;
        let commit = repo::git_env(&root, &["commit-tree", tree.trim(), "-p", &old_head, "-m", &msg], &stamp.env())?.trim().to_string();
        // What writing the files out would meet, before anything moves.
        repo::git_in(&root, &["read-tree", "-n", "-m", "-u", &old_head, &commit])?;
        Ok(commit)
    })();
    let _ = std::fs::remove_file(&index);
    let new_head = made?;
    {
        let _held = Unstopped::new();
        let refs = format!("start\nupdate HEAD {new_head} {old_head}\nupdate {LAST} {new_head}\nprepare\ncommit\n");
        git_input(&root, &["update-ref", "-m", what, "--stdin"], &[], refs.as_bytes())?;
        repo::git_in(&root, &["read-tree", "-m", "-u", &old_head, &new_head])
            .with_context(|| format!("the books' commit {new_head} holds the upgrade, but its files were not written: `git read-tree -m -u {old_head} HEAD` writes them"))?;
    }
    let mut said = vec![];
    if !inbox.is_empty() {
        let count = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
        let what = [count(hand.len(), "entry typed by hand", "entries typed by hand"), count(notes, "note", "notes")].into_iter().flatten().collect::<Vec<_>>().join(" and ");
        let then = match hand.is_empty() {
            true => "kept there for you, read by no one",
            false => "`abo check` says the command that books each entry",
        };
        said.push(format!("{HAND}: {what}, written there; {then}; committed with the upgrade, and by abo never again"));
    }
    let commit = repo::git_in(&root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
    Ok((commit, said))
}

/// The comment `line` holds, from where hledger or, in a TOML file, TOML
/// reads it as one: the line whole where it is all comment.
fn comment_of(line: &str, toml: bool) -> &str {
    let t = line.trim_start();
    if t.starts_with([';', '#', '*']) || t.is_empty() {
        return line;
    }
    let at = match toml {
        true => {
            let mut quote: Option<char> = None;
            let mut escaped = false;
            line.char_indices().find(|&(_, c)| {
                let hit = match (quote, c) {
                    (Some('"'), '\\') if !escaped => {
                        escaped = true;
                        return false;
                    }
                    (Some(q), c) if c == q && !escaped => {
                        quote = None;
                        false
                    }
                    (None, '"' | '\'') => {
                        quote = Some(c);
                        false
                    }
                    (None, '#') => true,
                    _ => false,
                };
                escaped = false;
                hit
            })
        }
        false => line.char_indices().find(|&(_, c)| c == ';'),
    };
    at.map_or(line, |(i, _)| &line[i..])
}

/// git run in `root` with `input` on its standard input.
fn git_input(root: &Path, args: &[&str], env: &[(&str, String)], input: &[u8]) -> Result<String> {
    use std::io::Write as _;
    let mut child = repo::git()
        .current_dir(root)
        .args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("running git")?;
    child.stdin.take().context("running git")?.write_all(input)?;
    let out = child.wait_with_output()?;
    let doing = args.first().copied().unwrap_or_default();
    anyhow::ensure!(out.status.success(), "git {doing}: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// While held, Ctrl-C and the signals a terminal or a shutdown sends are
/// ignored, by abo and by the git it runs: what moves HEAD and writes the
/// files out is not stopped half way but by SIGKILL.
struct Unstopped(Vec<(nix::sys::signal::Signal, nix::sys::signal::SigHandler)>);

impl Unstopped {
    fn new() -> Unstopped {
        use nix::sys::signal::{signal, SigHandler, Signal};
        let held = [Signal::SIGINT, Signal::SIGTERM, Signal::SIGHUP, Signal::SIGQUIT];
        // SAFETY: SIG_IGN, no handler run.
        Unstopped(held.into_iter().filter_map(|s| unsafe { signal(s, SigHandler::SigIgn) }.ok().map(|h| (s, h))).collect())
    }
}

impl Drop for Unstopped {
    fn drop(&mut self) {
        for (s, h) in &self.0 {
            // SAFETY: the handler that was there put back.
            let _ = unsafe { nix::sys::signal::signal(*s, *h) };
        }
    }
}
