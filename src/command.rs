//! An operation as the command that makes it, and as the subject of its
//! commit. The CLI reads commands into operations; this writes them back, for
//! the log, whoever made the change: a terminal or a form. One function each,
//! so that what is logged and what is done cannot say different things.

use crate::model::{self, Books, Op, OptionChange};

/// `abo <argv>` that makes `op` on `m`, every part written out, so that it
/// makes the same change on any later day; a document named where it is
/// filed (G-O8).
pub fn argv(op: &Op, m: &Books) -> Vec<String> {
    let s = |x: &str| x.to_string();
    let flag = |k: &str, v: &dyn std::fmt::Display| format!("--{k}={v}");
    let mut a: Vec<String>;
    match &op.clone().filled(m) {
        Op::Post { date, description, postings, link, document } => {
            a = vec![s("post"), flag("date", date), flag("desc", description)];
            a.extend(document.iter().map(|d| flag("document", d)));
            a.extend(link.partner.iter().map(|p| flag("partner", p)));
            a.extend(link.agreement.iter().map(|x| flag("agreement", x)));
            a.push(s("--"));
            a.extend(postings.iter().map(posting));
        }
        Op::File { sha256, date, name, ext, of } => {
            a = vec![s("file"), flag("date", date), flag("issuer", name)];
            match of {
                Some(model::Of::Entry(b) | model::Of::External(b) | model::Of::Reversal(b)) => a.push(flag("for", b)),
                Some(model::Of::Version(id, n)) => a.push(flag("for", &format!("{id}/{n}"))),
                None => {}
            }
            let filed = model::Document { date: *date, name: name.clone(), ext: ext.clone(), of: of.clone(), was: vec![] }.path(sha256);
            // Where it is filed, from wherever it was read: in the books, beside
            // the command, on any machine.
            a.extend([s("--"), filed]);
        }
        Op::Unfile { sha256 } => a = vec![s("unfile"), s("--"), m.documents.get(sha256).map_or(sha256.clone(), |d| d.path(sha256))],
        Op::Bill { date, description, postings, document, again, more } => {
            a = vec![s("bill"), flag("date", date), flag("desc", description)];
            if let Some(d) = document {
                a.push(flag("document", d));
            }
            if !more.number.is_empty() {
                a.push(flag("number", &more.number));
            }
            if let Some(d) = more.due {
                a.push(flag("due", &d));
            }
            if let Some(p) = &more.partner {
                a.push(flag("partner", p));
            }
            if *again {
                a.push(s("--again"));
            }
            a.push(s("--"));
            a.extend(postings.iter().map(posting));
        }
        Op::Invoice { date, customer, commodity, lines, rate, reason, reference, note, more, .. } => {
            // A line of the customer each. ponytail: a `\n` typed within a
            // line is read back as a break, as logs written before have it.
            a = vec![s("invoice"), flag("date", date)];
            if let Some(p) = &more.to {
                a.push(flag("partner", p));
            }
            if let Some(x) = &more.agreement {
                a.push(flag("agreement", x));
            }
            if let Some(p) = &more.period {
                a.push(flag("period", &period(p)));
            }
            // What it took from the books, written out: run again after the
            // partner's address or the configuration changed, it issues the
            // same invoice (G-O8).
            a.extend(customer.split('\n').map(|l| flag("to", &l)));
            a.push(flag("currency", commodity));
            a.extend(rate.map(|r| flag("vat-rate", &r.normalize())));
            a.extend(more.due_days.map(|d| flag("due-days", &d)));
            a.extend(more.income.iter().map(|i| flag("income", i)));
            // Under an agreement, what is left blank is said so: else its
            // template's would be taken, run again.
            let drafted = more.agreement.is_some();
            for (k, v) in [("vat-reason", reason), ("reference", reference), ("note", note), ("customer-tax-id", &more.customer_tax_id)] {
                if !v.is_empty() || (drafted && k != "customer-tax-id") {
                    a.push(flag(k, v));
                }
            }
            a.extend(more.pay_to.iter().map(|p| flag("pay-to", p)));
            a.extend(lines.iter().map(|l| flag("item", &format!("{}|{}|{}", l.quantity, l.unit_price, l.description))));
        }
        Op::Credit { invoice, date, note, .. } => {
            a = vec![s("credit"), flag("date", date)];
            if !note.is_empty() {
                a.push(flag("note", note));
            }
            a.extend([s("--"), debt(m, *invoice)]);
        }
        Op::Pay { debt: d, date, amount, from, cost } => {
            a = vec![s("pay"), flag("amount", amount), flag("from", from), flag("date", date)];
            if let Some(c) = cost {
                a.push(flag("cost", &format!("{} {}", c.quantity, c.commodity)));
            }
            a.extend(named(m, *d));
        }
        Op::WriteOff { debt: d, date, to, amount, credit, document } => {
            a = vec![s("write-off"), flag("to", to), flag("date", date)];
            a.extend(amount.map(|x| flag("amount", &x)));
            if *credit {
                a.push(s("--credit"));
            }
            a.extend(document.iter().map(|d| flag("document", d)));
            a.extend(named(m, *d));
        }
        Op::Revert { entry, date, number, document } => {
            a = vec![s("revert"), flag("date", date)];
            a.extend(number.iter().map(|n| flag("number", n)));
            // Where its PDF is filed: the log reads it from the commit.
            if let Some((h, ext)) = document {
                let of = model::Of::Reversal(m.entries.len() + 1);
                a.push(flag("document", &model::Document { date: *date, name: model::number_name(number.as_deref().unwrap_or("credit note")), ext: ext.clone(), of: Some(of), was: vec![] }.path(h)));
            }
            a.extend([s("--"), entry.to_string()]);
        }
        Op::External { date, description, postings, more, document } => {
            a = vec![s("book-invoice"), flag("date", date), flag("desc", description), flag("number", &more.number)];
            a.extend(more.due.iter().map(|d| flag("due", d)));
            a.extend(more.partner.iter().map(|p| flag("partner", p)));
            a.extend(more.agreement.iter().map(|x| flag("agreement", x)));
            if let Some((h, ext)) = document {
                let of = model::Of::External(m.entries.len() + 1);
                a.push(flag("document", &model::Document { date: *date, name: model::number_name(&more.number), ext: ext.clone(), of: Some(of), was: vec![] }.path(h)));
            }
            a.push(s("--"));
            a.extend(postings.iter().map(posting));
        }
        Op::Record { account, commodity, date, balance, clears } => {
            a = vec![s("record"), flag("account", account), flag("commodity", commodity), flag("date", date), flag("balance", balance), s("--")];
            a.extend(clears.iter().map(|r| format!("{}.{}", r.entry, r.n)));
        }
        Op::Unrecord { account, commodity } => a = vec![s("unrecord"), flag("account", account), flag("commodity", commodity)],
        Op::ConfigSet { key, value, after_today } => {
            a = vec![s("config"), s("set")];
            if *after_today {
                a.push(s("--after-today"));
            }
            a.extend([s("--"), key.clone(), value.clone()]);
        }
        Op::ConfigUnset { key } => a = vec![s("config"), s("unset"), s("--"), key.clone()],
        Op::Company { name, address, country, tax_id } => {
            a = vec![s("company")];
            a.extend(name.iter().map(|v| flag("name", v)));
            // A line of the address each; given empty, cleared.
            if let Some(ad) = address {
                a.extend(ad.lines().map(|l| flag("address", &l)));
                if ad.is_empty() {
                    a.push(s("--address="));
                }
            }
            a.extend(country.iter().map(|v| flag("country", v)));
            a.extend(tax_id.iter().map(|v| flag("tax-id", v)));
        }
        Op::OptionAdd { id, option } => a = option_flags(&["payment-options", "add", id], &OptionChange::all(option), false),
        Op::OptionEdit { id, new_id, change } => {
            let mut words = vec!["payment-options", "edit", id.as_str()];
            // Given nothing, its id: an edit without flags asks its questions.
            let rename = new_id.as_ref().map(|n| format!("--id={n}")).or_else(|| (*change == OptionChange::default()).then(|| format!("--id={id}")));
            words.extend(rename.as_deref());
            a = option_flags(&words, change, true);
        }
        Op::OptionRemove { id } => a = vec![s("payment-options"), s("remove"), id.clone()],
        Op::AccountAdd(x) => a = vec![s("account"), s("add"), s("--"), x.clone()],
        Op::AccountRemove(x) => a = vec![s("account"), s("remove"), s("--"), x.clone()],
        Op::AccountMove { from, to, date } => a = vec![s("account"), s("move"), flag("date", date), s("--"), from.clone(), to.clone()],
        Op::CommodityAdd(c, p) => a = vec![s("commodity"), s("add"), s("--"), c.clone(), p.to_string()],
        Op::CommodityRemove(c) => a = vec![s("commodity"), s("remove"), s("--"), c.clone()],
        Op::PriceAdd { of, date, price } => a = vec![s("price"), s("add"), s("--"), date.to_string(), of.clone(), price.quantity.to_string(), price.commodity.clone()],
        Op::PriceRemove { of, date } => a = vec![s("price"), s("remove"), s("--"), date.to_string(), of.clone()],
        Op::PartnerAdd { id, partner } => {
            a = vec![s("partner"), s("add")];
            a.extend(lines_flags(&partner.lines));
            if !partner.tax_id.is_empty() {
                a.push(flag("tax-id", &partner.tax_id));
            }
            if partner.employee {
                a.push(s("--employee"));
            }
            if partner.shareholder {
                a.push(s("--shareholder"));
            }
            a.extend([s("--"), id.clone()]);
        }
        Op::PartnerEdit { id, name, address, tax_id, employee, shareholder } => {
            a = vec![s("partner"), s("edit")];
            a.extend(name.iter().map(|n| flag("name", n)));
            if let Some(l) = address {
                a.extend(address_flags(l));
            }
            a.extend(tax_id.iter().map(|t| flag("tax-id", t)));
            a.extend(employee.map(|e| flag("employee", &if e { "yes" } else { "no" })));
            a.extend(shareholder.map(|e| flag("shareholder", &if e { "yes" } else { "no" })));
            // Given nothing, its tax number as it is: else the command asks.
            if name.is_none() && address.is_none() && tax_id.is_none() && employee.is_none() && shareholder.is_none() {
                a.push(flag("tax-id", &m.partners.get(id).map_or("", |p| p.tax_id.as_str())));
            }
            a.extend([s("--"), id.clone()]);
        }
        Op::PartnerRemove { id } => a = vec![s("partner"), s("remove"), s("--"), id.clone()],
        Op::AgreementAdd { id, parties, version } => {
            a = vec![s("agreement"), s("add")];
            a.extend(parties.iter().map(|p| flag("partner", p)));
            a.extend(version_flags(version));
            a.extend([s("--"), id.clone()]);
        }
        Op::Amend { id, version } => {
            a = vec![s("agreement"), s("amend")];
            a.extend(version_flags(version));
            // What the command keeps from the version in force, unless told.
            let base = m.agreements.get(id).and_then(|x| x.versions.get(x.in_force(version.from).unwrap_or(x.versions.len()).checked_sub(1)?));
            if version.until.is_none() && base.is_some_and(|b| b.until.is_some()) {
                a.push(s("--until="));
            }
            match (&version.template, base.and_then(|b| b.template.as_ref())) {
                (None, _) => a.push(s("--no-template")),
                (Some(new), Some(old)) => a.extend(old.keys().filter(|k| !new.contains_key(*k)).map(|k| format!("--template={k}="))),
                (Some(_), None) => {}
            }
            a.extend([s("--"), id.clone()]);
        }
        Op::AgreementEnd { id, status } => {
            a = match status {
                model::AgreementStatus::Subsumed { by, on } => vec![s("agreement"), s("subsume"), flag("by", by), flag("until", on)],
                model::AgreementStatus::Terminated { on } => vec![s("agreement"), s("terminate"), flag("until", on)],
                // Refused by the model; said as the command that asks it.
                model::AgreementStatus::Active => vec![s("agreement"), s("terminate")],
            };
            a.extend([s("--"), id.clone()]);
        }
        Op::AgreementRemove { id } => a = vec![s("agreement"), s("remove"), s("--"), id.clone()],
        Op::Comment { of, text } => {
            a = vec![s("comment")];
            match m.entry(*of).map(|e| &e.kind) {
                // By --number where that names it, as `named` says.
                Some(k) if k.elsewhere().is_some_and(|r| crate::input::external(m, &r.number).ok() == Some(*of)) => a.extend([flag("number", &k.printed().unwrap_or_default()), s("--")]),
                _ => a.extend([s("--"), debt(m, *of)]),
            }
            a.push(text.clone());
        }
        Op::Uncomment { id } => a = vec![s("uncomment"), s("--"), id.to_string()],
    }
    a
}

