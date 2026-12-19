//! `abo upgrade` (MODEL.md §9): books an abo before the log kept, given a
//! log. The reader of that abo, its store and its comparisons with abo's
//! last commit, is here whole, and called by `upgrade` alone.

mod derived;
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
pub fn upgrade(dir: &Path, change_closed: bool) -> Result<(String, Vec<String>)> {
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
        bail!("these books are a shallow clone, without the history `abo upgrade` reads who wrote each comment from: fetch it whole with {}, then upgrade", crate::mend::Mend::Unshallow);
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
    // What each posting is worth, settled once (§2.3), and what that changes
    // of the figures that abo worked out anew for each report.
    let (settled, unknown) = books.converted();
    let differs = books.differs(&settled);
    let worths: Vec<String> = differs.iter().map(|(_, l)| l.clone()).collect();
    if let (true, false, Some(c)) = (differs.iter().any(|(closed, _)| *closed), change_closed, books.config.company.closed_through) {
        bail!(
            "the books are closed through {c}, and figures of that period would change: what an amount in another currency is worth is now settled when it is booked, where the abo before worked it out anew for each report:\n  {}\nNothing is made. To go on all the same: `abo upgrade --change-closed`",
            worths.join("\n  ")
        );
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
    // The opening: the state read, each posting's worth settled (§9, 4).
    let opening: Files = model::render_signed(&settled);
    let json = serde_json::to_string_pretty(&opening)? + "\n";
    let state = model::parse(&opening).map_err(|e| anyhow::anyhow!("the opening does not read back: {}; this is a bug in abo", e.join("; ")))?;
    let stamp = repo::Stamp::now(&root)?;
    let argv = vec!["init".to_string(), format!("--from={OPENING}")];
    let log_text = crate::log::appended("", &stamp, repo::USER.try_with(Clone::clone).ok().as_deref(), Some(&crate::store::sha256(json.as_bytes())), &crate::store::change_id()?, &argv).map_err(anyhow::Error::msg)?;
    if !inbox.is_empty() && root.join(HAND).exists() {
        bail!("{HAND} is there already; move it out of the books first");
    }
    if root.join(OPENING).exists() {
        bail!("{OPENING} is there already; move it out of the books first");
    }
    let what = "Give the books a log";
    let msg = crate::store::message(what, &argv, repo::user().as_deref());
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
    let index = repo::git_in(&root, &["rev-parse", "--path-format=absolute", "--git-path", "abo-upgrade-index"])?.trim().to_string();
    crate::store::cleared(std::path::Path::new(&index));
    let made = (|| -> Result<String> {
        let env = [("GIT_INDEX_FILE", index.clone())];
        repo::git_env(&root, &["read-tree", "HEAD"], &env)?;
        let mut info = String::new();
        for k in &gone {
            info += &format!("0 {}\t{k}\n", "0".repeat(40));
        }
        for (k, bytes) in &files {
            let blob = repo::git_input(&root, &["hash-object", "-w", "--no-filters", "--stdin"], &[], bytes)?;
            info += &format!("100644 {}\t{k}\n", blob.trim());
        }
        repo::git_input(&root, &["update-index", "--index-info"], &env, info.as_bytes())?;
        let tree = repo::git_env(&root, &["write-tree"], &env)?;
        let commit = repo::git_env(&root, &["commit-tree", tree.trim(), "-p", &old_head, "-m", &msg], &stamp.env())?.trim().to_string();
        // What writing the files out would meet, before anything moves.
        // Books copied with `cp -a` hold files git's index has not seen as
        // they are: refreshed, read-tree takes them as unchanged.
        crate::store::in_copy(&root, false, |env| {
            // Ignored: not refreshed, a file only looks changed, and read-tree says so.
            let _ = repo::git_env(&root, &["update-index", "-q", "--refresh"], env);
            repo::git_env(&root, &["read-tree", "-n", "-m", "-u", &old_head, &commit], env).map(drop)
        })?;
        Ok(commit)
    })();
    crate::store::cleared(std::path::Path::new(&index));
    let new_head = made?;
    match crate::store::follow(&root, &old_head, &new_head, true, what) {
        // Made: what is left, the next abo does.
        Err(e) if repo::head(&root) == new_head => crate::store::unfinished(&e),
        r => r?,
    }
    let mut said = vec![];
    if !unknown.is_empty() {
        let named: Vec<String> = unknown.iter().map(|id| model::name(&books, *id)).collect();
        said.push(format!("No price says what these are worth, so each is worth what its other postings leave: {}", named.join(", ")));
    }
    if !worths.is_empty() {
        said.push(format!("What an amount in another currency is worth is now settled when it is booked; these figures differ from the abo before's:\n  {}", worths.join("\n  ")));
    }
    if !inbox.is_empty() {
        let count = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
        let what = [count(hand.len(), "entry typed by hand", "entries typed by hand"), count(notes, "note", "notes")].into_iter().flatten().collect::<Vec<_>>().join(" and ");
        let then = match hand.is_empty() {
            true => "kept there for you, read by no one",
            false => "`abo check` says the command that books each entry",
        };
        said.push(format!("{HAND}: {what}, written there; {then}; committed with the upgrade, and by abo never again"));
    }
    // It is made: git failing to shorten its name says nothing of it.
    let commit = repo::git_in(&root, &["rev-parse", "--short", "HEAD"]).map_or_else(|_| new_head[..7].to_string(), |c| c.trim().to_string());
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
