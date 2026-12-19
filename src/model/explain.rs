//! What is wrong, in words. `check` finds what breaks a rule, as data;
//! `said` writes each out, the one place that does: of books read, as they
//! are; of a change refused, of what it was given and of the books before
//! it, naming no entry that is not there yet. `explain` leaves out what only
//! follows from another fault it says.

use super::check::{commodity_ok, hash_ok, other_space, Broken, Fault, Subject, Violation, Whose};
use super::ops::Op;
use super::*;
use super::answer::hidden;

/// An entry as a person names it: an invoice or a credit note by its number,
/// a bill by its id and description, anything else by its id.
pub fn name(m: &Books, id: EntryId) -> String {
    match m.entry(id).map(|e| &e.kind) {
        Some(Kind::Debt(Debt::Issued { .. })) => format!("invoice {}", m.number_text(id).unwrap_or_default()),
        Some(Kind::Debt(Debt::Received(r))) => match r.side {
            Side::ToPay => format!("bill {id} ({})", m.entries[id - 1].description),
            Side::ToCollect => format!("invoice {} (written elsewhere, entry {id})", r.number),
        },
        Some(Kind::Reversal { paper: Some(Paper::Issued { .. }), .. }) => format!("credit note {}", m.number_text(id).unwrap_or_default()),
        Some(_) => format!("entry {id}"),
        None => format!("no entry has the id {id}"),
    }
}

/// `q` in `c`, to its places, with its commodity.
pub(super) fn amount(m: &Books, q: Decimal, c: &str) -> String {
    if round(q, m.places(c)) == q {
        format!("{} {c}", grouped(q, m.places(c), c, " "))
    } else {
        format!("{q} {c}")
    }
}

/// `a`, `a and b`, `a, b and c`.
pub(crate) fn and(v: &[String]) -> String {
    joined(v, "and")
}

pub(super) fn joined(v: &[String], word: &str) -> String {
    match v {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} {word} {last}", rest.join(", ")),
    }
}

/// Given text as it is printed: hidden characters would print as nothing,
/// or turn the line around, so each is shown as `?`.
pub(crate) fn shown(s: &str) -> String {
    s.chars().map(|c| if hidden(c) { '?' } else { c }).collect()
}


/// Why `id`, which does not stand, does not: what cancelled or reverted it.
pub(crate) fn gone(m: &Books, id: EntryId) -> String {
    match (m.reversed_by(id, &m.standing()), &m.entries[id - 1].kind) {
        (Some(r), Kind::Debt(Debt::Issued { .. })) => format!("{} is cancelled by {}", name(m, id), name(m, r)),
        (Some(r), _) => format!("{} is reverted by {}", name(m, id), name(m, r)),
        (None, _) => format!("{} does not stand", name(m, id)),
    }
}

/// What `kind` is called in a sentence about what pays or reverts it.
fn called(m: &Books, id: EntryId) -> &'static str {
    match m.entry(id).map(|e| &e.kind) {
        Some(Kind::Debt(d)) if d.side() == Side::ToPay => "bill",
        Some(Kind::Debt(_)) => "invoice",
        _ => "entry",
    }
}

/// What uses an account, as a sentence's end: why it cannot be removed.
fn uses_account(m: &Books, a: &str) -> Vec<String> {
    let mut v = vec![];
    if m.all_postings().iter().any(|(_, _, p)| p.account == a) {
        v.push("entries post to it".to_string());
    }
    if m.statements.keys().any(|k| k.0 == a) {
        v.push("a statement is recorded for it".to_string());
    }
    let c = &m.config;
    if c.invoice.receivable == a {
        v.push("the company's settings name it the receivable".to_string());
    }
    if c.invoice.income == a {
        v.push("the company's settings name it the income invoices are booked to".to_string());
    }
    if c.bill.payable.as_deref() == Some(a) {
        v.push("the company's settings name it the payable".to_string());
    }
    if m.vat_accounts().iter().any(|x| *x == a) {
        v.push("the company's settings name it a VAT account".to_string());
    }
    for (id, _) in c.payment.iter().filter(|(_, o)| o.account == a) {
        v.push(format!("the payment option {id} names it"));
    }
    v
}

fn uses_commodity(m: &Books, c: &str) -> Vec<String> {
    let mut v = vec![];
    if m.all_postings().iter().any(|(_, _, p)| p.amount.commodity == c || p.cost.as_ref().is_some_and(|x| x.commodity == c)) {
        v.push("entries post amounts in it".to_string());
    }
    if m.entries.iter().any(|e| match &e.kind {
        Kind::Debt(Debt::Issued { content, .. }) => content.commodity == c || content.home.as_ref().is_some_and(|h| h.price.commodity == c),
        _ => false,
    }) {
        v.push("an invoice is in it".to_string());
    }
    if m.prices.keys().any(|k| k.0 == c) {
        v.push("a price is of it".to_string());
    }
    if m.prices.values().any(|p| p.commodity == c) {
        v.push("a price is in it".to_string());
    }
    if m.statements.keys().any(|k| k.1 == c) {
        v.push("a statement is in it".to_string());
    }
    if m.config.company.currency == c {
        v.push("it is the company's currency".to_string());
    }
    v
}

/// What is wrong with an account's name, as I-A0 has it.
pub(super) fn account_problem(a: &str) -> String {
    let first = a.split(':').next().unwrap_or_default();
    if a.is_empty() {
        "an account needs a name".into()
    } else if let Some(c) = a.chars().find(|c| hidden(*c)) {
        format!("an account's name cannot hold U+{:04X}, a hidden character", c as u32)
    } else if a.split(':').any(str::is_empty) {
        format!("{a} has an empty segment, at an end or between two colons")
    } else if !super::check::account_canonical(a) {
        format!("{a}: each part of an account's name is a capital letter or a digit, then letters, digits and dashes: {}", super::check::canonical_account(a))
    } else if let Some(c) = CLASSES.iter().find(|c| c.eq_ignore_ascii_case(first)) {
        format!("{a} begins with {first}; the class is written {c}")
    } else {
        format!("{a} does not begin with a class: {}", joined(&CLASSES.map(String::from), "or"))
    }
}

/// What is wrong with a commodity of `p` places, as I-K0 has it.
pub(super) fn commodity_problem(c: &str, p: u32) -> String {
    if c.is_empty() {
        "a commodity needs a code".into()
    } else if !commodity_ok(c) && commodity_ok(&c.to_uppercase()) {
        format!("{} is not written in capitals: write {}", shown(c), c.to_uppercase())
    } else if !commodity_ok(c) {
        format!("{} is not three or more capital letters, A to Z, nor a currency's sign such as $ or €", shown(c))
    } else {
        format!("{p} places are more than a commodity has: BTC's 8 are the most")
    }
}

