//! What a command asks for (MODEL.md §5.6): its words read into the
//! operations it makes, by the one function that does, whoever gives them: a
//! terminal, a form, or a line of the log.

use super::args::*;
use crate::input;
use crate::model::{self, Books, Op};
use crate::{store, views};
use anyhow::{anyhow, bail, Context as _, Result};
use rust_decimal::Decimal;
use std::path::Path;

/// The file a command's words name.
#[derive(Clone, Copy)]
pub(crate) enum Paper<'a> {
    /// Its bytes, as it is given; none, where the words name none.
    Given(Option<&'a [u8]>),
    /// Its hash, as a line of the log holds it; its kind is its path's.
    Logged(Option<&'a str>),
}

impl Paper<'_> {
    /// The hash and the extension of the file at `path`.
    fn named(self, path: &Path) -> Result<(String, String)> {
        match self {
            Paper::Given(Some(b)) => Ok((store::sha256(b), store::sniff(b)?.0.to_string())),
            Paper::Given(None) => bail!("{}: its bytes are not given", path.display()),
            Paper::Logged(_) => Ok((self.pdf()?, path.to_string_lossy().rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default())),
        }
    }

    /// The hash of the PDF abo makes with the change: not known before.
    fn pdf(self) -> Result<String> {
        match self {
            Paper::Given(_) => Ok("0".repeat(64)),
            Paper::Logged(h) => h.map(String::from).ok_or_else(|| anyhow!("the line names no file, and the command writes one")),
        }
    }
}

/// What words ask for.
pub(crate) struct Asked {
    pub ops: Vec<Op>,
    /// The words with all they leave out written, where they make more than
    /// one operation: of one alone, `command::argv` writes it.
    pub words: Option<Vec<String>>,
}

