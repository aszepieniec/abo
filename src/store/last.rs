//! Changes between abo's commits (MODEL.md §8, P1 to P4): the files on
//! disk and at HEAD compared with those at abo's last commit, `LAST`, in
//! what abo alone writes, and put back as it holds them by `abo restore`.

use super::{files_at, read_files, repo, text_files, LAST};
use crate::model::{self, Books, Files};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What every protected difference ends with: its one mend (P3).
pub(super) const RESTORE: &str = "what abo writes, abo alone changes: `abo restore` puts back what abo's last commit holds";

/// What a merge of two lines that each hold changes of abo's says (P4).
pub(super) const LINES: &str = "two copies of the books each changed them";

/// Whether problem `p` holds every change up, `abo tidy` included, until
/// `abo restore`, or the books put back to one line, mends it (P3, P4).
pub fn holds_up(p: &str) -> bool {
    p.contains(RESTORE) || p.contains(LINES)
}

/// A part of the books that differs from abo's last commit in what abo
/// alone writes (P2): what `abo restore` writes as the commit holds it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    /// An entry or a statement, by its key: its block, or none.
    Block(Key),
    /// A file abo alone writes, whole, or none.
    File(String),
    /// A document's bytes.
    Document(String),
    /// journal/accounts.journal, each declaration the commit holds put back.
    Declarations,
    /// A merge of two lines each with changes of abo's: no restore mends it.
    Lines,
}

/// A block of a year's journal abo writes: an entry, by its id; a
/// statement, by its account, commodity and date.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    Id(model::EntryId),
    Statement(String, String, model::Date),
}

/// A protected difference: what is said of it, and the part it is of.
#[derive(Clone, Debug)]
pub(crate) struct Difference {
    pub said: String,
    pub part: Part,
}