/// What is wrong with a posting's cost, as I-E2 has it.
pub(super) fn cost_problem(m: &Books, p: &Posting) -> String {
    let Some(c) = &p.cost else { return String::new() };
    let (a, cost) = (amount(m, p.amount.quantity, &p.amount.commodity), amount(m, c.quantity, &c.commodity));
    if c.commodity == p.amount.commodity {
        format!("{}: the cost {cost} is in the amount's own commodity; give it in another", p.account)
    } else if p.amount.quantity.is_zero() || c.quantity.is_zero() {
        format!("{}: {a} at a cost of {cost}: neither can be nought; what was got for nothing has income beside it, at what it is worth", p.account)
    } else {
        format!("{}: {a} at a cost of {cost}: the two have opposite signs", p.account)
    }
}

/// Why a debt takes no exchange posting (N16): the costs as totals, for the
/// rest to come to nought, or else to leave it out.
pub(super) fn exchange_problem(m: &Books, op: &Op, named: &[Account]) -> Violation {
    let what = if matches!(op, Op::Bill { .. }) { "a bill" } else { "an invoice" };
    let none = format!("{what} moves no money when it is booked, and takes no exchange gain or loss, which {} books", and(named));
    let left = leftover(m, op);
    Violation {
        code: "N16",
        what: match left.as_ref().filter(|l| l.totals) {
            Some(l) => format!("{none}; {}", l.cost()),
            None => format!("{none}: leave it out; an exchange difference arises when it is paid, and its payment books it"),
        },
        of: left.map(|l| Subject::Written(l.postings)).unwrap_or_default(),
    }
}

/// What is wrong with a description, as I-E0 has it.
pub(super) fn description_problem(d: &str) -> String {
    let first = d.chars().next().unwrap_or(' ');
    if d.is_empty() {
        "a description is needed".into()
    } else if let Some(c) = d.chars().find(|c| hidden(*c)) {
        format!("a description cannot hold U+{:04X}, a hidden character", c as u32)
    } else if d.contains(';') {
        "a description cannot hold ';'".into()
    } else if first == ' ' || other_space(first) {
        "a description cannot begin with a space".into()
    } else if matches!(first, '!' | '(' | '*') {
        format!("a description cannot begin with '{first}'")
    } else if d.ends_with(|c: char| c == ' ' || other_space(c)) {
        "a description cannot end with a space".into()
    } else {
        "the description cannot be written on the entry's date line".into()
    }
}

/// The postings an operation was given, if it was given any.
fn given_postings(op: &Op) -> Option<&[Posting]> {
    match op {
        Op::Post { postings, .. } | Op::Bill { postings, .. } | Op::External { postings, .. } => Some(postings),
        _ => None,
    }
}


fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|w| w.to_string()).collect()
}

/// The payable set, declared first where no liability is there to be it.
fn payable_set(m: &Books) -> Subject {
    let a = m.payable_usual();
    let declare = a.is_none().then(|| words(&["account", "add", &m.payable_to_declare()]));
    let set = words(&["config", "set", "bill.payable", &a.unwrap_or_else(|| m.payable_to_declare().into())]);
    Subject::First(declare.into_iter().chain([set]).collect())
}

/// The commands that do what `op` was meant to, or let it be done, where it
/// cannot be made as asked: each is tried before it is offered.
pub(super) fn meant(m: &Books, op: &Op) -> Subject {
    let Op::AccountMove { from, to, date } = op else { return Subject::None };
    let step = |from: &str, to: &str| crate::command::argv(&Op::AccountMove { from: from.into(), to: to.into(), date: *date }, m);
    // Moved before, and holding a balance again: there it goes.
    if let Some(went) = m.moved_to(from) {
        return Subject::Do(vec![step(from, &went)]);
    }
    let under = |a: &str| a.strip_prefix(from.as_str()).is_some_and(|r| r.starts_with(':'));
    let again = m.balances().into_iter().filter(|((a, _), q)| !q.is_zero() && under(a)).map(|((a, _), _)| m.base_of(&a).to_string()).find_map(|a| m.moved_to(&a).map(|w| (a, w)));
    if let Some((a, went)) = again {
        return Subject::First(vec![step(&a, &went)]);
    }
    // Each account next under it, by itself.
    let next: std::collections::BTreeSet<&str> = m.accounts.iter().filter(|a| under(a) && !m.moved.contains_key(*a)).map(|a| a[from.len() + 1..].split(':').next().unwrap_or_default()).collect();
    if next.is_empty() {
        return Subject::None;
    }
    let declare = (!m.accounts.contains(to)).then(|| words(&["account", "add", to]));
    Subject::Do(declare.into_iter().chain(next.iter().map(|x| step(&format!("{from}:{x}"), &format!("{to}:{x}")))).collect())
}

