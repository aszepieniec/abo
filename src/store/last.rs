//! Changes between abo's commits (MODEL.md §8, P1 to P4): the files on
//! disk and at HEAD compared with those at abo's last commit, `LAST`, in
//! what abo alone writes, and put back as it holds them by `abo restore`.

use anyhow::Context as _;
use super::{files_at, read_files, repo, text_files, LAST};
use crate::model::{self, Books, Files};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What every protected difference ends with: its one mend (P3).
pub(super) const RESTORE: &str = "what abo writes, abo alone changes: `abo restore` puts back what abo's last commit holds";

/// The same, where `abo restore` would not run: without its offer.
pub(super) const HELD: &str = "what abo writes, abo alone changes";

/// What two lines of history, HEAD's and abo's last commit's, say (P4).
pub(super) const LINES: &str = "the books are on two lines of history";

/// What HEAD moved back on abo's last commit's line says (P4).
pub(super) const BEHIND: &str = "is behind abo's last commit";

/// Whether problem `p` holds every change up, `abo tidy` included, until
/// `abo restore`, or the books put back to one line, mends it (P3, P4).
pub fn holds_up(p: &str) -> bool {
    p.contains(HELD) || p.contains(LINES) || p.contains(BEHIND)
}

/// A part of the books that differs from abo's last commit in what abo
/// alone writes (P2): what `abo restore` writes as the commit holds it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    /// An entry or a statement, by its key: its block, or none.
    Block(Key),
    /// An entry typed by hand into the closed period: its file and block,
    /// taken out.
    Typed(String, String),
    /// A file abo alone writes, whole, or none.
    File(String),
    /// A document's bytes.
    Document(String),
    /// journal/accounts.journal, each declaration the commit holds put back.
    Declarations,
    /// HEAD an ancestor of abo's last commit: moved forward to it.
    Behind,
    /// HEAD and abo's last commit on two lines: no restore mends it.
    Lines,
}

