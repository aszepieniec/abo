//! The log, `abo.log` (MODEL.md §5.4): a line for each change abo makes,
//! appended by its commit, each holding the hash of the line above. What
//! the state is the replay of.

use crate::model::{self, Books, Violation};
use sha2::{Digest as _, Sha256};

/// Where the log is, from the books' root.
pub const PATH: &str = "abo.log";

/// A line of the log: seven fields, separated by tabs.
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
    /// The command, as `command::shell` writes it.
    pub command: String,
}

impl Line {
    /// The line as the log holds it, without its newline.
    pub fn text(&self) -> String {
        [&self.date, &self.name, &self.email, &self.user, &self.before, &self.file, &self.command].map(String::as_str).join("\t")
    }

    /// A line of the log, read back: None for one that is not seven fields.
    pub fn read(text: &str) -> Option<Line> {
        let f: Vec<&str> = text.split('\t').collect();
        let [date, name, email, user, before, file, command] = f[..] else { return None };
        Some(Line { date: date.into(), name: name.into(), email: email.into(), user: user.into(), before: before.into(), file: file.into(), command: command.into() })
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
    let mut out: Vec<Line> = vec![];
    let mut above: Option<&str> = None;
    for (i, raw) in text.lines().enumerate() {
        let l = Line::read(raw).ok_or_else(|| format!("{PATH}:{}: not a line of the log: seven fields, separated by tabs", i + 1))?;
        let want = above.map_or_else(|| "-".to_string(), hash);
        if l.before != want {
            return Err(format!("{PATH}:{}: does not follow the line above it: it holds {}, where that line's hash is {want}", i + 1, l.before));
        }
        above = Some(raw);
        out.push(l);
    }
    Ok(out)
}

/// The log `text` with a line appended: `command` made by `stamp`, through
/// the gateway's `user` where there is one, writing the file `file`.
pub fn appended(text: &str, stamp: &crate::repo::Stamp, user: Option<&str>, file: Option<&str>, argv: &[String]) -> Result<String, String> {
    let user = user.unwrap_or_default();
    // No field can hold a tab or a newline: the line would not read back.
    if let Some(bad) = [&stamp.name, &stamp.email, user].into_iter().find(|v| v.contains(['\t', '\n', '\r'])) {
        return Err(format!("{bad:?} holds a tab or a newline, which no line of the log can hold: give git a name and email without them (git config user.name, git config user.email)"));
    }
    let before = text.lines().last().map_or_else(|| "-".to_string(), hash);
    let line = Line {
        date: date(stamp.time, &stamp.tz),
        name: stamp.name.clone(),
        email: stamp.email.clone(),
        user: user.to_string(),
        before,
        file: file.unwrap_or_default().to_string(),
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
/// says is beside the books.
pub fn replay(text: &str) -> Result<(Books, Vec<Violation>), String> {
    let lines = lines(text)?;
    let mut it = lines.iter().enumerate().peekable();
    let Some((_, first)) = it.next() else { return Err(format!("{PATH} is empty: its first line opens the books")) };
    let argv = first.argv().ok_or_else(|| format!("{PATH}:1: not a command"))?;
    let mut m = opened(&argv).map_err(|e| format!("{PATH}:1: {e}"))?;
    // The state before the line above: what an undo goes back to.
    let mut before: Option<Books> = None;
    while let Some((i, l)) = it.next() {
        let at = |e: String| format!("{PATH}:{}: {e}", i + 1);
        let argv = l.argv().ok_or_else(|| at("not a command".into()))?;
        // Kept only where the next line takes this one back.
        let undone = it.peek().is_some_and(|(_, n)| n.argv().is_some_and(|a| a == ["undo"]));
        if argv == ["undo"] {
            let back = before.take().ok_or_else(|| at("an undo with no change above it to take back".into()))?;
            let n = model::undo(&m, &back).map_err(at)?;
            // Undo of this undo: the state it took back.
            before = undone.then_some(m);
            m = n;
            continue;
        }
        let ops = crate::command::ops(&argv, &m, (!l.file.is_empty()).then_some(l.file.as_str())).map_err(at)?;
        before = undone.then(|| m.clone());
        let writer = l.writer();
        for op in &ops {
            let had: std::collections::BTreeSet<usize> = m.comments.keys().copied().collect();
            model::apply_in_place(&mut m, op).map_err(at)?;
            // A comment is signed by its line (MODEL.md §2.10).
            for (_, c) in m.comments.iter_mut().filter(|(id, c)| c.by.is_none() && !had.contains(id)) {
                c.by = writer.clone();
            }
        }
    }
    let v = model::check(&m);
    Ok((m, v))
}

/// The books `abo init` opens with the words `argv`.
pub fn opened(argv: &[String]) -> Result<Books, String> {
    match argv.first().map(String::as_str) {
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
        let one = appended("", &stamp, None, None, &["init".into(), "Test".into()]).unwrap();
        let two = appended(&one, &stamp, Some("ann"), Some("ab"), &["post".into(), "--desc=a b".into()]).unwrap();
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
        let tabbed = crate::repo::Stamp { name: "A\tB".into(), ..stamp };
        assert!(appended("", &tabbed, None, None, &["undo".into()]).is_err());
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
        let mut log = appended("", &stamp, None, None, &w(&["init", "Test", "LLC", "--currency", "EUR", "--vat", "none"])).unwrap();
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
            log = appended(&log, &stamp, None, file.as_deref(), &argv).unwrap();
        }
        let t = std::time::Instant::now();
        let (m, v) = replay(&log).unwrap();
        let took = t.elapsed();
        assert!(v.is_empty(), "{v:?}");
        println!("replayed {n} lines, {} entries, {} comments, in {took:?}", m.entries.len(), m.comments.len());
    }
}