/// The faults `op` would bring to the books `m`, which it would make `n`,
/// and the conditions on a change it fails, said of it.
pub(super) fn explain(m: &Books, op: &Op, n: &Books, new: Vec<Broken>, conditions: Vec<Violation>) -> Vec<Violation> {
    let mut codes: Vec<&'static str> = vec![];
    for code in new.iter().map(|b| b.code).chain(conditions.iter().map(|x| x.code)) {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    let all = codes.clone();
    let has = |c: &str| all.contains(&c);
    let pay = matches!(op, Op::Pay { .. } | Op::WriteOff { .. });
    let paid_nothing = matches!(op, Op::Pay { amount, .. } if *amount <= Decimal::ZERO);
    // Crediting what is no invoice: all else follows from that.
    let no_invoice = matches!(op, Op::Credit { invoice, .. } if !m.entry(*invoice).is_some_and(|e| e.kind.issued().is_some())) && has("I-I1");
    let removal = matches!(op, Op::AccountRemove(_) | Op::CommodityRemove(_)) && has("I-A1");
    // What only follows from another kept: removing what is in use breaks
    // everything that used it; an undeclared commodity has no places; a
    // date refused as closed is not also out of order; a bill that is no
    // debt, or a payment from no money account, is not also on the wrong
    // account; a payment of nothing at a cost has the wrong sign.
    codes.retain(|c| {
        !match *c {
            _ if removal => *c != "I-A1",
            _ if no_invoice => !["I-I1", "I-D1", "N1", "N2"].contains(c),
            "I-K1" => has("I-A1"),
            // A name not so written: N13 says it, and how it is.
            "I-A0" => has("N13"),
            // The account an invoice or bill declares for a commodity not declared.
            "N13" => has("I-A1") && matches!(op, Op::Invoice { .. } | Op::Bill { .. } | Op::External { .. }),
            "I-E3" => has("N2"),
            // An invoice with no price: said once, as the invoice's.
            "N14" => has("I-E4"),
            "I-I2" => has("N2") || has("I-E3"),
            "I-P2" => matches!(op, Op::Invoice { .. }) && has("I-I1"),
            "I-P3" => has("N4") || has("I-B2") || has("I-A1") || has("N16"),
            // An exchange loss on an external invoice is a second debit:
            // N16 says what is amiss.
            "I-I5" if has("N16") => true,
            // A posting misnamed, or a sign or cost missing: once put right,
            // the bill may well credit what it should (a bill paid when it
            // came, say), so that is said first, and alone.
            "I-B2" => has("I-A0") || has("I-A1") || has("I-A2") || (has("I-E1") && given_postings(op).is_some_and(|ps| slip(m, ps).is_some())),
            "I-P1" => (!pay && has("I-R3")) || (has("N4") && !paid_nothing),
            "I-R3" => pay && has("I-P1"),
            "I-E2" => (pay && has("I-P1")) || (matches!(op, Op::Invoice { .. }) && has("I-I1")),
            "I-E0" | "I-E1" => matches!(op, Op::Invoice { .. }) && has("I-I1"),
            // An invoice in a commodity not declared has no price to be booked at.
            "I-E4" => matches!(op, Op::Invoice { .. }) && has("I-A1"),
            // Booked in a commodity not declared, or with no price: that first.
            "N12" => has("I-A1") || has("I-E4") || (matches!(op, Op::AccountMove { .. }) && has("I-A3")),
            // A posting in another commodity to an account named after one:
            // N12 says it, and where to post it instead.
            // Moved into an account named after another commodity: I-A3 says it.
            "I-A3" => has("N12") && !matches!(op, Op::AccountMove { .. }),
            // An account moved or a commodity taken out, leaving one named
            // after a commodity amiss: I-A3 says how.
            "I-A2" if has("I-A3") => true,
            // A customer named by a partner that is not there: that is said.
            "I-I1" => matches!(op, Op::Invoice { .. }) && has("I-T2") && new.iter().any(|b| matches!(&b.fault, Fault::Of(_, _, Subject::Field("customer")))),
            // A version over what is issued: N10 says why.
            "I-T4" => matches!(op, Op::Amend { .. }) && has("N10"),
            _ => false,
        }
    });
    // Each follows from another: none is left out.
    if codes.is_empty() {
        codes = all.clone();
    }
    let mut out: Vec<Violation> = vec![];
    for code in codes {
        let these = new.iter().filter(|b| b.code == code);
        let mut said: Vec<Violation> = match code {
            "I-P3" => on_debts(m, op, n, &these.collect::<Vec<_>>()),
            _ => these.flat_map(|b| self::said(n, Some((m, op)), b)).collect(),
        };
        said.extend(conditions.iter().filter(|x| x.code == code).cloned());
        for x in said {
            if !out.contains(&x) {
                out.push(x);
            }
        }
    }
    out
}

/// Entries on accounts debts are on, said by account: books may hold many
/// on the one a first debt would be on.
fn on_debts(m: &Books, op: &Op, n: &Books, these: &[&Broken]) -> Vec<Violation> {
    let next = m.entries.len() + 1;
    let mut v = vec![];
    let mut by: BTreeMap<&Account, Vec<EntryId>> = BTreeMap::new();
    for b in these {
        match &b.fault {
            Fault::OnDebts(id, accounts) if *id < next => accounts.iter().for_each(|a| by.entry(a).or_default().push(*id)),
            _ => v.extend(said(n, Some((m, op)), b)),
        }
    }
    let standing = m.standing();
    for (a, ids) in by {
        let names: Vec<String> = ids.iter().map(|id| name(m, *id)).collect();
        let post = match &names[..] {
            [one] => format!("{one} posts"),
            [a, b, rest @ ..] if rest.len() > 1 => format!("{a}, {b} and {} more post", rest.len()),
            all => format!("{} post", and(all)),
        };
        // A first debt on it; or an entry made to stand, or a setting.
        let first = !(1..next).any(|d| standing[d] && m.debt(d).is_some_and(|d| d.account == *a)) && n.entries.len() >= next && n.debt(next).is_some_and(|d| d.account == *a);
        v.push(Violation::new("I-P3", match first {
            true => format!("{post} to {a}, so no debt can be on it"),
            false => format!("{post} to {a}, an account debts are on: what is owed is booked as a bill or an invoice"),
        }));
    }
    v
}

/// `b`, in words, and what it is of: said of the books `n` as they are; or,
/// with the books before it and the operation, of a change refused, which
/// would make them `n`.
pub(super) fn said(n: &Books, change: Option<(&Books, &Op)>, b: &Broken) -> Vec<Violation> {
    let code = b.code;
    let one = |what: String, of: Subject| vec![Violation { code, what, of }];
    let m = change.map_or(n, |(m, _)| m);
    let op = change.map(|(_, op)| op);
    let is_new = |id: EntryId| id > m.entries.len();
    let who = |id: EntryId| match n.entry(id).map(|e| &e.kind) {
        _ if !is_new(id) => name(n, id),
        Some(Kind::Debt(d)) if d.side() == Side::ToPay => "this bill".to_string(),
        Some(Kind::Debt(_)) => "this invoice".into(),
        Some(Kind::Reversal { paper: Some(Paper::Issued { .. }), .. }) => "this credit note".into(),
        Some(Kind::Reversal { .. }) => "this reversal".into(),
        _ => "this entry".into(),
    };
    // Of an entry the books hold, whose it is first.
    let of = |id: EntryId, what: String| if is_new(id) { what } else { format!("{}: {what}", who(id)) };
    let posting = |r: &PostingRef| n.postings(r.entry).get(r.n - 1).cloned().unwrap_or_else(|| Posting::new("", Decimal::ZERO, ""));
    // What is taken out is in use, by what each fault is of.
    match op {
        Some(Op::AccountRemove(a)) if code == "I-A1" => {
            let by = uses_account(m, a);
            if !by.is_empty() {
                let posted = m.all_postings().iter().any(|(_, _, p)| p.account == *a);
                return one(format!("{a} cannot be removed: {}", and(&by)), if posted { Subject::InUse(a.clone()) } else { Subject::None });
            }
        }
        Some(Op::CommodityRemove(c)) if code == "I-A1" => {
            let by = uses_commodity(m, c);
            if !by.is_empty() {
                return one(format!("{c} cannot be removed: {}", and(&by)), Subject::None);
            }
        }
        Some(Op::PartnerRemove { id }) if code == "I-T2" => return one(named_by("partner", "a", "them", id, &naming_partner(m, id)), Subject::None),
        Some(Op::AgreementRemove { id }) if code == "I-T2" => return one(named_by("agreement", "an", "it", id, &naming_agreement(m, id)), Subject::None),
        _ => {}
    }
    match &b.fault {
        // Once it is a commodity, what was an account's name is its own.
        Fault::Said(what, of) => match op {
            Some(Op::CommodityAdd(c, _)) if code == "I-A3" => one(format!("{c} cannot be declared: once {c} is a commodity, {what}"), of.clone()),
            _ => one(what.clone(), of.clone()),
        },
        Fault::Of(whose, what, subject) => {
            let (new, name, at) = match whose {
                Whose::Entry(id) => (is_new(*id), who(*id), Subject::Entry(*id)),
                Whose::Document(h) => (m.documents.get(h) != n.documents.get(h), n.documents.get(h).map(|d| d.path(h)).unwrap_or_default(), Subject::None),
                Whose::Comment(id) => (!m.comments.contains_key(id), format!("comment {id}"), Subject::None),
                Whose::Price(c, d) => (!m.prices.contains_key(&(c.clone(), *d)), format!("{c} on {d}"), Subject::None),
                Whose::Statement(a, c, d) => (!m.statements.contains_key(&(a.clone(), c.clone(), *d)), format!("the statement of {} on {d}", n.statement_of(a, c)), Subject::Statement(a.clone(), *d)),
            };
            match (new && change.is_some(), op) {
                (false, _) => one(format!("{name}: {what}"), at),
                // At the rate nobody gave.
                (true, Some(Op::Invoice { rate: None, more, .. })) if *subject == Subject::Field("reason") => match m.untaxed(&more.customer_tax_id) {
                    Some(why) => one(format!("the rate defaulted to 0%, as {why}: say why no VAT is charged, or give a rate"), Subject::Field("default rate")),
                    None => one(what.clone(), subject.clone()),
                },
                (true, _) => one(what.clone(), subject.clone()),
            }
        }
        Fault::AccountNotDeclared(a) => match op {
            None => one(format!("{a} is not declared, and is in use: posted to, recorded or named in abo.toml"), Subject::Account(a.clone())),
            Some(op) => one(not_declared(m, op, a), undeclared(m, a)),
        },
        Fault::CommodityNotDeclared(c) => one(
            match op {
                None => format!("{c} is not declared, and is in use"),
                Some(_) => format!("the commodity {} is not declared", shown(c)),
            },
            Subject::Commodity(c.clone()),
        ),
        Fault::InUseAbove(p) => match op {
            None => one(format!("{p} is in use (posted to, recorded or named in abo.toml), and has accounts under it"), Subject::Account(p.clone())),
            Some(op) => {
                let uses = uses_account(m, p);
                // Of splitting an account, only where an account is declared;
                // one that debts are owed on per commodity is split by none.
                let of = match op {
                    Op::AccountAdd(_) if *p == m.config.invoice.receivable || m.payable().as_ref() == Some(p) => Subject::None,
                    // Only an option names it, which may name another.
                    Op::AccountAdd(_) if uses.len() == m.config.payment.values().filter(|o| o.account == *p).count() => Subject::Field("payment option"),
                    Op::AccountAdd(_) => Subject::Account(p.clone()),
                    _ => Subject::None,
                };
                one(in_use_above(m, op, p, &uses), of)
            }
        },
        Fault::NamedAfter { entry, account, named, posted } => {
            let alone = format!("{account}, named after {named}, holds {named} alone");
            one(
                match op {
                    Some(Op::AccountMove { from, .. }) if is_new(*entry) => format!("{alone}, and {from}, moved to it, holds {posted}"),
                    Some(Op::CommodityAdd(c, _)) => format!("{c} cannot be declared: {alone} once {c} is a commodity, and it holds {posted}"),
                    _ => format!("{alone}; {} posts {posted} to it", who(*entry)),
                },
                Subject::Entry(*entry),
            )
        }
        // Said of the account taken out, or declared under, that a mark names.
        Fault::Moved(x, to, why) => one(
            match op {
                Some(Op::AccountRemove(a)) if a == to => format!("{a} cannot be removed: {x} was moved to it, and says so"),
                Some(Op::AccountAdd(a)) if a.strip_prefix(to.as_str()).is_some_and(|r| r.starts_with(':')) => format!("{a} cannot be declared under {to}: {x} was moved to {to}, which takes its postings"),
                _ => why.clone(),
            },
            Subject::Mark(x.clone()),
        ),
        Fault::Places(r, a, cost) => {
            let what = match op {
                _ if *cost => "the cost ",
                Some(Op::Pay { cost: Some(_), .. }) if is_new(r.entry) && r.n == 2 => "what was paid, ",
                _ => "",
            };
            one(of(r.entry, format!("{what}{} {} has more than 8 places", a.quantity.abs(), a.commodity)), Subject::Entry(r.entry))
        }
        Fault::Cost(PostingRef { entry, .. }) | Fault::PaidNothing(entry) => one(
            of(*entry, match (&b.fault, op) {
                (_, Some(Op::Pay { debt, cost: Some(c), .. })) if is_new(*entry) => match m.debt(*debt) {
                    Some(d) if d.owed.commodity == c.commodity => format!("{} is in {}; a payment in {} has no cost", name(m, *debt), c.commodity, c.commodity),
                    _ => format!("what was paid, {}, must be above nought", amount(m, c.quantity, &c.commodity)),
                },
                (Fault::Cost(r), _) => cost_problem(n, &posting(r)),
                _ => "what was paid is nought".into(),
            }),
            Subject::Entry(*entry),
        ),
        Fault::Unbalanced(id, off) => match op.filter(|_| is_new(*id)).and_then(|op| unbalanced(m, op)) {
            Some((what, of)) => one(what, of),
            None => one(format!("{} does not balance: its postings sum to {off}, not nought", who(*id)), Subject::Entry(*id)),
        },
        Fault::NotInHome(r) => {
            let home = &n.config.company.currency;
            match op {
                // Booked at no price: it has none.
                Some(Op::Invoice { commodity, date, .. }) if is_new(r.entry) && n.price(commodity, *date).is_none() => one(
                    format!("no price of {commodity} in {home} on or before {date}{}: an invoice in {commodity} is booked in {home}, at the latest price on or before its date", match m.unpriced_in(commodity, *date) {
                        c if c == *commodity => String::new(),
                        c => format!(", nor of {c}, which it is priced in"),
                    }),
                    Subject::Commodity(commodity.clone()),
                ),
                _ => {
                    let p = posting(r);
                    one(format!("{} posts {} to {}; an invoice's income and VAT are in the company's currency, {home}", who(r.entry), amount(n, p.amount.quantity, &p.amount.commodity), p.account), Subject::Entry(r.entry))
                }
            }
        }
        Fault::NamesLater(id, to) => {
            let (what, does) = match n.entry(*id).map(|e| &e.kind) {
                Some(Kind::Payment { .. }) if n.writes_off(*id) => ("a write-off", "writes off"),
                Some(Kind::Payment { .. }) => ("a payment", "pays"),
                Some(Kind::Reversal { paper: Some(Paper::Issued { .. }), .. }) => ("a credit note", "cancels"),
                _ => ("a reversal", "reverts"),
            };
            let what = match n.entry(*to).filter(|e| *to < *id && !matches!(e.kind, Kind::Gone)) {
                Some(e) => of(*id, format!("{what} cannot be dated before the {} it {does} ({})", called(n, *to), e.date)),
                None => format!("{} names {to}, which is no entry before it", who(*id)),
            };
            one(what, Subject::Entry(*id))
        }
        Fault::SamePath(path) => one(format!("{} filed as {path}", if op.is_some() { "another document is" } else { "two documents are" }), Subject::None),
        Fault::TwoDocuments(id, first) => {
            let there = m.document_of(*id).map(|(h, d)| d.path(h)).filter(|_| change.is_some());
            one(format!("{} has a document already: {}", who(*id), there.unwrap_or(first.clone())), Subject::None)
        }
        Fault::NotOneLiability(id) => match op.filter(|_| is_new(*id)) {
            Some(op) => one(no_debt(m, op), if m.payable().is_none() { payable_set(m) } else { Subject::None }),
            None => one(format!("{} credits not exactly one liability account", who(*id)), Subject::Entry(*id)),
        },
        Fault::BeforeNumbered(id, last) => one(of(*id, format!("{} is dated {}; this one cannot be dated earlier", name(n, *last), n.entries[*last - 1].date)), Subject::Entry(*id)),
        Fault::SameNumber(id, other) => one(of(*id, format!("{} is numbered so already", name(n, *other))), Subject::Entry(*id)),
        Fault::Takes(id, other, (y, k)) => one(of(*id, format!("{} has number {k} of {y} already: a number printed by an invoice written elsewhere is no other's", name(n, *other))), Subject::Entry(*id)),
        Fault::TakesNothing(id, debt) => {
            let standing = m.standing();
            let settled = match op {
                Some(Op::Pay { amount, .. }) => !amount.is_sign_negative() && m.open(*debt, &standing).is_zero(),
                _ => false,
            };
            one(
                match settled {
                    true => format!("{} is {} already: nothing is open on it", name(m, *debt), m.status(*debt, &standing).map_or("settled", |s| s.word())),
                    false => of(*id, "the amount must be above nought".into()),
                },
                Subject::Entry(*id),
            )
        }
        Fault::PaysNone(id, debt) => one(
            match n.standing().get(*debt) {
                Some(false) if is_new(*id) => gone(n, *debt),
                Some(false) => format!("{} pays {}, and {}", who(*id), name(n, *debt), gone(n, *debt)),
                _ => format!("{} pays {debt}, which is neither a bill nor an invoice", who(*id)),
            },
            Subject::Entry(*id),
        ),
        Fault::Overpaid(debt) => {
            let Some(d) = n.debt(*debt) else { return vec![] };
            let c = &d.owed.commodity;
            let open = m.open(*debt, &m.standing());
            one(
                match op {
                    Some(Op::Pay { debt: x, .. }) if x == debt && open <= Decimal::ZERO => format!("{} is settled", name(m, *debt)),
                    Some(Op::Pay { debt: x, .. }) if x == debt => format!("only {} is open on {}", amount(m, open, c), name(m, *debt)),
                    _ => format!("{} {} {}, more than the {} it owes", who(*debt), if op.is_some() { "would be paid" } else { "is paid" }, amount(n, n.paid(*debt, &n.standing()), c), amount(n, d.owed.quantity, c)),
                },
                Subject::Entry(*debt),
            )
        }
        Fault::OnDebts(id, accounts) => {
            let own = n.debt(*id).map(|d| d.account);
            accounts
                .iter()
                .flat_map(|a| {
                    let what = match op {
                        Some(Op::WriteOff { .. }) if is_new(*id) => format!("{a} is an account bills and invoices owe on; write off to another, an expense or income"),
                        _ if own.as_ref() == Some(a) => of(*id, format!("{a} is this debt's own account; the entry posts to it once")),
                        _ => of(*id, format!("{a} is an account bills and invoices owe on: only they and their payments post to it")),
                    };
                    one(what, Subject::Entry(*id))
                })
                .collect()
        }
        // Cancelled already, what cancels it says so; paid, what is to be
        // reverted first is said as well (I-R3).
        Fault::RevertsIssued(id, to) => {
            let issued = n.entry(*to).is_some_and(|e| e.kind.issued().is_some());
            if change.is_some() && is_new(*id) && issued && !m.standing()[*to] {
                return vec![];
            }
            let credit = Subject::Do(vec![words(&["credit", &n.number_text(*to).unwrap_or_default()])]);
            let what = if issued { "an invoice is cancelled by a credit note" } else { "a credit note stands" };
            one(of(*id, format!("{} cannot be reverted: {what}", name(n, *to))), if issued && is_new(*id) { credit } else { Subject::None })
        }
        Fault::ReversedTwice(to, by) => {
            let verb = if n.entries[*to - 1].kind.issued().is_some() { "cancelled" } else { "reverted" };
            let target = match op {
                Some(Op::Revert { entry, .. }) => Some(*entry),
                Some(Op::Credit { invoice, .. }) => Some(*invoice),
                _ => None,
            };
            one(
                match m.reversed_by(*to, &m.standing()) {
                    Some(r) if target == Some(*to) => format!("{} is already {verb} by {}", name(m, *to), name(m, r)),
                    _ => format!("{} {} {verb} by both {}", name(n, *to), if op.is_some() { "would be" } else { "is" }, and(&by.iter().map(|r| who(*r)).collect::<Vec<_>>())),
                },
                Subject::None,
            )
        }
        Fault::ReversedNamed(to, by) => {
            // What the change reverses itself; else what it makes stand.
            let reverses = n.entries.last().filter(|_| n.entries.len() > m.entries.len()).and_then(|e| e.kind.reverses()) == Some(*to);
            if reverses {
                let (s, them) = if by.len() > 1 { ("entries", "the payments") } else { ("entry", "the payment") };
                return one(format!("{} is paid by {s} {}; revert {them} first", name(m, *to), and(&by.iter().map(|id| id.to_string()).collect::<Vec<_>>())), Subject::None);
            }
            by.iter().filter(|id| !is_new(**id)).flat_map(|id| one(format!("{} {}, paying {}, and {}", name(n, *id), if op.is_some() { "would stand again" } else { "stands" }, name(n, *to), gone(n, *to)), Subject::None)).collect()
        }
        Fault::ClearsNone((a, c, d), r) => one(format!("{}.{} is not a posting to {} dated on or before {d}", r.entry, r.n, n.statement_of(a, c)), Subject::Statement(a.clone(), *d)),
        Fault::ClearedTwice(both, r) => {
            // The one there before, where one is new.
            let (a, c, d) = both.iter().find(|k| change.is_some() && m.statements.contains_key(k)).unwrap_or(&both[0]);
            let what = format!("{}.{} is cleared already, by the statement of {} on {d}", r.entry, r.n, n.statement_of(a, c));
            let last = &both[1];
            one(if change.is_some() { what } else { format!("the statement of {} on {}: {what}", n.statement_of(&last.0, &last.1), last.2) }, Subject::Statement(last.0.clone(), last.2))
        }
        Fault::Sum(key, sum) => {
            let (a, c, d) = key;
            let (balance, sum) = (amount(n, n.statements[key].balance, c), amount(n, *sum, c));
            one(
                match op {
                    Some(_) if !m.statements.contains_key(key) => format!("what this clears, with what earlier ones cleared, sums to {sum}, not {balance}"),
                    _ => format!("the statement of {} on {d} says {balance}; what it and those before it clear{} sums to {sum}", n.statement_of(a, c), if op.is_some() { ", with this one," } else { "" }),
                },
                Subject::Statement(a.clone(), *d),
            )
        }
        Fault::NamesNone(id, what, x) => one(format!("{} names {what} {}, and there is none", who(*id), shown(x)), Subject::Entry(*id)),
        Fault::NoParty(id, a, to) => {
            let parties = n.agreements.get(a).map(|x| x.parties.join(", ")).unwrap_or_default();
            let plain = matches!(n.entry(*id).map(|e| &e.kind), Some(Kind::Plain(..)));
            one(
                match to {
                    None => format!("{} is issued under agreement {a}, and to no partner; it is to one of its parties", who(*id)),
                    Some(p) if plain => format!("{} is about agreement {a} and partner {p}, who is not a party to it: {parties}", who(*id)),
                    Some(p) => format!("{} is issued under agreement {a}, to {p}, who is not a party to it: {parties}", who(*id)),
                },
                Subject::Entry(*id),
            )
        }
    }
}

/// Why a partner or an agreement is not removed: what names it.
fn named_by(what: &str, a: &str, them: &str, id: &str, by: &[String]) -> String {
    format!("{} {} {what} {id}; {a} {what} is removed only while nothing names {them}", and(by), if by.len() > 1 { "name" } else { "names" })
}

/// A slip that leaves postings unbalanced, the one posting it is on.
enum Slip<'a> {
    /// A sign left off or turned: the posting that is half of all they sum to.
    Sign(&'a Posting),
    /// An amount in another commodity than the company's, without its cost.
    Cost(&'a Posting),
}

/// What `ps` come to in each commodity, each at its cost where it has one.
fn come_to(ps: &[Posting]) -> BTreeMap<&str, Decimal> {
    let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
    for p in ps {
        let a = p.cost.as_ref().unwrap_or(&p.amount);
        let s = sums.entry(&a.commodity).or_default();
        *s = s.checked_add(a.quantity).unwrap_or(*s);
    }
    sums
}

impl Leftover {
    fn quoted(&self) -> Vec<String> {
        self.postings.iter().map(|p| format!("'{p}'")).collect()
    }

    fn cost(&self) -> String {
        let cost = match self.postings.len() {
            1 => "its cost is the total its other side states",
            _ => "its costs sum to what its other side states, each worked out to its commodity's places, the last taking the rest",
        };
        format!("{cost}, written after @@: {}", and(&self.quoted()))
    }
}

/// What the postings `op` was given leave over, if that is less than a
/// smallest unit in each commodity. A bill or an invoice moves no money when
/// it is booked, and takes no exchange posting: one given is left out, and
/// the rest are to come to nought.
fn leftover(m: &Books, op: &Op) -> Option<Leftover> {
    let moves_none = matches!(op, Op::Bill { .. } | Op::External { .. });
    let ps: Vec<Posting> = given_postings(op)?.iter().filter(|p| !moves_none || !super::ops::exchange(m, &p.account)).cloned().collect();
    let sums: BTreeMap<&str, Decimal> = come_to(&ps).into_iter().filter(|(_, s)| !s.is_zero()).collect();
    let unit = |c: &str| Decimal::new(1, m.places(c));
    let small: Vec<(&str, Decimal)> = sums.iter().filter(|(c, s)| m.commodities.contains_key(**c) && s.abs() < unit(c)).map(|(c, s)| (*c, *s)).collect();
    if small.is_empty() {
        return None;
    }
    let off = sums.iter().map(|(c, s)| amount(m, *s, c)).collect();
    let units = small.iter().map(|(c, _)| format!("{} {c}", unit(c))).collect();
    // Nor is a posting offered that has more places than a figure takes
    // (I-K1), nor one beside a cost that has: the cost is written as the
    // total it came to.
    let fits = |q: Decimal| round(q, 8) == q;
    let long = !sums.values().all(|s| fits(*s)) || ps.iter().filter_map(|p| p.cost.as_ref()).any(|k| !fits(k.quantity));
    if (moves_none || long) && small.len() == sums.len() {
        // The debt's own posting at a cost, an external invoice's debit or a
        // bill's credit to a liability; else those at a cost, each worked
        // out to the commodity's places, the last taking the rest.
        let debt = |p: &Posting| match op {
            Op::External { .. } => p.amount.quantity > Decimal::ZERO,
            _ => class(&p.account) == "Liabilities" && p.amount.quantity < Decimal::ZERO,
        };
        let shown = |p: &Posting, cost: Decimal, c: &str| format!("{} {} {} @@ {} {c}", p.account, padded(p.amount.quantity, m.places(&p.amount.commodity)), p.amount.commodity, padded(cost.abs(), m.places(c)));
        let cost = |p: &Posting| p.cost.as_ref().map_or(Decimal::ZERO, |k| k.quantity);
        let mut postings = vec![];
        let written = sums.iter().all(|(c, s)| {
            let costed: Vec<&Posting> = ps.iter().filter(|p| p.cost.as_ref().is_some_and(|k| k.commodity == *c)).collect();
            if let Some(p) = costed.iter().find(|p| debt(p)) {
                postings.push(shown(p, cost(p) - s, c));
                return true;
            }
            let Some((last, rest)) = costed.split_last() else { return false };
            let mut left = cost(last) - s;
            for p in rest {
                let k = round(cost(p), m.places(c));
                left += cost(p) - k;
                postings.push(shown(p, k, c));
            }
            postings.push(shown(last, left, c));
            true
        });
        if written {
            return Some(Leftover { off, units, postings, totals: true });
        }
    }
    let postings = small.iter().map(|(c, s)| format!("{} {} {c}", if s.is_sign_negative() { super::ops::EXCHANGE_LOSSES } else { super::ops::EXCHANGE_GAINS }, (-*s).normalize())).collect();
    Some(Leftover { off, units, postings, totals: false })
}

/// The slip that likely unbalanced `ps`, if one does.
fn slip<'a>(m: &Books, ps: &'a [Posting]) -> Option<Slip<'a>> {
    let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
    for p in ps {
        let a = p.cost.as_ref().unwrap_or(&p.amount);
        let s = sums.entry(&a.commodity).or_default();
        *s = s.checked_add(a.quantity).unwrap_or(*s);
    }
    sums.retain(|_, s| !s.is_zero());
    let half = |p: &Posting| sums.len() == 1 && sums.get(p.amount.commodity.as_str()).is_some_and(|s| *s == p.amount.quantity * Decimal::TWO);
    // The paying line, written last as a rule, before the expense.
    ps.iter().rev().find(|p| p.cost.is_none() && half(p)).map(Slip::Sign)
        .or_else(|| ps.iter().find(|p| p.cost.is_none() && p.amount.commodity != m.config.company.currency).map(Slip::Cost))
}