/// `op`, a reversal, as a command that names what is taken back with it.
pub(crate) fn revert_with(op: &Op, with: &[model::EntryId], m: &Books) -> Vec<String> {
    let mut a = argv(op, m);
    let at = a.iter().position(|w| w == "--").unwrap_or(a.len());
    a.splice(at..at, with.iter().map(|id| format!("--with={id}")));
    a
}

/// The operations the words `argv` ask for on `m`, read as a line of the log
/// is (MODEL.md §5.4): they leave nothing out, so the day they are read on is
/// one no change is made on, and one that did leave its date out makes other
/// books. `file` is the line's file, the hash of a document or a PDF it
/// writes. None for a command outside the state, under `corporate/`; `init`
/// and `undo` are no operations, and replay makes them.
pub fn ops(argv: &[String], m: &Books, file: Option<&str>) -> Result<Vec<Op>, String> {
    let never = model::Date::constant(1, 1, 1);
    let asked = crate::cli::ops::read(argv, m, never, crate::cli::ops::Paper::Logged(file));
    asked.map(|a| a.ops).map_err(|e| format!("{} could not be read back: {e:#}", shell(&argv.iter().map(String::as_str).collect::<Vec<_>>())))
}

/// `2026-01-01..2026-01-31`, as abo reads a period: the end in it.
fn period(p: &model::Period) -> String {
    format!("{}..{}", p.from, p.to)
}

