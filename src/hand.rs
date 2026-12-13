//! The hand journal, `journal/hand.journal` (MODEL.md §2.11): the person's
//! own entries, typed and not yet booked. abo never writes it, commits it or
//! takes it out, and no journal includes it. abo reads it alone, as hledger
//! reads a journal, and says for each entry the command that books it, or
//! that abo's books hold it already. Nothing here is a problem of the books.

use crate::model::{self, Amount, Books, Op, Posting};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// An entry of the hand journal, and what abo says of it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Entry {
    /// The file it is in, from the books' root: the hand journal, or a
    /// file it includes.
    pub file: String,
    /// The line its date line is at, from 1.
    pub line: usize,
    /// Its date and description, as hledger reads them.
    pub date: String,
    pub description: String,
    /// The commands to run before `command`, each its words with `abo`
    /// left off: an account declared, where the entry posts to one not.
    pub first: Vec<Vec<String>>,
    /// The command that books it, its words with `abo` left off: none where
    /// abo's books hold it already, or abo cannot book it as typed.
    pub command: Option<Vec<String>>,
    /// The first entry of abo's that equals it, where some do.
    pub booked: Option<model::EntryId>,
    /// What abo says of it, in words: a line, with its place.
    pub said: String,
}

/// The hand journal's entries, as hledger reads it alone, each with what
/// abo says of it; none where there is no hand journal. An entry hledger
/// cannot read is said at its line, and the others are read without it.
///
/// An entry is booked already where entries of abo's equal it (`equal`),
/// none taken by an entry above it. Else its command is the first of
/// `candidates` that, applied to the books after the commands offered
/// above it, books entries equal to it; else none.
pub fn read(root: &Path, m: &Books) -> Result<Vec<Entry>, String> {
    let path = root.join(crate::store::HAND);
    if !path.is_file() {
        return Ok(vec![]);
    }
    let today = crate::store::today().map_err(|e| format!("{e:#}"))?;
    let mut text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", crate::store::HAND))?;
    let mut out: Vec<Entry> = vec![];
    // What abo does not take is said at its line and blanked: an include,
    // as the hand journal is one file; a periodic entry and an auto
    // posting rule, which hledger prints none of.
    let mut blanked = false;
    let lines: Vec<String> = text.lines().map(String::from).collect();
    for (i, l) in lines.iter().enumerate() {
        let why = if l.starts_with("include") || l.starts_with("!include") {
            "abo takes no include: the hand journal is one file, of entries typed; take it out"
        } else if l.starts_with('~') {
            "abo takes no periodic entry; type each entry it would make"
        } else if l.starts_with('=') {
            "abo takes no auto posting rule; type the postings it would add"
        } else {
            continue;
        };
        if let Some((line, first)) = blank(&mut text, i + 1) {
            out.push(Entry { file: crate::store::HAND.into(), line, date: String::new(), description: first, first: vec![], command: None, booked: None, said: format!("{}:{line}: {why}", crate::store::HAND) });
            blanked = true;
        }
    }
    // Read whole; where hledger cannot, the entry it names is blanked, its
    // lines kept as empty ones, and the rest read again from its text.
    let v: serde_json::Value = loop {
        let mut cmd = crate::hledger();
        cmd.arg("--no-conf").arg("-f");
        let o = match blanked {
            false => cmd.arg(&path).args(["print", "-O", "json"]).output(),
            true => {
                use std::io::Write as _;
                // Its includes read as from its own folder.
                cmd.arg("-").args(["print", "-O", "json"]).current_dir(path.parent().unwrap_or(root));
                cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
                cmd.spawn().and_then(|mut c| {
                    c.stdin.take().map(|mut i| i.write_all(text.as_bytes())).transpose()?;
                    c.wait_with_output()
                })
            }
        }
        .map_err(|e| format!("{}: hledger cannot be run: {e}", crate::store::HAND))?;
        if o.status.success() {
            break serde_json::from_slice(&o.stdout).map_err(|e| format!("{}: {e}", crate::store::HAND))?;
        }
        // Read from its text, it is named `-`: named by its path again.
        let err = String::from_utf8_lossy(&o.stderr).replacen("Error: -:", &format!("Error: {}:", path.display()), 1);
        let cannot = crate::store::hledger_cannot(&err);
        let why = cannot.split_once("hledger cannot read it: ").map_or(cannot.as_str(), |(_, w)| w).to_string();
        match at_hand(&err, &path).and_then(|line| blank(&mut text, line)) {
            Some((line, first)) if out.len() < 1000 => {
                let (date, description) = first.split_once(char::is_whitespace).unwrap_or((&first, ""));
                out.push(Entry {
                    file: crate::store::HAND.into(),
                    line,
                    date: date.into(),
                    description: description.trim().into(),
                    first: vec![],
                    command: None,
                    booked: None,
                    said: format!("{}:{line}: hledger cannot read it: {why}", crate::store::HAND),
                });
                blanked = true;
            }
            _ => return Err(cannot),
        }
    };
    let mut n = m.clone();
    let mut taken = BTreeSet::new();
    // In the order of the file, as the person runs them, not hledger's
    // order of dates.
    let mut ts: Vec<&serde_json::Value> = v.as_array().into_iter().flatten().collect();
    ts.sort_by_key(|t| t["tsourcepos"][0]["sourceLine"].as_u64().unwrap_or(0));
    for t in ts {
        out.push(entry(root, m, &mut n, &mut taken, today, t));
    }
    out.sort_by_key(|e| e.line);
    Ok(out)
}

