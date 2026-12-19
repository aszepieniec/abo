//! The operations, MODEL.md §5, and the conditions on a change, §4.9. Each
//! builds the next state; `apply` keeps it only if every invariant and every
//! condition holds of it. Undo is not here: it is the state before, which
//! whoever holds the states keeps.

use super::check::{Subject, Violation};
use super::explain::{gone, name, shown};
use super::*;

#[derive(Clone, Debug)]
pub enum Op {
    /// `link`: with an agreement and no partner, its party, if it has one.
    /// `document`: a filed one it is booked with, as a bill is.
    Post { date: Date, description: String, postings: Vec<Posting>, link: Link, document: Option<Hash> },
    /// `of`: the entry, or an agreement's version, it is the document of.
    File { sha256: Hash, date: Date, name: String, ext: String, of: Option<Of> },
    Unfile { sha256: Hash },
    /// `again`: booked though a standing bill owes the same (N8). `more`:
    /// the supplier's number for it and its due date, each if given.
    Bill { date: Date, description: String, postings: Vec<Posting>, document: Option<Hash>, again: bool, more: BillMore },
    /// `rate`: the configured one when none. Nought charges none, and needs
    /// `reason`.
    Invoice { date: Date, customer: String, commodity: Commodity, lines: Vec<Line>, rate: Option<Decimal>, reason: String, reference: String, note: String, pdf: Hash, more: InvoiceMore },
    Credit { invoice: EntryId, date: Date, note: String, pdf: Hash },
    /// `cost`: what was paid, when in another commodity than the debt's.
    Pay { debt: EntryId, date: Date, amount: Decimal, from: Account, cost: Option<Amount> },
    /// `amount`: of what is open, in the debt's commodity; all of it when none.
    /// `document`: a credit's, its credit note, filed.
    WriteOff { debt: EntryId, date: Date, to: Account, amount: Option<Decimal>, credit: bool, document: Option<Hash> },
    /// Of an external invoice, its credit note's printed number and PDF,
    /// each if given: the PDF's hash and extension, filed with it.
    Revert { entry: EntryId, date: Date, number: Option<String>, document: Option<(Hash, String)> },
    /// An external invoice (MODEL.md §2.4): `document`, its PDF's hash and
    /// extension, filed with it.
    External { date: Date, description: String, postings: Vec<Posting>, more: ExternalMore, document: Option<(Hash, String)> },
    Record { account: Account, commodity: Commodity, date: Date, balance: Decimal, clears: BTreeSet<PostingRef> },
    Unrecord { account: Account, commodity: Commodity },
    /// `after_today`: a closing date after today is meant (N1).
    ConfigSet { key: String, value: String, after_today: bool },
    /// The company's details, those given; an option held in its old name
    /// is held in its new one.
    Company { name: Option<String>, address: Option<String>, country: Option<String>, tax_id: Option<String> },
    OptionAdd { id: String, option: PayOption },
    /// The option `id`, renamed `new_id` if given, with what `change` gives.
    OptionEdit { id: String, new_id: Option<String>, change: OptionChange },
    OptionRemove { id: String },
    ConfigUnset { key: String },
    AccountAdd(Account),
    AccountRemove(Account),
    /// `from` and every account under it, under `to` in their stead: each
    /// declared there, its balance moved by one entry dated `date`, the
    /// configuration naming the new; the old taken out where nothing names it.
    AccountMove { from: Account, to: Account, date: Date },
    CommodityAdd(Commodity, u32),
    CommodityRemove(Commodity),
    PriceAdd { of: Commodity, date: Date, price: Amount },
    PriceRemove { of: Commodity, date: Date },
    /// Refused if the id is taken.
    PartnerAdd { id: Id, partner: Partner },
    /// The details given; no invoice changes.
    PartnerEdit { id: Id, lines: Option<String>, tax_id: Option<String>, employee: Option<bool>, shareholder: Option<bool> },
    /// While nothing names them (I-T2).
    PartnerRemove { id: Id },
    /// An active agreement of one version; refused if the id is taken.
    AgreementAdd { id: Id, parties: Vec<Id>, version: Version },
    /// A version, added after the agreement's last.
    Amend { id: Id, version: Version },
    /// Terminated, or subsumed by another, on a day.
    AgreementEnd { id: Id, status: AgreementStatus },
    /// One nothing names: added by mistake.
    AgreementRemove { id: Id },
    /// On bill or invoice `of`.
    Comment { of: EntryId, text: String },
    /// Takes out comment `id`.
    Uncomment { id: usize },
}

/// What an invoice may say besides, each with its default: the customer's
/// tax number, none; its terms, the configured; the payment options it
/// prints, by id, all.
#[derive(Clone, Debug, Default)]
pub struct InvoiceMore {
    pub customer_tax_id: String,
    /// The income account it books to: the configured, unless said, as
    /// for a reverse-charge sale or an export, which a VAT box reads apart.
    pub income: Option<Account>,
    pub due_days: Option<i64>,
    pub pay_to: Vec<String>,
    /// The partner it is to: the customer and their tax number, when not
    /// given, are theirs.
    pub to: Option<Id>,
    /// The agreement it is issued under; `to` is one of its parties.
    pub agreement: Option<Id>,
    /// What it is for, when for a period: printed.
    pub period: Option<Period>,
}

/// Why an operation is not defined on the books: in words, and what it is
/// of, from which the way out is told.
struct No {
    what: String,
    of: Subject,
}

impl From<String> for No {
    fn from(what: String) -> No {
        No { what, of: Subject::None }
    }
}

impl From<&str> for No {
    fn from(what: &str) -> No {
        what.to_string().into()
    }
}

pub fn apply(m: &Books, op: &Op, today: Date) -> Result<Books, Vec<Violation>> {
    let n = build(m, op).map_err(|no| {
        let of = if no.of == Subject::None { explain::meant(m, op) } else { no.of };
        vec![Violation { of, ..Violation::new("OP", no.what) }]
    })?;
    // What the books held before is not the change's to answer for: a change
    // that mends one problem of several goes ahead (MODEL.md §8).
    let before = check(m);
    let after = check(&n);
    // A number past what is computed with exactly, or a date past four
    // digits, is checked first and alone (I-K3, I-D1): the conditions on
    // the change compute with them, and would overflow.
    // One the books held before is theirs, said as such by whoever
    // applies the change (MODEL.md §8); one the change brings is its own.
    let first: Vec<Violation> = after.iter().filter(|x| matches!(x.code, "I-K3" | "I-D1")).cloned().collect();
    if !first.is_empty() {
        let new: Vec<Violation> = first.iter().filter(|x| !before.iter().any(|b| b.code == x.code && b.what == x.what)).cloned().collect();
        return Err(if new.is_empty() { first } else { explain(m, op, &n, new) });
    }
    let mut v: Vec<Violation> = after.into_iter().filter(|x| !before.iter().any(|b| b.code == x.code && b.what == x.what)).collect();
    v.extend(conditions(m, &n, op, today));
    if v.is_empty() {
        Ok(n)
    } else {
        Err(explain(m, op, &n, v))
    }
}

/// `op` made on `m`, unchecked: replay's, which applies what was checked
/// when it was made, and checks the state it ends with once (MODEL.md §5.4).
pub fn apply_in_place(m: &mut Books, op: &Op) -> Result<(), String> {
    *m = build(m, op).map_err(|no| no.what)?;
    Ok(())
}

/// Document `h` named by the entry just added to `n`, a `what`: one filed
/// and booked by none standing, dated as the entry.
fn booked_with(m: &Books, n: &mut Books, h: &Hash, date: Date, what: &str) -> Result<(), No> {
    let (next, standing) = (n.entries.len(), m.standing());
    let a = if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    match n.documents.get_mut(h) {
        Some(d) if d.version().is_some() => Err(No::from(format!("{} is an agreement's document, not {a} {what}'s", d.path(h)))),
        Some(d) if d.invoice().is_some() => Err(No::from(format!("{} is the PDF of {}, not {a} {what}'s document", d.path(h), name(m, d.invoice().unwrap_or_default())))),
        Some(d) if d.date != date => Err(No::from(format!("{} is dated {}; {a} {what} is dated as its document", d.path(h), d.date))),
        Some(d) if d.entry().is_none_or(|of| !standing[of]) => Ok(d.of = Some(Of::Entry(next))),
        Some(d) => Err(No { what: format!("{} is the document of {} already; another {what}'s document is filed first", d.path(h), name(m, d.entry().unwrap_or_default())), of: Subject::Unfiled }),
        None => Err(No { what: "no document is filed under that name or hash".into(), of: Subject::Unfiled }),
    }
}

/// A PDF filed with the entry just added to `n`, as the document `of` it:
/// named after the number it prints.
fn filed_with(m: &Books, n: &mut Books, document: Option<(Hash, String)>, date: Date, of: Of) -> Result<(), String> {
    let Some((h, ext)) = document else { return Ok(()) };
    let printed = n.entries.last().and_then(|e| e.kind.printed()).unwrap_or("credit note");
    if let Some(d) = n.documents.get_mut(&h) {
        // Booked again (MODEL.md §2.5): the PDF of an invoice reverted, or
        // of its credit note, names the entry that books it again, filed
        // where it is, under the same date and number.
        // Under its date and number as booked again, which may be put
        // right: the PDF moves with them.
        let again = d.invoice().is_some_and(|was| !m.standing()[was]) && std::mem::discriminant(d.of.as_ref().unwrap_or(&of)) == std::mem::discriminant(&of);
        if again {
            d.of = Some(of);
            d.date = date;
            d.name = number_name(printed);
            return Ok(());
        }
        return Err(format!("this document is filed already, as {}", d.path(&h)));
    }
    n.documents.insert(h, Document { date, name: number_name(printed), ext, of: Some(of) });
    Ok(())
}