/// A partner's lines as flags: the name, then a line of the address each,
/// or, with none, the address given empty, as an edit clears it.
pub fn lines_flags(lines: &str) -> Vec<String> {
    let (name, address) = lines.split_once('\n').unwrap_or((lines, ""));
    let mut v = vec![format!("--name={name}")];
    v.extend(address_flags(address));
    v
}

/// An address as flags, a line each; none as one given blank.
fn address_flags(address: &str) -> Vec<String> {
    match address {
        "" => vec!["--address=".into()],
        a => a.split('\n').map(|l| format!("--address={l}")).collect(),
    }
}

/// A version as flags: when, and its invoice template, a field each.
fn version_flags(v: &model::Version) -> Vec<String> {
    let mut a = vec![format!("--from={}", v.from)];
    a.extend(v.until.map(|u| format!("--until={u}")));
    // A line each: the first sets the field, each after adds a line.
    a.extend(v.template.iter().flatten().flat_map(|(k, x)| x.split('\n').map(move |l| format!("--template={k}={l}"))));
    a
}

/// `abo bill` as typed, for a change that is more than the bill: its
/// postings as given, with the money account a bill paid when it came is
/// paid from; `--paid-on`, where the payment is dated apart; and `--scan`
/// and `--issuer`, where its document is filed with it, named where it is
/// filed. The one command of the change, which makes it again as one
/// (MODEL.md §5.4).
pub fn bill(bill: &Op, paid_on: Option<model::Date>, scan: Option<&Op>, m: &Books) -> Vec<String> {
    let Op::Bill { date, .. } = bill else { return argv(bill, m) };
    let a = argv(bill, m);
    let mut flags = vec![];
    if let Some(Op::File { name, .. }) = scan {
        flags.extend(filed_at(scan).map(|p| format!("--scan={p}")));
        flags.push(format!("--issuer={name}"));
    }
    flags.extend(paid_on.filter(|d| d != date).map(|d| format!("--paid-on={d}")));
    with(a, flags)
}