/// The line of the hand journal hledger's error `err` names, if it names
/// one of it: `/…/journal/hand.journal:5-7:`.
fn at_hand(err: &str, path: &Path) -> Option<usize> {
    let mut e = err.strip_prefix("hledger: Error: ").unwrap_or(err);
    while let Some((_, r)) = e.split_once('\n').filter(|(l, _)| l.starts_with("in file included from ")) {
        e = r;
    }
    let first = e.lines().next()?.trim_end_matches(':');
    let parts: Vec<&str> = first.split(':').collect();
    let i = (1..parts.len()).find(|&i| parts[i].split('-').next().is_some_and(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit())))?;
    let file = parts[..i].join(":");
    let ours = std::path::Path::new(&file) == path || std::fs::canonicalize(&file).ok() == std::fs::canonicalize(path).ok();
    ours.then(|| parts[i].split('-').next()?.parse().ok()).flatten()
}

/// The entry of `text` at `line` blanked, each of its lines left empty so
/// that every other keeps its number: from the line at column 0 at or above
/// `line` with no empty line between, or `line` itself where none is, to
/// the next. Its first line and
/// the text of it; none where there is nothing at `line` to blank.
fn blank(text: &mut String, line: usize) -> Option<(usize, String)> {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let starts = |l: &str| l.chars().next().is_some_and(|c| !c.is_whitespace() && !matches!(c, ';' | '#' | '*'));
    let start = (1..=line.min(lines.len())).rev().take_while(|&i| i == line || !lines[i - 1].trim().is_empty()).find(|&i| starts(&lines[i - 1])).unwrap_or(line);
    if start == 0 || start > lines.len() {
        return None;
    }
    let end = (start + 1..=lines.len()).find(|&i| starts(&lines[i - 1]) || lines[i - 1].trim().is_empty() && lines.get(i).is_some_and(|l| starts(l))).unwrap_or(lines.len() + 1);
    let first = lines[start - 1].trim().to_string();
    if first.is_empty() {
        return None;
    }
    lines[start - 1..end - 1].iter_mut().for_each(String::clear);
    *text = lines.join("\n");
    Some((start, first))
}