fn build(m: &Books, op: &Op) -> Result<Books, No> {
    let mut n = m.clone();
    let next = m.entries.len() + 1;
    let about = |id: EntryId| m.entry(id).map(|e| e.description.clone()).ok_or(format!("no entry has the id {id}"));
    let entry = |date: Date, description: String, kind| Entry { date, description, kind };
    match op.clone() {
        Op::Post { date, description, postings, mut link, document } => {
            if let (None, Some([p])) = (&link.partner, link.agreement.as_ref().and_then(|a| m.agreements.get(a)).map(|a| &a.parties[..])) {
                link.partner = Some(p.clone());
            }
            n.entries.push(entry(date, description, Kind::Plain(routed(m, postings, date), link)).into());
            if let Some(h) = document {
                booked_with(m, &mut n, &h, date, "entry")?;
            }
        }
        Op::File { sha256, date, name, ext, of } => {
            // An external invoice's PDF, its invoice reverted, for the one
            // that books it again under its date and number (MODEL.md §2.5).
            let again = |d: &Document| d.invoice().is_some_and(|was| !m.standing()[was]) && of.as_ref().is_some_and(|o| d.of.as_ref().is_some_and(|x| std::mem::discriminant(x) == std::mem::discriminant(o)));
            if let Some(d) = m.documents.get(&sha256).filter(|d| again(d)) {
                n.documents.insert(sha256, Document { of, date, name, ext: d.ext.clone() });
            } else if let Some(d) = m.documents.get(&sha256) {
                let booked = match &d.of {
                    Some(Of::Entry(b)) if m.standing()[*b] => format!(", the document of {}", super::explain::name(m, *b)),
                    Some(Of::Version(a, v)) => format!(", the document of version {v} of agreement {a}"),
                    _ => String::new(),
                };
                return Err(No::from(format!("this document is filed already, as {}{booked}", d.path(&sha256))));
            } else {
                n.documents.insert(sha256, Document { date, name, ext, of });
            }
        }
        Op::Unfile { sha256 } => match m.documents.get(&sha256) {
            Some(Document { of: Some(Of::Version(a, v)), .. }) => return Err(No::from(format!("this is the document of version {v} of agreement {a}; an agreement's documents are kept with it, as a record"))),
            // An external invoice's, taken back with it, and booked again
            // with the right one (§2.5); a credit note's, which nothing
            // reverts (I-R1), taken out, and the right one filed for it.
            Some(Document { of: Some(Of::External(of)), .. }) if m.standing()[*of] => {
                return Err(No::from(format!("{} is the PDF of {}; revert it first, and book it again with the right one", m.documents[&sha256].path(&sha256), name(m, *of))));
            }
            Some(Document { of: Some(Of::Reversal(_)), .. }) => drop(n.documents.remove(&sha256)),
            // As Bill: a reverted bill's document is booked by none.
            Some(d) if d.entry().is_none_or(|of| !m.standing()[of]) => drop(n.documents.remove(&sha256)),
            Some(d) => {
                let of = d.entry().unwrap_or_default();
                let what = if matches!(m.entry(of).map(|e| &e.kind), Some(Kind::Bill(..))) { "bill" } else { "entry" };
                return Err(No::from(format!("{} is the document of {}; revert the {what} first", d.path(&sha256), name(m, of))));
            }
            None => return Err(No { what: "no document is filed with this hash".into(), of: Subject::Unfiled }),
        },
        Op::Bill { date, description, mut postings, document, more, .. } => {
            let more = BillMore { number: more.number.trim().to_string(), due: more.due, partner: more.partner };
            // What is owed, on a liability of its own for its commodity
            // (N12), declared with it; not VAT the bill charges itself. Only
            // under a liability declared: a misspelt one is refused (I-A1).
            let vat: Vec<Account> = m.vat_accounts().into_iter().cloned().collect();
            let mut owed = BTreeSet::new();
            for p in postings.iter_mut() {
                if class(&p.account) == "Liabilities" && p.amount.quantity < Decimal::ZERO && m.accounts.contains(m.base_of(&p.account)) && !vat.iter().any(|v| v == m.base_of(&p.account)) {
                    p.account = owed_on(m, &p.account, &p.amount.commodity);
                    n.accounts.insert(p.account.clone());
                    owed.insert(p.amount.commodity.clone());
                } else {
                    p.account = suffixed_on(m, &p.account, &p.amount.commodity, Some(date));
                }
            }
            at_price(m, &mut postings, &owed, date);
            n.entries.push(entry(date, description, Kind::Bill(postings, more)).into());
            if let Some(h) = document {
                booked_with(m, &mut n, &h, date, "bill")?;
            }
        }
        Op::Invoice { date, mut customer, commodity, lines, rate, reason, reference, note, pdf, mut more } => {
            let c = &m.config;
            // The partner's name and address, and tax number, each where
            // not given: an address given keeps the partner's tax number.
            if let Some(p) = more.to.as_ref().and_then(|p| m.partners.get(p)) {
                if customer.trim().is_empty() {
                    customer = p.lines.clone();
                }
                if more.customer_tax_id.trim().is_empty() {
                    more.customer_tax_id = p.tax_id.clone();
                }
            }
            // Unless given: none where the sale is known to be taxed elsewhere.
            let rate = rate.unwrap_or_else(|| if m.untaxed(&more.customer_tax_id).is_some() { Decimal::ZERO } else { c.invoice.vat_rate });
            let vat = match (&c.vat, rate) {
                (Vat::None, r) if r.is_zero() => InvoiceVat::NotRegistered,
                (Vat::None, _) => return Err(No::from("the company is not VAT registered, so an invoice charges none")),
                (_, r) if r.is_zero() => InvoiceVat::Exempt { reason },
                (_, rate) => InvoiceVat::Charged { rate },
            };
            // Booked in the company's currency, at the latest price on or
            // before its date; with none, I-E4 refuses it.
            let home = (commodity != c.company.currency)
                .then(|| m.price(&commodity, date))
                .flatten()
                .map(|(on, q)| Price { date: on, price: Amount { quantity: round(q, 8), commodity: c.company.currency.clone() } })
                .filter(|p| !p.price.quantity.is_zero());
            let output = match (&c.vat, &vat) {
                (Vat::Effective { output, .. }, InvoiceVat::Charged { .. }) => Some(output.clone()),
                _ => None,
            };
            let days = more.due_days.unwrap_or(c.invoice.terms_days);
            if days < 0 {
                return Err(No::from(format!("an invoice is due on its date or after, not {} days before", -days)));
            }
            let due = jiff::Span::new().try_days(days).and_then(|s| date.checked_add(s)).map_err(|_| format!("{days} days from {date} is no date abo can write"))?;
            if let Some(id) = more.pay_to.iter().find(|id| !c.payment.contains_key(*id)) {
                return Err(No::from(format!("there is no payment option {id}")));
            }
            // In the order of their ids, as the list shows them, however given.
            let ids: Vec<&String> = c.payment.keys().filter(|k| more.pay_to.is_empty() || more.pay_to.contains(k)).collect();
            let pay_to = ids.into_iter().map(|id| c.payment[id].printed()).collect();
            // Owed in another commodity on a receivable of its own (N12).
            let receivable = owed_on(m, &c.invoice.receivable, &commodity);
            n.accounts.insert(receivable.clone());
            // Income and VAT, in the company's currency (I-E4), where any
            // posting to them in it goes (G-O15, N12): to the account's
            // account in it while the account holds another, declared with it.
            let currency = &c.company.currency;
            let mut to = |given: &str| {
                let a = suffixed_on(m, given, currency, Some(date));
                if a != given {
                    n.accounts.insert(a.clone());
                }
                a
            };
            let income = to(more.income.as_deref().unwrap_or(&c.invoice.income));
            let output = output.map(|o| to(&o));
            let accounts = InvoiceAccounts { receivable, income, output };
            let first = customer.lines().next().unwrap_or("").trim().to_string();
            let content = Content { to: more.to, agreement: more.agreement, period: more.period, customer, customer_tax_id: more.customer_tax_id, commodity, home, lines, vat, due, pay_to, reference, note, accounts };
            n.entries.push(entry(date, String::new(), Kind::Invoice { content: Box::new(content), pdf }).into());
            // The number first: a name may begin with what the date line
            // reads as a status or a code, `*` or `(`; and `;` would begin a
            // comment. The name itself is kept as given, in the content.
            std::sync::Arc::make_mut(&mut n.entries[next - 1]).description = format!("Invoice {} | {}", n.number_text(next).unwrap(), first.replace(';', ","));
        }
        Op::Credit { invoice, date, note, pdf } => {
            let of = about(invoice)?;
            n.entries.push(entry(date, String::new(), Kind::CreditNote { of: invoice, note, pdf }).into());
            std::sync::Arc::make_mut(&mut n.entries[next - 1]).description = format!("Credit note {} | {of}", n.number_text(next).unwrap());
            // Each posting where the credit note books it (§2.4): an
            // account's account in a commodity, declared with it.
            for p in n.postings(next) {
                if !n.accounts.contains(&p.account) && m.accounts.contains(p.account.rsplit_once(':').map_or("", |(x, _)| x)) {
                    n.accounts.insert(p.account);
                }
            }
        }
        Op::Pay { debt, date, amount, from, cost } => n.entries.push(payment(m, debt, date, amount, &from, cost, "Pay")?.into()),
        Op::External { date, description, mut postings, mut more, document } => {
            more.number = more.number.trim().to_string();
            if let (None, Some([p])) = (&more.partner, more.agreement.as_ref().and_then(|a| m.agreements.get(a)).map(|a| &a.parties[..])) {
                more.partner = Some(p.clone());
            }
            // What is owed, on an account of its own for its commodity, as
            // a bill's (N12); the rest where any entry's goes.
            let mut owed = BTreeSet::new();
            for p in postings.iter_mut() {
                p.account = if p.amount.quantity > Decimal::ZERO && m.accounts.contains(m.base_of(&p.account)) && !exchange(m, &p.account) {
                    let a = owed_on(m, &p.account, &p.amount.commodity);
                    n.accounts.insert(a.clone());
                    owed.insert(p.amount.commodity.clone());
                    a
                } else {
                    suffixed_on(m, &p.account, &p.amount.commodity, Some(date))
                };
            }
            at_price(m, &mut postings, &owed, date);
            n.entries.push(entry(date, description, Kind::External(postings, more)).into());
            filed_with(m, &mut n, document, date, Of::External(next))?;
        }
        Op::WriteOff { debt, date, to, amount, credit, document } => {
            let standing = m.standing();
            let open = m.open(debt, &standing);
            if m.debt(debt).is_some() && open <= Decimal::ZERO {
                return Err(No::from(match standing[debt] {
                    true => format!("{} is {} already: nothing is open on it", name(m, debt), m.status(debt, &standing).map_or("settled", |s| s.word())),
                    false => gone(m, debt),
                }));
            }
            // In another commodity, at its share of the debt's own cost, or
            // what is left of it: what it was booked at in the company's
            // currency (I-E4). More than is open, I-P2 refuses it.
            let amount = amount.unwrap_or(open);
            let cost = (amount <= open).then(|| booked(m, debt, amount)).flatten();
            let mut e = payment(m, debt, date, amount, &to, cost.clone(), "Write off")?;
            if credit {
                credited(m, debt, amount, &mut e)?;
            }
            n.entries.push(e.into());
            match document {
                Some(_) if !credit => return Err(No::from("a write-off takes a document as a credit alone, its credit note: --credit")),
                Some(h) => booked_with(m, &mut n, &h, date, "credit")?,
                None => {}
            }
        }
        Op::Revert { entry: id, date, number, document } => {
            n.entries.push(entry(date, format!("Revert {}", about(id)?), Kind::Reversal { of: id, number: number.map(|t| t.trim().to_string()) }).into());
            filed_with(m, &mut n, document, date, Of::Reversal(next))?;
        }
        Op::Record { account, commodity, date, balance, clears } => {
            // Of `Assets:Bank` in CHF: recorded on `Assets:Bank`, of it and of
            // `Assets:Bank:CHF` alike; once on a day.
            let account = match account.rsplit_once(':') {
                Some((base, c)) if c == commodity && m.base_of(&account) == base => base.to_string(),
                _ => account,
            };
            if m.statements.keys().any(|k| k.1 == commodity && k.2 == date && m.same(&k.0, &account)) {
                return Err(No::from(format!("there is a statement of {} in {commodity} on {date} already; to record it again, take it out first", m.base_of(&account))));
            }
            if n.statements.insert((account.clone(), commodity.clone(), date), Statement { balance, clears }).is_some() {
                return Err(No::from(format!("there is a statement of {account} in {commodity} on {date} already; to record it again, take it out first")));
            }
        }
        Op::Unrecord { account, commodity } => {
            // The latest in it, of the account itself or of its account in it:
            // where it was recorded, whatever holds the commodity now.
            let base = m.base_of(&account).to_string();
            let key = m.statements.keys().filter(|k| k.1 == commodity && (k.0 == base || m.base_of(&k.0) == base)).max_by_key(|k| k.2).cloned();
            let key = key.ok_or(format!("there is no statement of {base} in {commodity}"))?;
            n.statements.remove(&key);
        }
        Op::ConfigSet { key, value, .. } => n.config = config_edit(&m.config, &key, Some(&value))?,
        Op::Company { name, address, country, tax_id } => {
            let c = &mut n.config.company;
            let was = c.name.clone();
            for (given, field) in [(name, &mut c.name), (country, &mut c.country), (tax_id, &mut c.tax_id)] {
                if let Some(v) = given {
                    *field = v.trim().to_string();
                }
            }
            if let Some(a) = address {
                c.address = a.lines().map(str::trim).collect::<Vec<_>>().join("\n").trim_matches('\n').to_string();
            }
            let now = c.name.clone();
            for o in n.config.payment.values_mut().filter(|o| o.holder == was) {
                o.holder = now.clone();
            }
        }
        Op::OptionAdd { id, option } => {
            if n.config.payment.contains_key(&id) {
                return Err(No::from(format!("there is a payment option {} already", shown(&id))));
            }
            let option = option.canonical();
            if option.account.trim().is_empty() {
                return Err(No::from(format!("payment option {id}: its account is empty: name an asset")));
            }
            // Declared along with it, as init declares an option's account.
            n.accounts.insert(option.account.clone());
            n.config.payment.insert(id, option);
        }
        Op::OptionEdit { id, new_id, mut change } => {
            let now = n.config.payment.remove(&id).ok_or(format!("there is no payment option {}", shown(&id)))?;
            // Another kind, on the old kind's default account or where that
            // was moved: the new kind's default, or where that was moved.
            let default = |k: PayKind| m.moved_to(k.account()).unwrap_or(k.account().to_string());
            // The old kind's default as named, or where it was moved.
            let on_default = now.account == default(now.kind) || now.account == now.kind.account();
            if let Some(kind) = change.kind.filter(|k| *k != now.kind && change.account.is_none() && on_default) {
                change.account = Some(default(kind));
            }
            let new = new_id.unwrap_or(id);
            if n.config.payment.contains_key(&new) {
                return Err(No::from(format!("there is a payment option {} already", shown(&new))));
            }
            let option = now.changed(change).canonical();
            if option.account.trim().is_empty() {
                return Err(No::from(format!("payment option {new}: its account is empty: name an asset")));
            }
            n.accounts.insert(option.account.clone());
            n.config.payment.insert(new, option);
        }
        Op::OptionRemove { id } => drop(n.config.payment.remove(&id).ok_or(format!("there is no payment option {}", shown(&id)))?),
        Op::ConfigUnset { key } => n.config = config_edit(&m.config, &key, None)?,
        Op::AccountAdd(a) => {
            if let Some(why) = held_itself(m, &a) {
                return Err(No::from(why));
            }
            if !n.accounts.insert(a.clone()) {
                return Err(No::from(format!("{a} is declared already")));
            }
        }
        Op::AccountRemove(a) => {
            // Only one empty: what is under it is taken out first.
            let under: Vec<&str> = m.accounts.iter().filter(|b| b.strip_prefix(a.as_str()).is_some_and(|r| r.starts_with(':'))).map(String::as_str).collect();
            if !under.is_empty() {
                return Err(No::from(format!("{a} has accounts under it, {}: take those out first", under.join(", "))));
            }
            if !n.accounts.remove(&a) {
                return Err(No::from(format!("{} is not declared", shown(&a))));
            }
            // Gone, it is moved nowhere; one moved to it keeps it (I-A4).
            n.moved.remove(&a);
        }
        Op::AccountMove { from, to, date } => {
            let under = |a: &str, b: &str| a == b || a.strip_prefix(b).is_some_and(|r| r.starts_with(':'));
            if to == from {
                return Err(No::from(format!("{from} is its own name already: there is nothing to move")));
            }
            // Declared by hand or not: the mark naming it would end at the comma.
            if to.contains(',') {
                return Err(No::from(format!("{to} holds a comma, where the mark that names where {from} went would end (N13): move it to a name without one")));
            }
            if let Some(why) = held_itself(m, &to) {
                return Err(No::from(why));
            }
            // A payment takes off the debt's own account: one moved would
            // be posted to again.
            let standing = m.standing();
            if let Some(d) = (1..=m.entries.len()).find(|d| m.debt(*d).is_some_and(|x| under(&x.account, &from)) && m.open(*d, &standing) > Decimal::ZERO) {
                return Err(No::from(format!("{} is owed on {}; pay or write it off first", name(m, d), m.debt(d).unwrap().account)));
            }
            // Retired already: it went where its mark says, and stays; but
            // what it holds again, a reversal's say, follows it there.
            let went = m.moved_to(&from);
            if let Some(went) = &went {
                let holds = m.balances().iter().any(|((a, _), q)| under(a, &from) && !q.is_zero());
                if !holds {
                    return Err(No::from(format!("{from} was moved to {went} already: move {went}, if it is to move on")));
                }
                if to != *went {
                    return Err(No::from(format!("{from} was moved to {went}, and what it holds again goes there too")));
                }
            }
            // An account in a commodity is its account's: it moves with it.
            if m.base_of(&from) != from {
                let of = m.base_of(&from);
                return Err(No::from(format!("{from} is {of}'s account in {}: it moves with {of}, which is the one to move", &from[of.len() + 1..])));
            }
            // Where abo books exchange differences itself, by name.
            if let Some(x) = [EXCHANGE_GAINS, EXCHANGE_LOSSES].into_iter().find(|x| under(x, &from) && m.accounts.contains(*x)) {
                return Err(No::from(format!("{x} is where abo books exchange differences itself, by that name: it is not moved")));
            }
            // Those moved before stay where they are, but for the one moved
            // again to where it went, with its accounts in commodities.
            let moved: Vec<Account> = m.accounts.iter().filter(|a| under(a, &from) && (went.is_some() || !m.moved.contains_key(*a))).cloned().collect();
            // One under it moved before and holding a balance again goes
            // where it went first: it is not carried along to another name.
            let stranded = m.balances().into_iter().filter(|((a, _), q)| !q.is_zero() && under(a, &from) && !moved.contains(a)).find_map(|((a, _), _)| m.moved_to(&a).map(|w| (a, w)));
            if let Some((a, w)) = stranded {
                let a = m.base_of(&a).to_string();
                let w = m.moved_to(&a).unwrap_or(w);
                return Err(No::from(format!("{a} under it was moved to {w}, and holds a balance again: it is moved there first")));
            }
            if moved.is_empty() {
                return Err(No::from(match m.accounts.iter().any(|a| under(a, &from)) {
                    true => format!("every account under {from} was moved already, and stays where it is, its declaration saying where it went"),
                    false => format!("no account is declared at or under {}", shown(&from)),
                }));
            }
            if class(&from) == from {
                return Err(No::from(format!("{from} is a class; it moves under nothing")));
            }
            if class(&to) != class(&from) {
                return Err(No::from(format!("{from} is in {}; an account keeps its class, as its balance says what it is", class(&from))));
            }
            if under(&to, &from) {
                return Err(No::from(format!("{to} is under {from}: an account is not moved under itself; move it beside, or move what is under it")));
            }
            let new = |a: &str| format!("{to}{}", &a[from.len()..]);
            // Onto one that holds nothing, as the old name a move left: back
            // where it was, say. Onto one that holds something, never.
            let balances = m.balances();
            if let Some(a) = moved.iter().map(|a| new(a)).find(|a| went.is_none() && balances.keys().any(|(b, _)| b == a)) {
                return Err(No::from(format!("{a} is declared already, and holds a balance: move it to a name not in use")));
            }
            // It carries the balance on its day: none of what it carries is
            // dated after it, so that the old account is at nought from then.
            if let Some((last, at)) = m.all_postings().iter().filter(|(_, d, p)| moved.contains(&p.account) && *d > date).map(|(_, d, p)| (*d, p.account.clone())).max() {
                return Err(No::from(format!("{at} has a posting dated {last}, after {date}: a move carries the balance on its day, so it is dated {last} or later")));
            }
            n.accounts.extend(moved.iter().map(|a| new(a)));
            // Income, expenses and equity in another commodity move at what
            // they were booked at, not at the price of the day they move:
            // what each year made is as it was.
            let home = &m.config.company.currency;
            let (costed, all) = (m.exchanged(None, None).costed, m.all_postings());
            let booked = |a: &str, c: &str| -> Option<Decimal> {
                all.iter().filter(|(_, _, p)| p.account == a && p.amount.commodity == c).map(|(r, d, p)| costed.get(r).copied().or_else(|| m.worth(p, *d))).sum()
            };
            let postings: Vec<Posting> = balances
                .into_iter()
                .filter(|((a, _), _)| moved.contains(a))
                .flat_map(|((a, c), q)| {
                    let cost = (c != *home && !["Assets", "Liabilities"].contains(&class(&a))).then(|| booked(&a, &c)).flatten().map(|w| round(w, 8)).filter(|w| !w.is_zero() && w.is_sign_negative() == q.is_sign_negative()).map(|w| Amount { quantity: w, commodity: home.clone() });
                    let with = |account: &str, sign: Decimal| Posting { cost: cost.clone().map(|k| Amount { quantity: k.quantity * sign, ..k }), ..Posting::new(account, q * sign, &c) };
                    [with(&new(&a), Decimal::ONE), with(&a, Decimal::NEGATIVE_ONE)]
                })
                .collect();
            if !postings.is_empty() {
                n.entries.push(entry(date, format!("Move {from} to {to}"), Kind::Plain(postings, Link::default())).into());
            }
            let c = &mut n.config;
            let mut named: Vec<&mut Account> = vec![&mut c.invoice.receivable, &mut c.invoice.income];
            named.extend(c.bill.payable.as_mut());
            match &mut c.vat {
                Vat::None => {}
                Vat::Flat { account, .. } => named.push(account),
                Vat::Effective { input, output } => named.extend([input, output]),
            }
            named.extend(c.payment.values_mut().map(|o| &mut o.account));
            for a in named.into_iter().filter(|a| under(a, &from)) {
                *a = new(a);
            }
            // ponytail: an hledger query of a VAT box is left as written;
            // one naming a moved account is the bookkeeper's to set again.
            let posted: BTreeSet<Account> = n.all_postings().into_iter().map(|(_, _, p)| p.account).chain(n.statements.keys().map(|k| k.0.clone())).collect();
            // An old one stays where an entry names it, and so does the one
            // above an account in a commodity that stays (I-A3).
            let in_commodity = |a: &str| posted.iter().any(|p| p.strip_prefix(a).and_then(|r| r.strip_prefix(':')).is_some_and(|c| n.commodities.contains_key(c)));
            for a in moved.iter().filter(|a| !posted.contains(*a) && !in_commodity(a)) {
                n.accounts.remove(a);
            }
            // One that stays names where it went, which takes postings (I-A4):
            // not so a group above both its account in a commodity and others.
            if let Some(a) = moved.iter().find(|a| n.accounts.contains(*a) && !posted.contains(*a) && !n.postable(&new(a))) {
                return Err(No::from(format!("{a} has an account in a commodity under it that stays, beside other accounts, and an account that takes no postings is not where one moves: move each account under it by itself")));
            }
            // A mark on one retired before follows where it went (I-A4).
            for went in n.moved.values_mut().filter(|w| moved.contains(*w)) {
                *went = new(went);
            }
            // Those that stay are retired, each to its new name (N15); a
            // name moved back to is in use again.
            for a in &moved {
                n.moved.remove(&new(a));
                if n.accounts.contains(a) {
                    n.moved.insert(a.clone(), new(a));
                } else {
                    n.moved.remove(a);
                }
            }
        }
        Op::CommodityAdd(c, p) => {
            if n.commodities.insert(c.clone(), p).is_some() {
                return Err(No::from(format!("{c} is declared already")));
            }
        }
        Op::CommodityRemove(c) => {
            n.commodities.remove(&c).ok_or(format!("{} is not declared", shown(&c)))?;
        }
        Op::PriceAdd { of, date, price } => {
            if n.prices.insert((of.clone(), date), price).is_some() {
                return Err(No::from(format!("there is a price of {of} on {date} already")));
            }
        }
        Op::PriceRemove { of, date } => {
            n.prices.remove(&(of.clone(), date)).ok_or(format!("there is no price of {} on {date}", shown(&of)))?;
        }
        Op::PartnerAdd { id, partner } => {
            if m.partners.contains_key(&id) {
                return Err(No::from(format!("there is a partner {} already", shown(&id))));
            }
            n.partners.insert(id, Partner { lines: lines(&partner.lines), tax_id: partner.tax_id.trim().to_string(), employee: partner.employee, shareholder: partner.shareholder });
        }
        Op::PartnerEdit { id, lines: l, tax_id, employee, shareholder } => {
            let p = n.partners.get_mut(&id).ok_or(format!("there is no partner {}", shown(&id)))?;
            if let Some(l) = l {
                p.lines = lines(&l);
            }
            if let Some(t) = tax_id {
                p.tax_id = t.trim().to_string();
            }
            if let Some(e) = employee {
                p.employee = e;
            }
            if let Some(s) = shareholder {
                p.shareholder = s;
            }
        }
        Op::PartnerRemove { id } => drop(n.partners.remove(&id).ok_or(format!("there is no partner {}", shown(&id)))?),
        Op::AgreementAdd { id, parties, version } => {
            if m.agreements.contains_key(&id) {
                return Err(No::from(format!("there is an agreement {} already", shown(&id))));
            }
            n.agreements.insert(id, Agreement { parties, status: AgreementStatus::Active, versions: vec![drafted(version)] });
        }
        Op::Amend { id, version } => n.agreements.get_mut(&id).ok_or(format!("there is no agreement {}", shown(&id)))?.versions.push(drafted(version)),
        Op::AgreementEnd { id, status } => {
            if status == AgreementStatus::Active {
                return Err(No::from("an agreement is ended by terminating it or by its being subsumed by another"));
            }
            n.agreements.get_mut(&id).ok_or(format!("there is no agreement {}", shown(&id)))?.status = status;
        }
        // Added by mistake: with its own signed copies, which name it alone.
        Op::AgreementRemove { id } => {
            n.agreements.remove(&id).ok_or(format!("there is no agreement {}", shown(&id)))?;
            n.documents.retain(|_, d| d.version().is_none_or(|(a, _)| a != id));
        }
        Op::Comment { of, text } => {
            // Each line without the spaces it ends with; none blank first or
            // last; a tab four spaces, as pasted from a table.
            let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ").lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim_matches('\n').to_string();
            let id = m.comments.keys().last().map_or(1, |k| k + 1);
            // Its writer is its commit's author, which the store gives.
            n.comments.insert(id, Comment { of, text, by: None });
        }
        Op::Uncomment { id } => drop(n.comments.remove(&id).ok_or(format!("there is no comment {id}"))?),
    }
    // An account in a commodity, `Assets:Bank:CHF`, is declared with the
    // entry or the statement that first uses it (N12).
    let added = n.entries.get(m.entries.len()).map(|_| n.postings(n.entries.len())).unwrap_or_default().into_iter().map(|p| p.account);
    let recorded = n.statements.keys().filter(|k| !m.statements.contains_key(*k)).map(|k| k.0.clone());
    let new: Vec<Account> = added.chain(recorded).filter(|a| !n.accounts.contains(a) && n.base_of(a) != a && a.rsplit_once(':').is_some_and(|(_, c)| n.is_commodity(c))).collect();
    n.accounts.extend(new);
    Ok(n)
}