fn below(root: &Path, a: &str, b: &str) -> bool {
    repo::git_in(root, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

fn short(root: &Path, rev: &str) -> String {
    repo::git_in(root, &["rev-parse", "--short", rev]).map_or_else(|_| rev.to_string(), |s| s.trim().to_string())
}

/// Whether a commit whose message is `body` and whose tree is `tree` is
/// abo's: its message names that tree (§5.4).
fn abos(body: &str, tree: &str) -> bool {
    body.lines().filter_map(|l| l.strip_prefix(": abo-tree ")).next_back().is_some_and(|t| t.trim() == tree.trim())
}

/// The commits of abo's in `range`, newest first, as git lists them.
fn abo_commits(root: &Path, range: &str) -> Vec<String> {
    let out = repo::git_in(root, &["log", "--topo-order", "--format=%H%x1f%T%x1f%B%x1e", range, "--"]).unwrap_or_default();
    out.split('\x1e')
        .filter_map(|c| {
            let [h, t, b] = c.trim_start().splitn(3, '\x1f').collect::<Vec<_>>()[..] else { return None };
            abos(b, t).then(|| h.to_string())
        })
        .collect()
}

/// abo's last commit (P4): the one `LAST` names, moved on to the latest
/// commit of abo's above it that HEAD's history holds, as a pull brings
/// one, but not past a merge of two lines that each hold changes of abo's;
/// HEAD, in books that name none, as cloned ones.
pub(super) fn abo_last(root: &Path) -> Option<String> {
    let rev = |r: &str| repo::git_in(root, &["rev-parse", "--verify", "-q", r]).ok().map(|h| h.trim().to_string());
    let head = rev("HEAD^{commit}")?;
    let Some(last) = rev(&format!("{LAST}^{{commit}}")) else {
        let _ = repo::git_in(root, &["update-ref", LAST, &head]);
        return Some(head);
    };
    if last == head || !below(root, &last, &head) || lines_apart(root, &last).is_some() {
        return Some(last);
    }
    match abo_commits(root, &format!("{last}..{head}")).into_iter().find(|c| below(root, &last, c)) {
        Some(c) => {
            let _ = repo::git_in(root, &["update-ref", LAST, &c]);
            Some(c)
        }
        None => Some(last),
    }
}

/// A merge since abo's last commit, `last`, of two lines that each hold
/// changes of abo's since their common commit (P4), said with its mend: the
/// books reset to the line `last` is on, and the other's changes made again
/// by the commands of its log.
pub(super) fn lines_apart(root: &Path, last: &str) -> Option<String> {
    let merges = repo::git_in(root, &["rev-list", "--merges", "--parents", &format!("{last}..HEAD")]).ok()?;
    for m in merges.lines() {
        let all: Vec<&str> = m.split_whitespace().collect();
        let (Some(merge), parents) = (all.first(), all.get(1..).unwrap_or_default()) else { continue };
        let mut base = vec!["merge-base", "--octopus"];
        base.extend(parents.iter().copied());
        let Ok(base) = repo::git_in(root, &base).map(|b| b.trim().to_string()) else { continue };
        let changed: Vec<&str> = parents.iter().copied().filter(|p| !abo_commits(root, &format!("{base}..{p}")).is_empty()).collect();
        if changed.len() < 2 {
            continue;
        }
        let own = parents.iter().copied().find(|p| below(root, last, p)).unwrap_or(parents[0]);
        let other = changed.iter().copied().find(|p| *p != own).unwrap_or(changed[0]);
        let (own, other) = (short(root, own), short(root, other));
        return Some(format!(
            "HEAD: {LINES}: the merge {} joins {own} and {other}, which each hold changes of abo's since {}, so an id or an invoice number may be given twice (MODEL §8, P4), and `abo restore` does not mend it. Put the books back to one line, this copy's, by git reset --hard {own}, and make the other's changes again by the commands of its log, which git log --format=%B {own}..{other} shows; the other copy is then cloned afresh from this one, which holds its changes",
            short(root, merge),
            short(root, &base),
        ));
    }
    None
}

/// The highest id the files `f` of abo's last commit gave: the highest
/// their journals hold, or one below the next id main.journal gives.
pub(super) fn given(f: &Files) -> usize {
    f.iter()
        .filter(|(k, _)| k.starts_with("journal/"))
        .flat_map(|(k, t)| {
            let main = k == "journal/main.journal";
            t.lines().filter_map(move |l| match main {
                true => l.strip_prefix("; next id: ")?.trim().parse::<usize>().ok().map(|n| n.saturating_sub(1)),
                false => l.strip_prefix("    ; id: ")?.trim().parse().ok(),
            })
        })
        .max()
        .unwrap_or(0)
}

/// A year's journal of `f`, by its name.
fn year(k: &str) -> bool {
    k.strip_prefix("journal/").and_then(|n| n.strip_suffix(".journal")).is_some_and(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))
}

/// The runs of lines of `lines` between blank lines, each as the range of
/// its lines.
fn spans(lines: &[&str]) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut start = None;
    for (i, l) in lines.iter().enumerate() {
        match (l.trim().is_empty(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(s..lines.len());
    }
    out
}

/// A block's date line: its first that is neither indented nor a comment.
fn date_line<'a>(block: &[&'a str]) -> Option<&'a str> {
    block.iter().copied().find(|l| !l.starts_with([' ', '\t', ';', '#', '*']))
}

/// The key of a block abo writes, if it is one.
fn key(block: &[&str]) -> Option<Key> {
    if let Some(id) = block.iter().find_map(|l| l.strip_prefix("    ; id: ")?.trim().parse().ok()) {
        return Some(Key::Id(id));
    }
    let balance = block.iter().find_map(|l| l.strip_prefix("    ; statement: "))?;
    let head = date_line(block)?;
    let (date, rest) = head.split_once(' ')?;
    Some(Key::Statement(rest.strip_prefix("Statement of ")?.trim().to_string(), balance.split_whitespace().last()?.to_string(), date.parse().ok()?))
}

/// The blocks abo writes in the year's journals of `f`, by their key: each
/// one's file and text.
fn blocks(f: &Files) -> BTreeMap<Key, (String, String)> {
    let mut out = BTreeMap::new();
    for (k, text) in f.iter().filter(|(k, _)| year(k)) {
        let lines: Vec<&str> = text.lines().collect();
        for s in spans(&lines) {
            if let Some(key) = key(&lines[s.clone()]) {
                out.insert(key, (k.clone(), lines[s].join("\n")));
            }
        }
    }
    out
}