/// Where HEAD is against abo's last commit (P4).
pub(super) enum Line {
    /// abo's last commit is HEAD, or an ancestor of it on its one line.
    One,
    /// HEAD is an ancestor of abo's last commit: said so.
    Behind(String),
    /// HEAD and abo's last commit are on two lines: said so.
    Apart(String),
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

/// The commits of abo's in `range`, newest first, as git lists them.
fn abo_commits(root: &Path, range: &str) -> Vec<String> {
    let out = repo::git_in(root, &["log", "--topo-order", "--format=%H%x1f%T%x1f%P%x1f%B%x1e", range, "--"]).unwrap_or_default();
    out.split('\x1e')
        .filter_map(|c| {
            let [h, t, p, b] = c.trim_start().splitn(4, '\x1f').collect::<Vec<_>>()[..] else { return None };
            super::abos(b, t, p.split_whitespace().next()).then(|| h.to_string())
        })
        .collect()
}

/// abo's last commit, and where HEAD is against it (P4), compared before
/// any file is read: the commit `LAST` names, moved on, HEAD on its line,
/// to the latest commit of abo's above it that HEAD's history holds, as a
/// pull brings one. In books that name none, as cloned ones, the latest
/// commit of abo's HEAD's history holds, the commits by hand after it
/// compared by P3; HEAD, where it holds none.
pub(super) fn abo_last(root: &Path) -> Option<(String, Line)> {
    let rev = |r: &str| repo::git_in(root, &["rev-parse", "--verify", "-q", r]).ok().map(|h| h.trim().to_string());
    let head = rev("HEAD^{commit}")?;
    let last = match rev(&format!("{LAST}^{{commit}}")) {
        Some(l) => l,
        None => {
            let l = abo_commits(root, &head).into_iter().next().unwrap_or_else(|| head.clone());
            let _ = repo::git_in(root, &["update-ref", LAST, &l]);
            l
        }
    };
    // abo's last commit reworded, its tree and parents kept, is abo's last
    // commit from then on (§5.4).
    let kept = |c: &str| repo::git_in(root, &["log", "-1", "--format=%T %P", c, "--"]).ok();
    let was = kept(&last);
    let last = match abo_commits(root, &format!("{last}..{head}")).into_iter().find(|c| was.is_some() && kept(c) == was) {
        Some(c) => {
            let _ = repo::git_in(root, &["update-ref", LAST, &c]);
            c
        }
        None => last,
    };
    if last == head {
        return Some((last, Line::One));
    }
    let (h, l) = (short(root, &head), short(root, &last));
    if below(root, &head, &last) {
        let said = format!("HEAD: {h} {BEHIND}, {l}, on its line: HEAD was moved back, by a reset or a branch checked out (MODEL §8, P4); {RESTORE_FORWARD}");
        return Some((last, Line::Behind(said)));
    }
    // Two lines each hold commits of abo's: HEAD's one not on abo's last
    // commit's line, or a merge joins two such. A line of commits by hand
    // alone beside it, as an amend or a squash of abo's commit leaves, is
    // compared as P1 says.
    let above = abo_commits(root, &format!("{last}..{head}"));
    if above.iter().any(|c| !below(root, &last, c)) || merged(root, &last, &head) {
        let own = short(root, &own_line(root, &last, &head));
        let said = format!(
            "HEAD: {LINES}: HEAD, {h}, and abo's last commit, {l}, are on two lines that each hold commits of abo's, as a branch, a reset onto another copy's line or a merge of one leaves them, so an id or an invoice number may be given twice (MODEL §8, P4), and `abo restore` does not mend it. The books have one copy that changes them; another takes its commits by fast-forward only. abo makes no change until HEAD is back on this copy's own line, at its last commit before the other line joined it, {own}: git reset --hard {own}, or the branch that holds {own} checked out. A change of the other line is made again by whoever made it, in a fresh clone of the books so mended"
        );
        return Some((last, Line::Apart(said)));
    }
    match above.into_iter().next() {
        Some(c) => {
            let _ = repo::git_in(root, &["update-ref", LAST, &c]);
            Some((c, Line::One))
        }
        None => Some((last, Line::One)),
    }
}

/// Whether a merge of `rev` into HEAD would join a line that holds commits
/// of abo's not on abo's last commit's line: two lines (P4).
pub(super) fn apart(root: &Path, rev: &str) -> bool {
    let Ok(last) = repo::git_in(root, &["rev-parse", "--verify", "-q", &format!("{LAST}^{{commit}}")]) else { return false };
    let last = last.trim();
    abo_commits(root, &format!("{last}..{rev}")).iter().any(|c| !below(root, last, c))
}

/// HEAD, a commit `abo restore` just made from abo's last commit, `last`,
/// made again with two parents, HEAD's and `last`, where HEAD's parent's
/// history does not hold `last`: its tree and message as they are, so the
/// line it was made on, met later, is not a second line (§8). The commit
/// made, if one was.
pub(super) fn descend(root: &Path, last: &str) -> anyhow::Result<Option<String>> {
    let parent = repo::git_in(root, &["rev-parse", "HEAD^"])?.trim().to_string();
    if below(root, last, &parent) {
        return Ok(None);
    }
    let meta = repo::git_in(root, &["log", "-1", "--date=raw", "--format=%T%x00%an%x00%ae%x00%ad%x00%cn%x00%ce%x00%cd%x00%B", "HEAD"])?;
    let [tree, an, ae, ad, cn, ce, cd, body] = meta.splitn(8, '\0').collect::<Vec<_>>()[..] else { anyhow::bail!("HEAD's commit cannot be read") };
    let env = [("GIT_AUTHOR_NAME", an), ("GIT_AUTHOR_EMAIL", ae), ("GIT_AUTHOR_DATE", ad), ("GIT_COMMITTER_NAME", cn), ("GIT_COMMITTER_EMAIL", ce), ("GIT_COMMITTER_DATE", cd)].map(|(k, v)| (k, v.to_string()));
    let body = body.trim_end().to_string() + "\n";
    let made = repo::git_env(root, &["commit-tree", tree, "-p", &parent, "-p", last, "-m", &body], &env)?.trim().to_string();
    repo::git_in(root, &["update-ref", "-m", "restore", "HEAD", &made])?;
    repo::git_in(root, &["update-ref", LAST, &made])?;
    Ok(Some(short(root, &made)))
}

/// What `abo restore` does where HEAD moved back (P4).
pub(super) const RESTORE_FORWARD: &str = "`abo restore` moves it forward to abo's last commit, as git merge --ff-only does, and loses nothing";

/// This copy's own last commit, where HEAD, `head`, and abo's last commit,
/// `last`, are on two lines (P4): the latest commit on HEAD's first
/// parents that is on one line with `last` — `last` or a commit after it,
/// with no commit of abo's off its line and no merge of two lines between
/// — as the commit HEAD was at before the other line joined it, its own
/// commits by hand kept; else `last`.
fn own_line(root: &Path, last: &str, head: &str) -> String {
    let firsts = repo::git_in(root, &["rev-list", "--first-parent", head]).unwrap_or_default();
    firsts
        .lines()
        .map(str::trim)
        .take_while(|c| *c != last)
        .find(|c| below(root, last, c) && abo_commits(root, &format!("{last}..{c}")).iter().all(|a| below(root, last, a)) && !merged(root, last, c))
        .unwrap_or(last)
        .to_string()
}

/// Whether a merge since abo's last commit, `last`, up to `tip`, joins two
/// lines that each hold commits of abo's since their common commit (P4).
fn merged(root: &Path, last: &str, tip: &str) -> bool {
    let merges = repo::git_in(root, &["rev-list", "--merges", "--parents", &format!("{last}..{tip}")]).unwrap_or_default();
    merges.lines().any(|m| {
        let parents: Vec<&str> = m.split_whitespace().skip(1).collect();
        let mut base = vec!["merge-base", "--octopus"];
        base.extend(parents.iter().copied());
        let Ok(base) = repo::git_in(root, &base).map(|b| b.trim().to_string()) else { return false };
        parents.iter().filter(|p| !abo_commits(root, &format!("{base}..{p}")).is_empty()).count() >= 2
    })
}

/// The highest id the files `f` of abo's last commit gave: the highest
/// their journals hold, or one below the next id main.journal gives.
pub(super) fn given(f: &Files) -> usize {
    f.iter()
        .filter(|(k, _)| k.starts_with("journal/"))
        .flat_map(|(k, t)| {
            let lines: Vec<&str> = t.lines().collect();
            match k == "journal/main.journal" {
                true => lines.iter().filter_map(|l| l.strip_prefix("; next id: ")?.trim().parse::<usize>().ok().map(|n| n.saturating_sub(1))).collect::<Vec<_>>(),
                false => spans(&lines).into_iter().flat_map(|s| ids(&lines[s])).collect(),
            }
        })
        .max()
        .unwrap_or(0)
}

/// `f` with each year's journal in its form as hledger reads it, as abo
/// writes it: its indentation and space at a line's end are form (§8).
pub(super) fn formed(mut f: Files) -> Files {
    for (_, t) in f.iter_mut().filter(|(k, _)| year(k)) {
        *t = model::formed(t);
    }
    f
}

/// A year's journal of `f`, by its name.
pub(super) fn year(k: &str) -> bool {
    k.strip_prefix("journal/").and_then(|n| n.strip_suffix(".journal")).is_some_and(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))
}