/// A partner's lines as kept: each trimmed, the blank ones left out, but
/// for the first, the name: blank before an address it stays, and is
/// refused (I-T1), as the address's first line is no name.
fn lines(s: &str) -> String {
    let kept = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    match s.lines().next() {
        Some(name) if name.trim().is_empty() && !kept.is_empty() => format!("\n{kept}"),
        _ => kept,
    }
}

/// A version as kept: its template without the fields left blank, and none
/// if none is left.
fn drafted(mut v: Version) -> Version {
    if let Some(t) = &mut v.template {
        t.retain(|_, x| !x.trim().is_empty());
    }
    // A template of nothing is none.
    v.template = v.template.filter(|t| !t.is_empty());
    v
}

/// Undo (MODEL.md §5.3): from the books `after` the last operation, and the
/// books `before` it, the state undo leaves. That is `before`, but that an
/// id once given stays given: an entry the operation added leaves a gap. An
/// invoice or credit note it issued is not taken back: it may be with the
/// customer, and is cancelled by a credit note.
pub fn undo(after: &Books, before: &Books) -> Result<Books, String> {
    for id in before.entries.len() + 1..=after.entries.len() {
        let number = after.number_text(id).unwrap_or_default();
        match after.entry(id).map(|e| &e.kind) {
            Some(Kind::Invoice { .. }) => return Err(format!("the last change issued invoice {number}, which may be with the customer already; an issued invoice is not taken back, but cancelled by a credit note")),
            Some(Kind::CreditNote { .. }) => return Err(format!("the last change issued credit note {number}, which may be with the customer already; it is not taken back: issue the invoice again")),
            _ => {}
        }
    }
    let mut n = before.clone();
    if n.entries.len() < after.entries.len() {
        n.entries.resize_with(after.entries.len(), || Entry::gone().into());
    }
    Ok(n)
}