/// Transaction `t` of `hledger print -O json`, and what abo says of it: of
/// the books `m`; `n`, the books with the commands offered above it made,
/// which its own is made on; `taken`, the entries of abo's said to equal
/// one above it.
fn entry(root: &Path, m: &Books, n: &mut Books, taken: &mut BTreeSet<model::EntryId>, today: model::Date, t: &serde_json::Value) -> Entry {
    let line = t["tsourcepos"][0]["sourceLine"].as_u64().unwrap_or(0) as usize;
    let file = match t["tsourcepos"][0]["sourceName"].as_str().unwrap_or("-") {
        "-" => crate::store::HAND.to_string(),
        f => {
            let f = Path::new(f);
            let canon = std::fs::canonicalize(root).unwrap_or(root.to_path_buf());
            f.strip_prefix(&canon).or(f.strip_prefix(root)).map_or_else(|_| f.display().to_string(), |r| r.display().to_string())
        }
    };
    let date = t["tdate"].as_str().unwrap_or_default().to_string();
    let description = t["tdescription"].as_str().unwrap_or_default().to_string();
    let code = t["tcode"].as_str().unwrap_or_default().trim().to_string();
    let at = format!("{file}:{line}: {date} {description}");
    let mut e = Entry { file, line, date: date.clone(), description: description.clone(), first: vec![], command: None, booked: None, said: String::new() };
    let (day, postings) = match postings(m, t) {
        Ok(p) => p,
        Err(why) => {
            e.said = format!("{at}: abo cannot book it as typed: {why}");
            return e;
        }
    };
    if let Some(ids) = booked(m, day, &description, &postings, taken) {
        taken.extend(&ids);
        e.booked = Some(ids[0]);
        let as_ = match &ids[..] {
            [id] => format!("entry {id}"),
            _ => format!("entries {} and {}", ids[0], ids[ids.len() - 1]),
        };
        e.said = format!("{at}: abo's books hold it already, as {as_}: take it out of the hand journal");
        return e;
    }
    let shell = |a: &[String]| format!("`{}`", crate::command::shell(&a.iter().map(String::as_str).collect::<Vec<_>>()));
    match offer(n, day, &description, &code, &postings, today) {
        Ok(o) => {
            *n = o.books;
            let first = match &o.first[..] {
                [] => String::new(),
                f => format!("first {}, then ", f.iter().map(|a| shell(a)).collect::<Vec<_>>().join(", ")),
            };
            e.said = format!("{at}: {first}{} books it; then take it out of the hand journal", shell(&o.argv));
            e.command = Some(o.argv);
            e.first = o.first;
        }
        Err((rule, near)) => {
            let rule = rule.map_or(String::new(), |r| format!(": {r}"));
            let near = match &near[..] {
                [] => String::new(),
                v => format!("; the nearest it has: {}", v.iter().map(|c| format!("`{}`", crate::command::shell(&[c.as_str()]))).collect::<Vec<_>>().join(", ")),
            };
            e.said = format!("{at}: no command of abo's books it as typed{rule}{near}");
        }
    }
    e
}

/// A command offered, as tried: the commands to run first, its own words,
/// and the books with all of them made.
struct Offer {
    first: Vec<Vec<String>>,
    argv: Vec<String>,
    books: Books,
}

/// The first command of `candidates` that, applied to `n` as abo applies
/// a change, books entries that together equal the entry typed (`equal`).
/// Each account it names that is not declared is declared first, by `abo
/// account add`. Else the rule the first command refused breaks, in its
/// own words, and the names of the commands accepted that book otherwise,
/// none of them offered.
fn offer(n: &Books, date: model::Date, description: &str, code: &str, postings: &[Posting], today: model::Date) -> Result<Offer, (Option<String>, Vec<String>)> {
    let mut k = n.clone();
    let mut first: Vec<Vec<String>> = vec![];
    // Not one abo books under its own in the commodity (I-A1).
    let undeclared: BTreeSet<&str> = postings.iter().filter(|p| !k.accounts.contains(&p.account) && model::suffixed(&k, &p.account, &p.amount.commodity) == p.account).map(|p| p.account.as_str()).collect();
    let mut rule: Option<String> = None;
    for a in undeclared {
        let add = vec!["account".to_string(), "add".into(), a.into()];
        match tried(&k, &add, today) {
            Ok(b) => {
                k = b;
                first.push(add);
            }
            Err(v) => rule = rule.or(v.into_iter().next().map(|v| v.what)),
        }
    }
    let mut near: Vec<String> = vec![];
    for argv in candidates(&k, date, description, code, postings) {
        let books = match tried(&k, &argv, today) {
            Ok(b) => b,
            Err(v) => {
                rule = rule.or(v.into_iter().next().map(|v| v.what));
                continue;
            }
        };
        let ids: Vec<model::EntryId> = (k.entries.len() + 1..=books.entries.len()).collect();
        if equal(&books, &ids, date, description, postings) {
            return Ok(Offer { first, argv, books });
        }
        if !near.contains(&argv[0]) {
            near.push(argv[0].clone());
        }
    }
    Err((rule, near))
}