/// An account declared under `a`, which is not itself declared.
fn under(m: &Books, a: &str) -> Option<String> {
    m.accounts.iter().find(|b| b.len() > a.len() && b.starts_with(a) && b.as_bytes()[a.len()] == b':').cloned()
}

/// The declared account `a` was likely meant to be: the same but for case,
/// the same last part (`Bank` for `Assets:Bank`), or two letters off.
pub fn near(m: &Books, a: &str) -> Option<String> {
    let lower = a.to_lowercase();
    let last = |b: &str| b.rsplit(':').next().unwrap_or(b).to_lowercase();
    let off = |b: &str| distance(&lower, &b.to_lowercase());
    // What may be posted to, or owed on per commodity, its own named after it.
    // Not one moved, which takes nothing new (N15).
    let postable: Vec<&String> = m.accounts.iter().filter(|b| (m.postable(b) || m.owes_per_commodity(b)) && m.moved_to(b).is_none()).collect();
    postable.iter().find(|b| b.to_lowercase() == lower)
        .or_else(|| postable.iter().find(|b| !a.contains(':') && last(b) == lower))
        .or_else(|| postable.iter().filter(|b| off(b) <= 2).min_by_key(|b| off(b)))
        .map(|b| b.to_string())
}

/// The edits, letter by letter, that make `a` into `b` (Levenshtein).
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let here = row[j + 1];
            row[j + 1] = (here + 1).min(row[j] + 1).min(prev + usize::from(x != b[j]));
            prev = here;
        }
    }
    row[b.len()]
}