/// A write-off as a credit: the VAT the debt booked taken back from `to`'s
/// posting, in proportion to what is credited of the debt's total, worked
/// out to the commodity's places over every credit of it so far, so that
/// credits of the whole take back its VAT exactly (N3, I-K1). A VAT posting
/// at a cost is taken back at its share of that cost; one in the debt's
/// commodity at no cost, on a write-off at a cost, at its share of the
/// debt's: so `to` takes the write-off's share of the debt's cost less the
/// VAT's, and the entry balances in the commodity the debt was booked at.
/// Each share goes where any posting to its VAT account in the commodity
/// goes: to the account's account in it, while the account holds another
/// (G-O15).
fn credited(m: &Books, debt: EntryId, amount: Decimal, e: &mut Entry) -> Result<(), String> {
    let d = m.debt(debt).ok_or_else(|| format!("{} is not a bill or an invoice", name(m, debt)))?;
    // On a VAT account, or on its account in a commodity (I-A3).
    let vat = m.vat_accounts();
    let is_vat = |a: &str| vat.iter().any(|v| v.as_str() == m.base_of(a));
    let booked: Vec<Posting> = m.postings(debt).into_iter().filter(|p| is_vat(&p.account)).collect();
    if booked.is_empty() {
        return Ok(());
    }
    // More than is open, I-P2 refuses it, for what it is.
    if amount > m.open(debt, &m.standing()) {
        return Ok(());
    }
    let date = e.date;
    let Kind::Payment { postings, .. } = &mut e.kind else { unreachable!() };
    // What `to` is posted in: the debt's commodity, or the cost it is written off at.
    let x = postings[1].amount.commodity.clone();
    let at_cost = postings[0].cost.is_some();
    // The debt's cost over its amount, for VAT in its commodity at no cost.
    let rate = booked_whole(m, debt).filter(|(_, k)| k.commodity == x).map(|(o, k)| k.quantity / o);
    // What the debt booked on each VAT account, it or its account in the
    // commodity alike, by commodity: how much, and at what cost in `x`.
    let mut on: BTreeMap<(&str, Commodity), (Decimal, Option<Decimal>)> = BTreeMap::new();
    for p in &booked {
        let k = match &p.cost {
            Some(k) if k.commodity == x => Some(k.quantity),
            None if p.amount.commodity == x => None,
            None if at_cost && p.amount.commodity == d.owed.commodity && rate.is_some() => times(p.amount.quantity, rate.unwrap_or_default()),
            _ => return Err(format!("{} booked its VAT in {}, which a write-off in {x} takes back at no cost it was booked at: write it off without --credit, and take back its VAT as it was booked by a plain entry", name(m, debt), p.amount.commodity)),
        };
        let at = on.entry((m.base_of(&p.account), p.amount.commodity.clone())).or_default();
        at.0 += p.amount.quantity;
        at.1 = match (at.1, k) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or_default() + b.unwrap_or_default()),
        };
    }
    let total = d.owed.quantity.abs();
    let standing = m.standing();
    // Its earlier credits: what writes it off and takes back VAT.
    let before: Vec<EntryId> = (1..=m.entries.len()).filter(|&i| standing[i] && matches!(&m.entries[i - 1].kind, Kind::Payment { of, .. } if *of == debt) && m.postings(i).iter().any(|q| is_vat(&q.account))).collect();
    let credited: Decimal = before.iter().flat_map(|&i| m.postings(i)).filter(|q| q.account == d.account).map(|q| q.amount.quantity.abs()).sum::<Decimal>() + amount;
    let mut taken = Decimal::ZERO;
    for ((vat, c), (booked, cost)) in on {
        // Taken back so far, by earlier credits, from this VAT account or
        // its account in the commodity, and at what cost.
        let earlier: Vec<Posting> = before.iter().flat_map(|&i| m.postings(i)).filter(|q| m.base_of(&q.account) == vat && q.amount.commodity == c).collect();
        let already: Decimal = earlier.iter().map(|q| q.amount.quantity).sum();
        let share = -round(booked * credited / total, m.places(&c)) - already;
        // At the share's part of the posting's cost, so that what it gives
        // back realises nothing (N3); all of what is left with the last.
        let cost = cost.map(|k| match -(already + share) == booked {
            true => -k - earlier.iter().filter_map(|q| q.cost.as_ref()).map(|k| k.quantity).sum::<Decimal>(),
            false => round(share * k / booked, m.places(&x)),
        });
        if share.is_zero() && cost.is_none_or(|k| k.is_zero()) {
            continue;
        }
        // Where any posting to it in the commodity goes (G-O15, N12).
        let mut p = Posting::new(&suffixed_on(m, vat, &c, Some(date)), share, &c);
        if let Some(k) = cost {
            p.cost = Some(Amount { quantity: k, commodity: x.clone() });
        }
        taken += cost.unwrap_or(share);
        postings.push(p);
    }
    // What `to` takes is what the VAT does not.
    postings[1].amount.quantity -= taken;
    Ok(())
}

/// One posting taking `amount` off the debt, the other from `from`.
fn payment(m: &Books, debt: EntryId, date: Date, amount: Decimal, from: &str, cost: Option<Amount>, verb: &str) -> Result<Entry, No> {
    let d = m.debt(debt).ok_or(match m.entry(debt) {
        Some(_) => format!("{} is not a bill or an invoice", name(m, debt)).into(),
        None => No { what: format!("no bill or invoice has the id {debt}"), of: Subject::NoDebt },
    })?;
    let q = -amount * d.sign;
    let mut off = Posting::new(&d.account, q, &d.owed.commodity);
    let sign = |x: Decimal| if q < Decimal::ZERO { -x.abs() } else { x.abs() };
    let mut postings = vec![];
    match cost {
        Some(c) => {
            let paid = sign(c.quantity);
            // What it takes off the debt at the cost the debt was booked at;
            // what it cost besides is an exchange gain or loss, realised.
            // Paid more than is open, I-P2 refuses it: no difference to say.
            let open = m.open(debt, &m.standing());
            let at = (amount <= open).then(|| booked(m, debt, amount)).flatten().filter(|b| b.commodity == c.commodity).map_or(paid, |b| sign(b.quantity));
            off.cost = Some(Amount { quantity: at, commodity: c.commodity.clone() });
            postings.push(off);
            postings.push(Posting::new(&suffixed_on(m, from, &c.commodity, Some(date)), -paid, &c.commodity));
            let difference = paid - at;
            if !difference.is_zero() {
                let to = if difference > Decimal::ZERO { EXCHANGE_LOSSES } else { EXCHANGE_GAINS };
                postings.push(Posting::new(to, difference, &c.commodity));
            }
        }
        None => {
            postings.push(off);
            postings.push(Posting::new(&suffixed_on(m, from, &d.owed.commodity, Some(date)), -q, &d.owed.commodity));
        }
    }
    let what = &m.entry(debt).unwrap().description;
    Ok(Entry { date, description: format!("{verb} {what}"), kind: Kind::Payment { of: debt, postings } })
}

/// The account a debt in `commodity` is owed on, of those that `account`
/// names: under it, named after the commodity, `Assets:Receivable:USD`, so
/// that each holds one commodity (N12) and debts in several are open at
/// once. Given with its commodity, as it is. Books that held their debts on
/// `account` itself, before debts were owed per commodity, hold those in
/// the company's currency there still, and those in another beside it,
/// `Assets:ReceivableUSD`: an account posted to takes none under it (I-A2).
pub fn owed_on(m: &Books, account: &str, commodity: &str) -> Account {
    // Posted to by a debt or its payment, or by a plain entry that stands:
    // one reversed, and its reversal, move nothing there (I-P3).
    let standing = m.standing();
    let counts = |id: EntryId| match m.entries[id - 1].kind {
        Kind::Plain(..) => standing[id],
        Kind::Reversal { of, .. } => !matches!(m.entry(of).map(|e| &e.kind), Some(Kind::Plain(..))),
        _ => true,
    };
    let posted = |a: &str| (1..=m.entries.len()).any(|id| counts(id) && m.postings(id).iter().any(|p| p.account == a));
    let base = m.base_of(account);
    // Named under one that owed on itself before: as those books owe.
    if base != account && posted(base) {
        return owed_on(m, base, commodity);
    }
    // Named after its commodity already, under another or beside it.
    if base != account || account.ends_with(commodity) {
        return account.to_string();
    }
    let itself = posted(account);
    match (itself, commodity == m.config.company.currency) {
        (true, true) => account.to_string(),
        (true, false) => format!("{account}{commodity}"),
        (false, _) => format!("{account}:{commodity}"),
    }
}

