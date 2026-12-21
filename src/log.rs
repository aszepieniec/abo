//! The log, `abo.log` (MODEL.md §5.4): a line for each change abo makes,
//! appended by its commit, each holding the hash of the line above, and the
//! result of its change: what the state is put together from.

use crate::model::{self, object, Books, Violation};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use sha2::{Digest as _, Sha256};

/// Where the log is, from the books' root.
pub const PATH: &str = "abo.log";

/// A line of the log: ten fields, separated by tabs.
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
    pub id: String,
    /// The command, as `command::shell` writes it: what was asked. No state
    /// is read from it.
    pub command: String,
    /// What the change did, as its commit's subject says it.
    pub what: String,
    /// What it came to: the difference it made to the books, as JSON
    /// (`object::diff`).
    pub result: String,
}

/// What a change adds to the log besides who made it, and when.
pub struct Did<'a> {
    pub argv: &'a [String],
    /// The SHA-256 of the one file it writes beside the state, if one.
    pub file: Option<&'a str>,
    pub what: &'a str,
    pub result: &'a Value,
}

/// Whether the command of these words is an undo.
pub fn undoes(argv: &[String]) -> bool {
    argv.first().is_some_and(|a| a == "undo")
}

/// An id for a change, drawn at random: 128 bits, as 32 hex digits.
pub fn drawn() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether the log `text` holds a line of the change `id`.
pub(crate) fn holds(text: &str, id: &str) -> bool {
    text.lines().any(|l| Line::read(l).is_some_and(|l| l.id == id))
}

/// Whether `id` is written as one.
pub fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Line {
    /// The line as the log holds it, without its newline.
    pub fn text(&self) -> String {
        [&self.date, &self.name, &self.email, &self.user, &self.before, &self.file, &self.id, &self.command, &self.what, &self.result].map(String::as_str).join("\t")
    }

    /// A line of the log, read back: None for one that is not its fields.
    pub fn read(text: &str) -> Option<Line> {
        let f: Vec<&str> = text.split('\t').collect();
        let [date, name, email, user, before, file, id, command, what, result] = f[..] else { return None };
        is_id(id).then(|| Line { date: date.into(), name: name.into(), email: email.into(), user: user.into(), before: before.into(), file: file.into(), id: id.into(), command: command.into(), what: what.into(), result: result.into() })
    }

    /// The command's words, `abo` left off.
    pub fn argv(&self) -> Option<Vec<String>> {
        crate::command::unshell(&self.command)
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
            return (out, Some(format!("{PATH}:{}: not a line of the log: ten fields, separated by tabs", i + 1)));
        };
        let want = above.map_or_else(|| "-".to_string(), hash);
        if l.before != want {
            return (out, Some(format!("{PATH}:{}: does not follow the line above it: it holds {}, where that line's hash is {want}", i + 1, l.before)));
        }
        if !ids.insert(l.id.clone()) {
            return (out, Some(format!("{PATH}:{}: the change {} is in the log already: a change is made once", i + 1, l.id)));
        }
        above = Some(raw);
        out.push(l);
    }
    (out, None)
}