/// What an account named and not declared is, as data.
fn undeclared(m: &Books, a: &str) -> Subject {
    use super::check::{account_canonical, account_ok, canonical_account, commodity_ok};
    // One with accounts under it is nothing to declare.
    if under(m, a).is_some() {
        return Subject::None;
    }
    let parts = a.rsplit_once(':');
    let (meant, first, can) = match parts {
        // A commodity before its last part: no account can be so named.
        _ if a.split(':').rev().skip(1).any(|c| m.is_commodity(c)) => (None, None, false),
        // The account it is under, in that commodity.
        Some((x, c)) if m.accounts.contains(x) && (m.is_commodity(&c.to_uppercase()) || commodity_ok(&c.to_uppercase())) => (Some(x.to_string()), None, true),
        Some((x, c)) if class(x) == x && m.is_commodity(c) => (None, None, false),
        Some((x, c)) if m.is_commodity(c) => (None, Some(x.to_string()), false),
        _ => (near(m, a).or_else(|| a.contains(' ').then(|| canonical_account(a))), None, true),
    };
    Subject::Undeclared { account: a.into(), meant, under: first, can: can && account_ok(a) && account_canonical(a) }
}

/// What an exchange leaves over, less than a commodity's smallest unit, and
/// the postings as they are to be written for it to come to nought (§2.3).
struct Leftover {
    off: Vec<String>,
    units: Vec<String>,
    postings: Vec<String>,
    /// The postings are those at a cost, each written as the total it came
    /// to: not one more, the gain or the loss.
    totals: bool,
}