/// Where a posting to `account` in `commodity` goes (N12), the first of:
/// `account` itself, while it holds that commodity; its account in that
/// commodity, under it, where that is declared; `account` itself, while it
/// holds nothing; and its account in that commodity, `Assets:Bank` in CHF
/// to `Assets:Bank:CHF`, declared with the entry. One named after the
/// commodity, `Assets:Bank:CHF` in CHF, goes where `Assets:Bank` in CHF
/// does. One not declared, one in a commodity not declared, and one with
/// other accounts under it and none in that commodity are as written.
pub fn suffixed(m: &Books, account: &str, commodity: &str) -> Account {
    suffixed_on(m, account, commodity, None)
}

/// `suffixed`, of what the accounts held on `date`: a posting dated back
/// goes where it would have gone, booked on its day.
pub fn suffixed_on(m: &Books, account: &str, commodity: &str, date: Option<Date>) -> Account {
    let base = m.base_of(account);
    if base != account {
        return match &account[base.len() + 1..] == commodity && m.is_commodity(commodity) {
            true => suffixed_on(m, base, commodity, date),
            false => account.to_string(),
        };
    }
    if !m.accounts.contains(account) || !m.is_commodity(commodity) {
        return account.to_string();
    }
    let under = format!("{account}:{commodity}");
    let held = m.held_on(account, date);
    // Dated back: nothing else held on a later day either, so that it never
    // holds two at once.
    let alone = date.is_none_or(|d| m.holdings(account).iter().filter(|(on, _)| *on > d).all(|(_, h)| h.iter().all(|c| c == commodity)));
    if held.contains_key(commodity) && alone {
        account.to_string()
    } else if m.accounts.contains(&under) {
        under
    } else if !m.leaf(account) || (held.is_empty() && alone) {
        account.to_string()
    } else {
        under
    }
}

/// Why `a`, an account's account in a commodity, is not declared: the
/// account it is under holds that commodity itself, so a posting to it in
/// that commodity goes there, and the commodity would be in two accounts.
fn held_itself(m: &Books, a: &str) -> Option<String> {
    let (x, c) = a.rsplit_once(':')?;
    (m.is_commodity(c) && m.accounts.contains(x) && m.held(x).contains_key(c)).then(|| format!("{x} holds {c} itself, and what is posted to {a} in {c} goes there: {c} would be in two accounts; post to {x}"))
}

/// `suffixed`, posting by posting: one posting to an account that held
/// nothing, in one commodity, and another to it in another, in one entry,
/// the second to its account in that commodity.
pub fn routed(m: &Books, postings: Vec<Posting>, date: Date) -> Vec<Posting> {
    let mut out: Vec<Posting> = vec![];
    for p in postings {
        let mut account = suffixed_on(m, &p.account, &p.amount.commodity, Some(date));
        let c = &p.amount.commodity;
        if m.accounts.contains(&account) && m.base_of(&account) == account && m.is_commodity(c) && out.iter().any(|q| q.account == account && q.amount.commodity != *c) {
            account = format!("{account}:{c}");
        }
        out.push(Posting { account, ..p });
    }
    out
}

/// A debt in another commodity than the company's, given no cost, at its
/// day's price as its cost (§5): each posting of the entry in a commodity
/// `owed` is in, at no cost, at that price, so that the entry balances as
/// before: to 8 places, what that leaves over on the debt's own. Where there
/// is no price, or another posting is at a cost in that commodity, which
/// then balances only as given, as given.
fn at_price(m: &Books, postings: &mut [Posting], owed: &BTreeSet<Commodity>, date: Date) {
    let home = &m.config.company.currency;
    let costed: BTreeSet<Commodity> = postings.iter().filter_map(|p| p.cost.as_ref().map(|k| k.commodity.clone())).collect();
    for c in owed.iter().filter(|c| *c != home && !costed.contains(*c)) {
        let Some(rate) = m.rate(c, date) else { continue };
        let at = |p: &Posting| (p.amount.commodity == *c && p.cost.is_none()).then(|| times(p.amount.quantity, rate)).flatten();
        let of: Vec<usize> = (0..postings.len()).filter(|&i| postings[i].amount.commodity == *c).collect();
        // A cost past what is computed with: refused as given (I-K3).
        let Some(mut costs) = of.iter().map(|&i| at(&postings[i])).collect::<Option<Vec<Decimal>>>() else { continue };
        // Each rounded apart, they may not come to nought as the amounts do.
        if of.iter().map(|&i| postings[i].amount.quantity).sum::<Decimal>().is_zero() {
            let left: Decimal = costs.iter().sum();
            let debt = (0..of.len()).max_by_key(|&i| costs[i].abs()).unwrap_or_default();
            costs[debt] -= left;
        }
        for (i, k) in of.into_iter().zip(costs) {
            postings[i].cost = Some(Amount { quantity: k, commodity: home.clone() });
        }
    }
}

/// Where a payment books what a debt in another commodity cost more, or
/// less, than it was booked at.
pub const EXCHANGE_LOSSES: &str = "Expenses:ExchangeLosses";
pub const EXCHANGE_GAINS: &str = "Income:ExchangeGains";

/// Whether `a` is where abo books exchange differences: one of the two, or
/// its account in a commodity.
pub fn exchange(m: &Books, a: &str) -> bool {
    [EXCHANGE_GAINS, EXCHANGE_LOSSES].contains(&m.base_of(a))
}

/// What `amount` of debt `debt` was booked at, in the company's currency,
/// if it was booked at a cost: its share of the cost, and all that is left
/// of it when `amount` is all that is open, so that a debt paid off leaves
/// nothing at cost on its account.
fn booked(m: &Books, debt: EntryId, amount: Decimal) -> Option<Amount> {
    let standing = m.standing();
    let (o, c, _, took) = parts_before(m, debt, m.entries.len() + 1)?;
    let taken: Decimal = took.iter().filter(|(p, _)| standing[**p]).map(|(_, t)| *t).sum();
    let quantity = part(m, o, &c, taken, amount, amount < m.open(debt, &standing))?;
    Some(Amount { quantity, commodity: c.commodity })
}

/// Of a debt owing `o` booked at `c`, with `taken` of `c` taken by the
/// parts standing, what a part of `amount` takes: its share, the amount
/// times the cost over `o`, worked out to the places of the cost's
/// commodity and no more than is left; or, not `some`, being all that is
/// open, what is left (I-K1).
fn part(m: &Books, o: Decimal, c: &Amount, taken: Decimal, amount: Decimal, some: bool) -> Option<Decimal> {
    let k = c.quantity;
    // Divided first where the product would pass what a decimal holds.
    let share = amount.checked_mul(k).and_then(|x| x.checked_div(o)).or_else(|| amount.checked_div(o)?.checked_mul(k)).map(|x| round(x, m.places(&c.commodity)));
    let left = (k - taken).max(Decimal::ZERO);
    match some {
        true => Some(share?.min(left)),
        false => Some(left),
    }
}

/// What debt `debt` owes and was booked at (`booked_whole`), and the share
/// of that cost each interval a payment or write-off stands took, keyed by
/// the entry that makes it stand: the part itself, or a reversal that makes
/// it stand again. A part made takes its share then, as a magnitude: its
/// posting's own cost there, or, paid in the debt's own commodity at none,
/// what `booked` would have given it then, among the parts standing that
/// day. It keeps that share for every day it stands, whatever is made
/// after. A part reverted, and a reversal of it, so gives back what it
/// took, and the parts after it keep theirs. A part made again, its
/// reversal reverted, takes a share of its own from the reversal that makes
/// it stand again, as any new part does: the one it took first, no more
/// than is left of the cost, or what is left, being all that is open (§5.2,
/// I-K1). A report dated while the part first stood so takes the share it
/// took first.
pub fn parts(m: &Books, debt: EntryId) -> Option<(Decimal, Amount, BTreeMap<EntryId, Decimal>)> {
    parts_before(m, debt, m.entries.len() + 1).map(|(o, c, made, _)| (o, c, made))
}

/// `parts`, of the entries before `end`; and, besides, the share each part
/// holds after them, keyed by the part: that of the latest entry to make it
/// stand.
fn parts_before(m: &Books, debt: EntryId, end: EntryId) -> Option<(Decimal, Amount, BTreeMap<EntryId, Decimal>, BTreeMap<EntryId, Decimal>)> {
    let d = m.debt(debt)?;
    let (o, c) = booked_whole(m, debt)?;
    // The books as they stood before `p`: what stood, and was open.
    let before = |p: EntryId| {
        let mut then = vec![false; m.entries.len() + 1];
        then[..p].fill(true);
        for id in (1..p).rev() {
            if let Some(of) = m.entries[id - 1].kind.reverses().filter(|of| *of < id) {
                if then[id] {
                    then[of] = false;
                }
            }
        }
        then
    };
    let own = |p: EntryId| m.postings(p).into_iter().find(|x| x.account == d.account);
    // Of each part, the share it holds now.
    let mut took = BTreeMap::new();
    // Of each entry that makes a part stand, the share it took.
    let mut made: BTreeMap<EntryId, Decimal> = BTreeMap::new();
    for p in debt + 1..end.min(m.entries.len() + 1) {
        if matches!(m.entries[p - 1].kind, Kind::Payment { of, .. } if of == debt) {
            let Some(x) = own(p) else { continue };
            let t = match x.cost.filter(|k| k.commodity == c.commodity) {
                Some(k) => k.quantity.abs(),
                None => {
                    let then = before(p);
                    let taken: Decimal = took.iter().filter(|(q, _)| then[**q]).map(|(_, t)| *t).sum();
                    let q = x.amount.quantity.abs();
                    part(m, o, &c, taken, q, q < m.open(debt, &then))?
                }
            };
            took.insert(p, t);
            made.insert(p, t);
        } else if let Some(a) = remakes(m, p).filter(|a| made.contains_key(a)) {
            let Some(x) = own(a) else { continue };
            let then = before(p);
            let taken: Decimal = took.iter().filter(|(q, _)| then[**q] && **q != a).map(|(_, t)| *t).sum();
            let left = (c.quantity - taken).max(Decimal::ZERO);
            let t = match x.amount.quantity.abs() < m.open(debt, &then) {
                true => made[&a].min(left),
                false => left,
            };
            took.insert(a, t);
            made.insert(p, t);
        }
    }
    Some((o, c, made, took))
}

/// The payment or write-off reversal `r` makes stand again: `r` reverts
/// its reversal, or the reversal of a reversal that does (§2.4).
pub fn remakes(m: &Books, r: EntryId) -> Option<EntryId> {
    let (mut id, mut n) = (r, 0);
    while let Some(Kind::Reversal { of, .. }) = m.entry(id).map(|e| &e.kind) {
        if *of >= id {
            return None;
        }
        (id, n) = (*of, n + 1);
    }
    (n >= 2 && n % 2 == 0 && matches!(m.entry(id)?.kind, Kind::Payment { .. })).then_some(id)
}

/// What reversal `r` books, where it makes a part of a debt stand again
/// that took its share at a cost: the part's postings, its posting to the
/// debt at the share it takes again (`parts`), what that changes on the
/// exchange account, a loss above nought and a gain below; the part's own,
/// where that share is the cost it was made at. None for any other
/// reversal, which books its entry's postings negated.
pub fn remade(m: &Books, r: EntryId) -> Option<Vec<Posting>> {
    let a = remakes(m, r)?;
    let Kind::Payment { of: debt, .. } = m.entry(a)?.kind else { return None };
    let d = m.debt(debt)?;
    let mut ps = m.postings(a);
    let i = ps.iter().position(|x| x.account == d.account)?;
    let cost = ps[i].cost.clone()?;
    let (_, c, made, _) = parts_before(m, debt, r + 1)?;
    if cost.commodity != c.commodity {
        return None;
    }
    let t = *made.get(&r)?;
    let at = if cost.quantity.is_sign_negative() { -t } else { t };
    let difference = cost.quantity - at;
    if difference.is_zero() {
        return Some(ps);
    }
    ps[i].cost = Some(Amount { quantity: at, ..cost });
    let on = |x: &Posting| exchange(m, &x.account) && x.amount.commodity == c.commodity && x.cost.is_none();
    let rest = ps.iter().filter(|x| on(x)).map(|x| x.amount.quantity).sum::<Decimal>() + difference;
    ps.retain(|x| !on(x));
    if !rest.is_zero() {
        ps.push(Posting::new(if rest > Decimal::ZERO { EXCHANGE_LOSSES } else { EXCHANGE_GAINS }, rest, &c.commodity));
    }
    Some(ps)
}