/// The operations `words`, `abo` left off, ask for on `m`. What they leave
/// out is taken from `m` and `day`, today, here and nowhere else. None for a
/// command outside the state, under `corporate/`.
pub(crate) fn read(words: &[String], m: &Books, day: model::Date, paper: Paper) -> Result<Asked> {
    let cli = super::parsed(words).map_err(anyhow::Error::msg)?;
    let on = |d: Option<&str>| on(day, d);
    // A flag given blank, as a form gives a field left so, is none, and is
    // not what the books would have for one left out.
    let some = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
    let given = |d: Option<String>| some(d).map(|d| on(Some(&d))).transpose();
    let link = |partner, agreement| model::Link { partner: some(partner), agreement: some(agreement) };
    let filed = |d: Option<String>| some(d).map(|d| input::filed(m, &d)).transpose();
    // Dated as its document, unless said; the model refuses an earlier date,
    // and a document not filed.
    let dated = |d: Option<&str>, document: &Option<String>| match (d.filter(|d| !d.trim().is_empty()), document.as_ref().and_then(|h| m.documents.get(h))) {
        // Its day, or the first open one where that is closed (N2).
        (None, Some(doc)) => Ok(m.config.company.closed_through.filter(|c| doc.date <= *c).and_then(|c| c.tomorrow().ok()).unwrap_or(doc.date)),
        (d, _) => on(d),
    };
    let one = |op: Op| Ok(Asked { ops: vec![op], words: None });
    match cli.cmd {
        Cmd::Post { date, description, document, partner, agreement, postings } => {
            let postings = input::postings(m, &postings)?;
            let document = filed(document)?;
            one(Op::Post { date: dated(date.as_deref(), &document)?, description, postings, link: link(partner, agreement), document })
        }
        Cmd::File { date, issuer, bill, src } => {
            // An entry's id, or an agreement's version: `acme-hosting/2`.
            // `06` is no id, as abo writes none so (MODEL.md §2.7).
            let of = match bill.as_deref().map(|b| (b, b.rsplit_once('/'))) {
                None => None,
                Some((_, Some((a, n)))) => Some(model::Of::Version(a.to_string(), n.parse().map_err(|_| anyhow!("--for {a}/{n}: {n} is not a version's number, such as 1"))?)),
                Some((b, None)) => Some(model::Of::Entry(b.parse().ok().filter(|_| !b.starts_with('0')).ok_or_else(|| input::Unreadable(format!("--for {b} is neither an entry's id, as `abo entries` shows it, nor an agreement's version, such as acme-hosting/2")))?)),
            };
            let (sha256, ext) = paper.named(&src)?;
            one(input::filing(m, sha256, ext, given(date)?, issuer.as_deref().unwrap_or_default(), of)?)
        }
        Cmd::Unfile { document } => one(Op::Unfile { sha256: input::filed(m, &document)? }),
        Cmd::Bill { date, description, document, again, number, due, partner, paid_on, scan, issuer, postings } => {
            // A scan filed with it, dated as the bill: one change.
            let scanned = match &scan {
                Some(path) => {
                    let (sha256, ext) = paper.named(path)?;
                    Some(input::filing(m, sha256, ext, Some(on(date.as_deref())?), issuer.as_deref().unwrap_or_default(), None)?)
                }
                None => None,
            };
            let document = match &scanned {
                Some(Op::File { sha256, .. }) => Some(sha256.clone()),
                _ => filed(document)?,
            };
            let date = dated(date.as_deref(), &document)?;
            let typed = input::postings(m, &postings)?;
            let more = model::BillMore { number: number.unwrap_or_default(), due: given(due)?, partner: some(partner) };
            let paid_on = given(paid_on)?;
            let paid = m.paid_at_once(&typed).ok().flatten();
            let bill = |postings, document| Op::Bill { date, description: description.clone(), postings, document, again, more: more.clone() };
            // As typed, the one command of all it makes (MODEL.md §5.4).
            let words = (scanned.is_some() || paid.is_some()).then(|| crate::command::bill(&bill(typed.clone(), document.clone().filter(|_| scanned.is_none())), paid_on, scanned.as_ref(), m));
            let mut ops: Vec<Op> = scanned.into_iter().collect();
            // Paid when it came: the bill and its payment, dated --paid-on,
            // else as the bill.
            match paid {
                Some(p) => ops.extend([bill(p.postings, document), Op::Pay { debt: m.entries.len() + 1, date: paid_on.unwrap_or(date), amount: p.amount, from: p.from, cost: p.cost }]),
                None => {
                    ops.push(bill(typed, document));
                    // Nothing for --paid-on to date: refused as the bill alone
                    // would be, in its own words, or else said so.
                    if paid_on.is_some() {
                        let mut n = m.clone();
                        for op in &ops {
                            n = model::apply(&n, op, day).map_err(store::Refused::of)?;
                        }
                        bail!("--paid-on dates the payment of a bill paid when it came, and these postings book a bill as they stand, not a bill and its payment (MODEL.md G-O13): leave --paid-on out; to pay it on another day, book the bill crediting what is owed, then pay it, its day given as --date: `abo pay --help`");
                    }
                }
            }
            Ok(Asked { ops, words })
        }
        Cmd::Invoice { mut to, mut partner, mut agreement, period, like, items, date, due_days, vat_rate, currency, reference, mut pay_to, note, mut customer_tax_id, income, vat_reason, preview: _ } => {
            let date = on(date.as_deref())?;
            // Like another: what it says, to whom it was, unless given.
            let like = match &some(like) {
                Some(n) => {
                    let id = input::debt(m, n)?;
                    let Some(model::Kind::Debt(model::Debt::Issued { content: c, .. })) = m.entry(id).map(|e| &e.kind) else { bail!("--like {n}: {n} is not an invoice") };
                    if agreement.is_none() {
                        agreement = c.agreement.clone();
                    }
                    if to.is_empty() && partner.is_none() {
                        match m.partner_of(id) {
                            Some(p) => partner = Some(p.clone()),
                            None => {
                                to = c.customer.lines().map(String::from).collect();
                                if customer_tax_id.is_empty() {
                                    customer_tax_id = c.customer_tax_id.clone();
                                }
                            }
                        }
                    }
                    // How it is paid, but by an option there is no more.
                    if pay_to.is_empty() {
                        pay_to = views::paid_by(m, id);
                    }
                    views::fields_of(m, id)
                }
                None => None,
            };
            let (partner, agreement) = (some(partner), some(agreement));
            to.retain(|l| !l.trim().is_empty() || partner.is_none());
            let period = some(period).as_deref().map(input::period).transpose()?;
            // Under an agreement, what is not given is its invoice template's,
            // of the version in force on the day it is for: its period's first.
            let day = period.as_ref().map_or(date, |p| p.from);
            let template = agreement.as_ref().and_then(|a| m.agreements.get(a)).and_then(|a| a.template_on(day)).cloned();
            let draft = views::brought(m, like.or(template).unwrap_or_default(), vat_rate.as_deref());
            let why_none = vat_reason.clone().filter(|r| !r.trim().is_empty());
            let from = |given: Option<String>, k: &str| given.or_else(|| draft.get(k).cloned()).unwrap_or_default();
            let (reference, note, vat_reason) = (from(reference, "reference"), from(note, "note"), from(vat_reason, "vat_reason"));
            let currency = some(currency.or_else(|| draft.get("currency").cloned()));
            let income = some(income.or_else(|| draft.get("income").cloned()));
            let registered = !matches!(m.config.vat, model::Vat::None);
            let vat_rate = some(vat_rate.or_else(|| draft.get("vat_rate").cloned()))
                .map(|r| Decimal::from_str_exact(r.trim().trim_end_matches('%').trim()).map_err(|_| input::Unreadable(format!("the VAT rate {r:?} is not a number, such as 21 or 5.5"))))
                .transpose()?;
            let due_days = some(due_days.or_else(|| draft.get("due_days").cloned()))
                .map(|d| d.trim().parse::<i64>().map_err(|_| input::Unreadable(format!("{d} days is not a whole number of them"))))
                .transpose()?;
            let items = if items.is_empty() { draft.get("items").map(|i| i.lines().map(String::from).collect()).unwrap_or_default() } else { items };
            let items: Vec<String> = items.into_iter().filter(|i| !i.trim().is_empty()).collect();
            let lines: Vec<model::Line> = items.iter().enumerate().map(|(n, raw)| input::line(n + 1, raw)).collect::<Result<_>>()?;
            let commodity = currency.unwrap_or_else(|| m.config.company.currency.clone());
            // An option's id, or the start of one alone; anything else the model refuses.
            // One given blank is none: every option, as with none given (§5.6).
            let pay_to = pay_to
                .into_iter()
                .filter(|id| !id.trim().is_empty())
                .map(|id| match m.config.payment.keys().filter(|k| k.starts_with(&id)).collect::<Vec<_>>()[..] {
                    [k] if !m.config.payment.contains_key(&id) => k.clone(),
                    _ => id,
                })
                .collect();
            let more = model::InvoiceMore { customer_tax_id, income, due_days, pay_to, to: partner, agreement, period };
            let tax_id = more.to.as_ref().and_then(|p| m.partners.get(p)).filter(|_| more.customer_tax_id.trim().is_empty()).map_or(more.customer_tax_id.as_str(), |p| p.tax_id.as_str());
            if let Some(why) = why_none {
                let rate = vat_rate.unwrap_or_else(|| m.vat_rate_for(tax_id));
                if !registered {
                    bail!("--vat-reason says why no VAT is charged, {why:?}, and vat.method is none: the company is not VAT registered, which is the reason its invoices say. Leave it out");
                }
                if !rate.is_zero() {
                    bail!("--vat-reason says why no VAT is charged, {why:?}, and this invoice charges {}%: leave it out, or give --vat-rate 0", rate.normalize());
                }
            }
            one(Op::Invoice { date, customer: to.join("\n"), commodity, lines, rate: vat_rate, reason: vat_reason, reference, note, pdf: paper.pdf()?, more })
        }
        Cmd::Credit { date, note, number } => one(Op::Credit { invoice: input::debt(m, &number)?, date: on(date.as_deref())?, note, pdf: paper.pdf()? }),
        Cmd::Pay { debt, number, amount, from, cost, date } => {
            let id = input::debt_or_number(m, debt.as_deref(), number.as_deref())?;
            let amount = debt_amount(m, id, some(amount).as_deref(), true)?.unwrap_or_else(|| m.to_pay(id));
            let cost = some(cost).map(|c| input::amount(m, &c)).transpose()?;
            // In what is paid: the debt's commodity, or the cost's.
            // Not named: the option's account, which the payment books in
            // its commodity's, and says so (`filled`).
            let from = some(from).unwrap_or_else(|| {
                let owed = m.debt(id).map(|d| d.owed.commodity).unwrap_or_default();
                let a = m.paid_from_in(cost.as_ref().map_or(&owed, |c| &c.commodity));
                let base = m.base_of(&a);
                // Its option's account, where it is that account's in the
                // commodity, so that what is booked says so (`filled`).
                let options = || m.config.payment.values();
                if options().any(|o| o.account == base) && !options().any(|o| o.account == a) { base.to_string() } else { a }
            });
            one(Op::Pay { debt: id, date: on(date.as_deref())?, amount, from, cost })
        }
        Cmd::WriteOff { debt, number, amount, credit, to, date, document } => {
            let id = input::debt_or_number(m, debt.as_deref(), number.as_deref())?;
            let amount = debt_amount(m, id, some(amount).as_deref(), false)?;
            let document = filed(document)?;
            one(Op::WriteOff { debt: id, date: dated(date.as_deref(), &document)?, to, amount, credit, document })
        }
        Cmd::Revert { date, entry, with, number, document } => {
            let document = document.map(|p| paper.named(&p)).transpose()?;
            let (entry, mut date) = (input::debt(m, &entry)?, on(date.as_deref())?);
            // What goes with it is worked out as it is typed, and named in
            // the log, where it is that and no other.
            let mut ids = with.iter().map(|e| input::debt(m, e)).collect::<Result<Vec<_>>>()?;
            ids.retain(|id| *id != entry);
            if let (true, Paper::Given(_)) = (ids.is_empty(), paper) {
                // Refused, it is refused for what would go back with it.
                let (Ok((all, day)) | Err((all, day, _))) = model::reverting(m, entry, date, day);
                ids = all.into_iter().filter(|id| *id != entry).collect();
                date = day;
            } else {
                // Named or found, they go back on one day: the latest of theirs.
                date = ids.iter().filter_map(|&id| Some(m.entry(id)?.date)).fold(date, std::cmp::max);
            }
            ids.sort_by(|a, b| b.cmp(a));
            ids.dedup();
            let last = Op::Revert { entry, date, number, document };
            let words = (!ids.is_empty()).then(|| crate::command::revert_with(&last, &ids, m));
            let ops = ids.into_iter().map(|entry| Op::Revert { entry, date, number: None, document: None }).chain([last]).collect();
            Ok(Asked { ops, words })
        }
        Cmd::BookInvoice { number, description, date, due, partner, agreement, document, postings } => {
            let document = document.map(|p| paper.named(&p)).transpose()?;
            let postings = input::postings(m, &postings)?;
            one(Op::External { date: on(date.as_deref())?, description, postings, more: model::ExternalMore { number, due: given(due)?, partner: some(partner), agreement: some(agreement) }, document })
        }
        Cmd::Record { account, commodity, date, balance, all, clears } => {
            let (account, commodity) = statement_account(m, some(account).unwrap_or_else(|| m.paid_from()), some(commodity), "record --account")?;
            let date = on(date.as_deref())?;
            let mut clears: std::collections::BTreeSet<model::PostingRef> = clears.iter().map(|c| input::posting_ref(c)).collect::<Result<_>>()?;
            if all {
                let cleared: std::collections::BTreeSet<_> = m.statements.values().flat_map(|st| st.clears.iter().copied()).collect();
                // Of `Assets:Bank` in CHF: its postings and `Assets:Bank:CHF`'s alike.
                clears.extend(m.all_postings().into_iter().filter(|(r, d, p)| m.same(&p.account, &account) && p.amount.commodity == commodity && *d <= date && !cleared.contains(r)).map(|(r, ..)| r));
            }
            let balance = input::balance(&commodity, &balance)?;
            one(Op::Record { account, commodity, date, balance, clears })
        }
        // The commodity as `record` and `reconcile` take it.
        Cmd::Unrecord { account, commodity } => {
            let (account, commodity) = statement_account(m, some(account).unwrap_or_else(|| m.paid_from()), some(commodity), "unrecord --account")?;
            one(Op::Unrecord { account, commodity })
        }
        Cmd::Config { change: Some(ConfigCmd::Set { after_today, key, value }) } => one(Op::ConfigSet { key, value, after_today }),
        Cmd::Config { change: Some(ConfigCmd::Unset { key }) } => one(Op::ConfigUnset { key }),
        Cmd::Company { name, address, country, tax_id } => one(Op::Company { name, address: (!address.is_empty()).then(|| address.join("\n")), country, tax_id }),
        // The flags answer the option's questions, as the terminal and the
        // form do: what is not given is what they offer.
        Cmd::PaymentOptions { change: Some(PaymentCmd::Add { id, parts }) } => {
            let id = id.context("an option added with flags, or --ni, needs an id, a word of small letters, digits and dashes, given after add, with its details as flags: `abo payment-options add --help`")?;
            let mut answers = parts.answers();
            answers.insert("id".into(), id);
            let (id, option) = super::prompt::flagged_option(m, answers)?;
            one(Op::OptionAdd { id, option })
        }
        Cmd::PaymentOptions { change: Some(PaymentCmd::Edit { id, new_id, parts }) } => one(Op::OptionEdit { id: option_named(m, &id)?, new_id, change: parts.change() }),
        // Removed by its whole id alone: the start of one may name another than meant.
        Cmd::PaymentOptions { change: Some(PaymentCmd::Remove { id }) } => match option_named(m, &id)? {
            k if k != id => {
                let what = format!("there is no payment option {id}: {k} is, and an option is removed by its whole id");
                let of = model::Subject::Do(vec![["payment-options", "remove", &k].iter().map(|w| w.to_string()).collect()]);
                Err(store::Refused::of(vec![model::Violation { of, ..model::Violation::new("OP", what) }]).into())
            }
            _ => one(Op::OptionRemove { id }),
        },
        Cmd::Account { change: Some(AccountCmd::Add { account }) } => one(Op::AccountAdd(account)),
        Cmd::Account { change: Some(AccountCmd::Remove { account }) } => one(Op::AccountRemove(account)),
        Cmd::Account { change: Some(AccountCmd::Move { date, names }) } => {
            let date = on(date.as_deref())?;
            anyhow::ensure!(!names.is_empty() && names.len().is_multiple_of(2), "accounts are moved in pairs, each its name and then its new one");
            let ops: Vec<Op> = names.chunks(2).map(|p| Op::AccountMove { from: p[0].clone(), to: p[1].clone(), date }).collect();
            let words = (ops.len() > 1).then(|| crate::command::moves(&names, date));
            Ok(Asked { ops, words })
        }
        Cmd::Commodity { change: Some(CommodityCmd::Add { code, places }) } => {
            // How many the model says (I-K0): here, only that it is a number.
            let places = places.trim().parse().map_err(|_| input::Unreadable(format!("{places} is not a number of places: the digits after the point, 0 to 8, such as 2")))?;
            one(Op::CommodityAdd(code, places))
        }
        Cmd::Commodity { change: Some(CommodityCmd::Remove { code }) } => one(Op::CommodityRemove(code)),
        Cmd::Price { change: Some(PriceCmd::Add { date, code, price }) } => {
            // The date first, as typed: left out, the commodity takes its place.
            if model::ymd(&date).is_none() && date.starts_with(|c: char| c.is_alphabetic()) && date.trim() != "today" {
                bail!("{date} is not a date: a price is added with the date first, such as 2026-09-30, then what is priced, then its price: `abo price add --help`");
            }
            one(Op::PriceAdd { of: code, date: on(Some(&date))?, price: input::amount(m, &price.join(" "))? })
        }
        Cmd::Price { change: Some(PriceCmd::Remove { date, code }) } => one(Op::PriceRemove { of: code, date: on(Some(&date))? }),
        Cmd::Partner { change: Some(PartnerCmd::Add { id, details, employee, shareholder }) } => {
            let name = details.name.context("a partner's name is needed: --name")?;
            let partner = model::Partner { lines: joined(&name, &details.address.join("\n")), tax_id: details.tax_id.unwrap_or_default(), employee: yes_no("employee", employee)?.unwrap_or(false), shareholder: yes_no("shareholder", shareholder)?.unwrap_or(false) };
            one(Op::PartnerAdd { id, partner })
        }
        Cmd::Partner { change: Some(PartnerCmd::Edit { id, details, employee, shareholder }) } => {
            // Of the name and the address, the one not given is no part of it.
            let address = (!details.address.is_empty()).then(|| details.address.join("\n"));
            one(Op::PartnerEdit { id, name: details.name, address, tax_id: details.tax_id, employee: yes_no("employee", employee)?, shareholder: yes_no("shareholder", shareholder)? })
        }
        Cmd::Partner { change: Some(PartnerCmd::Remove { id }) } => one(Op::PartnerRemove { id }),
        // Added, its signed copy filed, the one it replaces ended: one change.
        Cmd::Agreement { change: Some(AgreementCmd::Add { id, parties, version, scan, signed, replaces }) } => {
            let version = version.version(day, m, None, false)?;
            let from = version.from;
            let copy = scan.map(|p| signed_copy(m, paper.named(&p)?, given(signed)?.unwrap_or(from), &id, 1, parties.first())).transpose()?;
            let replaces = some(replaces);
            let ended = replaces.as_ref().map(|old| -> Result<Op> { Ok(Op::AgreementEnd { id: old.clone(), status: model::AgreementStatus::Subsumed { by: id.clone(), on: from.yesterday()? } }) }).transpose()?;
            let add = Op::AgreementAdd { id, parties, version };
            let words = (copy.is_some() || ended.is_some()).then(|| crate::command::agreement(&add, copy.as_ref(), replaces.as_deref(), m));
            Ok(Asked { ops: std::iter::once(add).chain(copy).chain(ended).collect(), words })
        }
        // What is not given is the version's in force from then.
        Cmd::Agreement { change: Some(AgreementCmd::Amend { id, version, no_template, scan, signed }) } => {
            let from = on(Some(version.from.as_deref().context("--from is needed: the day the new terms begin")?))?;
            let a = m.agreements.get(&id);
            let base = a.and_then(|a| a.versions.get(a.in_force(from).unwrap_or(a.versions.len()).checked_sub(1)?));
            let version = version.version(day, m, base, no_template)?;
            // Of no agreement: refused as without a scan, not for its name.
            let copy = scan.zip(a).map(|(p, a)| signed_copy(m, paper.named(&p)?, given(signed)?.unwrap_or(from), &id, a.versions.len() + 1, a.parties.first())).transpose()?;
            let amend = Op::Amend { id, version };
            let words = copy.is_some().then(|| crate::command::agreement(&amend, copy.as_ref(), None, m));
            Ok(Asked { ops: std::iter::once(amend).chain(copy).collect(), words })
        }
        Cmd::Agreement { change: Some(AgreementCmd::Terminate { id, until }) } => one(Op::AgreementEnd { id, status: model::AgreementStatus::Terminated { on: on(until.as_deref())? } }),
        Cmd::Agreement { change: Some(AgreementCmd::Subsume { id, by, until }) } => one(Op::AgreementEnd { id, status: model::AgreementStatus::Subsumed { by, on: on(until.as_deref())? } }),
        Cmd::Agreement { change: Some(AgreementCmd::Remove { id }) } => one(Op::AgreementRemove { id }),
        Cmd::Comment { entry, text, number } => {
            // By --number, the one word given is what to say.
            let (entry, text) = match (text, &number) {
                (Some(t), None) => (Some(entry), t),
                (None, Some(_)) => (None, entry),
                _ => bail!("give the bill's id or the invoice's number and what to say; or --number and what to say"),
            };
            one(Op::Comment { of: input::debt_or_number(m, entry.as_deref(), number.as_deref())?, text })
        }
        Cmd::Uncomment { id } => one(Op::Uncomment { id: id.trim().parse().map_err(|_| input::not_found(format!("there is no comment {id}: give its id, as `abo comments` shows it")))? }),
        // Outside the state (MODEL.md §10).
        Cmd::Corporate { change: Some(CorporateCmd::Add { .. } | CorporateCmd::Mkdir { .. } | CorporateCmd::Mv { .. } | CorporateCmd::Rm { .. }) } => Ok(Asked { ops: vec![], words: None }),
        _ => bail!("not a command that changes the books"),
    }
}

