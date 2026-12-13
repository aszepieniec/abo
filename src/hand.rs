//! The hand journal, `journal/hand.journal` (MODEL.md §2.11): the person's
//! own entries, typed and not yet booked. abo never writes it, commits it or
//! takes it out, and no journal includes it. abo reads it alone, as hledger
//! reads a journal, and says for each entry the command that books it, or
//! that abo's books hold it already. Nothing here is a problem of the books.

use crate::model::{self, Amount, Books, Op, Posting};
use rust_decimal::Decimal;
use std::collections::BTreeMap;
use std::path::Path;

/// An entry of the hand journal, and what abo says of it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Entry {
    /// The line its date line is at, from 1.
    pub line: usize,
    /// Its date and description, as hledger reads them.
    pub date: String,
    pub description: String,
    /// The command that books it, its words with `abo` left off: none where
    /// abo's books hold it already, or abo cannot book it as typed.
    pub command: Option<Vec<String>>,
    /// The entry of abo's that holds its date, accounts and amounts already.
    pub booked: Option<model::EntryId>,
    /// What abo says of it, in words: a line, with its place.
    pub said: String,
}

/// The hand journal's entries, as hledger reads it alone, each with what
/// abo says of it; none where there is no hand journal. What hledger cannot
/// read is said at its line.
pub fn read(root: &Path, m: &Books) -> Result<Vec<Entry>, String> {
    let path = root.join(crate::store::HAND);
    if !path.is_file() {
        return Ok(vec![]);
    }
    let o = crate::hledger().arg("--no-conf").arg("-f").arg(&path).args(["print", "-O", "json"]).output().map_err(|e| format!("{}: hledger cannot be run: {e}", crate::store::HAND))?;
    if !o.status.success() {
        return Err(crate::store::hledger_cannot(&String::from_utf8_lossy(&o.stderr)));
    }
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|e| format!("{}: {e}", crate::store::HAND))?;
    Ok(v.as_array().into_iter().flatten().map(|t| entry(m, t)).collect())
}

/// Transaction `t` of `hledger print -O json`, and what abo says of it.
fn entry(m: &Books, t: &serde_json::Value) -> Entry {
    let line = t["tsourcepos"][0]["sourceLine"].as_u64().unwrap_or(0) as usize;
    let date = t["tdate"].as_str().unwrap_or_default().to_string();
    let description = t["tdescription"].as_str().unwrap_or_default().to_string();
    let at = format!("{}:{line}: {date} {description}", crate::store::HAND);
    let mut e = Entry { line, date: date.clone(), description: description.clone(), command: None, booked: None, said: String::new() };
    let (day, postings) = match postings(t) {
        Ok(p) => p,
        Err(why) => {
            e.said = format!("{at}: abo cannot book it as typed: {why}");
            return e;
        }
    };
    if let Some(id) = booked(m, day, &postings) {
        e.booked = Some(id);
        e.said = format!("{at}: abo's books hold it already, as entry {id}: take it out of the hand journal");
        return e;
    }
    let argv = command(m, day, &description, &postings);
    e.said = format!("{at}: `{}` books it; then take it out of the hand journal", crate::command::shell(&argv.iter().map(String::as_str).collect::<Vec<_>>()));
    e.command = Some(argv);
    e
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
fn postings(t: &serde_json::Value) -> Result<(model::Date, Vec<Posting>), String> {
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
            let amount = json_amount(a).ok_or(format!("{account}: an amount abo cannot hold"))?;
            if amount.commodity.is_empty() {
                return Err(format!("{account}: {} names no commodity: write it with its commodity, such as {} EUR", amount.quantity, amount.quantity));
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
/// paid when it came is booked (G-O13).
pub fn booked(m: &Books, date: model::Date, postings: &[Posting]) -> Option<model::EntryId> {
    let want = moves(m, postings.iter());
    let standing = m.standing();
    let on: Vec<model::EntryId> = (1..=m.entries.len()).filter(|&id| m.entries[id - 1].date == date && standing.get(id).copied().unwrap_or(false)).collect();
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