/// The log `text` with a line appended: the change `id`, made by `stamp`, through
/// the gateway's `user` where there is one, which did `did`.
pub fn appended(text: &str, stamp: &crate::repo::Stamp, user: Option<&str>, id: &str, did: &Did) -> Result<String, String> {
    let user = user.unwrap_or_default();
    // No field can hold a tab or a newline: the line would not read back.
    if let Some(bad) = [&stamp.name, &stamp.email, user].into_iter().find(|v| v.contains(['\t', '\n', '\r'])) {
        return Err(format!("{bad:?} holds a tab or a newline, which no line of the log can hold: give git a name and email without them"));
    }
    let before = text.lines().last().map_or_else(|| "-".to_string(), hash);
    let line = Line {
        date: date(stamp.time, &stamp.tz),
        name: stamp.name.clone(),
        email: stamp.email.clone(),
        user: user.to_string(),
        before,
        file: did.file.unwrap_or_default().to_string(),
        id: id.to_string(),
        command: crate::command::shell(&did.argv.iter().map(String::as_str).collect::<Vec<_>>()),
        // One field, whatever a name in it holds.
        what: did.what.split(['\t', '\n', '\r']).collect::<Vec<_>>().join(" "),
        result: did.result.to_string(),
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

/// The books the log `text` makes: each line's result put onto the books
/// before it, the first onto none (MODEL.md §5.4). No command is read, and no
/// amount worked out. What breaks an invariant in the state it ends with is
/// beside the books.
pub fn replay(text: &str) -> Result<(Books, Vec<Violation>), String> {
    let r = Replayed::of(text)?;
    if let Some(e) = r.stopped {
        return Err(e);
    }
    let v = model::check(&r.books);
    Ok((r.books, v))
}

/// What replaying a log gives: the state, the one before its last line,
/// what each line did, and where it stopped, if it did.
#[derive(Clone, Debug)]
pub struct Replayed {
    pub books: Books,
    /// The state as the object the results are put onto.
    pub now: Value,
    /// That of the state before the last line read: what `abo undo` goes
    /// back to. None at the first line.
    pub before: Option<Value>,
    /// What each line read did.
    pub whats: Vec<String>,
    /// The lines read.
    pub read: usize,
    /// The first line whose result this abo cannot read, said at its number:
    /// the state is that of the lines above it.
    pub stopped: Option<String>,
}

impl Replayed {
    /// The log `text` replayed from its first line.
    pub fn of(text: &str) -> Result<Replayed, String> {
        let (lines, stopped) = read(text);
        if lines.is_empty() {
            return Err(stopped.unwrap_or_else(|| format!("{PATH} is empty: its first line opens the books")));
        }
        let mut r = Replayed::on(&lines, json!({}), 0, None, vec![])?;
        if r.stopped.is_none() {
            r.stopped = stopped;
        }
        Ok(r)
    }

    /// The log's `lines` from its line `from` (from 0) on put onto `now`, the
    /// state of those above, whose last was put onto `before`, and which did
    /// `whats`.
    pub fn on(lines: &[Line], mut now: Value, from: usize, mut before: Option<Value>, mut whats: Vec<String>) -> Result<Replayed, String> {
        let results: Option<Vec<Value>> = lines.iter().skip(from).map(|l| serde_json::from_str(&l.result).ok().filter(Value::is_object)).collect();
        // The ids of what a write-off as a credit booked: made again by an
        // undo of an undo, it is one still.
        let credits = credits(lines);
        let fill = |now: &mut Value, d: &Value, l: &Line| object::filled(now, d, l.date.get(..10).unwrap_or_default(), |id| credits.contains(id));
        let mut amiss = None;
        for (i, (l, d)) in lines.iter().skip(from).zip(results.iter().flatten()).enumerate() {
            if from + i + 1 == lines.len() && from + i > 0 {
                before = Some(now.clone());
            }
            object::patch(&mut now, d);
            fill(&mut now, d, l);
            whats.push(l.what.clone());
        }
        if results.is_some() {
            match object::books(&now) {
                Ok(books) => return Ok(Replayed { books, now, before, whats, read: lines.len(), stopped: None }),
                Err(e) => amiss = Some(e),
            }
        }
        // Read line by line, up to the first that gives no books this abo
        // can read.
        let (mut now, mut last) = (json!({}), None);
        for (i, l) in lines.iter().enumerate() {
            let was = now.clone();
            let books = match serde_json::from_str::<Value>(&l.result).ok().filter(Value::is_object) {
                Some(d) => {
                    object::patch(&mut now, &d);
                    fill(&mut now, &d, l);
                    object::books(&now)
                }
                None => Err("its result is no object of JSON".into()),
            };
            match books {
                Ok(books) => last = Some(Replayed { books, now: now.clone(), before: (i > 0).then_some(was), whats: lines[..=i].iter().map(|l| l.what.clone()).collect(), read: i + 1, stopped: None }),
                Err(e) => {
                    let e = format!("{PATH}:{}: its result is not one this abo reads, a newer abo may have written it: {e}", i + 1);
                    return match last {
                        Some(r) => Ok(Replayed { stopped: Some(e), ..r }),
                        None => Err(e),
                    };
                }
            }
        }
        // Every line read: it was the state given that is none of this abo's,
        // kept in `.abo/` by one before it.
        last.ok_or_else(|| amiss.unwrap_or_default())
    }
}

/// The ids of the entries `lines` booked as credits against a debt, as their
/// commands say.
fn credits(lines: &[Line]) -> BTreeSet<String> {
    let of = |l: &Line| l.argv().is_some_and(|a| a.first().is_some_and(|c| c == "write-off") && a.iter().take_while(|w| *w != "--").any(|w| w == "--credit"));
    let booked = |l: &Line| serde_json::from_str::<Value>(&l.result).ok()?.get("entries")?.as_object().map(|e| e.keys().cloned().collect::<Vec<_>>());
    lines.iter().filter(|l| of(l)).filter_map(booked).flatten().collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back_and_holds_the_hash_of_the_one_above() {
        let stamp = crate::repo::Stamp { name: "A B".into(), email: "a@b.c".into(), time: 1_762_243_925, tz: "+0100".into() };
        let add = |text: &str, stamp: &crate::repo::Stamp, user, file, id: &str, argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
            appended(text, stamp, user, id, &Did { argv: &argv, file, what: "Do\tit", result: &json!({ "a": "b\tc\n" }) })
        };
        let one = add("", &stamp, None, None, &drawn().unwrap(), &["init", "Test"]).unwrap();
        let two = add(&one, &stamp, Some("ann"), Some("ab"), &drawn().unwrap(), &["post", "--desc=a b"]).unwrap();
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
        assert_eq!((l[1].what.as_str(), l[1].result.as_str()), ("Do it", r#"{"a":"b\tc\n"}"#));
        // An id is in the log once.
        let id = l[1].id.clone();
        let twice = add(&two, &stamp, None, None, &id, &["undo"]).unwrap();
        let (read_, stopped) = read(&twice);
        assert!(read_.len() == 2 && stopped.is_some_and(|e| e.contains("in the log already")));
        assert!(Line::read(&l[1].text().replace(&id, "1234")).is_none());
        let tabbed = crate::repo::Stamp { name: "A\tB".into(), ..stamp };
        assert!(add("", &tabbed, None, None, &drawn().unwrap(), &["undo"]).is_err());
    }

    /// Replay's cost, and a line's length, on a log of `ABO_REPLAY_LINES`
    /// lines (5 000 unless given): bills, their payments, entries, invoices
    /// and comments. `cargo test --release -- --ignored --nocapture replay_time`.
    #[test]
    #[ignore]
    fn replay_time() {
        let n: usize = std::env::var("ABO_REPLAY_LINES").ok().and_then(|v| v.parse().ok()).unwrap_or(5000);
        let stamp = crate::repo::Stamp { name: "A B".into(), email: "a@b.c".into(), time: 1_735_689_600, tz: "+0100".into() };
        let w = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let init = w(&["init", "Test", "LLC", "--currency", "EUR", "--vat", "none"]);
        let mut books = crate::store::opening(crate::cli::init_config(&init).unwrap());
        books.commodities.insert("EUR".into(), 2);
        let mut now = object::obj(&books);
        let mut log = appended("", &stamp, None, &drawn().unwrap(), &Did { argv: &init, file: None, what: "", result: &now }).unwrap();
        let mut commands = 0;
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
            for op in crate::command::ops(&argv, &books, file.as_deref()).unwrap() {
                model::apply_in_place(&mut books, &op).unwrap();
            }
            let is = object::obj(&books);
            let line = appended("", &stamp, None, &drawn().unwrap(), &Did { argv: &argv, file: file.as_deref(), what: "", result: &object::diff(&now, &is) }).unwrap();
            let mut line = Line::read(line.trim_end()).unwrap();
            line.before = hash(log.lines().last().unwrap());
            commands += line.command.len();
            log += &(line.text() + "\n");
            now = is;
        }
        let t = std::time::Instant::now();
        let (m, v) = replay(&log).unwrap();
        let took = t.elapsed();
        assert!(v.is_empty(), "{v:?}");
        println!("replayed {n} lines, {} entries, {} comments, in {took:?}; {} bytes of log, {commands} of them commands", m.entries.len(), m.comments.len(), log.len());
    }
}