/// The blocks of a year's journal `lines`, each as the range of its lines,
/// as hledger reads entries: one begins at each date line, a line at the
/// line's start that is no comment, with the lines of their own begun by
/// `;`, `#` or `*` directly above it; a blank line ends one and begins none.
/// A line at the line's start begun by no date, under a block's lines, is
/// one of them garbled, where the next line begins no block (MODEL.md §8).
pub(super) fn spans(lines: &[&str]) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut start: Option<usize> = None;
    // Whether the block begun holds its date line yet.
    let mut dated = false;
    let begins = |l: &str| !l.trim().is_empty() && !l.starts_with([' ', '\t']);
    for (i, l) in lines.iter().enumerate() {
        let blank = l.trim().is_empty();
        let own = l.starts_with([';', '#', '*']);
        let garbled = dated && !own && !dates(l) && !lines.get(i + 1).is_some_and(|n| begins(n));
        let head = !blank && !own && !l.starts_with([' ', '\t']) && !garbled;
        if blank || ((own || head) && dated) {
            if let Some(s) = start.take() {
                out.push(s..i);
            }
            dated = false;
        }
        if !blank {
            start.get_or_insert(i);
            dated |= head;
        }
    }
    if let Some(s) = start {
        out.push(s..lines.len());
    }
    out
}

/// Whether `l` begins with what hledger may read as a date: digits, a
/// separator, `-`, `/` or `.`, and a digit.
fn dates(l: &str) -> bool {
    let rest = l.trim_start_matches(|c: char| c.is_ascii_digit());
    rest.len() < l.len() && rest.strip_prefix(['-', '/', '.']).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
}

/// A block's date line: its first that is neither indented nor a comment.
fn date_line<'a>(block: &[&'a str]) -> Option<&'a str> {
    block.iter().copied().find(|l| !l.starts_with([' ', '\t', ';', '#', '*']))
}

/// The key of a block abo writes, if it is one.
fn key(block: &[&str]) -> Option<Key> {
    if let Some(&id) = ids(block).first() {
        return Some(Key::Id(id));
    }
    let balance = tagged(block).find_map(|l| model::tag_end(l).0.strip_prefix("    ; statement: "))?;
    let head = date_line(block)?;
    let (date, rest) = head.split_once(' ')?;
    Some(Key::Statement(rest.strip_prefix("Statement of ")?.trim().to_string(), balance.split_whitespace().last()?.to_string(), date.parse().ok()?))
}

/// The lines of a block that may hold its entry's tags: those before its
/// first posting (§2.11).
fn tagged<'a>(block: &'a [&'a str]) -> impl Iterator<Item = &'a str> + 'a {
    block.iter().copied().take_while(|l| !model::posted(l))
}

/// Each id a block's `; id:` lines give, in their order: those between its
/// date line and its first posting; one under a posting is a note.
fn ids(block: &[&str]) -> Vec<model::EntryId> {
    tagged(block).filter_map(|l| model::tag_end(l.strip_prefix("    ; id: ")?).0.trim().parse().ok()).collect()
}

/// Whether `block` is of `key`: an entry's, of each id its `; id:` lines
/// give (§8).
fn of(block: &[&str], key: &Key) -> bool {
    match key {
        Key::Id(id) => ids(block).contains(id),
        k => self::key(block).as_ref() == Some(k),
    }
}

