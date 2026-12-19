//! The log, `abo.log` (MODEL.md §5.4): a line for each change abo makes,
//! appended by its commit, each holding the hash of the line above. What
//! the state is the replay of.

use crate::model::{self, Books, Violation};
use sha2::{Digest as _, Sha256};

/// Where the log is, from the books' root.
pub const PATH: &str = "abo.log";

/// A line of the log: eight fields, separated by tabs; seven, without the
/// id, where it was written before changes had ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The commit's author date, `2026-11-04T09:12:05+01:00`.
    pub date: String,
    pub name: String,
    pub email: String,
    /// The gateway's user, where the change came through it; else empty.
    pub user: String,
    /// 16 hex digits of the SHA-256 of the line above; `-` on the first.
    pub before: String,
    /// The SHA-256 of the one file the line writes beside the state, else empty.
    pub file: String,
    /// The change's id (MODEL.md §5.6), as `drawn` writes one.
    pub id: Option<String>,
    /// The command, as `command::shell` writes it.
    pub command: String,
}

/// Whether the command of these words is an undo: of the change above it, by
/// its name, or, in a line from before ids, by none.
pub fn undoes(argv: &[String]) -> bool {
    argv.len() <= 2 && argv.first().is_some_and(|a| a == "undo")
}

/// An id for a change, drawn at random: 128 bits, as 32 hex digits.
pub fn drawn() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether `id` is written as one.
pub fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Line {
    /// The line as the log holds it, without its newline.
    pub fn text(&self) -> String {
        [&self.date, &self.name, &self.email, &self.user, &self.before, &self.file].into_iter().chain(&self.id).chain([&self.command]).map(String::as_str).collect::<Vec<_>>().join("\t")
    }

    /// A line of the log, read back: None for one that is not its fields.
    pub fn read(text: &str) -> Option<Line> {
        let f: Vec<&str> = text.split('\t').collect();
        let (date, name, email, user, before, file, id, command) = match f[..] {
            [date, name, email, user, before, file, id, command] if is_id(id) => (date, name, email, user, before, file, Some(id.to_string()), command),
            [date, name, email, user, before, file, command] => (date, name, email, user, before, file, None, command),
            _ => return None,
        };
        Some(Line { date: date.into(), name: name.into(), email: email.into(), user: user.into(), before: before.into(), file: file.into(), id, command: command.into() })
    }

    /// The command's words, `abo` left off.
    pub fn argv(&self) -> Option<Vec<String>> {
        crate::command::unshell(&self.command)
    }

    /// What an undo of it names it by: its id; a line from before ids, its
    /// hash, as the line below it holds.
    pub fn name(&self) -> String {
        self.id.clone().unwrap_or_else(|| hash(&self.text()))
    }

    /// Who wrote it and when, as a comment it adds is signed.
    pub fn writer(&self) -> Option<model::Writer> {
        let t = jiff::fmt::strtime::parse("%Y-%m-%dT%H:%M:%S%:z", &self.date).ok()?;
        let o = t.offset()?.seconds();
        let tz = format!("{}{:02}{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 3600, o.abs() % 3600 / 60);
        Some(model::Writer { name: self.name.clone(), email: self.email.clone(), user: (!self.user.is_empty()).then(|| self.user.clone()), time: t.to_timestamp().ok()?.as_second(), tz })
    }
}

/// The 16 hex digits a line below `line` holds as `before`.
pub fn hash(line: &str) -> String {
    Sha256::digest(line.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// A commit's date as the log writes it, from git's seconds and offset
/// (`+0100`): `2026-11-04T09:12:05+01:00`.
pub fn date(time: i64, tz: &str) -> String {
    let offset = jiff::fmt::strtime::parse("%z", tz).ok().and_then(|t| t.offset()).unwrap_or(jiff::tz::Offset::UTC);
    jiff::Timestamp::from_second(time).map_or_else(|_| String::new(), |t| t.to_zoned(jiff::tz::TimeZone::fixed(offset)).strftime("%Y-%m-%dT%H:%M:%S%:z").to_string())
}

/// The log's lines, oldest first, each checked against the one above it:
/// a line not the log's, or one that does not hold the hash of the line
/// above, is said with its number.
pub fn lines(text: &str) -> Result<Vec<Line>, String> {
    let (lines, stopped) = read(text);
    match stopped {
        Some(e) => Err(e),
        None => Ok(lines),
    }
}

/// The lines of the log that read, oldest first, up to the first that does
/// not: one not a line's fields, of an id a line above holds, or out of the
/// hash chain; and what is said of
/// that one, at its number (MODEL.md §8).
pub fn read(text: &str) -> (Vec<Line>, Option<String>) {
    let mut out: Vec<Line> = vec![];
    let mut above: Option<&str> = None;
    let mut ids = std::collections::BTreeSet::new();
    for (i, raw) in text.lines().enumerate() {
        let Some(l) = Line::read(raw) else {
            return (out, Some(format!("{PATH}:{}: not a line of the log: eight fields, separated by tabs, or seven, as before changes had ids", i + 1)));
        };
        let want = above.map_or_else(|| "-".to_string(), hash);
        if l.before != want {
            return (out, Some(format!("{PATH}:{}: does not follow the line above it: it holds {}, where that line's hash is {want}", i + 1, l.before)));
        }
        if let Some(id) = l.id.clone().filter(|id| !ids.insert(id.clone())) {
            return (out, Some(format!("{PATH}:{}: the change {id} is in the log already: a change is made once", i + 1)));
        }
        above = Some(raw);
        out.push(l);
    }
    (out, None)
}

/// The log `text` with a line appended: the change `id`, made by `stamp`, through
/// the gateway's `user` where there is one, writing the file `file`.
pub fn appended(text: &str, stamp: &crate::repo::Stamp, user: Option<&str>, file: Option<&str>, id: &str, argv: &[String]) -> Result<String, String> {
    let user = user.unwrap_or_default();
    // No field can hold a tab or a newline: the line would not read back.
    if let Some(bad) = [&stamp.name, &stamp.email, user].into_iter().find(|v| v.contains(['\t', '\n', '\r'])) {
        return Err(format!("{bad:?} holds a tab or a newline, which no line of the log can hold: give git a name and email without them, {}", crate::mend::Mend::Identity { everywhere: false }));
    }
    let before = text.lines().last().map_or_else(|| "-".to_string(), hash);
    let line = Line {
        date: date(stamp.time, &stamp.tz),
        name: stamp.name.clone(),
        email: stamp.email.clone(),
        user: user.to_string(),
        before,
        file: file.unwrap_or_default().to_string(),
        id: Some(id.to_string()),
        command: crate::command::shell(&argv.iter().map(String::as_str).collect::<Vec<_>>()),
    };
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out += &line.text();
    out.push('\n');
    Ok(out)
}

/// The file the change of `ops` writes beside the state: a document filed,
/// an invoice's or a credit note's PDF, an external invoice's or its credit
/// note's. One a change at most.
pub fn file_of(ops: &[&model::Op]) -> Option<String> {
    use model::Op;
    ops.iter().find_map(|op| match op {
        Op::File { sha256, .. } => Some(sha256.clone()),
        Op::Invoice { pdf, .. } | Op::Credit { pdf, .. } => Some(pdf.clone()),
        Op::External { document: Some((h, _)), .. } | Op::Revert { document: Some((h, _)), .. } => Some(h.clone()),
        _ => None,
    })
}

/// The books the log `text` makes: each line applied in turn to empty
/// books, unchecked, as each was checked when it was made (MODEL.md §5.4),
/// and the invariants checked once, on the state it ends with: what that
/// says is beside the books. An opening is read by `opening`, from its hash.
pub fn replay(text: &str) -> Result<(Books, Vec<Violation>), String> {
    let r = Replayed::of(text, &|_| None)?;
    if let Some(e) = r.stopped {
        return Err(e);
    }
    let v = model::check(&r.books);
    Ok((r.books, v))
}

/// The opening `abo upgrade` wrote, by its hash: its bytes, where abo has
/// them (MODEL.md §9).
pub type Opening<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// What replaying a log gives: the state, the one before its last line,
/// what each line did, and where it stopped, if it did.
#[derive(Clone, Debug)]
pub struct Replayed {
    pub books: Books,
    /// The state before the last line read: what `abo undo` goes back to.
    pub before: Option<Books>,
    /// What each line read did, as `command::subject` says it.
    pub whats: Vec<String>,
    /// The lines read.
    pub read: usize,
    /// The first line that does not read, or that abo cannot apply, said
    /// at its number: the state is the replay of the lines above it.
    pub stopped: Option<String>,
}

impl Replayed {
    /// The log `text` replayed from its first line.
    pub fn of(text: &str, opening: Opening) -> Result<Replayed, String> {
        let (lines, stopped) = read(text);
        let Some(first) = lines.first() else {
            return Err(stopped.unwrap_or_else(|| format!("{PATH} is empty: its first line opens the books")));
        };
        let argv = first.argv().ok_or_else(|| format!("{PATH}:1: not a command"))?;
        let books = opened(&argv, &first.file, opening).map_err(|e| format!("{PATH}:1: {e}"))?;
        let what = match argv.iter().any(|a| a.starts_with("--from=")) {
            true => "Open the books from what an abo before the log kept".to_string(),
            false => format!("Open the books for {}", books.config.company.name),
        };
        let mut r = Replayed { books, before: None, whats: vec![what], read: 1, stopped: None };
        r.on(&lines, 1);
        if r.stopped.is_none() {
            r.stopped = stopped;
        }
        Ok(r)
    }

    /// The log's `lines` from its line `from` (from 0) on applied in turn, up
    /// to the first that cannot be.
    pub fn on(&mut self, lines: &[Line], from: usize) {
        for (i, l) in lines.iter().enumerate().skip(from) {
            let at = |e: String| format!("{PATH}:{}: {e}", i + 1);
            // The state before this line is kept where the next line takes
            // it back, and for the last: what an undo of it goes back to.
            let keep = lines.get(i + 1).is_none_or(|n| n.argv().is_some_and(|a| undoes(&a)));
            match self.step(l, &lines[i - 1], keep) {
                Ok(()) => self.read = i + 1,
                Err(e) => {
                    self.stopped = Some(at(e));
                    return;
                }
            }
        }
    }

    /// Line `l`, below `above`, applied: its operations, or, an undo,
    /// `undo(after, before)`.
    fn step(&mut self, l: &Line, above: &Line, keep: bool) -> Result<(), String> {
        let argv = l.argv().ok_or("not a command")?;
        if undoes(&argv) {
            if argv.get(1).is_some_and(|n| *n != above.name()) {
                return Err("an undo of a change that is not the one above it".into());
            }
            let back = self.before.take().ok_or("an undo with no change above it to take back")?;
            let n = model::undo(&self.books, &back)?;
            // Undo of this undo: the state it took back.
            let was = std::mem::replace(&mut self.books, n);
            self.before = keep.then_some(was);
            let last = self.whats.last().cloned().unwrap_or_default();
            self.whats.push(undone(&last));
            return Ok(());
        }
        let ops = crate::command::ops(&argv, &self.books, (!l.file.is_empty()).then_some(l.file.as_str()))?;
        let was = keep.then(|| self.books.clone());
        let writer = l.writer();
        let mut whats = vec![];
        for op in &ops {
            let had: std::collections::BTreeSet<usize> = self.books.comments.keys().copied().collect();
            // What it did, of the books before it where it takes something
            // out; else of those after, as invoice numbers are.
            let gone = matches!(op, model::Op::Unfile { .. } | model::Op::Uncomment { .. } | model::Op::Unrecord { .. });
            if gone {
                whats.push(crate::command::subject(op, &self.books, &self.books));
            }
            model::apply_in_place(&mut self.books, op)?;
            if !gone {
                whats.push(crate::command::subject(op, &self.books, &self.books));
            }
            // A comment is signed by its line (MODEL.md §2.10).
            for (_, c) in self.books.comments.iter_mut().filter(|(id, c)| c.by.is_none() && !had.contains(id)) {
                c.by = writer.clone();
            }
        }
        self.before = was;
        self.whats.push(match whats.is_empty() {
            // Outside the state: a corporate command, said as its words.
            true => corporate_what(&argv),
            false => joined(&whats),
        });
        Ok(())
    }
}

/// What an undo of a line that did `last` does: takes it back, or, of an
/// undo, makes again what that took back.
pub fn undone(last: &str) -> String {
    match (last.strip_prefix("Take back: "), last.strip_prefix("Make again: ")) {
        (Some(w), _) => format!("Make again: {w}"),
        (_, Some(w)) => format!("Take back: {w}"),
        _ => format!("Take back: {last}"),
    }
}

/// What several operations made as one change did, as its commit's subject
/// says it: each after the first begun in small letters.
pub fn joined(whats: &[String]) -> String {
    let lower = |w: &str| w.chars().next().map_or(String::new(), |c| c.to_lowercase().collect::<String>() + &w[c.len_utf8()..]);
    whats.iter().enumerate().map(|(i, w)| if i == 0 { w.clone() } else { lower(w) }).collect::<Vec<_>>().join("; ")
}

/// What a corporate command did, as `corporate` says it.
fn corporate_what(argv: &[String]) -> String {
    crate::corporate::subject(argv)
}

/// The books the first line, `abo init` with the words `argv`, opens: its
/// configuration, or, `--from`, the opening whose hash is `file`.
pub fn opened(argv: &[String], file: &str, opening: Opening) -> Result<Books, String> {
    match argv.first().map(String::as_str) {
        Some("init") if argv.iter().any(|a| a.starts_with("--from=")) => {
            let bytes = opening(file).ok_or_else(|| "its opening is in none of the books' files and commits: put opening.json back by hand".to_string())?;
            let files: model::Files = serde_json::from_slice(&bytes).map_err(|e| format!("its opening is not an object of each file's path and its text: {e}"))?;
            model::parse(&files).map_err(|e| format!("its opening cannot be read: {}", e.join("; ")))
        }
        Some("init") => Ok(crate::store::opening(crate::cli::init_config(argv)?)),
        _ => Err("the first line is no `abo init`".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back_and_holds_the_hash_of_the_one_above() {
        let stamp = crate::repo::Stamp { name: "A B".into(), email: "a@b.c".into(), time: 1_762_243_925, tz: "+0100".into() };
        let one = appended("", &stamp, None, None, &drawn().unwrap(), &["init".into(), "Test".into()]).unwrap();
        let two = appended(&one, &stamp, Some("ann"), Some("ab"), &drawn().unwrap(), &["post".into(), "--desc=a b".into()]).unwrap();
        let l = lines(&two).unwrap();
        assert_eq!(l[0].before, "-");
        assert_eq!(l[0].date, "2025-11-04T09:12:05+01:00");
        assert_eq!(l[1].before, hash(one.trim_end()));
        assert_eq!(l[1].command, "abo post '--desc=a b'");
        assert_eq!((l[1].user.as_str(), l[1].file.as_str()), ("ann", "ab"));
        let w = l[1].writer().unwrap();
        assert_eq!((w.time, w.tz.as_str(), w.user.as_deref()), (1_762_243_925, "+0100", Some("ann")));
        // Moved, or one above it changed: caught.
        let swapped: String = two.lines().rev().map(|l| format!("{l}\n")).collect();
        assert!(lines(&swapped).is_err());
        assert!(lines(&two.replacen("Test", "Tesd", 1)).is_err());
        // An id is in the log once; a line from before ids has none.
        let id = l[1].id.clone().unwrap();
        let twice = appended(&two, &stamp, None, None, &id, &["undo".into()]).unwrap();
        let (read_, stopped) = read(&twice);
        assert!(read_.len() == 2 && stopped.is_some_and(|e| e.contains("in the log already")));
        let old = Line { id: None, ..l[0].clone() }.text();
        assert_eq!((old.split('\t').count(), Line::read(&old).unwrap().id), (7, None));
        assert!(Line::read(&l[1].text().replace(&id, "1234")).is_none());
        let tabbed = crate::repo::Stamp { name: "A\tB".into(), ..stamp };
        assert!(appended("", &tabbed, None, None, &drawn().unwrap(), &["undo".into()]).is_err());
    }

    /// Replay's cost, on a log of `ABO_REPLAY_LINES` lines (5 000 unless
    /// given): bills, their payments, entries, invoices and comments, a day
    /// apart. `cargo test --release -- --ignored --nocapture replay_time`.
    #[test]
    #[ignore]
    fn replay_time() {
        let n: usize = std::env::var("ABO_REPLAY_LINES").ok().and_then(|v| v.parse().ok()).unwrap_or(5000);
        let stamp = crate::repo::Stamp { name: "A B".into(), email: "a@b.c".into(), time: 1_735_689_600, tz: "+0100".into() };
        let w = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut log = appended("", &stamp, None, None, &drawn().unwrap(), &w(&["init", "Test", "LLC", "--currency", "EUR", "--vat", "none"])).unwrap();
        let start: model::Date = "2020-01-01".parse().unwrap();
        let (mut entries, mut bills, mut last_bill) = (0usize, vec![], None);
        for i in 1..n {
            let day = start.checked_add(jiff::Span::new().days((i / 4) as i64)).unwrap().to_string();
            let date = format!("--date={day}");
            let (argv, file) = match i % 5 {
                0 => {
                    entries += 1;
                    bills.push(entries);
                    last_bill = Some(entries);
                    (w(&["bill", &date, &format!("--desc=Hosting {i}"), "--", "Expenses:General  12.50 EUR", "Liabilities:Payable  -12.50 EUR"]), None)
                }
                1 if !bills.is_empty() => {
                    entries += 1;
                    (w(&["pay", "--amount=12.50", "--from=Assets:Bank", &date, "--", &bills.remove(0).to_string()]), None)
                }
                2 => {
                    entries += 1;
                    (w(&["invoice", &date, &format!("--to=Customer {i}"), "--currency=EUR", "--vat-rate=0", "--income=Income:Sales", "--vat-reason=none", &format!("--item=1|100|Work {i}")]), Some(format!("{i:064x}")))
                }
                3 if last_bill.is_some() => (w(&["comment", "--", &last_bill.unwrap_or_default().to_string(), &format!("note {i}")]), None),
                _ => {
                    entries += 1;
                    (w(&["post", &date, &format!("--desc=Coffee {i}"), "--", "Expenses:General  3.20 EUR", "Assets:Cash  -3.20 EUR"]), None)
                }
            };
            log = appended(&log, &stamp, None, file.as_deref(), &drawn().unwrap(), &argv).unwrap();
        }
        let t = std::time::Instant::now();
        let (m, v) = replay(&log).unwrap();
        let took = t.elapsed();
        assert!(v.is_empty(), "{v:?}");
        println!("replayed {n} lines, {} entries, {} comments, in {took:?}", m.entries.len(), m.comments.len());
    }
}