/// What debt `debt` owes, and what it was booked at, both above nought:
/// its own posting's cost; at no cost, its worth in the company's currency
/// at the price of its day, as abo values it (§5.2). abo books a debt
/// at that price (`at_price`); this is for one without: booked before it
/// did, with no price by its day, or at a price whose cost would pass 8
/// digits after the point, or with its other postings at costs in its
/// commodity. None in the company's currency at no cost.
pub fn booked_whole(m: &Books, debt: EntryId) -> Option<(Decimal, Amount)> {
    let d = m.debt(debt)?;
    let own = m.postings(debt).into_iter().find(|p| p.account == d.account)?;
    let home = &m.config.company.currency;
    let day = m.entries.get(debt - 1)?.date;
    let c = own.cost.clone().or_else(|| (own.amount.commodity != *home).then(|| m.worth(&Posting { cost: None, ..own.clone() }, day)).flatten().map(|w| Amount { quantity: w, commodity: home.clone() }))?;
    Some((own.amount.quantity.abs(), Amount { quantity: c.quantity.abs(), commodity: c.commodity }))
}

/// What a key of abo.toml holds, by its schema.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Keys of its own, set together: `{ method = "flat", rate = "6.5", ... }`.
    Table,
    WholeNumber,
    /// Text, which is also how dates, decimals, accounts and the like are
    /// written there.
    Text,
}

pub fn shape(key: &str) -> Shape {
    match key.split('.').collect::<Vec<_>>()[..] {
        ["company"] | ["vat"] | ["invoice"] | ["bill"] | ["payment"] | ["payment", _] => Shape::Table,
        ["invoice", "terms_days"] => Shape::WholeNumber,
        _ => Shape::Text,
    }
}

/// `git config` on abo.toml: a dotted key set to a value, or unset. The
/// value is read as the key's shape, and as nothing else: `vat` takes a
/// table, `invoice.terms_days` a whole number, an address any text, `{`
/// first or not.
fn config_edit(c: &Config, key: &str, value: Option<&str>) -> Result<Config, String> {
    config_edited(c, key, value).map_err(|e| e.replace('`', ""))
}

/// What a key of abo.toml holds, past its shape: the schema `Config` is
/// read by, written out, so that what is wrong with a value is said from it
/// and never from what serde or toml say.
#[derive(Clone, Copy)]
enum Holds {
    Text,
    Date,
    Number,
    WholeNumber,
    Flag,
    OneOf(&'static [&'static str]),
    Keys,
    /// Keys of one's choosing, each holding the same keys.
    Any,
}

/// The keys of the table at `path` in `root`: each with its kind, and
/// whether abo.toml needs it. None where any key may stand there.
fn keys(root: &toml::Value, path: &[&str]) -> Option<Vec<(&'static str, Holds, bool)>> {
    use Holds::*;
    let method = root.get("vat").and_then(|v| v.get("method")).and_then(toml::Value::as_str).unwrap_or("");
    Some(match path {
        [] => vec![("company", Keys, true), ("vat", Keys, true), ("invoice", Keys, true), ("bill", Keys, false), ("payment", Any, false)],
        ["company"] => vec![("name", Text, true), ("currency", Text, true), ("address", Text, false), ("tax_id", Text, false), ("country", Text, false), ("closed_through", Date, false), ("cost_method", OneOf(&["fifo", "average"]), false)],
        ["vat"] => {
            let mut k = vec![("method", OneOf(&["none", "flat", "effective"]), true)];
            match method {
                "flat" => k.extend([("rate", Number, true), ("account", Text, true)]),
                "effective" => k.extend([("input", Text, true), ("output", Text, true)]),
                _ => {}
            }
            k
        }
        ["bill"] => vec![("payable", Text, false)],
        ["invoice"] => vec![("receivable", Text, true), ("income", Text, true), ("terms_days", WholeNumber, true), ("vat_rate", Number, true)],
        ["payment"] => return None,
        ["payment", _] => {
            let mut k = vec![("kind", OneOf(&["bank", "cash", "crypto"]), true), ("account", Text, true)];
            k.extend(["label", "holder", "iban", "bic", "network", "address", "bank", "details"].map(|f| (f, Text, false)));
            k
        }
        _ => vec![],
    })
}

/// The key of abo.toml `key` was likely meant for: one whose name, or
/// whose last part, it is, a dash for an underscore, in any case;
/// `cost_method` for `company.cost_method`.
pub fn key_meant(root: &toml::Value, key: &str) -> Option<String> {
    let want = key.replace('-', "_").to_lowercase();
    fn find(root: &toml::Value, path: &mut Vec<&'static str>, want: &str) -> Option<String> {
        for (name, kind, _) in keys(root, path)? {
            path.push(name);
            let full = path.join(".");
            let last = want.rsplit('.').next().unwrap_or(want);
            if full == want || name == last || (last.len() > 3 && apart(name, last) <= 2) {
                return Some(full);
            }
            if matches!(kind, Holds::Keys) {
                if let Some(f) = find(root, path, want) {
                    return Some(f);
                }
            }
            path.pop();
        }
        None
    }
    find(root, &mut vec![], &want).filter(|f| *f != key)
}

/// How many letters, put in, taken out or changed, `a` is from `b`.
fn apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let next = (row[j + 1] + 1).min(row[j] + 1).min(prev + usize::from(x != b[j]));
            prev = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// Whether `key` names a key abo.toml may hold, set or not, by its schema
/// and the configuration `c`: `vat.rate` under a flat rate, any id under
/// `payment`.
pub fn key_known(c: &Config, key: &str) -> bool {
    let Ok(root) = toml::Value::try_from(c) else { return false };
    let mut path: Vec<&str> = vec![];
    for part in key.split('.') {
        match keys(&root, &path) {
            None => {}
            Some(known) if known.iter().any(|(n, ..)| *n == part) => {}
            Some(_) => return false,
        }
        path.push(part);
    }
    !key.is_empty()
}

/// What is wrong with abo.toml as `root` holds it, said of `key`, set to
/// `value` or unset: the first key it does not know, a key it needs and
/// lacks, or a value not of its key's kind.
fn config_problem(root: &toml::Value, key: &str, value: Option<&str>) -> Option<String> {
    let (key, value) = (shown(key), shown(value.unwrap_or_default()));
    fn walk(root: &toml::Value, at: &toml::Value, path: &mut Vec<String>, key: &str, value: &str) -> Option<String> {
        let table = at.as_table()?;
        let here: Vec<&str> = path.iter().map(String::as_str).collect();
        let Some(known) = keys(root, &here) else {
            // Keys of one's choosing: each its own table, of the same keys.
            for (k, v) in table {
                if !v.is_table() {
                    return Some(format!("{key} takes keys, such as {{ name = value, ... }}"));
                }
                path.push(k.clone());
                let p = walk(root, v, path, key, value);
                path.pop();
                p?;
            }
            return None;
        };
        if let Some(k) = table.keys().find(|k| !known.iter().any(|(n, ..)| n == k)) {
            let names: Vec<&str> = known.iter().map(|(n, ..)| *n).collect();
            let hint = key_meant(root, key).map(|m| format!("; the key is {m}")).unwrap_or_default();
            return Some(format!("{key} names no key of abo.toml: {} is not one of {}{hint}", shown(k), names.join(", ")));
        }
        for (name, kind, needed) in known {
            let Some(v) = table.get(name) else {
                if needed {
                    return Some(if value.is_empty() { format!("{key} cannot be unset: abo.toml needs {name}") } else { format!("{key} needs {name}") });
                }
                continue;
            };
            let text = v.as_str();
            let ok = match kind {
                Holds::Text => text.is_some(),
                Holds::Date => text.is_some_and(|t| super::ymd(t).is_some()),
                Holds::Number => text.is_some_and(|t| t.parse::<Decimal>().is_ok()),
                Holds::WholeNumber => v.is_integer(),
                Holds::Flag => v.is_bool(),
                Holds::OneOf(these) => text.is_some_and(|t| these.contains(&t)),
                Holds::Keys | Holds::Any => v.is_table(),
            };
            if !ok {
                let at = if path.is_empty() { name.to_string() } else { format!("{}.{name}", path.join(".")) };
                let given = text.map_or_else(|| v.to_string(), shown);
                return Some(match kind {
                    Holds::Date => match given.is_empty() {
                        true => format!("{at} takes a date written yyyy-mm-dd, such as 2026-06-30, and was given none"),
                        false => format!("{at} takes a date written yyyy-mm-dd, such as 2026-06-30; {given} is not one"),
                    },
                    Holds::Number => format!("{at} takes a number, such as 8.1; {given} is not one"),
                    Holds::WholeNumber => format!("{at} takes a whole number; {given} is not one"),
                    Holds::Flag => format!("{at} takes true or false; {given} is not one"),
                    Holds::OneOf(these) => {
                        let lower = these.iter().find(|t| t.eq_ignore_ascii_case(&given)).map(|t| format!(", written in lowercase: {t}")).unwrap_or_default();
                        format!("{at}: {given} is not {}{lower}", super::explain::joined(&these.iter().map(|t| t.to_string()).collect::<Vec<_>>(), "or"))
                    }
                    Holds::Text => format!("{at} takes text; {given} is not"),
                    Holds::Keys | Holds::Any => format!("{at} takes keys, such as {{ name = value, ... }}"),
                });
            }
            if matches!(kind, Holds::Keys | Holds::Any) {
                path.push(name.to_string());
                let p = walk(root, v, path, key, value);
                path.pop();
                if p.is_some() {
                    return p;
                }
            }
        }
        None
    }
    walk(root, root, &mut vec![], &key, &value)
}

fn config_edited(c: &Config, key: &str, value: Option<&str>) -> Result<Config, String> {
    let shown_key = shown(key);
    let mut root = toml::Value::try_from(c).map_err(|e| e.to_string())?;
    let parts: Vec<&str> = key.split('.').collect();
    let (last, path) = parts.split_last().unwrap();
    let mut t = root.as_table_mut().unwrap();
    for p in path {
        t = t.entry(p.to_string()).or_insert_with(|| toml::Value::Table(Default::default())).as_table_mut().ok_or(format!("{shown_key}: {} holds a value, not keys", shown(p)))?;
    }
    match value {
        None => drop(t.remove(*last).ok_or(format!("{shown_key} is not set"))?),
        Some(value) => {
            let v = match shape(key) {
                Shape::Table => toml::from_str::<toml::Table>(&format!("v = {value}")).ok().and_then(|t| t.get("v").cloned()).filter(toml::Value::is_table).ok_or(format!("{shown_key} takes keys, such as {{ name = value, ... }}"))?,
                Shape::WholeNumber => toml::Value::Integer(value.parse().map_err(|_| format!("{shown_key} takes a whole number"))?),
                // An account named empty: said as such, not as one not declared.
                Shape::Text if value.trim().is_empty() && ["receivable", "income", "payable", "input", "output", "account"].contains(last) => {
                    return Err(format!("{shown_key} is empty: name a declared account"));
                }
                Shape::Text => toml::Value::String(value.into()),
            };
            drop(t.insert(last.to_string(), v));
        }
    }
    if let Some(why) = config_problem(&root, key, value) {
        return Err(why);
    }
    // ponytail: the schema above is `Config`'s; were they to part, serde's
    // refusal is said as no more than that.
    root.try_into().map_err(|_: toml::de::Error| format!("{shown_key}: abo.toml would not be read with it"))
}

/// A supplier's number as N8 compares it: its letters and digits, in
/// lower case. `OW-1042`, `ow 1042` and `OW1042` are one number.
pub fn bill_number_key(n: &str) -> String {
    // Folded as a letter's every case is one: `ϐ` and `Β`, `ß` and `SS`.
    n.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect()
}

/// How many days apart two bills owing the same are taken for one (N8).
pub const BILL_WEEK: i32 = 7;