/// A date as written; `day` where it is left out, or `today`.
fn on(day: model::Date, d: Option<&str>) -> Result<model::Date> {
    match d {
        Some(d) if d.trim() != "today" => input::day(Some(d)),
        _ => Ok(day),
    }
}

/// The signed copy of version `n` of agreement `id`, filed with it in the
/// name of its first party, as `abo file --for` files it.
fn signed_copy(m: &Books, (sha256, ext): (String, String), date: model::Date, id: &str, n: usize, party: Option<&String>) -> Result<Op> {
    input::filing(m, sha256, ext, Some(date), party.map_or("", String::as_str), Some(model::Of::Version(id.into(), n)))
}

/// A payment option by its id, or the start of one alone; an id that names
/// none is the model's to refuse.
pub(crate) fn option_named(m: &Books, id: &str) -> Result<String> {
    let options = &m.config.payment;
    match &options.keys().filter(|k| k.starts_with(id)).collect::<Vec<_>>()[..] {
        _ if options.contains_key(id) => Ok(id.to_string()),
        [k] => Ok((*k).clone()),
        [] => Ok(id.to_string()),
        some => bail!("{id} is the start of more than one payment option: {}", some.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")),
    }
}

/// `--amount` of pay or write-off: in the debt's commodity, written or not;
/// none where not given. Of what is no debt, what it owes is not asked:
/// paying it, or writing it off, is refused as it is. `cost`: what was
/// paid in another commodity is `--cost`, as the refusal says.
fn debt_amount(b: &model::Books, id: usize, amount: Option<&str>, cost: bool) -> Result<Option<Decimal>> {
    let Some(a) = amount else { return Ok(None) };
    input::amount_owed(b, id, a, cost).context("--amount")
}

/// The account a statement is of, and its commodity: under one with an
/// account for each commodity, the commodity's, or the one alone; the
/// commodity, as given, or the one the account is named after or holds,
/// else the company's.
pub(crate) fn statement_account(b: &Books, account: String, commodity: Option<String>, cmd: &str) -> Result<(String, String)> {
    let mut account = b.now(&account);
    if b.accounts.contains(&account) && !b.postable(&account) {
        let per: Vec<&String> = b.accounts.iter().filter(|a| a.len() > account.len() && a.starts_with(&account) && b.base_of(a) == account).collect();
        match (&commodity, &per[..]) {
            (Some(c), _) => account = model::suffixed(b, &account, c),
            (None, [one]) => account = (*one).clone(),
            (None, [first, ..]) => bail!(
                "{account} has an account under it for each commodity, {}: a statement is of one, `abo {cmd} {first}`",
                per.iter().map(|a| a.as_str()).collect::<Vec<_>>().join(", ")
            ),
            (None, []) => {}
        }
    }
    // What it holds with its accounts in commodities: one account in each.
    let mut held: Vec<String> = b.balances().into_keys().filter(|(a, _)| b.same(a, &account)).map(|(_, c)| c).collect();
    held.dedup();
    let commodity = commodity
        .or_else(|| account.rsplit_once(':').map(|(_, c)| c.to_string()).filter(|c| b.commodities.contains_key(c)))
        .or_else(|| (held.len() == 1).then(|| held[0].clone()))
        .unwrap_or_else(|| b.config.company.currency.clone());
    Ok((account, commodity))
}

fn yes_no(flag: &str, e: Option<String>) -> Result<Option<bool>> {
    e.map(|e| match e.as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => bail!("--{flag} takes yes or no, not {e}"),
    })
    .transpose()
}