/// `abo agreement add` or `amend` as one command, for a change that is more
/// than the version: `--scan` naming its signed copy where it is filed,
/// `--signed` the day it is dated, and `--replaces`, the agreement the new
/// one subsumes. The one command of the change, which makes it again as one
/// (MODEL.md §5.4).
pub fn agreement(op: &Op, scan: Option<&Op>, replaces: Option<&str>, m: &Books) -> Vec<String> {
    let mut flags = vec![];
    if let Some(Op::File { date, .. }) = scan {
        flags.extend(filed_at(scan).map(|p| format!("--scan={p}")));
        flags.push(format!("--signed={date}"));
    }
    flags.extend(replaces.map(|r| format!("--replaces={r}")));
    with(argv(op, m), flags)
}

/// Where `op` files its document, where it files one.
fn filed_at(op: Option<&Op>) -> Option<String> {
    let Some(Op::File { sha256, date, name, ext, of }) = op else { return None };
    Some(model::Document { date: *date, name: name.clone(), ext: ext.clone(), of: of.clone(), was: vec![] }.path(sha256))
}

/// `words` with `flags` more, before the `--` after which none is one.
pub fn with(mut words: Vec<String>, flags: Vec<String>) -> Vec<String> {
    let at = words.iter().position(|w| w == "--").unwrap_or(words.len());
    words.splice(at..at, flags);
    words
}