/// N1 to N6; N5 is now the invariant I-P3. Said of the operation already:
/// `explain` leaves them as they are.
fn conditions(m: &Books, n: &Books, op: &Op, today: Date) -> Vec<Violation> {
    let mut v = vec![];
    macro_rules! no {
        ($code:literal, $($t:tt)*) => { v.push(Violation::new($code, format!($($t)*))) };
    }
    let closed_through = m.config.company.closed_through;
    let closed = |d: Date| closed_through.is_some_and(|c| d <= c);
    let added = n.entries.get(m.entries.len());
    // N15: nothing new is booked to an account moved. What follows an
    // entry made before the move posts where it did — a reversal, a credit
    // note, a payment's posting to its debt's own account — but not before
    // the old account's last posting, the move's, so that it stays at
    // nought from the move on.
    if let Some(e) = added.filter(|_| !matches!(op, Op::AccountMove { .. })) {
        let id = n.entries.len();
        let follows: Box<dyn Fn(&Posting) -> bool> = match &e.kind {
            Kind::Reversal { .. } | Kind::CreditNote { .. } => Box::new(|_| true),
            Kind::Payment { of, .. } => {
                let own = n.debt(*of).map(|d| d.account);
                Box::new(move |p: &Posting| own.as_deref() == Some(p.account.as_str()))
            }
            _ => Box::new(|_| false),
        };
        for p in n.postings(id) {
            let Some(to) = m.moved_to(&p.account) else { continue };
            let last = m.all_postings().iter().filter(|(_, _, q)| q.account == p.account).map(|(_, d, _)| *d).max();
            if !follows(&p) {
                v.push(Violation { code: "N15", what: format!("{} was moved to {to}: what is booked now goes to {to}", p.account), of: Subject::Instead(p.account.clone(), to.to_string()) });
            } else if let Some(last) = last.filter(|l| e.date < *l) {
                v.push(Violation { code: "N15", what: format!("{} was moved to {to}, its last posting dated {last}: what follows an entry made before the move is dated {last} or later", p.account), of: Subject::Field("date") });
            }
        }
    }
    // Nor do the settings name one: they follow a move, and are not set back.
    if matches!(op, Op::ConfigSet { .. } | Op::ConfigUnset { .. } | Op::OptionAdd { .. } | Op::OptionEdit { .. }) {
        let before = m.config_accounts();
        for a in n.config_accounts().iter().filter(|a| !before.contains(a)) {
            if let Some(to) = m.moved_to(a) {
                // Of an account in a commodity, the account it is of, as
                // the settings name that one.
                // The payable names no account in a commodity (I-C3).
                let to = match m.base_of(a) {
                    base if base != a && n.config.bill.payable.as_deref() == Some(a.as_str()) => m.moved_to(base).unwrap_or(to),
                    _ => to,
                };
                v.push(Violation { code: "N15", what: format!("{a} was moved to {to}: the settings name {to}"), of: Subject::Instead(a.clone(), to.to_string()) });
            }
        }
    }
    let mut dated: Vec<Date> = added.map(|e| e.date).into_iter().collect();
    let mut touched: Vec<Date> = dated.clone();
    match op {
        Op::Record { date, .. } => {
            dated.push(*date);
            touched.push(*date);
        }
        Op::File { date, of, .. } => {
            dated.push(*date);
            // An agreement's document changes no figure.
            if !matches!(of, Some(Of::Version(..))) {
                touched.push(*date);
            }
        }
        Op::Unfile { sha256 } => touched.extend(m.documents.get(sha256).map(|d| d.date)),
        Op::PriceAdd { date, .. } => {
            dated.push(*date);
            touched.push(*date);
        }
        Op::PriceRemove { date, .. } => touched.push(*date),
        // A move at nought books no entry, and is dated all the same.
        Op::AccountMove { date, .. } if added.is_none() => dated.push(*date),
        Op::Unrecord { .. } => touched.extend(m.statements.keys().filter(|k| !n.statements.contains_key(*k)).map(|k| k.2)),
        _ => {}
    }
    for d in dated {
        if d > today {
            no!("N1", "{d} is after today, {today}");
        }
    }
    // The books closed through a day to come take no entry until it is past,
    // and the date does not move back (N6): only where it is said to be meant.
    if let (Op::ConfigSet { after_today: false, .. }, Some(d)) = (op, n.config.company.closed_through.filter(|d| *d > today && Some(*d) != closed_through)) {
        no!("N1", "{d} is after today, {today}: closed through it, the books would take nothing dated up to it, today's entries included, and a closing date does not move back");
    }
    for d in touched {
        if closed(d) {
            let c = closed_through.unwrap();
            no!("N2", "{d} is in a closed period (the books are closed through {c}); the first open day is {}", c.tomorrow().unwrap_or(c));
        }
    }
    // Posts to `a`, or to its account in a commodity (I-A3).
    let posts = |a: &str| added.is_some() && (n.postings(n.entries.len()).iter().any(|p| n.base_of(&p.account) == a));
    match (op, &m.config.vat) {
        (Op::Bill { .. }, Vat::Flat { account: a, .. }) | (Op::Bill { .. }, Vat::Effective { output: a, .. }) if posts(a) => {
            no!("N3", "a bill posts nothing to {a} under this VAT method")
        }
        // As an invoice abo issues: output VAT under `effective`, nothing
        // to input VAT or a flat rate's account.
        (Op::External { .. }, Vat::Flat { account: a, .. }) | (Op::External { .. }, Vat::Effective { input: a, .. }) if posts(a) => {
            no!("N3", "an invoice posts nothing to {a} under this VAT method")
        }
        _ => {}
    }
    // I-I5: what the customer owes, the one debit, on the receivable or an
    // account under it; read from the configuration, so a condition.
    if let (Op::External { .. }, Some(_)) = (op, added) {
        let r = &m.config.invoice.receivable;
        let debits: Vec<Posting> = n.postings(n.entries.len()).into_iter().filter(|p| p.amount.quantity > Decimal::ZERO).collect();
        if !matches!(&debits[..], [p] if p.account == *r || p.account.strip_prefix(r.as_str()).is_some_and(|x| x.starts_with(':'))) {
            no!("I-I5", "an external invoice debits one account, with what the customer owes: the receivable, {r}, or an account under it");
        }
    }
    // What pays or writes off a debt moves no VAT: that was booked with it.
    // A credit takes back the debt's own, in proportion (N3).
    if let Op::Pay { .. } | Op::WriteOff { credit: false, .. } = op {
        let vat = m.vat_accounts();
        if let Some(a) = vat.into_iter().find(|a| posts(a)) {
            no!("N3", "a payment or a write-off posts nothing to {a}");
        }
    }
    if let Op::Pay { from, .. } = op {
        if !m.moves_money(from) {
            no!("N4", "{from} is not an account money moves through");
        }
    }
    // A write-off moves no money: it is an expense, or income.
    if let Op::WriteOff { debt, to, credit, .. } = op {
        // A credit is a price reduced, at what the debt was booked at: no
        // exchange difference (N3, N16).
        if *credit && exchange(m, to) {
            no!("N3", "{to} is where exchange gains and losses are booked, and a credit takes a price down at what the debt was booked at, realising none: credit it to the income or the expense the debt was booked to");
        }
        let invoice = m.entry(*debt).is_some_and(|e| matches!(e.kind, Kind::Invoice { .. } | Kind::External(..)));
        if let Some(want) = m.written_off_as(*debt, *credit).filter(|w| !w.contains(&class(to))) {
            match want {
                ["Expenses"] if class(to) == "Income" => no!("N4", "{to} is income; what a customer never pays is written off to an expense, and a price reduced, a credit, is written off with --credit, to income"),
                ["Expenses"] => no!("N4", "{to} is not an expense account; what a customer never pays is written off to an expense"),
                _ if invoice => no!("N4", "{to} is not an income or an expense account; a credit on an invoice takes income down, or is written off to an expense"),
                _ => no!("N4", "{to} is not an income or an expense account; what a supplier forgives is written off to income, or against the expense it was booked to"),
            }
        }
        // Against an expense, only the one the bill was booked to: what it takes back.
        if m.entry(*debt).is_some_and(|e| matches!(e.kind, Kind::Bill(..)) && class(to) == "Expenses") && !m.postings(*debt).iter().any(|p| p.account == *to || m.base_of(&p.account) == to.as_str()) {
            let booked: Vec<String> = m.postings(*debt).into_iter().map(|p| p.account).filter(|a| class(a) == "Expenses").collect();
            no!("N4", "{} was not booked to {to}, but to {}; a forgiven bill is written off to income, or against the expense it was booked to", name(m, *debt), booked.join(" and "));
        }
    }
    // A debt moves no money when booked, and takes no exchange gain or
    // loss: one arises when it is paid, and its payment books it (N16).
    if let (Op::Bill { .. } | Op::Invoice { .. } | Op::External { .. }, Some(_)) = (op, added) {
        for p in n.postings(m.entries.len() + 1).into_iter().filter(|p| exchange(m, &p.account)) {
            no!("N16", "{} is where exchange gains and losses are booked, and a debt moves no money when it is booked: it takes none; an exchange difference arises when it is paid, and its payment books it", p.account);
        }
    }
    if let Some(c) = closed_through {
        if n.config.company.closed_through.is_none_or(|nc| nc < c) {
            no!("N6", "the books are closed through {c}; a closing date only moves forward, but undo takes it back while it is the last change");
        }
    }
    // The company's currency is what every figure is reckoned in, a
    // closed period's too: not changed while one is (N2, G-P1).
    if let (Some(c), true) = (closed_through, n.config.company.currency != m.config.company.currency) {
        let what = format!("company.currency is what every figure of the books is in, those of the period closed through {c} too, which stay as they are (G-P1): it is not changed while a period is closed, which is reopened first");
        v.push(Violation { code: "N2", what, of: Subject::Closed });
    }
    // What income, expenses or equity hold in another commodity has a
    // worth: a price by its day, or what was given for it (N14). One not
    // declared takes no price, and is refused as that (I-A1).
    {
        let before: BTreeSet<PostingRef> = m.unpriced().into_iter().map(|(r, ..)| r).collect();
        // What a revert takes back is as though it never were: it needs no price.
        let gone = if matches!(op, Op::Revert { .. }) { n.taken_back(None) } else { BTreeSet::new() };
        if let Some((r, d, p)) = n.unpriced().into_iter().find(|(r, _, p)| !before.contains(r) && !gone.contains(&r.entry) && n.commodities.contains_key(&p.amount.commodity)) {
            let (c, home) = (&p.amount.commodity, &n.config.company.currency);
            let amount = grouped(p.amount.quantity, n.places(c), c, " ");
            let set = n.unpriced_in(c, d);
            let of = if set == *c { String::new() } else { format!(", nor of {set}, which it is priced in") };
            match op {
                Op::PriceRemove { .. } => no!("N14", "{} posts {amount} {c} to {} on {d}, valued in {home} at this price; it stays while that does, or another is set on or before {d}", name(m, r.entry), p.account),
                _ => v.push(Violation { code: "N14", what: format!("{amount} {c} to {} on {d}: there is no price of {c} by then to say what that is in {home}{of}; set one first, of {set} on {d} or before", n.base_of(&p.account)), of: Subject::PriceBy(set.clone(), d) }),
            }
        }
    }
    // What a statement shows stays shown: nothing is added before it.
    if let Some(e) = added {
        for p in n.postings(n.entries.len()) {
            let c = p.amount.commodity.clone();
            if let Some((_, _, d)) = m.statements.keys().filter(|k| k.1 == c && k.2 >= e.date && m.same(&k.0, &p.account)).max_by_key(|k| k.2) {
                let this = if matches!(op, Op::Pay { .. }) { "this payment" } else { "this" };
                v.push(Violation { code: "N7", what: format!("{} in {} has a statement on {d}, and {this} is dated {}, on or before it; date it after {d}, or take the statement out first", m.base_of(&p.account), p.amount.commodity, e.date), of: Subject::In(m.base_of(&p.account).to_string(), c) });
                break;
            }
        }
    }
    // A new account is written one way (check::segment_ok), whatever
    // declares it: account add or move, a payment option.
    for a in n.accounts.difference(&m.accounts) {
        if !super::check::account_canonical(a) {
            // Shown, its hidden characters `?`: a name typed may hold a
            // terminal's escape, which a refusal does not print.
            no!("N13", "{}: each part of an account's name is a capital letter or a digit, then letters, digits and dashes: {}", super::explain::shown(a), super::explain::shown(&super::check::canonical_account(a)));
        }
    }
    // The account for a posting's commodity, which takes it where its own
    // does not; a reversal moves what its entry moved, where it did.
    let apart = |p: &Posting| match op {
        Op::Revert { .. } => Subject::Account(p.account.clone()),
        _ if m.base_of(&p.account) != p.account => Subject::Account(p.account.clone()),
        _ => Subject::Instead(p.account.clone(), format!("{}:{}", p.account, p.amount.commodity)),
    };
    // An account holds one commodity at a time, that of its latest
    // posting: emptied, it may take another. One named after a commodity,
    // under another, holds that one alone.
    if added.is_some() {
        for p in n.postings(n.entries.len()) {
            if let Some((parent, named)) = p.account.rsplit_once(':').filter(|(_, c)| m.commodities.contains_key(*c) || *c == m.config.company.currency) {
                if *named != p.amount.commodity && n.accounts.contains(parent) {
                    let c = &p.amount.commodity;
                    // Its parent where that takes postings in other commodities; else one apart.
                    let to = if n.base_of(&p.account) == parent { parent } else { "an account of its own" };
                    v.push(Violation {
                        code: "N12",
                        what: format!("{} is named after {named}, and this posts {} {c} to it; an account named after a commodity holds that one alone: post {c} to {to}", p.account, p.amount.quantity.abs()),
                        of: if to == parent { Subject::Instead(p.account.clone(), to.to_string()) } else { Subject::Account(p.account.clone()) },
                    });
                    continue;
                }
            }
            let mut held: BTreeMap<Commodity, Decimal> = BTreeMap::new();
            // Of the entries on or before its day: what it held then.
            let on = added.map(|e| e.date);
            for q in (1..=m.entries.len()).filter(|id| on.is_none_or(|d| m.entries[id - 1].date <= d)).flat_map(|id| m.postings(id)).filter(|q| q.account == p.account) {
                *held.entry(q.amount.commodity).or_default() += q.amount.quantity;
            }
            held.retain(|_, q| !q.is_zero());
            if !held.is_empty() && !held.contains_key(&p.amount.commodity) {
                let q = super::padded(p.amount.quantity.abs(), m.places(&p.amount.commodity));
                let balance: Vec<String> = held.iter().map(|(c, b)| format!("{} {c}", super::padded(*b, m.places(c)))).collect();
                let c = &p.amount.commodity;
                v.push(Violation {
                    code: "N12",
                    what: format!(
                        "{} holds {}, and this moves {q} {c} through it; an account holds one commodity at a time: {}",
                        p.account,
                        super::explain::and(&balance),
                        match op {
                            Op::Revert { .. } => "a reversal moves what its entry moved, where it did: book the opposite as an entry of its own instead, which goes to the account for its commodity".to_string(),
                            _ => format!("post {c} to an account of its own, or to this one once its balance is nought"),
                        }
                    ),
                    of: apart(&p),
                });
                break;
            }
        }
    }
    // Dated back, an entry may leave an account holding two commodities on
    // a later day: refused, on the first such day it brings about.
    if let Some(e) = added {
        let mut seen: Vec<String> = vec![];
        for p in n.postings(n.entries.len()) {
            // One named after a commodity holds it alone: N12 and I-A3 say so.
            if seen.contains(&p.account) || m.base_of(&p.account) != p.account {
                continue;
            }
            seen.push(p.account.clone());
            let before: BTreeSet<Date> = m.holdings(&p.account).into_iter().filter(|(_, h)| h.len() > 1).map(|(d, _)| d).collect();
            if let Some((d, h)) = n.holdings(&p.account).into_iter().find(|(d, h)| h.len() > 1 && *d > e.date && !before.contains(d)) {
                let h: Vec<String> = h.into_iter().collect();
                // A reversal moves what its entry moved, where it did: no
                // date mends that while the account holds another since.
                let mend = match op {
                    Op::Revert { .. } => "a reversal moves what its entry moved, where it did: book the opposite as an entry of its own instead, which goes to the account for its commodity".to_string(),
                    _ => format!("date it on or after {d}, or post it to an account of its own"),
                };
                v.push(Violation {
                    code: "N12",
                    what: format!("{} would hold {} from {d}, as this is dated {}, before then; an account holds one commodity at a time: {mend}", p.account, super::explain::and(&h), e.date),
                    of: apart(&p),
                });
                break;
            }
        }
    }
    // Paid at a cost from an account holding the debt's own commodity, and
    // none of the cost's, itself or in its account for it: the cost is
    // what is amiss, not a sum owed in the cost's commodity.
    if let (Some(e), Op::Pay { debt, cost: Some(cost), from, .. }) = (added, op) {
        // Named as the account in the cost's commodity, or as the one it is under.
        let from = &m.base_of(from).to_string();
        let on = Some(e.date);
        let held = m.held_on(from, on);
        let there = suffixed_on(m, from, &cost.commodity, on);
        if let Some(d) = m.debt(*debt).map(|d| d.owed.commodity).filter(|d| held.contains_key(d) && *d != cost.commodity) {
            if there != *from && !m.held_on(&there, on).contains_key(&cost.commodity) {
                let balance: Vec<String> = held.iter().map(|(c, b)| super::explain::amount(m, *b, c)).collect();
                let c = &cost.commodity;
                v.push(Violation {
                    code: "N12",
                    what: format!("{from} holds {}, the debt's own commodity, and no {c}, itself or in {there}, to pay its cost of {} with: a payment from it in {d} is given with no cost", super::explain::and(&balance), super::explain::amount(m, cost.quantity.abs(), c)),
                    of: Subject::Field("cost"),
                });
            }
        }
    }
    // What a statement shows moved as booked: reversing it would book a
    // movement no bank made. The other side is corrected instead.
    if let Op::Revert { entry, .. } = op {
        if let Some(((a, c, d), _)) = m.statements.iter().find(|(_, s)| s.clears.iter().any(|r| r.entry == *entry)) {
            v.push(Violation {
                code: "N9",
                what: format!("{} moved money the statement of {} in {c} on {d} shows, as it was booked: reverting it, on any day, would book a movement that never was; {} was booked to, if that was wrong, is put right by an entry of its own", name(m, *entry), m.base_of(a), match &m.entries[*entry - 1].kind {
                    Kind::Payment { of, .. } => format!("what {}, which it paid,", name(m, *of)),
                    _ => "what its other side".to_string(),
                }),
                of: Subject::Shown { account: m.base_of(a).to_string(), commodity: c.clone(), paid: matches!(m.entries[*entry - 1].kind, Kind::Payment { .. }) },
            });
            // Whatever its date, it is refused: no advice to date it later.
            v.retain(|x| x.code != "N7");
        }
    }
    // The same bill twice. Under the same number of the supplier's, owing
    // the same on the same account, whatever its date and whatever it is
    // said to be: a supplier numbers each bill once. Without a number, what
    // is owed on the same account within a week either side, however the
    // bill was split among expenses — a bill booked again on the day it
    // came — unless it is said to be another.
    // A bill whose reversal is reverted stands again, and is held to its
    // number as one booked now; that it is like another was said when it was
    // booked.
    let standing = m.standing();
    let stands = n.standing();
    let again: Vec<EntryId> = if matches!(op, Op::Revert { .. }) { (1..=m.entries.len()).filter(|&id| !standing[id] && stands[id]).collect() } else { vec![] };
    let booked = match op {
        Op::Bill { again, .. } if added.is_some() => vec![(n.entries.len(), *again)],
        _ => again.iter().filter(|&&id| matches!(m.entries[id - 1].kind, Kind::Bill(..))).map(|&id| (id, true)).collect(),
    };
    for (id, again) in booked {
        let (Some(new), e) = (n.debt(id), &n.entries[id - 1]) else { continue };
        let near = |d: Date| (d - e.date).get_days().abs() <= BILL_WEEK;
        let (number, partner) = match &e.kind {
            Kind::Bill(_, more) => (more.number.as_str(), more.partner.as_ref()),
            _ => ("", None),
        };
        // Bills of two partners: their numbers say nothing of each other.
        let number_key = bill_number_key(number);
        let same_number = |k: &Kind| matches!(k, Kind::Bill(_, more) if !number_key.is_empty() && bill_number_key(&more.number) == number_key && !matches!((partner, &more.partner), (Some(a), Some(b)) if a != b));
        let owes_same = |id: EntryId| standing[id] && matches!(m.entries[id - 1].kind, Kind::Bill(..)) && m.debt(id).as_ref() == Some(&new);
        // Of one partner, under one number of theirs, whatever either owes.
        let same_partner = |id: EntryId| partner.is_some() && standing[id] && matches!(&m.entries[id - 1].kind, Kind::Bill(_, more) if more.partner.as_ref() == partner);
        let q = super::padded(new.owed.quantity, m.places(&new.owed.commodity));
        // The standing bill's number as it holds it, which `abo bills` shows.
        let theirs = |id: EntryId| match &m.entries[id - 1].kind {
            Kind::Bill(_, more) => more.number.clone(),
            _ => number.to_string(),
        };
        if let Some(id) = (1..=m.entries.len()).find(|&id| same_partner(id) && same_number(&m.entries[id - 1].kind)) {
            let number = theirs(id);
            v.push(Violation {
                code: "N8",
                what: format!("{}, dated {}, is the bill of partner {} under their number {number}; a supplier numbers each bill once, so this is that bill", name(m, id), m.entries[id - 1].date, partner.unwrap()),
                of: Subject::Entry(id),
            });
        } else if let Some(id) = (1..=m.entries.len()).find(|&id| owes_same(id) && same_number(&m.entries[id - 1].kind)) {
            let number = theirs(id);
            v.push(Violation {
                code: "N8",
                what: format!("{}, dated {}, under the supplier's number {number}, owes the same, {q} {}, on {}; a supplier numbers each bill once, so this is that bill", name(m, id), m.entries[id - 1].date, new.owed.commodity, new.account),
                of: Subject::Entry(id),
            });
        } else if let Some(id) = (1..=m.entries.len()).find(|&id| !again && owes_same(id) && near(m.entries[id - 1].date)) {
            no!("N8", "{}, dated {}, owes the same, {q} {}, on {}; to book another like it, say it is another", name(m, id), m.entries[id - 1].date, new.owed.commodity, new.account);
        }
    }
    // So with an invoice under an agreement that stands again: it was under
    // the version in force when it was booked, and would be under the one in
    // force now.
    // ponytail: the state does not say which version came after the invoice,
    // so any two in effect by its day refuse it; keep the entry count with
    // each version if that ever refuses one that did not change.
    for id in again {
        let Some((a, day)) = m.under(id).and_then(|a| Some((a, m.invoice_day(id)?))) else { continue };
        if m.agreements.get(a).is_some_and(|x| x.versions.iter().filter(|v| v.from <= day).count() > 1) {
            no!("N10", "{} is for {day}, under agreement {a}, of which more than one version took effect by then: made to stand again, it could be under another than it was booked under; book it again instead", name(m, id));
        }
    }
    // What was issued keeps its version: no version takes effect on or
    // before the day a standing invoice under the agreement is for, which
    // is under the one in force then.
    if let Op::Amend { id, version } = op {
        if let Some(a) = m.agreements.get(id) {
            if a.status != AgreementStatus::Active {
                no!("N11", "agreement {id} is not active, {}, its last day {}; an agreement not active takes no new version", status_word(&a.status), a.ended_on().unwrap());
            }
            let standing = m.standing();
            if let Some(last) = m.invoices_under(id, &standing).into_iter().max_by_key(|&e| m.invoice_day(e)).filter(|&e| m.invoice_day(e).is_some_and(|d| version.from <= d)) {
                let day = m.invoice_day(last).unwrap_or_default();
                no!("N10", "{} is for {day}, under agreement {id} and the version in force then; a new version takes effect after {day}", name(m, last));
            }
        }
    }
    if let Op::AgreementEnd { id, .. } = op {
        if let Some(a) = m.agreements.get(id).filter(|a| a.status != AgreementStatus::Active) {
            no!("N11", "agreement {id} is {} already, its last day {}; what became of it does not change but by undo", status_word(&a.status), a.ended_on().unwrap());
        }
    }
    v
}

/// An agreement's status, said: terminated, or subsumed by another.
fn status_word(s: &AgreementStatus) -> String {
    match s {
        AgreementStatus::Terminated { .. } => "terminated".into(),
        AgreementStatus::Subsumed { by, .. } => format!("subsumed by {by}"),
        AgreementStatus::Active => "active".into(),
    }
}