/// `argv`'s operations, read as its line in the log is, applied to `n` as
/// abo applies a change: the books after it, or the rules it breaks.
fn tried(n: &Books, argv: &[String], today: model::Date) -> Result<Books, Vec<model::Violation>> {
    let ops = crate::command::ops(argv, n, None).map_err(|e| vec![model::Violation::new("OP", e)])?;
    let mut k = n.clone();
    for op in &ops {
        k = model::apply(&k, op, today)?;
    }
    Ok(k)
}

/// The commands tried for an entry typed, in turn, each written out whole
/// as the log writes a command (MODEL.md §5.4): `abo bill`, then with
/// `--again`; `abo post`; `abo book-invoice`, its number the entry's code,
/// where it has one; and, for each open debt on an account it posts to,
/// `abo pay` from, and `abo write-off` to, each other account it names, of
/// what it posts to the debt's account.
fn candidates(n: &Books, date: model::Date, description: &str, code: &str, postings: &[Posting]) -> Vec<Vec<String>> {
    let bill = Op::Bill { date, description: description.to_string(), postings: postings.to_vec(), document: None, again: false, more: model::BillMore::default() };
    let again = Op::Bill { date, description: description.to_string(), postings: postings.to_vec(), document: None, again: true, more: model::BillMore::default() };
    let post = Op::Post { date, description: description.to_string(), postings: postings.to_vec(), link: model::Link::default(), document: None };
    let mut out = vec![crate::command::bill(&bill, postings, None, None, n), crate::command::bill(&again, postings, None, None, n), crate::command::argv(&post, n)];
    if !code.is_empty() {
        let more = model::ExternalMore { number: code.to_string(), ..Default::default() };
        out.push(crate::command::argv(&Op::External { date, description: description.to_string(), postings: postings.to_vec(), more, document: None }, n));
    }
    let standing = n.standing();
    for d in (1..=n.entries.len()).filter(|&d| n.open(d, &standing) > Decimal::ZERO) {
        let Some(debt) = n.debt(d) else { continue };
        let on = |p: &&Posting| p.account == debt.account && p.amount.commodity == debt.owed.commodity;
        let amount = -postings.iter().filter(on).map(|p| p.amount.quantity).sum::<Decimal>() * debt.sign;
        if amount.is_zero() {
            continue;
        }
        for o in postings.iter().filter(|p| p.account != debt.account) {
            let cost = (o.amount.commodity != debt.owed.commodity).then(|| Amount { quantity: o.amount.quantity.abs(), commodity: o.amount.commodity.clone() });
            out.push(crate::command::argv(&Op::Pay { debt: d, date, amount, from: o.account.clone(), cost }, n));
            out.push(crate::command::argv(&Op::WriteOff { debt: d, date, to: o.account.clone(), amount: Some(amount), credit: false, document: None }, n));
        }
    }
    out
}