/// What a block says that hledger reads, its comments apart: each line to
/// its `;`, its spaces made one, a number as the number it is.
fn bare(text: &str) -> String {
    let word = |w: &str| w.parse::<rust_decimal::Decimal>().map_or_else(|_| w.to_string(), |d| d.normalize().to_string());
    text.lines().map(|l| l.split(';').next().unwrap_or_default().split_whitespace().map(word).collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// abo's last commit's files and books: the files that differ from them
/// are compared as read.
pub(super) struct Held {
    pub rev: String,
    pub files: Files,
    pub books: Books,
    /// Of `books.entries`, those abo wrote: the rest are typed by hand.
    pub abos: usize,
}

pub(super) fn held(root: &Path, rev: &str) -> Option<Held> {
    let files = files_at(root, rev).ok()?;
    let (books, problems) = read_files(root, &files, None);
    let typed = problems.iter().filter(|p| p.contains("is an entry abo did not write")).count();
    let books = books?;
    Some(Held { rev: rev.to_string(), abos: books.entries.len().saturating_sub(typed), files, books })
}

/// The documents commit `rev` holds, by path: each one's blob.
fn documents_at(root: &Path, rev: &str) -> BTreeMap<String, String> {
    let out = repo::git_in(root, &["ls-tree", "-r", "-z", rev, "--", "bills", "contracts", "invoices"]).unwrap_or_default();
    out.split('\0')
        .filter_map(|e| {
            let (meta, path) = e.split_once('\t')?;
            let text = path.ends_with("/index") || path.ends_with(".json") || path.ends_with("/.keep") || path.strip_prefix("contracts/").is_some_and(|r| !r.contains('/'));
            (!text).then(|| (path.to_string(), meta.split_whitespace().nth(2).unwrap_or_default().to_string()))
        })
        .collect()
}

/// The books as read, `books` from `files`, the first `abos` of its entries
/// abo's, against abo's last commit, `last`: each protected difference
/// (P2, P3). `disk`, the files on disk, else HEAD's.
pub(super) fn differences(root: &Path, last: &str, files: &Files, books: &Books, abos: usize, disk: bool) -> Vec<Difference> {
    let mut out = vec![];
    if disk {
        if let Some(said) = lines_apart(root, last) {
            out.push(Difference { said, part: Part::Lines });
        }
    }
    // Nothing differs from abo's last commit where git says so: no file
    // need be read.
    let paths = ["abo.toml", "journal", "invoices", "bills", "contracts", "partners.toml"];
    let mut diff = vec!["diff", "--quiet", "--no-ext-diff", last];
    if !disk {
        diff.push("HEAD");
    }
    diff.push("--");
    diff.extend(paths);
    if repo::git_in(root, &diff).is_ok() {
        return out;
    }
    let Some(h) = held(root, last) else { return out };
    let mut add = |said: String, part: Part| out.push(Difference { said, part });
    let (then, now) = (blocks(&h.files), blocks(files));
    let closed = h.books.config.company.closed_through;
    let given = given(&h.files);
    let name = |m: &Books, id: usize, e: &model::Entry| match m.number_text(id).filter(|_| matches!(e.kind, model::Kind::Invoice { .. } | model::Kind::CreditNote { .. })) {
        Some(n) => format!("entry {id}, invoice {n} on {}", e.date),
        None => format!("entry {id}, {:?} on {}", e.description, e.date),
    };
    let gone = |e: &&model::Entry| !matches!(e.kind, model::Kind::Gone);
    for id in 1..=h.abos.max(abos) {
        let was = h.books.entries.get(id - 1).filter(|_| id <= h.abos).filter(gone);
        let is = books.entries.get(id - 1).filter(|_| id <= abos).filter(gone);
        let key = Key::Id(id);
        let file = |of: &BTreeMap<Key, (String, String)>| of.get(&key).map_or("journal/".to_string(), |(f, _)| f.clone());
        let text = |of: &BTreeMap<Key, (String, String)>| of.get(&key).map(|(_, t)| bare(t));
        // An invoice's postings, which its entry does not hold, follow
        // from what it says: as written, compared too.
        let derived = |e: &model::Entry| matches!(e.kind, model::Kind::Invoice { .. } | model::Kind::CreditNote { .. });
        match (was, is) {
            (Some(w), Some(i)) if w != i || (derived(w) && text(&then) != text(&now)) => {
                let how = if w.date != i.date {
                    format!(": it is dated {}, where it held {}", i.date, w.date)
                } else if w.description != i.description {
                    format!(": it is described {:?}, where it held {:?}", i.description, w.description)
                } else {
                    ": its postings or tags".to_string()
                };
                add(format!("{}: {}, which abo's last commit holds, was changed by hand{how}; {RESTORE}", file(&now), name(&h.books, id, w)), Part::Block(key));
            }
            (Some(w), None) => add(format!("{}: {}, which abo's last commit holds, was taken out by hand; {RESTORE}", file(&then), name(&h.books, id, w)), Part::Block(key)),
            (None, Some(i)) if id <= given => add(format!("{}: {}, an id abo gave and took back, which abo's last commit holds no entry of; {RESTORE}", file(&now), name(books, id, i)), Part::Block(key)),
            (None, Some(i)) if closed.is_some_and(|c| i.date <= c) => {
                add(format!("{}: {}, in the period abo's last commit holds closed through {}, which it holds no entry of; {RESTORE}", file(&now), name(books, id, i), closed.unwrap_or(i.date)), Part::Block(key))
            }
            _ => {}
        }
    }
    // A comment, part of its entry's block.
    for (cid, c) in &h.books.comments {
        let how = match books.comments.get(cid) {
            Some(n) if n == c => continue,
            Some(_) => "changed",
            None => "taken out",
        };
        let file = now.get(&Key::Id(c.of)).or(then.get(&Key::Id(c.of))).map_or("journal/", |(f, _)| f.as_str());
        add(format!("{file}: comment {cid} on entry {}, which abo's last commit holds, was {how} by hand; {RESTORE}", c.of), Part::Block(Key::Id(c.of)));
    }
    for (cid, c) in books.comments.iter().filter(|(cid, c)| !h.books.comments.contains_key(*cid) && c.of <= h.abos) {
        let file = now.get(&Key::Id(c.of)).map_or("journal/", |(f, _)| f.as_str());
        add(format!("{file}: comment {cid} on entry {}, which abo's last commit holds no comment of, was added by hand; {RESTORE}", c.of), Part::Block(Key::Id(c.of)));
    }
    for k in h.books.statements.keys().chain(books.statements.keys().filter(|k| !h.books.statements.contains_key(*k))).collect::<BTreeSet<_>>() {
        let how = match (h.books.statements.get(k), books.statements.get(k)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(_), Some(_)) => "which abo's last commit holds, was changed",
            (Some(_), None) => "which abo's last commit holds, was taken out",
            (None, _) => "which abo's last commit does not hold, was added",
        };
        let key = Key::Statement(k.0.clone(), k.1.clone(), k.2);
        let file = now.get(&key).or(then.get(&key)).map_or("journal/", |(f, _)| f.as_str());
        add(format!("{file}: the statement of {} in {} on {}, {how} by hand; {RESTORE}", k.0, k.1, k.2), Part::Block(key));
    }
    // The settings, each by its key.
    if h.books.config != books.config {
        let flat = |c: &model::Config| {
            let mut all = BTreeMap::new();
            fn walk(at: String, v: &toml::Value, all: &mut BTreeMap<String, String>) {
                match v {
                    toml::Value::Table(t) => t.iter().for_each(|(k, v)| walk(if at.is_empty() { k.clone() } else { format!("{at}.{k}") }, v, all)),
                    v => drop(all.insert(at, v.to_string())),
                }
            }
            walk(String::new(), &toml::Value::try_from(c).unwrap_or(toml::Value::Boolean(false)), &mut all);
            all
        };
        let (a, b) = (flat(&h.books.config), flat(&books.config));
        for k in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            if a.get(k) != b.get(k) {
                let said = |v: Option<&String>| v.cloned().unwrap_or_else(|| "not set".into());
                add(format!("abo.toml: {k} is {}, where abo's last commit holds {}; {RESTORE}", said(b.get(k)), said(a.get(k))), Part::File("abo.toml".into()));
            }
        }
    }
    for id in h.books.partners.keys().chain(books.partners.keys()).collect::<BTreeSet<_>>() {
        let how = match (h.books.partners.get(id), books.partners.get(id)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(_), Some(_)) => "which abo's last commit holds, was changed",
            (Some(_), None) => "which abo's last commit holds, was taken out",
            (None, _) => "which abo's last commit does not hold, was added",
        };
        add(format!("partners.toml: partner {id}, {how} by hand; {RESTORE}"), Part::File("partners.toml".into()));
    }
    for id in h.books.agreements.keys().chain(books.agreements.keys()).collect::<BTreeSet<_>>() {
        let how = match (h.books.agreements.get(id), books.agreements.get(id)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(_), Some(_)) => "which abo's last commit holds, was changed",
            (Some(_), None) => "which abo's last commit holds, was taken out",
            (None, _) => "which abo's last commit does not hold, was added",
        };
        add(format!("contracts/{id}.toml: agreement {id}, {how} by hand; {RESTORE}"), Part::File(format!("contracts/{id}.toml")));
    }
    let index = |d: &model::Document| if d.invoice().is_some() { "invoices/index" } else if d.version().is_some() { "contracts/index" } else { "bills/index" };
    for hash in h.books.documents.keys().chain(books.documents.keys()).collect::<BTreeSet<_>>() {
        let (how, d) = match (h.books.documents.get(hash), books.documents.get(hash)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(a), Some(_)) => ("which abo's last commit holds, was changed", a),
            (Some(a), None) => ("which abo's last commit holds, was taken out", a),
            (None, Some(b)) => ("which abo's last commit does not hold, was added", b),
            (None, None) => continue,
        };
        let i = index(d);
        add(format!("{i}: the line of {}, {how} by hand; {RESTORE}", d.path(hash)), Part::File(i.into()));
    }
    // An invoice's content, as it says it, not as it is laid out.
    let json = |t: Option<&String>| t.and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok());
    for (k, t) in h.files.iter().filter(|(k, _)| k.starts_with("invoices/") && k.ends_with(".json")) {
        let how = match files.get(k) {
            None => "taken out",
            Some(_) if json(Some(t)) == json(files.get(k)) => continue,
            Some(_) => "changed",
        };
        let n = k.rsplit('/').next().and_then(|n| n.strip_suffix(".json")).unwrap_or(k);
        add(format!("{k}: what invoice {n} says, which abo's last commit holds, was {how} by hand; {RESTORE}"), Part::File(k.clone()));
    }
    // Each declaration the last commit holds, as it is written: a
    // commodity's, as hledger reads its places and marks from it.
    let decl = |f: &Files, c: &str| {
        f.get("journal/accounts.journal")
            .and_then(|t| t.lines().find(|l| l.starts_with("commodity ") && l.split(';').next().unwrap_or_default().split_whitespace().last() == Some(c)).map(|l| l.split(';').next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")))
    };
    let mut decls = vec![];
    for a in h.books.accounts.iter().filter(|a| !books.accounts.contains(*a)) {
        decls.push(format!("`account {a}`, which abo's last commit declares, was taken out"));
    }
    for (a, to) in h.books.moved.iter().filter(|(a, to)| books.moved.get(*a) != Some(to) && books.accounts.contains(*a)) {
        decls.push(format!("account {a}, which abo's last commit declares moved to {to}, was changed"));
    }
    for (c, p) in &h.books.commodities {
        match books.commodities.get(c) {
            None => decls.push(format!("commodity {c}, which abo's last commit declares, was taken out")),
            Some(q) if q != p || decl(&h.files, c) != decl(files, c) => decls.push(format!("commodity {c}, which abo's last commit declares as `{}`, was changed", decl(&h.files, c).unwrap_or_default())),
            Some(_) => {}
        }
    }
    for ((c, d), p) in &h.books.prices {
        match books.prices.get(&(c.clone(), *d)) {
            None => decls.push(format!("the price of {c} on {d}, which abo's last commit declares, was taken out")),
            Some(q) if q != p => decls.push(format!("the price of {c} on {d}, which abo's last commit declares as {} {}, was changed", p.quantity, p.commodity)),
            Some(_) => {}
        }
    }
    for d in decls {
        add(format!("journal/accounts.journal: {d} by hand; {RESTORE}"), Part::Declarations);
    }
    // A document, as git holds it: HEAD's against the last commit's. One
    // only on disk otherwise is a change not committed (§8).
    let head = documents_at(root, "HEAD");
    for (p, blob) in documents_at(root, last) {
        let how = match head.get(&p) {
            Some(b) if *b == blob => continue,
            Some(_) => "a document abo's last commit holds, changed by hand",
            None => match repo::git_in(root, &["hash-object", "--", &p]).ok().filter(|_| root.join(&p).is_file()).map(|b| b.trim().to_string()) {
                Some(b) if b == blob => "not committed: abo's last commit holds this document, and HEAD does not",
                Some(_) => "a document abo's last commit holds, changed by hand and not committed",
                None => "a document abo's last commit holds, taken out by hand",
            },
        };
        add(format!("{p}: {how}; {RESTORE}"), Part::Document(p.clone()));
    }
    out
}

/// `text`, a year's journal, with the blocks `out` says taken out, or the
/// first of them alone; and whether one was.
fn without(text: &str, out: impl Fn(&[&str]) -> bool, first: bool) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    let mut drop = vec![false; lines.len()];
    let mut found = false;
    for s in spans(&lines).into_iter().filter(|s| out(&lines[s.clone()])) {
        if first && found {
            break;
        }
        found = true;
        // With the blank line after it, or, last, the one before.
        let (from, to) = if s.end < lines.len() { (s.start, s.end + 1) } else { (s.start.saturating_sub(usize::from(s.start > 0)), s.end) };
        drop[from..to].iter_mut().for_each(|d| *d = true);
    }
    (joined(lines.iter().zip(drop).filter(|(_, d)| !d).map(|(l, _)| *l).collect()), found)
}

