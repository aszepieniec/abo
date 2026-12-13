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
    // Every note is carried, wherever it stood: those the abo before kept,
    // said by what they stood on; then every other line that holds what
    // hledger or TOML reads as a comment and that the abo before would not
    // write back, said by its file and line.
    let kept = text::render(&text::Noted { books: books.clone(), notes: old.books.notes.clone() });
    let mut stray: Vec<(String, usize, Vec<String>)> = vec![];
    for (name, body) in disk.iter().filter(|(k, _)| (k.starts_with("journal/") && k.ends_with(".journal")) || matches!(k.as_str(), "abo.toml" | "partners.toml")) {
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
        let mut ls: Vec<&str> = n.before.iter().map(String::as_str).collect();
        ls.extend(n.on.inline.iter().map(String::as_str));
        ls.extend(n.on.lines.iter().map(String::as_str));
        for s in n.postings.values() {
            ls.extend(s.inline.iter().map(String::as_str));
            ls.extend(s.lines.iter().map(String::as_str));
        }
        said(&mut inbox, format!("above entry {id}"), ls);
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
        let count = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
        let what = [count(hand.len(), "entry typed by hand", "entries typed by hand"), count(notes, "note", "notes")].into_iter().flatten().collect::<Vec<_>>().join(" and ");
        let then = match hand.is_empty() {
            true => "kept there for you, read by no one",
            false => "`abo check` says the command that books each entry",
        };
        said.push(format!("{HAND}: {what}, written there; {then}; abo commits the file never"));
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

fn write(root: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let at = root.join(rel);
    if let Some(d) = at.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&at, bytes).with_context(|| rel.to_string())
}