/// What `op` did, as a commit's subject says it and the log keeps it: of the
/// books before it, `m`, and after it, `n`.
pub fn subject(op: &Op, m: &Books, n: &Books) -> String {
    match op {
        Op::Post { description, .. } => format!("Book {description}"),
        Op::File { sha256, date, name, ext, of } => format!("File {}", model::Document { date: *date, name: name.clone(), ext: ext.clone(), of: of.clone(), was: vec![] }.path(sha256)),
        Op::Unfile { sha256 } => format!("Take out {}", m.documents.get(sha256).map_or(sha256.clone(), |d| d.path(sha256))),
        Op::Bill { description, .. } => format!("Book the bill {description}"),
        Op::Invoice { .. } => format!("Invoice {}", n.number_text(n.entries.len()).unwrap_or_default()),
        Op::Credit { .. } => format!("Credit note {}", n.number_text(n.entries.len()).unwrap_or_default()),
        Op::External { more, .. } => format!("Book the invoice {} written elsewhere", more.number),
        Op::Pay { debt: d, amount, .. } => {
            let c = m.debt(*d).map(|x| x.owed.commodity).unwrap_or_default();
            format!("Pay {} {c} of {}", model::grouped(*amount, m.places(&c), &c, " "), name(m, *d))
        }
        Op::WriteOff { debt: d, credit, .. } => format!("{} {}", if *credit { "Credit" } else { "Write off" }, name(m, *d)),
        Op::Revert { entry, .. } => format!("Revert {}", name(m, *entry)),
        Op::Record { account, commodity, date, .. } => format!("Record the statement of {} on {date}", in_commodity(m, account, commodity)),
        Op::Unrecord { account, commodity } => {
            let base = m.base_of(account);
            match m.statements.keys().filter(|k| &k.1 == commodity && m.same(&k.0, base)).max_by_key(|k| k.2) {
                Some(k) => format!("Take out the statement of {} on {}", m.statement_of(&m.now(&k.0), &k.1), k.2),
                None => format!("Take out the latest statement of {}", in_commodity(m, account, commodity)),
            }
        }
        // What is asked most, in words; any other by its key.
        Op::ConfigSet { key, value, .. } if key == "company.closed_through" => format!("Close the books through {value}"),
        Op::ConfigSet { key, value, .. } if key == "invoice.terms_days" => format!("Set the days a customer has to pay to {value}"),
        Op::ConfigSet { key, value, .. } => format!("Set {key} to {value}"),
        Op::ConfigUnset { key } => format!("Unset {key}"),
        Op::Company { .. } => "Change the company's details".into(),
        Op::OptionAdd { id, .. } => format!("Add the payment option {id}"),
        Op::OptionEdit { id, .. } => format!("Change the payment option {id}"),
        Op::OptionRemove { id } => format!("Remove the payment option {id}"),
        Op::AccountAdd(x) | Op::CommodityAdd(x, _) => format!("Declare {x}"),
        Op::AccountRemove(x) | Op::CommodityRemove(x) => format!("Take out {x}"),
        Op::AccountMove { from, to, .. } => format!("Move {} to {to}", m.now(from)),
        Op::PriceAdd { of, date, .. } => format!("Add the price of {of} on {date}"),
        Op::PriceRemove { of, date } => format!("Take out the price of {of} on {date}"),
        Op::PartnerAdd { id, .. } => format!("Add the partner {id}"),
        Op::PartnerEdit { id, .. } => format!("Change the partner {id}"),
        Op::PartnerRemove { id } => format!("Remove the partner {id}"),
        Op::AgreementAdd { id, .. } => format!("Add the agreement {id}"),
        Op::Amend { id, .. } => format!("Amend the agreement {id}: version {}", n.agreements.get(id).map_or(0, |a| a.versions.len())),
        Op::AgreementEnd { id, status: model::AgreementStatus::Subsumed { by, on } } => format!("Subsume the agreement {id} by {by}, its last day {on}"),
        Op::AgreementEnd { id, status } => format!("Terminate the agreement {id}{}", match status {
            model::AgreementStatus::Terminated { on } => format!(", its last day {}", n.agreements.get(id).and_then(|a| a.last_day()).unwrap_or(*on)),
            _ => String::new(),
        }),
        Op::AgreementRemove { id } => format!("Remove the agreement {id}"),
        Op::Comment { of, .. } => format!("Comment {} on {}", n.comments.keys().last().copied().unwrap_or_default(), name(m, *of)),
        Op::Uncomment { id } => match m.comments.get(id) {
            Some(c) => format!("Take out comment {id}, on {}", name(m, c.of)),
            None => format!("Take out comment {id}"),
        },
    }
}