/// What is said of `a`, named by `op` and not declared.
fn not_declared(m: &Books, op: &Op, a: &str) -> String {
    match (under(m, a), near(m, a)) {
    (Some(c), _) => format!("{} has accounts under it, such as {c}: name one of those", shown(a)),
    // A commodity before its last part: no account can be so named.
    (None, _) if a.split(':').rev().skip(1).any(|c| m.is_commodity(c)) => {
        let c = a.split(':').rev().skip(1).find(|c| m.is_commodity(c)).unwrap_or_default();
        format!("{} is not declared, and cannot be: {c} is a commodity, and names only an account's account in it, which takes none under it", shown(a))
    }
    // Named after a commodity: the account it is under, in that commodity.
    (None, _) if a.rsplit_once(':').is_some_and(|(x, c)| m.accounts.contains(x) && (m.is_commodity(&c.to_uppercase()) || super::check::commodity_ok(&c.to_uppercase()))) => {
        format!("{} is not declared: {} is", shown(a), a.rsplit_once(':').map_or("", |(x, _)| x))
    }
    // Under a class itself: an account in a commodity is of an account.
    (None, _) if a.rsplit_once(':').is_some_and(|(x, c)| class(x) == x && m.is_commodity(c)) => {
        let (x, c) = a.rsplit_once(':').unwrap_or_default();
        format!("{} is not declared, and cannot be: a class has no account in a commodity; an account in {c} is under an account of the class, {x}:<account>:{c}, that account declared first", shown(a))
    }
    (None, _) if a.rsplit_once(':').is_some_and(|(x, c)| !m.accounts.contains(x) && m.is_commodity(c)) => {
        let (x, c) = a.rsplit_once(':').unwrap_or_default();
        format!("{} is not declared: it is {x}'s account in {c}, and {x} is not declared either, which is declared first", shown(a))
    }
    (None, Some(b)) => format!("{} is not declared: {b} is", shown(a)),
    // Where a payment books an exchange gain or loss.
    (None, None) if matches!(op, Op::Pay { .. }) && [super::ops::EXCHANGE_LOSSES, super::ops::EXCHANGE_GAINS].contains(&a) => format!(
        "{} is not declared: the payment {} than the debt was booked at, and books the difference there as an exchange {}",
        shown(a),
        match (a == super::ops::EXCHANGE_LOSSES, matches!(op, Op::Pay { debt, .. } if m.debt(*debt).is_some_and(|d| d.sign > Decimal::ZERO))) {
            (true, true) => "brings in less",
            (false, true) => "brings in more",
            (true, false) => "costs more",
            (false, false) => "costs less",
        },
        if a == super::ops::EXCHANGE_LOSSES { "loss" } else { "gain" }
    ),
    // Typed with hledger's two spaces after a word of the name.
    (None, None) if a.contains(' ') => format!("{} has a space in it, and an account's name has none: write it as one word, {}", shown(a), super::check::canonical_account(a)),
    (None, None) => format!("{} is not declared", shown(a)),
}
}

