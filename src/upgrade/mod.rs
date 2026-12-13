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
    if root.join(crate::log::PATH).exists() || repo::git_bytes(&root, &format!("HEAD:{}", crate::log::PATH)).is_ok() {
        bail!("these books have a log, abo.log, already: `abo upgrade` gives a log to books kept before it, once");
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
    let mut inbox = String::new();
    for (name, at, block) in &hand {
        inbox += &format!("; typed by hand in {name}, at line {at}:\n");
        for (_, l) in block {
            inbox += l;
            inbox.push('\n');
        }
        inbox.push('\n');
    }
    let said = |out: &mut String, head: String, lines: Vec<&str>| {
        if lines.is_empty() {
            return;
        }
        *out += &format!("; {head}:\n");
        for l in lines {
            let l = l.trim().trim_start_matches(['#', ';', '*']).trim();
            *out += &if l.is_empty() { ";\n".to_string() } else { format!(";   {l}\n") };
        }
        out.push('\n');
    };
    let notes = &old.books.notes;
    for (id, n) in notes.entries.iter().filter(|(id, _)| **id < first) {
        let mut ls: Vec<&str> = n.before.iter().map(String::as_str).collect();
        ls.extend(n.on.inline.iter().map(String::as_str));
        ls.extend(n.on.lines.iter().map(String::as_str));
        for s in n.postings.values() {
            ls.extend(s.inline.iter().map(String::as_str));
            ls.extend(s.lines.iter().map(String::as_str));
        }
        said(&mut inbox, format!("above entry {id}"), ls);
    }
    for (year, ls) in &notes.ends {
        said(&mut inbox, format!("at the end of journal/{year:04}.journal"), ls.iter().map(String::as_str).collect());
    }
    for (d, n) in &notes.decls {
        let at = match d {
            text::Decl::Account(a) => format!("on account {a}"),
            text::Decl::Commodity(c) => format!("on commodity {c}"),
            text::Decl::Price(c, day) => format!("on the price of {c} on {day}"),
        };
        let mut ls: Vec<&str> = n.before.iter().map(String::as_str).collect();
        ls.extend(n.inline.iter().map(String::as_str));
        said(&mut inbox, at, ls);
    }
    said(&mut inbox, "at the end of journal/accounts.journal".into(), notes.decls_end.iter().map(String::as_str).collect());
    // The opening: the state read, without notes, as that abo wrote it.
    let opening: Files = text::render(&text::Noted { books: books.clone(), notes: Default::default() });
    let json = serde_json::to_string_pretty(&opening)? + "\n";
    let state = model::parse(&opening).map_err(|e| anyhow::anyhow!("the opening does not read back: {}; this is a bug in abo", e.join("; ")))?;
    let stamp = repo::Stamp::now(&root)?;
    let argv = vec!["init".to_string(), format!("--from={OPENING}")];
    let log = crate::log::appended("", &stamp, repo::USER.try_with(Clone::clone).ok().as_deref(), Some(&crate::store::sha256(json.as_bytes())), &argv).map_err(anyhow::Error::msg)?;
    if !inbox.is_empty() && root.join(HAND).exists() {
        bail!("{HAND} is there already; move it out of the books first");
    }
    let what = "Give the books a log";
    let msg = crate::store::message(what, &[(&argv, what)]);
    // Written, then committed; failed, put back as it was.
    let written = (|| -> Result<()> {
        // abo's files from the log: written whole; those it writes no more taken out.
        let new = model::render(&state);
        for k in crate::store::text_files(&root)?.keys().filter(|k| !new.contains_key(*k)) {
            std::fs::remove_file(root.join(k))?;
        }
        for (k, v) in &new {
            write(&root, k, v.as_bytes())?;
        }
        write(&root, OPENING, json.as_bytes())?;
        write(&root, crate::log::PATH, log.as_bytes())?;
        let mut add = vec!["add", "-A", "--force", "--"];
        add.extend(["abo.log", OPENING, "abo.toml", "partners.toml", "journal", "invoices", "bills", "contracts"].into_iter().filter(|p| root.join(p).exists()));
        repo::git_in(&root, &add)?;
        repo::git_env(&root, &["commit", "-q", "-m", &msg], &stamp.env())?;
        repo::git_in(&root, &["update-ref", LAST, "HEAD"])?;
        Ok(())
    })();
    if let Err(e) = written {
        let _ = repo::git_in(&root, &["reset", "-q", "--hard", "HEAD"]);
        let _ = std::fs::remove_file(root.join(OPENING));
        let _ = std::fs::remove_file(root.join(crate::log::PATH));
        return Err(e);
    }
    let mut said = vec![];
    if !inbox.is_empty() {
        write(&root, HAND, inbox.as_bytes())?;
        said.push(format!("{HAND}: {} typed by hand, and the notes, written there, for you to book with what `abo check` proposes; abo commits it never", hand.len()));
    }
    let commit = repo::git_in(&root, &["rev-parse", "--short", "HEAD"])?.trim().to_string();
    Ok((commit, said))
}

fn write(root: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let at = root.join(rel);
    if let Some(d) = at.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&at, bytes).with_context(|| rel.to_string())
}