/// The blocks abo writes in the year's journals of `f`, by each key they
/// are of: one with two ids under each. Each one's file and text.
fn claims(f: &Files) -> BTreeMap<Key, Vec<(String, String)>> {
    let mut out: BTreeMap<Key, Vec<(String, String)>> = BTreeMap::new();
    for (k, text) in f.iter().filter(|(k, _)| year(k)) {
        let lines: Vec<&str> = text.lines().collect();
        for s in spans(&lines) {
            let block = &lines[s];
            let mut keys: Vec<Key> = ids(block).into_iter().map(Key::Id).collect();
            keys.dedup();
            if keys.is_empty() {
                keys.extend(key(block));
            }
            for key in keys {
                out.entry(key).or_default().push((k.clone(), block.join("\n")));
            }
        }
    }
    out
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

/// What a block says from its date line, as read: `bare`, and each of its
/// comments, `꞉` read as `:`. A block of abo's changed in any line but in
/// its form differs (§8, P3).
fn told(text: &str) -> String {
    let rest = dated_on(text);
    let comments = rest.lines().filter_map(|l| l.split_once(';')).map(|(_, c)| c.trim_end().replace(model::COLON, ":"));
    std::iter::once(bare(&rest)).chain(comments).collect::<Vec<_>>().join("\n")
}

/// A tag of abo's own that abo writes with no value, `; bill:`, given one
/// in `text`, a block: the tag so written, its value cut at the comma that
/// ends it (§7.2).
fn valued(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    lines.iter().zip(model::roles(&lines)).filter(|(_, r)| *r == model::Role::Tag).map(|(l, _)| model::tag_end(l).0).find(|t| t.strip_prefix("    ; bill:").is_some_and(|v| !v.trim().is_empty())).map(|t| t.trim().to_string())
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
    let files = formed(files_at(root, rev).ok()?);
    let (books, problems) = read_files(root, &files, None);
    let typed = problems.iter().filter(|p| p.contains("is an entry abo did not write")).count();
    let books = books?;
    Some(Held { rev: rev.to_string(), abos: books.entries.len().saturating_sub(typed), files, books })
}

/// Whether `path`, under `bills/`, `contracts/` or `invoices/`, is one of
/// abo's own files there, which it names (§7.1, §7.6): the three indexes,
/// an agreement's `contracts/<id>.toml`, an invoice's `.json`. Every other
/// file there is a document, whatever its name: `.keep`, `index` or
/// `.json` in a directory below too (§8).
pub(super) fn own(path: &str) -> bool {
    ["bills/index", "contracts/index", "invoices/index"].contains(&path)
        || path.strip_prefix("contracts/").is_some_and(|r| !r.contains('/') && r.ends_with(".toml"))
        || (path.starts_with("invoices/") && path.ends_with(".json"))
}

/// The documents commit `rev` holds, by path: each one's blob.
fn documents_at(root: &Path, rev: &str) -> BTreeMap<String, String> {
    let out = repo::git_in(root, &["ls-tree", "-r", "-z", rev, "--", "bills", "contracts", "invoices"]).unwrap_or_default();
    out.split('\0')
        .filter_map(|e| {
            let (meta, path) = e.split_once('\t')?;
            (!own(path)).then(|| (path.to_string(), meta.split_whitespace().nth(2).unwrap_or_default().to_string()))
        })
        .collect()
}

/// The books as read, `books` from `files`, the first `abos` of its entries
/// abo's, against abo's last commit, `last`: each protected difference
/// (P2, P3). `disk`, the files on disk, else HEAD's.
pub(super) fn differences(root: &Path, last: &str, files: &Files, books: &Books, abos: usize, disk: bool) -> Vec<Difference> {
    let mut out = found(root, last, files, books, abos, disk);
    // Each said with the commits by hand since abo's last commit that
    // changed its file (P3).
    for d in &mut out {
        let hashes = hand_commits(root, last, &[d.said.split(':').next().unwrap_or_default()]);
        if !hashes.is_empty() {
            d.said = format!("{}; changed by hand in {}", d.said, hashes.join(", "));
        }
    }
    out
}

/// The commits by hand since abo's last commit, `last`, that changed
/// `paths`, newest first, by their short hash: where a protected
/// difference came from, which git holds (P3).
pub(super) fn hand_commits(root: &Path, last: &str, paths: &[&str]) -> Vec<String> {
    let mut args = vec!["log", "--format=%h", &format!("{last}..HEAD"), "--"].into_iter().map(String::from).collect::<Vec<_>>();
    args.extend(paths.iter().map(|p| p.to_string()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    repo::git_in(root, &args).unwrap_or_default().lines().map(str::to_string).collect()
}

fn found(root: &Path, last: &str, files: &Files, books: &Books, abos: usize, disk: bool) -> Vec<Difference> {
    let mut out = vec![];
    // Nothing differs from abo's last commit where git says so: no file
    // need be read.
    let paths = ["abo.toml", "journal", "invoices", "bills", "contracts", "partners.toml"];
    // On disk, the bytes, compared by abo: not through git's stat cache nor
    // its line-ending conversion (§8).
    let same = match disk {
        true => super::unlike(root, last, &paths).is_empty(),
        false => {
            let mut diff = vec!["diff", "--quiet", "--no-ext-diff", last, "HEAD", "--"];
            diff.extend(paths);
            repo::git_in(root, &diff).is_ok()
        }
    };
    if same {
        // But a document abo's last commit holds that no line of its index
        // names, as an abo from before took in: none of abo's.
        return documents(root, last);
    }
    let Some(h) = held(root, last) else { return out };
    let files = &formed(files.clone());
    let mut add = |said: String, part: Part| out.push(Difference { said, part });
    let (then, now) = (blocks(&h.files), blocks(files));
    let closed = h.books.config.company.closed_through;
    let given = given(&h.files);
    let name = |m: &Books, id: usize, e: &model::Entry| match m.number_text(id).filter(|_| matches!(e.kind, model::Kind::Invoice { .. } | model::Kind::CreditNote { .. })) {
        Some(n) => format!("entry {id}, invoice {n} on {}", e.date),
        None => format!("entry {id}, {:?} on {}", e.description, e.date),
    };
    let gone = |e: &&std::sync::Arc<model::Entry>| !matches!(e.kind, model::Kind::Gone);
    for id in 1..=h.abos.max(abos) {
        let was = h.books.entries.get(id - 1).filter(|_| id <= h.abos).filter(gone);
        let is = books.entries.get(id - 1).filter(|_| id <= abos).filter(gone);
        let key = Key::Id(id);
        let file = |of: &BTreeMap<Key, (String, String)>| of.get(&key).map_or("journal/".to_string(), |(f, _)| f.clone());
        let text = |of: &BTreeMap<Key, (String, String)>| of.get(&key).map(|(_, t)| bare(t));
        // An invoice's postings, which its entry does not hold, follow
        // from what it says: as written, compared too.
        let derived = |e: &model::Entry| matches!(e.kind, model::Kind::Invoice { .. } | model::Kind::CreditNote { .. });
        // A value given by hand to a tag abo writes with none, `; bill:
        // urgent`, is no form: abo reads it nowhere, and tidy would drop it.
        let valued = now.get(&key).and_then(|(_, t)| valued(t));
        // The comments on it and the notes in its block, abo's as every
        // line of it is (P2); the lines of their own above it apart.
        let inner = |m: &Books| {
            let n = m.notes.entries.get(&id).map(|n| (n.on.clone(), n.postings.clone())).unwrap_or_default();
            (m.comments.iter().filter(|(_, c)| c.of == id).map(|(k, c)| (*k, c.clone())).collect::<Vec<_>>(), n)
        };
        match (was, is) {
            (Some(w), Some(i)) if w != i || inner(&h.books) != inner(books) || (derived(w) && text(&then) != text(&now)) || valued.is_some() => {
                let how = if let Some(t) = valued.clone().filter(|_| w == i) {
                    format!(": its tag `{t}` was given a value, which abo writes none of and reads nowhere")
                } else if w.date != i.date {
                    format!(": it is dated {}, where it held {}", i.date, w.date)
                } else if w.description != i.description {
                    format!(": it is described {:?}, where it held {:?}", i.description, w.description)
                } else if w != i || derived(w) && text(&then) != text(&now) {
                    ": its postings or tags".to_string()
                } else {
                    ": its comments or notes".to_string()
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
    // An entry with an id abo's last commit does not hold, above those it
    // gave, added by hand whatever its tags: abo's (P2), taken out. Read
    // as none: `open` sets it aside.
    for (k, text) in files.iter().filter(|(k, _)| year(k)) {
        let lines: Vec<&str> = text.lines().collect();
        for s in spans(&lines) {
            let block = &lines[s.clone()];
            let Some(Key::Id(id)) = key(block) else { continue };
            if id <= given || then.contains_key(&Key::Id(id)) {
                continue;
            }
            let head = date_line(block).unwrap_or_default();
            let at = s.start + block.iter().position(|l| *l == head).unwrap_or(0) + 1;
            add(format!("{k}:{at}: {:?}, an entry with id {id}, which abo's last commit does not hold, added by hand; {RESTORE}", head.split(';').next().unwrap_or_default().trim_end()), Part::Typed(k.clone(), block.join("\n")));
        }
    }
    // An entry typed by hand whose comments give it an id, as hledger
    // reads them: one abo's last commit does not hold, taken out (§8).
    for (k, at, block) in model::hand_ids(files) {
        let head = block.lines().next().unwrap_or_default();
        add(format!("{k}:{at}: {:?}, an entry typed by hand with an `id:` tag, which abo's last commit holds no entry of there, added by hand; {RESTORE}", head.split(';').next().unwrap_or_default().trim_end()), Part::Typed(k.clone(), block));
    }
    // An entry typed by hand, no id, into the period closed: abo's (P2).
    if let Some(c) = closed {
        for (k, text) in files.iter().filter(|(k, _)| year(k)) {
            let lines: Vec<&str> = text.lines().collect();
            for s in spans(&lines) {
                let block = &lines[s.clone()];
                let Some(head) = date_line(block) else { continue };
                let Some(d) = head.split_whitespace().next().and_then(|d| d.parse::<model::Date>().ok()) else { continue };
                if key(block).is_some() || d > c {
                    continue;
                }
                let at = s.start + block.iter().position(|l| *l == head).unwrap_or(0) + 1;
                add(format!("{k}:{at}: {:?}, an entry typed by hand in the period abo's last commit holds closed through {c}; {RESTORE}", head.split(';').next().unwrap_or_default().trim_end()), Part::Typed(k.clone(), block.join("\n")));
            }
        }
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
    // One abo's last commit does not hold, as a commit of another copy's
    // brings: taken out.
    for k in files.keys().filter(|k| k.starts_with("invoices/") && k.ends_with(".json") && !h.files.contains_key(*k)) {
        let n = k.rsplit('/').next().and_then(|n| n.strip_suffix(".json")).unwrap_or(k);
        add(format!("{k}: what invoice {n} says, which abo's last commit does not hold, was added by hand; {RESTORE}"), Part::File(k.clone()));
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
    // A price dated in the period closed is abo's, as an entry there is
    // (P2): one added by hand is a difference, which restore takes out.
    if let Some(c) = closed {
        for ((k, d), p) in books.prices.iter().filter(|((k, d), _)| *d <= c && !h.books.prices.contains_key(&(k.clone(), *d))) {
            decls.push(format!("the price of {k} on {d}, {} {}, in the period abo's last commit holds closed through {c}, was added", p.quantity, p.commodity));
        }
    }
    for d in decls {
        add(format!("journal/accounts.journal: {d} by hand; {RESTORE}"), Part::Declarations);
    }
    // An index is abo's, line for line: compared as written, and put back
    // so, whatever it says of the books (P2).
    for i in ["bills/index", "contracts/index", "invoices/index"] {
        let (was, is) = (h.files.get(i), files.get(i));
        if was == is || out.iter().any(|d| d.part == Part::File(i.into())) {
            continue;
        }
        let (a, b): (Vec<&str>, Vec<&str>) = (was.map_or(vec![], |t| t.lines().collect()), is.map_or(vec![], |t| t.lines().collect()));
        // The first line that differs, searched within the lines; the same
        // lines but for their endings, the first line whose ending differs.
        let n = a.len().max(b.len());
        fn ended(t: Option<&String>) -> Vec<&str> {
            t.map_or(vec![], |t| t.split_inclusive('\n').collect())
        }
        let at = (0..n).find(|&k| a.get(k) != b.get(k)).unwrap_or_else(|| {
            let (x, y) = (ended(was), ended(is));
            (0..x.len().max(y.len())).find(|&k| x.get(k) != y.get(k)).unwrap_or(0).min(n.saturating_sub(1))
        });
        let at_end = (0..n).all(|k| a.get(k) == b.get(k));
        let how = match (a.get(at), b.get(at)) {
            _ if at_end => "its line endings are not abo's last commit's".into(),
            (Some(x), Some(y)) => format!("it says `{y}`, where abo's last commit holds `{x}`"),
            (Some(x), None) => format!("abo's last commit holds `{x}` there"),
            (None, Some(y)) => format!("abo's last commit holds no line `{y}`"),
            (None, None) => "its line endings are not abo's last commit's".into(),
        };
        out.push(Difference { said: format!("{i}:{}: {how}, changed by hand; {RESTORE}", at + 1), part: Part::File(i.into()) });
    }
    out.extend(documents(root, last));
    out
}

/// Each document that differs from abo's last commit, `last`, as git
/// holds it: HEAD's against the last commit's. One only on disk otherwise
/// is a change not committed (§8). Read from no books.
fn documents(root: &Path, last: &str) -> Vec<Difference> {
    let mut out = vec![];
    let mut add = |said: String, part: Part| out.push(Difference { said, part });
    let head = documents_at(root, "HEAD");
    let mut held = documents_at(root, last);
    // An invoice's PDF abo's last commit does not hold: taken out.
    for p in head.keys().filter(|p| p.starts_with("invoices/") && !held.contains_key(*p)) {
        add(format!("{p}: an invoice's PDF abo's last commit does not hold, added by hand; {RESTORE}"), Part::Document(p.clone()));
    }
    // A document under bills/ or contracts/ that no line of its index at
    // abo's last commit names is none of abo's: one HEAD holds, taken out,
    // as abo commits none (P2, P3).
    let named: BTreeSet<String> = ["bills/index", "contracts/index"]
        .iter()
        .filter_map(|i| repo::git_in(root, &["show", &format!("{last}:{i}")]).ok())
        .flat_map(|t| t.lines().filter_map(|l| l.split(' ').nth(1).map(str::to_string)).collect::<Vec<_>>())
        .collect();
    let unnamed = |p: &str| (p.starts_with("bills/") || p.starts_with("contracts/")) && !named.contains(p);
    held.retain(|p, _| !unnamed(p));
    for p in head.keys().filter(|p| unnamed(p)) {
        let index = if p.starts_with("bills/") { "bills/index" } else { "contracts/index" };
        add(format!("{p}: a document committed that no line of {index} names at abo's last commit, which abo commits none of; {RESTORE}"), Part::File(p.clone()));
    }
    for (p, blob) in held {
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
/// first of them alone; and each taken out, whole. `whole`, with the lines
/// of their own above its date line, and from its date line where a line
/// at column 0 cut it; else those are left where they are. `mark`, a line
/// left where the first was, its place.
fn takings(text: &str, out: impl Fn(&[&str]) -> bool, first: bool, whole: bool, mark: Option<&str>) -> (String, Vec<String>) {
    let lines: Vec<&str> = text.lines().collect();
    let mut drop = vec![false; lines.len()];
    let mut found = vec![];
    let mut at = None;
    let all = spans(&lines);
    for (n, s) in all.iter().enumerate().filter(|(_, s)| out(&lines[(*s).clone()])) {
        if first && !found.is_empty() {
            break;
        }
        // Cut from its date line by a line at column 0: the spans before
        // it back to its date line, which hold no entry of abo's, with it.
        let mut s = s.clone();
        let mut m = n;
        while whole && date_line(&lines[s.clone()]).is_none() && m > 0 && all[m - 1].end == s.start && key(&lines[all[m - 1].clone()]).is_none() {
            m -= 1;
            s.start = all[m].start;
        }
        let block = lines[s.clone()].join("\n");
        let start = if whole { s.start } else { s.start + dated(&block) };
        found.push(block);
        // With the blank line after it, or, last, the one before; where it
        // is marked, the mark in its place, the blank line kept.
        let blank = |j: usize| lines.get(j).is_some_and(|l| l.trim().is_empty());
        let (from, to) = match s.end < lines.len() {
            _ if mark.is_some() && at.is_none() => {
                at = Some(start);
                (start, s.end)
            }
            true => (start, s.end + usize::from(blank(s.end))),
            false if start == s.start => (start - usize::from(start > 0 && blank(start - 1)), s.end),
            false => (start, s.end),
        };
        drop[from..to].iter_mut().for_each(|d| *d = true);
    }
    let mut kept = vec![];
    for (i, (l, d)) in lines.iter().zip(drop).enumerate() {
        if Some(i) == at {
            kept.push(mark.unwrap_or_default());
        }
        if !d {
            kept.push(*l);
        }
    }
    (joined(kept), found)
}

/// Of the years' journals, every block `out` says taken out, whole; the
/// first, where no year holds `mark` yet, marked by it.
fn take(years: &mut BTreeMap<String, String>, out: impl Fn(&[&str]) -> bool, mark: &str) -> Vec<String> {
    let mut found = vec![];
    let mut free = !years.values().any(|t| t.lines().any(|l| l == mark));
    for text in years.values_mut() {
        let (t, f) = takings(text, &out, false, true, free.then_some(mark));
        free &= f.is_empty();
        *text = t;
        found.extend(f);
    }
    found
}

/// `text` with `block` where the line `mark` is, if it is there and
/// `block`'s date and id place it there: the place its block held.
fn placed(text: &str, mark: &str, block: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let i = lines.iter().position(|l| *l == mark)?;
    let at = order(&block.lines().collect::<Vec<_>>());
    let fits = spans(&lines).into_iter().filter_map(|s| Some((s.start, order(&lines[s.clone()])?))).all(|(start, o)| (start < i) == (Some(o) < at));
    fits.then(|| joined(lines[..i].iter().copied().chain(block.lines()).chain(lines[i + 1..].iter().copied()).collect()))
}

/// `text` with each line `mark` says taken out, and a blank line by it.
fn unmarked(text: &str, mark: impl Fn(&str) -> bool) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut drop = vec![false; lines.len()];
    let blank = |j: usize| lines.get(j).is_some_and(|l| l.trim().is_empty());
    for i in (0..lines.len()).filter(|&i| mark(lines[i])) {
        drop[i] = true;
        if blank(i + 1) {
            drop[i + 1] = true;
        } else if i > 0 && blank(i - 1) {
            drop[i - 1] = true;
        }
    }
    joined(lines.iter().zip(drop).filter(|(_, d)| !d).map(|(l, _)| *l).collect())
}

/// The number of lines of their own above `block`'s date line.
fn dated(block: &str) -> usize {
    block.lines().position(|l| !l.starts_with([' ', '\t', ';', '#', '*'])).unwrap_or(0)
}

/// `block` from its date line: what is abo's of an entry's block (P2).
fn dated_on(block: &str) -> String {
    block.lines().skip(dated(block)).collect::<Vec<_>>().join("\n")
}

/// Of `l`, in a block with no `; id:` line, its id line garbled: the word
/// after it, if any. An indented line whose comment is `id` and one word at
/// most after it, as `; id 2` or `; id=2`, or with a posting typed before
/// its `;`, as ` 7  ; id: 3` (§8).
fn id_word(l: &str) -> Option<&str> {
    let rest = l.strip_prefix([' ', '\t'])?.split_once(';')?.1.trim_start().strip_prefix("id")?;
    if rest.starts_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let words: Vec<&str> = rest.trim_start_matches([':', '=', ' ', '\t']).split_whitespace().collect();
    (words.len() <= 1).then(|| words.first().copied().unwrap_or(""))
}

/// The id a block's id line, garbled, gives: where it has no `; id:` line,
/// and its first garbled one names a number (§8).
fn garbled(block: &[&str]) -> Option<model::EntryId> {
    // One that gives no id, `; id: 7` with a posting run into it, gives
    // its first word.
    if let Some(l) = tagged(block).find_map(|l| l.strip_prefix("    ; id: ")) {
        return ids(block).is_empty().then(|| l.split_whitespace().next()?.parse().ok()).flatten();
    }
    let date = block.iter().position(|l| !l.starts_with([' ', '\t', ';', '#', '*']))?;
    for l in &block[date + 1..] {
        if let Some(w) = id_word(l) {
            return w.parse().ok();
        }
        if model::posted(l) {
            return None;
        }
    }
    None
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
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push("");
            }
            out.extend(&mine);
            out.push("");
            out.extend(&lines[spans[i].start..]);
        }
        // After the last entry: above the lines of the year's end, the
        // blocks of no entry after it, which stay last (§2.11).
        None => {
            let end = (0..spans.len()).rev().take_while(|&i| orders[i].is_none()).last().map_or(lines.len(), |i| spans[i].start);
            out.extend(&lines[..end]);
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push("");
            }
            out.extend(&mine);
            out.push("");
            out.extend(&lines[end..]);
        }
    }
    joined(out)
}

/// `text` with the lines of `block` taken out where they first stand
/// together, and a blank line by them; and whether they were.
fn cut(text: &str, block: &str) -> (String, bool) {
    let mut lines: Vec<&str> = text.lines().collect();
    let mine: Vec<&str> = block.lines().collect();
    let Some(i) = (0..lines.len()).find(|&i| !mine.is_empty() && lines[i..].starts_with(&mine)) else { return (text.to_string(), false) };
    lines.drain(i..i + mine.len());
    let blank = |j: usize| lines.get(j).is_none_or(|l| l.trim().is_empty());
    if i > 0 && blank(i - 1) && blank(i) {
        lines.remove(i - 1);
    }
    (joined(lines), true)
}

/// main.journal's `text`, including `name`, a year's journal, where it
/// does not: among the years in their order.
fn including(text: &str, name: &str) -> String {
    let line = format!("include {name}");
    // A line that says it only once trimmed, ` include 2025.journal`, hledger
    // reads otherwise: it is written again as abo writes it.
    let lines: Vec<&str> = text.lines().filter(|l| *l == line || l.trim() != line).collect();
    if lines.iter().any(|l| *l == line) {
        return joined(lines);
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
pub(super) fn restored(root: &Path, h: &Held, books: Option<&Books>, parts: &[Part]) -> anyhow::Result<Restored> {
    let disk = formed(text_files(root)?);
    let mut puts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut gone: Vec<String> = vec![];
    // The years' journals: each block taken out where it is, and put where
    // the last commit's date and id place it.
    let then = blocks(&h.files);
    let mut years: BTreeMap<String, String> = disk.iter().filter(|(k, _)| year(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut main = disk.get("journal/main.journal").cloned().unwrap_or_default();
    // Each entry put back whole, as abo's last commit holds it from its
    // date line: every block of its key taken out, the lines of their own
    // above them kept above it.
    // An entry whose block was taken out with it is put back too.
    let mut todo: Vec<Key> = parts.iter().filter_map(|p| if let Part::Block(k) = p { Some(k.clone()) } else { None }).collect();
    let mut done: BTreeMap<Key, Vec<String>> = BTreeMap::new();
    while let Some(key) = todo.pop() {
        if done.contains_key(&key) {
            continue;
        }
        // Its place marked where its block stands (§8).
        let mark = format!("\u{1}{key:?}");
        let mut found = take(&mut years, |b| of(b, &key), &mark);
        // None of its key that says what it says: a block of no id, of one
        // abo's last commit does not hold or of another entry's that says
        // otherwise, or of its id line garbled, that does, is it.
        let was = then.get(&key).map(|(_, t)| bare(&dated_on(t)));
        let says = |b: &str| Some(bare(&dated_on(b))) == was;
        if let (false, Some(was), Key::Id(id)) = (found.iter().any(|b| says(b)), &was, &key) {
            found.extend(take(&mut years, |b| {
                let text = bare(&dated_on(&b.join("\n")));
                self::key(b).is_none_or(|k| then.get(&k).is_none_or(|(_, t)| bare(&dated_on(t)) != text)) && (text == *was || garbled(b) == Some(*id))
            }, &mark));
        }
        for b in &found {
            todo.extend(ids(&b.lines().collect::<Vec<_>>()).into_iter().map(Key::Id).filter(|k| then.contains_key(k)));
        }
        // The lines of their own above each, kept above it.
        let above = found.iter().flat_map(|b| b.lines().take(dated(b)).map(str::to_string)).collect();
        done.insert(key, above);
    }
    // Each block taken out as typed, its lines of their own above it left
    // where they are (§2.11).
    for p in parts {
        // As read, an id typed by hand set aside (§8): no id abo's last
        // commit holds.
        if let Part::Typed(file, block) = p {
            if file == "journal/main.journal" {
                main = cut(&main, block).0;
            } else if let Some(text) = years.get_mut(file) {
                let was = bare(&dated_on(block));
                let (t, found) = takings(text, |b| self::key(b).is_none_or(|k| !then.contains_key(&k)) && bare(&dated_on(&b.join("\n"))) == was, true, false, None);
                *text = if found.is_empty() { cut(text, block).0 } else { t };
            }
        }
    }
    let into: BTreeSet<String> = done.keys().filter_map(|k| then.get(k)).map(|(f, _)| f.clone()).collect();
    for (key, above) in done {
        if let Some((file, block)) = then.get(&key) {
            let block = above.into_iter().chain(dated_on(block).lines().map(str::to_string)).collect::<Vec<_>>().join("\n");
            let text = years.entry(file.clone()).or_default();
            // Where its block stood, if its date and id place it there.
            *text = placed(text, &format!("\u{1}{key:?}"), &block).unwrap_or_else(|| with(text, &block));
        }
    }
    for text in years.values_mut() {
        *text = unmarked(text, |l| l.starts_with('\u{1}'));
    }
    // Each year an entry is put back in, included, as hledger reads none
    // other.
    for f in &into {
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
            // A document no line of its index names is taken out, whatever
            // abo's last commit holds at its path (§8).
            Part::File(f) => match h.files.get(f).filter(|_| whole(f)) {
                Some(t) => drop(puts.insert(f.clone(), t.clone().into_bytes())),
                None => gone.push(f.clone()),
            },
            Part::Document(f) => match repo::git_bytes(root, &format!("{}:{f}", h.rev)) {
                Ok(b) => drop(puts.insert(f.clone(), b)),
                Err(_) => gone.push(f.clone()),
            },
            Part::Declarations => {
                let mut n = books.context("the books cannot be read: their declarations are not put back")?.clone();
                let was = &h.books;
                n.accounts.extend(was.accounts.iter().cloned());
                n.moved.extend(was.moved.iter().map(|(a, t)| (a.clone(), t.clone())));
                n.commodities.extend(was.commodities.iter().map(|(c, p)| (c.clone(), *p)));
                n.prices.extend(was.prices.iter().map(|(k, v)| (k.clone(), v.clone())));
                // One added in the period closed taken out, its notes with it.
                if let Some(c) = was.config.company.closed_through {
                    n.prices.retain(|k, _| k.1 > c || was.prices.contains_key(k));
                    let mut notes = std::mem::take(&mut n.notes);
                    notes.prune(&n);
                    n.notes = notes;
                }
                for (d, notes) in &was.notes.decls {
                    n.notes.decls.entry(d.clone()).or_insert_with(|| notes.clone());
                }
                let a = "journal/accounts.journal";
                puts.insert(a.into(), model::render(&n)[a].clone().into_bytes());
            }
            Part::Block(_) | Part::Typed(..) | Part::Behind | Part::Lines => {}
        }
    }
    gone.retain(|f| !puts.contains_key(f));
    Ok((puts.into_iter().collect(), gone))
}

/// Whether `k` is a file abo alone writes whole (P2): the settings, the
/// partners, an agreement, an index, an invoice's `.json`.
fn whole(k: &str) -> bool {
    ["abo.toml", "partners.toml"].contains(&k) || own(k)
}

/// What `abo restore` writes where the books cannot be read, read from no
/// books but abo's last commit, `h`: each file abo alone writes whole, and
/// each block of abo's, whose text differs from what it holds, put back as
/// it holds them. What it writes, what it says of each, and the files then.
pub(super) fn rescued(root: &Path, h: &Held) -> anyhow::Result<(Restored, Vec<String>, Files, Vec<Part>)> {
    let disk = formed(text_files(root)?);
    let mut parts = vec![];
    let mut said = vec![];
    for (k, t) in h.files.iter().filter(|(k, _)| whole(k)) {
        if disk.get(k) != Some(t) {
            parts.push(Part::File(k.clone()));
            said.push(format!("{k}, which abo alone writes, put back whole"));
        }
    }
    // One abo's last commit does not hold, as a commit of another copy's
    // brings: taken out, as on books read.
    for k in disk.keys().filter(|k| whole(k) && !h.files.contains_key(*k)) {
        parts.push(Part::File(k.clone()));
        said.push(format!("{k}, which abo alone writes and abo's last commit does not hold, taken out"));
    }
    // Each document, as git holds it: put back, or taken out.
    for d in documents(root, &h.rev) {
        said.push(d.said.split(&format!("; {HELD}")).next().unwrap_or_default().to_string());
        parts.push(d.part);
    }
    // A block of abo's by its key, whatever its tags say: its date,
    // description, postings and tags compared.
    // More than one block of one id, or one with two ids, differs too.
    let (then, now) = (blocks(&h.files), claims(&disk));
    for k in then.keys().chain(now.keys()).collect::<BTreeSet<_>>() {
        let is = now.get(k).map_or(&[][..], Vec::as_slice);
        let same = match (then.get(k), is) {
            (Some((_, w)), [(_, t)]) => told(w) == told(t) && ids(&t.lines().collect::<Vec<_>>()).len() <= 1,
            _ => false,
        };
        if same {
            continue;
        }
        let what = match k {
            Key::Id(id) => format!("entry {id}"),
            Key::Statement(a, c, d) => format!("the statement of {a} in {c} on {d}"),
        };
        let file = then.get(k).or(is.first()).map_or("journal/", |(f, _)| f.as_str());
        let others = match is.len() {
            0 | 1 => String::new(),
            2 => ", and the other block with its id taken out".to_string(),
            n => format!(", and the {} other blocks with its id taken out", n - 1),
        };
        match then.contains_key(k) {
            true => said.push(format!("{file}: {what}, put back as abo's last commit holds it{others}")),
            false => said.push(format!("{file}: {what}, which abo's last commit does not hold, taken out")),
        }
        parts.push(Part::Block(k.clone()));
    }
    // A block whose `; id:` lines give no id, `abc` or `-1`: an id abo's
    // last commit does not hold, taken out (§8).
    for (k, text) in disk.iter().filter(|(k, _)| year(k)) {
        let lines: Vec<&str> = text.lines().collect();
        for s in spans(&lines) {
            let block = &lines[s];
            if ids(block).is_empty() && tagged(block).any(|l| l.starts_with("    ; id: ")) {
                let head = date_line(block).unwrap_or_default();
                said.push(format!("{k}: {:?}, an entry whose `; id:` gives no id, taken out", head.split(';').next().unwrap_or_default().trim_end()));
                parts.push(Part::Typed(k.clone(), block.join("\n")));
            }
        }
    }
    let (puts, gone) = restored(root, h, None, &parts)?;
    let files = applied(disk, &(puts.clone(), gone.clone()));
    Ok(((puts, gone), said, files, parts))
}

/// The text files `disk` with what `abo restore` writes, `r`, written:
/// the books it would leave, to be read before anything is written.
pub(super) fn applied(mut disk: Files, r: &Restored) -> Files {
    let (puts, gone) = r;
    for (k, b) in puts {
        if disk.contains_key(k) || k.starts_with("journal/") || whole(k) {
            disk.insert(k.clone(), String::from_utf8_lossy(b).into_owned());
        }
    }
    for k in gone {
        disk.remove(k);
    }
    disk
}