/// The date and postings of transaction `t`, as abo would book them: one
/// date, real postings, each amount in a commodity; or why not.
fn postings(m: &Books, t: &serde_json::Value) -> Result<(model::Date, Vec<Posting>), String> {
    let date = t["tdate"].as_str().and_then(model::ymd).ok_or("it has no date hledger reads")?;
    if let Some(d) = t["tdate2"].as_str() {
        return Err(format!("abo keeps one date of an entry; take the second, ={d}, out"));
    }
    let mut out = vec![];
    for p in t["tpostings"].as_array().into_iter().flatten() {
        let account = p["paccount"].as_str().unwrap_or_default();
        if p["ptype"] != "RegularPosting" {
            return Err(format!("{account}: abo books no virtual posting; every posting is real, and the entry balances"));
        }
        if !p["pbalanceassertion"].is_null() {
            return Err(format!("{account}: abo takes no balance assertion; a statement's balance is recorded with `abo record`"));
        }
        if let Some(d) = p["pdate"].as_str().or(p["pdate2"].as_str()) {
            return Err(format!("{account}: abo keeps one date of an entry; take the posting's, date:{d}, out"));
        }
        let amounts = p["pamount"].as_array().cloned().unwrap_or_default();
        for a in &amounts {
            let mut amount = json_amount(a).ok_or(format!("{account}: an amount abo cannot hold"))?;
            // A bare amount, as `abo post` takes one: the company's currency.
            if amount.commodity.is_empty() {
                amount.commodity = m.config.company.currency.clone();
            }
            // A cost, its total signed as the amount, `@` or `@@`.
            let cost = match a["acost"].as_object() {
                Some(k) => {
                    let c = json_amount(&k["contents"]).ok_or(format!("{account}: a cost abo cannot hold"))?;
                    let total = if k["tag"] == "UnitCost" { c.quantity.abs() * amount.quantity.abs() } else { c.quantity.abs() };
                    Some(Amount { quantity: if amount.quantity < Decimal::ZERO { -total } else { total }, ..c })
                }
                None => None,
            };
            out.push(Posting { account: account.into(), amount, cost });
        }
        if amounts.is_empty() {
            return Err(format!("{account} leaves its amount out, and the other postings balance without it: take it out, or write its amount"));
        }
    }
    Ok((date, out))
}

fn json_amount(a: &serde_json::Value) -> Option<Amount> {
    let q = &a["aquantity"];
    let quantity = Decimal::try_from_i128_with_scale(q["decimalMantissa"].as_i64()? as i128, q["decimalPlaces"].as_u64()? as u32).ok()?;
    Some(Amount { quantity: quantity.normalize(), commodity: a["acommodity"].as_str()?.into() })
}

/// Postings as compared: by account, commodity and the commodity of the
/// cost, the amounts summed and the costs summed; where the amounts sum to
/// nought, nothing.
fn summed<'a>(ps: impl Iterator<Item = &'a Posting>) -> BTreeMap<(String, String, String), (Decimal, Decimal)> {
    let mut by: BTreeMap<(String, String, String), (Decimal, Decimal)> = BTreeMap::new();
    for p in ps {
        let cost = p.cost.as_ref();
        let s = by.entry((p.account.clone(), p.amount.commodity.clone(), cost.map(|c| c.commodity.clone()).unwrap_or_default())).or_default();
        s.0 += p.amount.quantity;
        s.1 += cost.map_or(Decimal::ZERO, |c| c.quantity);
    }
    by.retain(|_, s| !s.0.is_zero());
    by.values_mut().for_each(|s| *s = (s.0.normalize(), s.1.normalize()));
    by
}

/// Whether entries `ids` of `m` together equal the entry typed: each dated
/// `date`, the first described `description`, and their postings, summed,
/// the typed postings summed.
fn equal(m: &Books, ids: &[model::EntryId], date: model::Date, description: &str, postings: &[Posting]) -> bool {
    let Some(&first) = ids.first() else { return false };
    let own: Vec<Posting> = ids.iter().flat_map(|&id| m.postings(id)).collect();
    m.entries[first - 1].description == description && ids.iter().all(|&id| m.entries[id - 1].date == date) && summed(own.iter()) == summed(postings.iter())
}

/// The entries of abo's that equal the entry typed: one standing entry, or
/// a bill and the payment booked right after it, as `abo bill` books a bill
/// paid when it came (G-O13); none of them `taken`, each equal to an entry
/// typed above it.
fn booked(m: &Books, date: model::Date, description: &str, postings: &[Posting], taken: &BTreeSet<model::EntryId>) -> Option<Vec<model::EntryId>> {
    let standing = m.standing();
    let free = |id: model::EntryId| standing.get(id).copied().unwrap_or(false) && !taken.contains(&id);
    for id in (1..=m.entries.len()).filter(|&id| free(id)) {
        let paid = matches!(m.entries.get(id).map(|e| &e.kind), Some(model::Kind::Payment { of, .. }) if *of == id) && free(id + 1);
        for ids in [vec![id], vec![id, id + 1]].into_iter().take(if paid { 2 } else { 1 }) {
            if equal(m, &ids, date, description, postings) {
                return Some(ids);
            }
        }
    }
    None
}