/// A debt or an entry as a command names it: an invoice by its number.
fn debt(m: &Books, id: model::EntryId) -> String {
    m.number(id).map_or_else(|| id.to_string(), |(y, n)| format!("{y:04}-{n:04}"))
}

/// A debt as the last words of a command: an invoice written elsewhere by
/// --number, where its number names it and not another of that number, one
/// reverted say; any other after `--`, by its id.
fn named(m: &Books, id: model::EntryId) -> Vec<String> {
    match m.entry(id).map(|e| &e.kind) {
        Some(k) if k.elsewhere().is_some_and(|r| crate::input::external(m, &r.number).ok() == Some(id)) => vec![format!("--number={}", k.printed().unwrap_or_default())],
        _ => vec!["--".into(), debt(m, id)],
    }
}

/// A debt or an entry as a person names it.
fn name(m: &Books, id: model::EntryId) -> String {
    match &m.entry(id).map(|e| &e.kind) {
        Some(model::Kind::Debt(d)) if d.side() == model::Side::ToPay => format!("bill {id}"),
        Some(model::Kind::Debt(_)) => format!("invoice {}", m.number_text(id).unwrap_or_default()),
        Some(model::Kind::Reversal { paper: Some(model::Paper::Issued { .. }), .. }) => format!("credit note {}", debt(m, id)),
        _ => format!("entry {id}"),
    }
}

fn posting(p: &model::Posting) -> String {
    let mut s = format!("{}  {} {}", p.account, p.amount.quantity, p.amount.commodity);
    if let Some(c) = &p.cost {
        s += &format!(" @@ {} {}", c.quantity.abs(), c.commodity);
    }
    s
}

/// The flags of what `c` gives an option: each field given, a line of
/// the bank's or of the details each; `all`, those given empty too, as an
/// edit clears them.
pub fn option_flags(words: &[&str], c: &OptionChange, all: bool) -> Vec<String> {
    let kind = c.kind.and_then(|k| serde_json::to_value(k).ok()).and_then(|v| v.as_str().map(String::from));
    let mut flags: Vec<(&str, String)> = vec![];
    let one = [("kind", &kind), ("label", &c.label), ("holder", &c.holder), ("iban", &c.iban), ("bic", &c.bic), ("network", &c.network), ("wallet", &c.address), ("account", &c.account)];
    flags.extend(one.into_iter().filter_map(|(k, v)| v.clone().map(|v| (k, v))));
    // Repeatable: a line each, and given empty, none.
    for (k, v) in [("bank", &c.bank), ("details", &c.details)] {
        if let Some(v) = v {
            flags.extend(v.lines().map(|l| (k, l.to_string())));
            if v.is_empty() {
                flags.push((k, String::new()));
            }
        }
    }
    let mut a: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    a.extend(flags.into_iter().filter(|(_, v)| all || !v.is_empty()).map(|(k, v)| format!("--{k}={v}")));
    a
}