fn joined(lines: Vec<&str>) -> String {
    if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" }
}

/// Where a block stands among a journal's: by its date, an entry before a
/// statement, an entry by its id; one of neither after both.
fn order(block: &[&str]) -> Option<(model::Date, u8, usize)> {
    let date = date_line(block)?.split_whitespace().next()?.parse().ok()?;
    Some(match key(block) {
        Some(Key::Id(id)) => (date, 0, id),
        Some(Key::Statement(..)) => (date, 1, 0),
        None => (date, 2, 0),
    })
}

/// `text`, a year's journal, with `block` put in where its date and id
/// place it: before the first block after it, the comments above that one
/// with it.
fn with(text: &str, block: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mine: Vec<&str> = block.lines().collect();
    let at = order(&mine);
    let spans = spans(&lines);
    // A block of comments alone stands where the one after it does.
    let orders: Vec<Option<(model::Date, u8, usize)>> = spans.iter().map(|s| order(&lines[s.clone()])).collect();
    let place = (0..spans.len()).find(|&i| {
        let next = orders[i..].iter().find_map(|o| *o);
        next.is_some_and(|n| at.is_some_and(|a| n > a))
    });
    let mut out: Vec<&str> = vec![];
    match place {
        Some(i) => {
            out.extend(&lines[..spans[i].start]);
            out.extend(&mine);
            out.push("");
            out.extend(&lines[spans[i].start..]);
        }
        None => {
            out.extend(&lines);
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push("");
            }
            out.extend(&mine);
            out.push("");
        }
    }
    joined(out)
}

