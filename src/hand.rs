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
    /// The entry of abo's that holds its date, accounts and amounts already.
    pub booked: Option<model::EntryId>,
    /// What abo says of it, in words: a line, with its place.
    pub said: String,
}

/// The hand journal's entries, as hledger reads it alone, each with what
/// abo says of it; none where there is no hand journal. An entry hledger
/// cannot read is said at its line, and the others are read without it.
///
/// Each entry's command is the operation tried on the books: on the state
/// after the commands offered for the entries above it, so that two alike
/// entries are offered two commands, the second `--again` where N8 asks it.
/// An entry is booked already where an entry of abo's moves what it moves
/// on its day, and no entry above it in the hand journal took that one.
pub fn read(root: &Path, m: &Books) -> Result<Vec<Entry>, String> {
    let path = root.join(crate::store::HAND);
    if !path.is_file() {
        return Ok(vec![]);
    }
    let today = crate::store::today().map_err(|e| format!("{e:#}"))?;
    let mut text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", crate::store::HAND))?;
    let mut out: Vec<Entry> = vec![];
    // Read whole; where hledger cannot, the entry it names is blanked, its
    // lines kept as empty ones, and the rest read again from its text.
    let mut blanked = false;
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
    for t in v.as_array().into_iter().flatten() {
        out.push(entry(root, m, &mut n, &mut taken, today, t));
    }
    // In the order of the file: the hand journal's own, then what it includes.
    out.sort_by_key(|e| (e.file != crate::store::HAND, e.file.clone(), e.line));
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
/// `line` to the next. Its first line and the text of it; none where there
/// is nothing at `line` to blank.
fn blank(text: &mut String, line: usize) -> Option<(usize, String)> {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let starts = |l: &str| l.chars().next().is_some_and(|c| !c.is_whitespace() && !matches!(c, ';' | '#' | '*'));
    let start = (1..=line.min(lines.len())).rev().find(|&i| starts(&lines[i - 1]))?;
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
/// which its own is made on; `taken`, the entries of abo's said to hold one
/// above it.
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
    if let Some(id) = booked(m, day, &postings, taken) {
        taken.insert(id);
        e.booked = Some(id);
        e.said = format!("{at}: abo's books hold it already, as entry {id}: take it out of the hand journal");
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
            match o.number {
                // An invoice sent without abo: its number is the person's to give.
                true => e.said = format!("{at}: it reads as an invoice sent without abo: {first}{} books it, NUMBER being the number it prints; then take it out of the hand journal", shell(&o.argv)),
                false => {
                    e.said = format!("{at}: {first}{} books it; then take it out of the hand journal", shell(&o.argv));
                    e.command = Some(o.argv);
                }
            }
            e.first = o.first;
        }
        Err(why) => e.said = format!("{at}: abo cannot book it as typed: {why}"),
    }
    e
}

/// A command offered, as tried: the commands to run first, its own words,
/// whether its `--number` is NUMBER for the person to give, and the books
/// with all of them made.
struct Offer {
    first: Vec<Vec<String>>,
    argv: Vec<String>,
    number: bool,
    books: Books,
}