/// The `abo init` that opens books `b` without asking anything.
pub fn init(b: &crate::questions::NewBooks) -> Vec<String> {
    let c = &b.config.company;
    let mut a = vec!["init".to_string(), c.name.clone()];
    let mut flag = |f: &str, v: &str| flag(&mut a, f, v);
    for line in c.address.lines() {
        flag("--address", line);
    }
    for (f, v) in [("--country", &c.country), ("--tax-id", &c.tax_id)] {
        if !v.is_empty() {
            flag(f, v);
        }
    }
    flag("--currency", &c.currency);
    match &b.config.vat {
        model::Vat::None => flag("--vat", "none"),
        model::Vat::Flat { rate, account } => {
            flag("--vat", "flat");
            flag("--flat-rate", &rate.to_string());
            flag("--flat-account", account);
        }
        model::Vat::Effective { input, output } => {
            flag("--vat", "effective");
            flag("--vat-input", input);
            flag("--vat-output", output);
        }
    }
    if !matches!(b.config.vat, model::Vat::None) {
        flag("--sales-rate", &b.config.invoice.vat_rate.to_string());
    }
    if let Some((name, email)) = &b.author {
        flag("--git-name", name);
        flag("--git-email", email);
    }
    for (id, o) in &b.config.payment {
        let mut t = toml::Value::try_from(o).unwrap_or(toml::Value::Table(Default::default()));
        if let Some(t) = t.as_table_mut() {
            t.retain(|_, v| v.as_str() != Some(""));
            t.insert("id".into(), toml::Value::from(id.as_str()));
        }
        flag("--payment", &t.to_string());
    }
    a
}

/// Push `--name value`, or `--name=value` when the value starts with a dash
/// and would otherwise read as a flag.
fn flag(argv: &mut Vec<String>, name: &str, value: &str) {
    if value.starts_with('-') {
        argv.push(format!("{name}={value}"));
    } else {
        argv.push(name.to_string());
        argv.push(value.to_string());
    }
}

/// `abo` and `words` as a shell takes them back: a word with anything but
/// letters, digits and `-_.,:/=@%+` in it single-quoted, and one with a
/// control character in it, a newline say, written `$'...'` with escapes, so
/// that a command is one line of its commit, as the log reads it back.
pub fn shell(words: &[&str]) -> String {
    std::iter::once("abo".to_string()).chain(words.iter().map(|w| quoted(w))).collect::<Vec<_>>().join(" ")
}

/// One word as a shell takes it back, as `shell` writes each.
pub fn quoted(w: &str) -> String {
    if !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.,:/=@%+".contains(&b)) {
        w.to_string()
    // A character that does not show, written as its number: pasted, the
    // shell reads it back; printed, nothing in it turns to `?`.
    } else if w.chars().any(crate::model::answer::hidden) {
        let escaped: String = w
            .chars()
            .map(|c| match c {
                '\\' => "\\\\".to_string(),
                '\'' => "\\'".to_string(),
                '\n' => "\\n".to_string(),
                '\t' => "\\t".to_string(),
                '\r' => "\\r".to_string(),
                c if crate::model::answer::hidden(c) && (c as u32) > 0xFFFF => format!("\\U{:08x}", c as u32),
                c if crate::model::answer::hidden(c) => format!("\\u{:04x}", c as u32),
                c => c.to_string(),
            })
            .collect();
        format!("$'{escaped}'")
    } else {
        format!("'{}'", w.replace('\'', "'\\''"))
    }
}

/// The words of a command as `shell` writes it, `abo` left off: None for a
/// line that is not one.
pub fn unshell(line: &str) -> Option<Vec<String>> {
    let (mut words, mut w, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('$', false) if chars.peek() == Some(&'\'') => {
                chars.next();
                any = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        '\\' => w.push(match chars.next()? {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            u @ ('u' | 'U') => char::from_u32(u32::from_str_radix(&(0..if u == 'u' { 4 } else { 8 }).map(|_| chars.next()).collect::<Option<String>>()?, 16).ok()?)?,
                            c => c,
                        }),
                        c => w.push(c),
                    }
                }
            }
            ('\'', _) => (quoted, any) = (!quoted, true),
            ('\\', false) => w.push(chars.next()?),
            (' ', false) => {
                if any || !w.is_empty() {
                    words.push(std::mem::take(&mut w));
                }
                any = false;
            }
            _ => w.push(c),
        }
    }
    if quoted {
        return None;
    }
    if any || !w.is_empty() {
        words.push(w);
    }
    (words.first().map(String::as_str) == Some("abo")).then(|| words.split_off(1))
}