/// What is said of `p`, in use, where `op` has accounts under it.
fn in_use_above(m: &Books, op: &Op, p: &str, uses: &[String]) -> String {
    match op {
    // An option's account declared under one in use, as `account add` says it.
    Op::OptionAdd { option: PayOption { account: a, .. }, .. } | Op::OptionEdit { change: OptionChange { account: Some(a), .. }, .. }
        if a.strip_prefix(p).is_some_and(|r| r.starts_with(':')) && !uses.is_empty() =>
    {
        // Not the option being changed, whose account it was.
        let own = match op {
            Op::OptionEdit { id, .. } => format!("the payment option {id} names it"),
            _ => String::new(),
        };
        let uses: Vec<String> = uses.iter().filter(|u| **u != own).cloned().collect();
        format!("{a} cannot be declared under {p}: {}", and(&uses))
    }
    // Under the receivable, owed on per commodity: one named after one.
    Op::AccountAdd(a) if *p == m.config.invoice.receivable && m.owes_per_commodity(p) => format!(
        "{a} cannot be declared under {p}: what is under the receivable is named after a commodity declared, one for each, such as {p}:{}", m.config.company.currency
    ),
    Op::AccountAdd(a) if m.config.bill.payable.as_deref() == Some(p) && m.owes_per_commodity(p) => format!(
        "{a} cannot be declared under {p}: what is under the payable is named after a commodity declared, one for each, such as {p}:{}", m.config.company.currency
    ),
    Op::AccountAdd(a) if *p == m.config.invoice.receivable => format!(
        "{a} cannot be declared under {p}: {}, and these books owe on it itself; a debt in another commodity is owed beside it, as {p}USD, which the invoice declares",
        and(uses)
    ),
    Op::AccountAdd(a) => format!("{a} cannot be declared under {p}: {}", and(uses)),
    // Onto its own parent: what stays under it, where entries name it.
    Op::AccountMove { from, to, .. } if uses.is_empty() => format!(
        "{to} cannot take {from}'s place: {from} stays declared under {p}, where entries name it, and {p} would then hold postings with an account under it; move it beside, under another name"
    ),
    Op::AccountMove { to, .. } => format!("{to} cannot be under {p}: {}", and(uses)),
    // Its accounts in the commodity left as accounts of their own.
    Op::CommodityRemove(c) => format!("{c} cannot be removed: {p}:{c}, {p}'s account in {c}, would be an account of its own under {p}, which is in use; take {p}:{c} out first"),
    _ => {
        match under(m, p) {
            Some(c) => format!("{p} has accounts under it, such as {c}: post to one of those"),
            None => format!("{p} has accounts under it: post to one of those"),
        }
    }
}
}