/// The command that books an entry typed, tried on `n`: the operations it
/// makes applied as abo applies them, so that it is offered only where it
/// is accepted. An account it names that is not declared is declared
/// first, by `abo account add`; a bill N8 takes for one booked is booked
/// `--again`. Else why abo cannot book it.
fn offer(n: &Books, date: model::Date, description: &str, code: &str, postings: &[Posting], today: model::Date) -> Result<Offer, String> {
    let (mut argv, number) = command_of(n, date, description, code, postings)?;
    let mut first: Vec<Vec<String>> = vec![];
    let mut k = n.clone();
    let mut why: Option<String> = None;
    loop {
        match tried(&k, &argv, today) {
            Ok(books) => return Ok(Offer { first, argv, number, books }),
            Err(v) => {
                let said = why.get_or_insert_with(|| v.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")).clone();
                if first.is_empty() && v.iter().any(|x| x.code == "I-A1") {
                    // Each account it names, declared, that is not: where
                    // abo would not book it under one of its own.
                    let undeclared: BTreeSet<&str> = postings.iter().filter(|p| !k.accounts.contains(&p.account) && model::suffixed(&k, &p.account, &p.amount.commodity) == p.account).map(|p| p.account.as_str()).collect();
                    for a in undeclared {
                        let add = vec!["account".to_string(), "add".into(), a.into()];
                        if let Ok(b) = tried(&k, &add, today) {
                            k = b;
                            first.push(add);
                        }
                    }
                    if !first.is_empty() {
                        continue;
                    }
                }
                if argv[0] == "bill" && !argv.iter().any(|w| w == "--again") && v.iter().any(|x| x.code == "N8") {
                    let at = argv.iter().position(|w| w == "--").unwrap_or(argv.len());
                    argv.insert(at, "--again".into());
                    continue;
                }
                return Err(said);
            }
        }
    }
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

/// The command that books an entry typed, not yet tried: `abo pay` where it
/// pays an open bill or invoice; `abo book-invoice` where it debits the
/// receivable, an invoice sent without abo, its number the entry's code or
/// else NUMBER, for the person to give (the second of the pair true); else
/// `abo bill` or `abo post`, as `command` says.
fn command_of(n: &Books, date: model::Date, description: &str, code: &str, postings: &[Posting]) -> Result<(Vec<String>, bool), String> {
    let standing = n.standing();
    let receivable = n.config.invoice.receivable.clone();
    let payable = n.payable();
    // The accounts debts are on, the receivable and the payable, each with
    // its accounts for a commodity: as I-P3 reads them.
    let debts: BTreeSet<String> = (1..=n.entries.len()).filter(|&d| standing[d]).filter_map(|d| n.debt(d)).map(|d| n.base_of(&d.account).to_string()).collect();
    let on_debt = |a: &str| {
        let b = n.base_of(a);
        b == receivable || payable.as_deref() == Some(b) || debts.contains(b)
    };
    let (on, off): (Vec<&Posting>, Vec<&Posting>) = postings.iter().partition(|p| on_debt(&p.account));
    match (&on[..], &off[..]) {
        // What a customer owes, debited: an invoice sent without abo.
        ([p], _) if model::class(&p.account) == "Assets" && p.amount.quantity > Decimal::ZERO => {
            let more = model::ExternalMore { number: if code.is_empty() { "NUMBER".into() } else { code.to_string() }, ..Default::default() };
            let op = Op::External { date, description: description.to_string(), postings: postings.to_vec(), more, document: None };
            Ok((crate::command::argv(&op, n), code.is_empty()))
        }
        // A bill's debt taken off, or an invoice's: paid from or into one
        // money account.
        ([p], [o]) if (model::class(&p.account) == "Liabilities") == (p.amount.quantity > Decimal::ZERO) => {
            let amount = p.amount.quantity.abs();
            let c = &p.amount.commodity;
            let open = |d: model::EntryId| n.debt(d).filter(|x| n.base_of(&x.account) == n.base_of(&p.account) && &x.owed.commodity == c).map(|_| n.open(d, &standing)).unwrap_or_default();
            let fits: Vec<model::EntryId> = (1..=n.entries.len()).filter(|&d| open(d) >= amount).collect();
            let Some(&debt) = fits.iter().find(|&&d| open(d) == amount).or(fits.first()) else {
                return Err(format!("it pays {amount} {c} on {}, and no bill or invoice standing has that open: a payment is booked with `abo pay`, of the bill or invoice it pays", p.account));
            };
            let cost = (o.amount.commodity != *c).then(|| Amount { quantity: o.amount.quantity.abs(), commodity: o.amount.commodity.clone() });
            let op = Op::Pay { debt, date, amount, from: o.account.clone(), cost };
            Ok((crate::command::argv(&op, n), false))
        }
        _ => Ok((command(n, date, description, postings), false)),
    }
}

/// The command that books an entry typed: `abo bill` where its postings
/// read as a bill's, or a bill paid when it came (G-O13); else `abo post`.
/// Written out whole, as the log writes a command (MODEL.md §5.4).
pub fn command(m: &Books, date: model::Date, description: &str, postings: &[Posting]) -> Vec<String> {
    let payable = m.payable();
    let owed = |p: &Posting| p.amount.quantity < Decimal::ZERO && payable.as_deref().is_some_and(|a| a == p.account || m.base_of(&p.account) == a);
    let bill = postings.iter().any(owed) || matches!(m.paid_at_once(postings), Ok(Some(_)));
    let op = match bill {
        true => Op::Bill { date, description: description.to_string(), postings: postings.to_vec(), document: None, again: false, more: model::BillMore::default() },
        false => Op::Post { date, description: description.to_string(), postings: postings.to_vec(), link: model::Link::default(), document: None },
    };
    match bill {
        true => crate::command::bill(&op, postings, None, None, m),
        false => crate::command::argv(&op, m),
    }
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

/// What postings move, each account's own and its accounts' in a
/// commodity as one: by account and commodity, those that move nothing
/// left out.
fn moves<'a>(m: &Books, ps: impl Iterator<Item = &'a Posting>) -> BTreeMap<(String, String), Decimal> {
    let mut by: BTreeMap<(String, String), Decimal> = BTreeMap::new();
    for p in ps {
        *by.entry((m.base_of(&p.account).to_string(), p.amount.commodity.clone())).or_default() += p.amount.quantity;
    }
    by.retain(|_, q| !q.is_zero());
    by.values_mut().for_each(|q| *q = q.normalize());
    by
}

/// The entry of abo's that holds what `postings` move on `date` already:
/// one standing entry, or a bill and its payment of that day, as a bill
/// paid when it came is booked (G-O13); none of those `taken`, which hold
/// another entry typed already, one entry of abo's for one typed.
pub fn booked(m: &Books, date: model::Date, postings: &[Posting], taken: &BTreeSet<model::EntryId>) -> Option<model::EntryId> {
    let want = moves(m, postings.iter());
    let standing = m.standing();
    let on: Vec<model::EntryId> = (1..=m.entries.len()).filter(|&id| m.entries[id - 1].date == date && standing.get(id).copied().unwrap_or(false) && !taken.contains(&id)).collect();
    for &id in &on {
        let own = m.postings(id);
        if moves(m, own.iter()) == want {
            return Some(id);
        }
        // A bill with its payments of the day.
        if matches!(m.entries[id - 1].kind, model::Kind::Bill(..)) {
            let paid: Vec<Posting> = on.iter().filter(|&&p| matches!(&m.entries[p - 1].kind, model::Kind::Payment { of, .. } if *of == id)).flat_map(|&p| m.postings(p)).collect();
            if !paid.is_empty() && moves(m, own.iter().chain(&paid)) == want {
                return Some(id);
            }
        }
    }
    None
}