/// A name and an address as a partner's lines: the first the name, blank or
/// not, for the model to refuse (I-T1).
fn joined(name: &str, address: &str) -> String {
    format!("{name}\n{address}")
}

impl VersionFlags {
    /// The version these flags say, over `base`, the one in force, for an
    /// amendment: what they do not give is its.
    fn version(&self, day: model::Date, b: &Books, base: Option<&model::Version>, no_template: bool) -> Result<model::Version> {
        let from = match &self.from {
            Some(d) => on(day, Some(d))?,
            None => bail!("--from is needed: the day it takes effect"),
        };
        let until = match self.until.as_deref() {
            Some("") => None,
            Some(d) => Some(on(day, Some(d))?),
            None => base.and_then(|v| v.until),
        };
        if no_template {
            if !self.template.is_empty() || self.template_from.is_some() {
                bail!("--no-template says the new version has none; it takes no --template or --template-from");
            }
            return Ok(model::Version { from, until, template: None });
        }
        let template = match &self.template_from {
            Some(e) => {
                let id = input::debt(b, e)?;
                if !b.entry(id).is_some_and(|x| x.kind.issued().is_some()) {
                    bail!("--template-from {e}: an invoice fills a template");
                }
                views::fields_of(b, id).unwrap_or_default()
            }
            None => base.and_then(|v| v.template.clone()).unwrap_or_default(),
        };
        let rate = self.template.iter().rev().find_map(|f| f.strip_prefix("vat_rate="));
        let mut template = views::brought(b, template, rate);
        // The first of a name replaces it; each after, a line more.
        let mut given: Vec<&str> = vec![];
        for f in &self.template {
            let (k, x) = f.split_once('=').with_context(|| format!("--template {f}: write it name=value"))?;
            match given.contains(&k) {
                true => template.entry(k.to_string()).or_default().push_str(&format!("\n{x}")),
                false => drop(template.insert(k.to_string(), x.to_string())),
            }
            given.push(k);
        }
        Ok(model::Version { from, until, template: Some(template) })
    }
}