/// What is said of the postings `op` was given, where they do not balance:
/// none where they do, and what abo made of them does not.
fn unbalanced(m: &Books, op: &Op) -> Option<(String, Subject)> {
    let ps = given_postings(op)?;
    let sums = come_to(ps);
    let off: Vec<String> = sums.iter().filter(|(_, s)| !s.is_zero()).map(|(c, s)| amount(m, *s, c)).collect();
    // What was given balances: what abo made of it does not,
    // which `check` says of the entry.
    if off.is_empty() {
        return None;
    }
    if let Some(l) = leftover(m, op) {
        let come = format!("the postings come to {} where they should come to nought, less than the smallest unit shown", and(&l.off));
        return Some((match op {
            _ if !l.totals => format!("{come}, {}: what an exchange leaves over is an exchange gain or loss, a posting of its own: {}", and(&l.units), and(&l.quoted())),
            Op::Bill { .. } | Op::External { .. } => format!("{come}: {} moves no money when it is booked, and takes no exchange gain or loss; {}", if matches!(op, Op::Bill { .. }) { "a bill" } else { "an invoice" }, l.cost()),
            _ => format!("{come}: a cost is written to 8 places at most, as the total its other side states, after @@; written after @@: {}", and(&l.quoted())),
        }, Subject::Written(l.postings.clone())));
    }
    let mut said = format!("the postings come to {} where they should come to nought: change an amount, or leave one out for abo to work out", and(&off));
    let currency = &m.config.company.currency;
    match slip(m, ps) {
        Some(Slip::Sign(p)) => said += &format!("; {} looks to have the wrong sign: {}  {}", p.account, p.account, amount(m, -p.amount.quantity, &p.amount.commodity)),
        Some(Slip::Cost(p)) => said += &format!("; what is in another commodity is written with what it cost in {currency}, the whole amount after @@: {}  {} @@ <its cost> {currency}", p.account, amount(m, p.amount.quantity, &p.amount.commodity)),
        None => {}
    }
    Some((said, Subject::None))
}

/// What is said of a bill that is no debt.
fn no_debt(m: &Books, op: &Op) -> String {
    // The payable; else a liability declared; else one to declare.
    let such = match m.payable().or_else(|| m.payable_usual()) {
        // No payable set: a bill paid when it came waits for one.
        Some(a) if m.payable().is_none() => format!("{a}; no payable is set, which a bill paid when it came needs"),
        Some(a) => a,
        None => format!("{}, declared first", m.payable_to_declare()),
    };
    // The payable credited in more than one posting: one, with all it owes.
    if let Op::Bill { postings, .. } = op {
        let credits: Vec<&Posting> = postings.iter().filter(|q| q.amount.quantity < Decimal::ZERO && class(&q.account) == "Liabilities").collect();
        if credits.len() > 1 && credits.iter().all(|q| m.base_of(&q.account) == m.base_of(&credits[0].account)) {
            return format!("a bill credits what it owes in one posting, and these credit {} in {}: write them as one", m.base_of(&credits[0].account), credits.len());
        }
    }
    match op {
        // Paid from two money accounts, say: why it is not read as a
        // bill and its payment (`Books::paid_at_once`), and what to do.
        Op::Bill { postings, .. } => match m.paid_at_once(postings) {
            Err(why) => format!("a bill is a debt: it credits what is owed, one liability account; {why}"),
            Ok(_) => format!("a bill credits one liability account, such as {such}"),
        },
        _ => format!("a bill credits one liability account, such as {such}"),
    }
}

/// What names partner `p`, as a person names each: entries, agreements.
fn naming_partner(m: &Books, p: &str) -> Vec<String> {
    let mut v: Vec<String> = (1..=m.entries.len())
        .filter(|&id| match m.entry(id).map(|e| &e.kind) {
            Some(Kind::Plain(_, link)) => link.partner.as_deref() == Some(p),
            k => k.and_then(Kind::debt).is_some_and(|d| d.partner().is_some_and(|x| x == p)),
        })
        .map(|id| name(m, id))
        .collect();
    v.extend(m.agreements.iter().filter(|(_, a)| a.parties.iter().any(|x| x == p)).map(|(id, _)| format!("agreement {id}")));
    v
}

/// What names agreement `a`: invoices issued under it and entries about it, its documents, and the
/// agreements it subsumes.
fn naming_agreement(m: &Books, a: &str) -> Vec<String> {
    let mut v: Vec<String> = (1..=m.entries.len()).filter(|&id| m.agreement_of(id).is_some_and(|x| x == a)).map(|id| name(m, id)).collect();
    v.extend(m.agreements.iter().filter(|(_, x)| matches!(&x.status, AgreementStatus::Subsumed { by, .. } if by == a)).map(|(id, _)| format!("agreement {id}")));
    v
}

#[cfg(test)]
mod test {
    use super::*;

    /// A fault of the entry being added is said of it by its kind, not by an
    /// id it does not have yet (G-O10); of one the books hold, by its name.
    #[test]
    fn the_entry_being_added_is_this_one() {
        let m = tests::fresh();
        let mut n = m.clone();
        n.entries.push(Entry { date: tests::day("2027-01-01"), description: "Hosting".into(), kind: Kind::Plain(vec![], Default::default()), lots: BTreeMap::new() }.into());
        let op = Op::CommodityAdd("ABC".into(), 2);
        let b = Broken { code: "I-T2", fault: Fault::NamesNone(1, "partner", "ann".into()) };
        assert_eq!(said(&n, Some((&m, &op)), &b)[0].what, "this entry names partner ann, and there is none");
        assert_eq!(said(&n, Some((&n, &op)), &b)[0].what, "entry 1 names partner ann, and there is none");
        assert_eq!(said(&n, None, &b)[0].what, "entry 1 names partner ann, and there is none");
    }
}