/// main.journal's `text`, including `name`, a year's journal, where it
/// does not: among the years in their order.
fn including(text: &str, name: &str) -> String {
    let line = format!("include {name}");
    let lines: Vec<&str> = text.lines().collect();
    if lines.iter().any(|l| l.trim() == line) {
        return text.to_string();
    }
    let later = lines.iter().position(|l| l.strip_prefix("include ").is_some_and(|n| year(&format!("journal/{}", n.trim())) && n.trim() > name));
    let at = later.unwrap_or_else(|| lines.iter().rposition(|l| l.starts_with("include ")).map_or(0, |i| i + 1));
    let mut out = lines.clone();
    out.insert(at, &line);
    joined(out)
}

/// The files `abo restore` writes, with their bytes, and those it takes out.
pub(super) type Restored = (Vec<(String, Vec<u8>)>, Vec<String>);

/// What `abo restore` writes: each part of `parts` as abo's last commit,
/// `h`, holds it, into the books at `root` read as `books`. Each path
/// written, with its bytes, and each taken out.
pub(super) fn restored(root: &Path, h: &Held, books: &Books, parts: &[Part]) -> anyhow::Result<Restored> {
    let disk = text_files(root)?;
    let mut puts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut gone: Vec<String> = vec![];
    // The years' journals: each block taken out where it is, and put where
    // the last commit's date and id place it.
    let then = blocks(&h.files);
    let mut years: BTreeMap<String, String> = disk.iter().filter(|(k, _)| year(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    for key in parts.iter().filter_map(|p| match p {
        Part::Block(k) => Some(k),
        _ => None,
    }) {
        let mut had = false;
        for text in years.values_mut() {
            let (t, found) = without(text, |b| self::key(b).as_ref() == Some(key), false);
            (*text, had) = (t, had || found);
        }
        if let Some((file, block)) = then.get(key) {
            // Taken out under its own key, it may be there under another,
            // as an id changed by hand, or none: that copy is it.
            let was = bare(block);
            let copy = |b: &[&str]| self::key(b).is_none_or(|k| !then.contains_key(&k)) && bare(&b.join("\n")) == was;
            for text in years.values_mut().filter(|_| !had) {
                let (t, found) = without(text, copy, true);
                if found {
                    *text = t;
                    break;
                }
            }
            let text = years.entry(file.clone()).or_default();
            *text = with(text, block);
        }
    }
    // Each year an entry is put back in, included, as hledger reads none
    // other.
    let mut main = disk.get("journal/main.journal").cloned().unwrap_or_default();
    let into: BTreeSet<&String> = parts.iter().filter_map(|p| match p {
        Part::Block(k) => then.get(k).map(|(f, _)| f),
        _ => None,
    }).collect();
    for f in into {
        main = including(&main, f.strip_prefix("journal/").unwrap_or(f));
    }
    for (k, v) in years {
        if disk.get(&k) != Some(&v) {
            puts.insert(k, v.into_bytes());
        }
    }
    if disk.get("journal/main.journal") != Some(&main) {
        puts.insert("journal/main.journal".into(), main.into_bytes());
    }
    for p in parts {
        match p {
            Part::File(f) => match h.files.get(f) {
                Some(t) => drop(puts.insert(f.clone(), t.clone().into_bytes())),
                None => gone.push(f.clone()),
            },
            Part::Document(f) => drop(puts.insert(f.clone(), repo::git_bytes(root, &format!("{}:{f}", h.rev))?)),
            Part::Declarations => {
                let mut n = books.clone();
                let was = &h.books;
                n.accounts.extend(was.accounts.iter().cloned());
                n.moved.extend(was.moved.iter().map(|(a, t)| (a.clone(), t.clone())));
                n.commodities.extend(was.commodities.iter().map(|(c, p)| (c.clone(), *p)));
                n.prices.extend(was.prices.iter().map(|(k, v)| (k.clone(), v.clone())));
                for (d, notes) in &was.notes.decls {
                    n.notes.decls.entry(d.clone()).or_insert_with(|| notes.clone());
                }
                let a = "journal/accounts.journal";
                puts.insert(a.into(), model::render(&n)[a].clone().into_bytes());
            }
            Part::Block(_) | Part::Lines => {}
        }
    }
    gone.retain(|f| !puts.contains_key(f));
    Ok((puts.into_iter().collect(), gone))
}