#[test]
fn a_command_is_shown_as_a_shell_takes_it() {
    let words = ["pay", "9", "--cost=11 USD", "--to=a'b", ""];
    assert_eq!(shell(&words), "abo pay 9 '--cost=11 USD' '--to=a'\\''b' ''");
    assert_eq!(unshell(&shell(&words)).unwrap(), words);
    assert_eq!(unshell("Book entry 3"), None);
    // A newline and its kin: one line, as a shell takes it back.
    let words = ["company", "--country=\n", "--address=a\\b'c\r\td\u{7f}\u{85}"];
    let line = shell(&words);
    assert_eq!(line, "abo company $'--country=\\n' $'--address=a\\\\b\\'c\\r\\td\\u007f\\u0085'");
    assert_eq!(unshell(&line).unwrap(), words);
    // Every character that does not show, past U+FFFF too.
    let words = ["corporate", "rm", "corporate/a\u{202e}b\u{200d}c\u{e0041}"];
    let line = shell(&words);
    assert_eq!(line, "abo corporate rm $'corporate/a\\u202eb\\u200dc\\U000e0041'");
    assert_eq!(unshell(&line).unwrap(), words);
}

/// A change as done, from `what`, which names it as a commit does: its
/// verb in the past, and what it was done to. `Book Rent, October` is
/// (`Booked`, `Rent, October`).
pub fn done(what: &str) -> (String, String) {
    const VERBS: [(&str, &str); 24] = [
        ("Credit note ", "Credit note"), ("Credit ", "Credited"),
        ("Declare ", "Declared"), ("Take out ", "Took out"), ("Record ", "Recorded"), ("Change ", "Changed"), ("Set ", "Set"),
        ("Unset ", "Unset"), ("File ", "Filed"), ("Book the bill ", "Booked the bill"), ("Book ", "Booked"), ("Pay ", "Paid"), ("Write off ", "Wrote off"),
        ("Revert ", "Reverted"), ("Add ", "Added"), ("Remove ", "Removed"), ("Undo ", "Undid"), ("Close ", "Closed"),
        ("Amend ", "Amended"), ("Terminate ", "Terminated"), ("Subsume ", "Subsumed"),
        ("Make ", "Made"), ("Move ", "Moved"), ("Put back ", "Put back"),
    ];
    VERBS
        .iter()
        .find_map(|(now, then)| what.strip_prefix(now).map(|rest| (then.to_string(), rest.to_string()))) // shown
        .unwrap_or_else(|| (what.to_string(), String::new()))
}

/// An undo as done, from `what`, its line's subject; none of another change.
pub(crate) fn undid(what: &str) -> Option<String> {
    let of = |a: &str, b: &str| what.strip_prefix(a).map(|w| format!("{b}{w}")); // shown
    of("Take back: ", "Took back: ").or_else(|| of("Make again: ", "Made again: "))
}

/// A change as it is said once made, from `what`, as a commit names it:
/// each of its parts as `done` says it, a sentence of its own; an undo as its
/// line names it.
pub fn made(what: &str) -> String {
    if what.starts_with("Take back: ") || what.starts_with("Make again: ") { // shown
        return what.to_string();
    }
    let upper = |w: &str| w.chars().next().map(|c| c.to_uppercase().chain(w.chars().skip(1)).collect::<String>()).unwrap_or_default();
    what.split("; ") // shown
        .map(|w| match done(&upper(w)) {
            (verb, rest) if rest.is_empty() => verb,
            (verb, rest) => format!("{verb} {rest}"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// What a statement of `account` in `commodity` is of, said:
/// `Assets:Bank in CHF`, of the account that holds it.
fn in_commodity(m: &crate::model::Books, account: &str, commodity: &str) -> String {
    m.statement_of(&crate::model::suffixed(m, account, commodity), commodity)
}

/// `abo account move` of each pair of `names`, as one change.
pub fn moves(names: &[String], date: crate::model::Date) -> Vec<String> {
    ["account".to_string(), "move".into(), format!("--date={date}"), "--".into()].into_iter().chain(names.iter().cloned()).collect()
}
