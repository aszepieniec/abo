//! A logged command read back into the operations it makes: the inverse of
//! `command::argv` (MODEL.md §5.4). What it reads is written resolved, every
//! default written out, so nothing here reads the day, a file, or a
//! question's answer: only the words, the books they are made on, and the
//! line's file.

use super::args::*;
use crate::input;
use crate::model::{self, Books, Op};
use anyhow::{anyhow, bail, Context as _, Result};

/// The operations `argv`, `abo` left off, makes on `m`; `file`, the hash of
/// the file its line writes beside the state. None for a command outside
/// the state, under `corporate/`.
pub(crate) fn ops(argv: &[String], m: &Books, file: Option<&str>) -> Result<Vec<Op>> {
    let cli = super::parsed(argv).map_err(anyhow::Error::msg)?;
    let file = || file.map(String::from).ok_or_else(|| anyhow!("the line names no file, and the command writes one"));
    let day = |d: Option<&str>| match d {
        Some(d) => input::day(Some(d)),
        None => bail!("no date: a command is logged with its date"),
    };
    let ext = |path: &str| path.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
    let one = |op: Op| Ok(vec![op]);
    match cli.cmd {
        Cmd::Post { date, description, document, partner, agreement, postings } => one(Op::Post {
            date: day(date.as_deref())?,
            description,
            postings: input::postings(m, &postings)?,
            link: model::Link { partner, agreement },
            document: document.map(|d| filed(m, &d)),
        }),
        Cmd::File { date, issuer, bill, src } => {
            let date = day(date.as_deref())?;
            let name = issuer.context("no --issuer")?;
            let path = src.to_string_lossy();
            // An external invoice's PDF, or its credit note's, by the entry's
            // id, as `abo file` reads it.
            let id = bill.as_deref().and_then(|b| b.parse::<usize>().ok().filter(|_| !b.starts_with('0')));
            let printed = id.and_then(|id| match &m.entry(id)?.kind {
                model::Kind::Debt(model::Debt::Received(model::Received { side: model::Side::ToCollect, .. })) => Some(model::Of::External(id)),
                model::Kind::Reversal { of, .. } if m.entry(*of).is_some_and(|x| x.kind.elsewhere().is_some()) => Some(model::Of::Reversal(id)),
                _ => None,
            });
            let of = match (printed, bill.as_deref().map(|b| b.rsplit_once('/'))) {
                (Some(of), _) => Some(of),
                (None, None) => None,
                (None, Some(Some((a, n)))) => Some(model::Of::Version(a.to_string(), n.parse()?)),
                (None, Some(None)) => Some(model::Of::Entry(id.context("--for names no entry")?)),
            };
            one(Op::File { sha256: file()?, date, name, ext: ext(&path), of })
        }
        Cmd::Unfile { document } => one(Op::Unfile { sha256: filed(m, &document) }),
        Cmd::Bill { date, description, document, again, number, due, partner, paid_on, scan, issuer, postings } => {
            let date = day(date.as_deref())?;
            let more = model::BillMore { number: number.unwrap_or_default(), due: due.map(|d| day(Some(&d))).transpose()?, partner };
            let filing = match &scan {
                Some(path) => Some(Op::File { sha256: file()?, date, name: issuer.context("--scan with no --issuer")?, ext: ext(&path.to_string_lossy()), of: None }),
                None => None,
            };
            let document = match &filing {
                Some(Op::File { sha256, .. }) => Some(sha256.clone()),
                _ => document.map(|d| filed(m, &d)),
            };
            let postings = input::postings(m, &postings)?;
            let paid_on = paid_on.map(|d| day(Some(&d))).transpose()?;
            let mut out: Vec<Op> = filing.into_iter().collect();
            // Paid when it came: the bill, then its payment, as `abo bill`
            // makes them.
            match m.paid_at_once(&postings) {
                Ok(Some(p)) => {
                    out.push(Op::Bill { date, description, postings: p.postings, document, again, more });
                    out.push(Op::Pay { debt: m.entries.len() + 1, date: paid_on.unwrap_or(date), amount: p.amount, from: p.from, cost: p.cost });
                }
                _ => out.push(Op::Bill { date, description, postings, document, again, more }),
            }
            Ok(out)
        }
        Cmd::Invoice { to, partner, agreement, period, items, date, due_days, vat_rate, currency, reference, pay_to, note, customer_tax_id, income, vat_reason, .. } => {
            let lines: Vec<model::Line> = items.iter().enumerate().map(|(n, raw)| input::line(n + 1, raw)).collect::<Result<_>>()?;
            one(Op::Invoice {
                date: day(date.as_deref())?,
                customer: to.join("\n"),
                commodity: currency.unwrap_or_else(|| m.config.company.currency.clone()),
                lines,
                rate: vat_rate,
                reason: vat_reason.unwrap_or_default(),
                reference: reference.unwrap_or_default(),
                note: note.unwrap_or_default(),
                pdf: file()?,
                more: model::InvoiceMore { customer_tax_id, income, due_days, pay_to, to: partner, agreement, period: period.as_deref().map(input::period).transpose()? },
            })
        }
        Cmd::Credit { date, note, number } => one(Op::Credit { invoice: input::debt(m, &number)?, date: day(date.as_deref())?, note, pdf: file()? }),
        Cmd::Pay { debt, number, amount, from, cost, date } => {
            let id = input::debt_or_number(m, debt.as_deref(), number.as_deref())?;
            let amount = super::run::debt_amount(m, id, amount.as_deref(), true)?.context("no --amount")?;
            one(Op::Pay { debt: id, date: day(date.as_deref())?, amount, from: from.context("no --from")?, cost: cost.map(|c| input::amount(m, &c)).transpose()? })
        }
        Cmd::WriteOff { debt, number, amount, credit, to, date, document } => {
            let id = input::debt_or_number(m, debt.as_deref(), number.as_deref())?;
            let amount = super::run::debt_amount(m, id, amount.as_deref(), false)?;
            one(Op::WriteOff { debt: id, date: day(date.as_deref())?, to, amount, credit, document: document.map(|d| filed(m, &d)) })
        }
        Cmd::Revert { date, entry, number, document } => {
            let document = document.map(|p| -> Result<_> { Ok((file()?, ext(&p.to_string_lossy()))) }).transpose()?;
            one(Op::Revert { entry: input::debt(m, &entry)?, date: day(date.as_deref())?, number, document })
        }
        Cmd::BookInvoice { number, description, date, due, partner, agreement, document, postings } => {
            let document = document.map(|p| -> Result<_> { Ok((file()?, ext(&p.to_string_lossy()))) }).transpose()?;
            one(Op::External {
                date: day(date.as_deref())?,
                description,
                postings: input::postings(m, &postings)?,
                more: model::ExternalMore { number, due: due.map(|d| day(Some(&d))).transpose()?, partner, agreement },
                document,
            })
        }
        Cmd::Record { account, commodity, date, balance, all: false, clears } => one(Op::Record {
            account: account.context("no --account")?,
            commodity: commodity.context("no --commodity")?,
            date: day(date.as_deref())?,
            balance,
            clears: clears.iter().map(|c| input::posting_ref(c)).collect::<Result<_>>()?,
        }),
        Cmd::Unrecord { account, commodity } => one(Op::Unrecord { account: account.context("no --account")?, commodity: commodity.context("no --commodity")? }),
        Cmd::Config { change: Some(ConfigCmd::Set { after_today, key, value }) } => one(Op::ConfigSet { key, value, after_today }),
        Cmd::Config { change: Some(ConfigCmd::Unset { key }) } => one(Op::ConfigUnset { key }),
        Cmd::Company { name, address, country, tax_id } => one(Op::Company { name, address: (!address.is_empty()).then(|| address.join("\n")), country, tax_id }),
        Cmd::PaymentOptions { change: Some(PaymentCmd::Add { id: Some(id), parts }) } => {
            let c = parts.change();
            let s = |v: Option<String>| v.unwrap_or_default();
            let option = model::PayOption {
                kind: c.kind.context("no --kind")?,
                label: s(c.label),
                holder: s(c.holder),
                iban: s(c.iban),
                bic: s(c.bic),
                network: s(c.network),
                address: s(c.address),
                bank: s(c.bank),
                details: s(c.details),
                account: s(c.account),
            };
            one(Op::OptionAdd { id, option })
        }
        Cmd::PaymentOptions { change: Some(PaymentCmd::Edit { id, new_id, parts }) } => one(Op::OptionEdit { id, new_id, change: parts.change() }),
        Cmd::PaymentOptions { change: Some(PaymentCmd::Remove { id }) } => one(Op::OptionRemove { id }),
        Cmd::Account { change: Some(AccountCmd::Add { account }) } => one(Op::AccountAdd(account)),
        Cmd::Account { change: Some(AccountCmd::Remove { account }) } => one(Op::AccountRemove(account)),
        Cmd::Account { change: Some(AccountCmd::Move { date, names }) } => moves(&names, day(date.as_deref())?),
        Cmd::Commodity { change: Some(CommodityCmd::Add { code, places }) } => one(Op::CommodityAdd(code, places)),
        Cmd::Commodity { change: Some(CommodityCmd::Remove { code }) } => one(Op::CommodityRemove(code)),
        Cmd::Price { change: Some(PriceCmd::Add { date, code, price }) } => one(Op::PriceAdd { of: code, date: day(Some(&date))?, price: input::amount(m, &price.join(" "))? }),
        Cmd::Price { change: Some(PriceCmd::Remove { date, code }) } => one(Op::PriceRemove { of: code, date: day(Some(&date))? }),
        Cmd::Partner { change: Some(PartnerCmd::Add { id, details, employee, shareholder }) } => one(Op::PartnerAdd {
            id,
            partner: model::Partner { lines: lines(details.name.unwrap_or_default(), details.address), tax_id: details.tax_id.unwrap_or_default(), employee: yes(employee)?.unwrap_or(false), shareholder: yes(shareholder)?.unwrap_or(false) },
        }),
        Cmd::Partner { change: Some(PartnerCmd::Edit { id, details, employee, shareholder }) } => one(Op::PartnerEdit {
            id,
            lines: details.name.map(|n| lines(n, details.address)),
            tax_id: details.tax_id,
            employee: yes(employee)?,
            shareholder: yes(shareholder)?,
        }),
        Cmd::Partner { change: Some(PartnerCmd::Remove { id }) } => one(Op::PartnerRemove { id }),
        Cmd::Agreement { change: Some(AgreementCmd::Add { id, parties, version, scan, signed, replaces }) } => {
            let v = version.version(m, None, false)?;
            let filed = scan.map(|p| -> Result<Op> {
                let date = signed.as_deref().map(|d| day(Some(d))).transpose()?.unwrap_or(v.from);
                Ok(Op::File { sha256: file()?, date, name: crate::repo::slug(parties.first().map_or("", String::as_str)), ext: ext(&p.to_string_lossy()), of: Some(model::Of::Version(id.clone(), 1)) })
            });
            let ended = replaces.map(|old| -> Result<Op> { Ok(Op::AgreementEnd { id: old, status: model::AgreementStatus::Subsumed { by: id.clone(), on: v.from.yesterday()? } }) });
            let mut out = vec![Op::AgreementAdd { id, parties, version: v }];
            out.extend(filed.transpose()?);
            out.extend(ended.transpose()?);
            Ok(out)
        }
        Cmd::Agreement { change: Some(AgreementCmd::Amend { id, version, no_template, scan, signed }) } => {
            let from = day(version.from.as_deref())?;
            let a = m.agreements.get(&id);
            let base = a.and_then(|a| a.versions.get(a.in_force(from).unwrap_or(a.versions.len()).checked_sub(1)?)).cloned();
            let (n, party) = a.map_or((1, String::new()), |a| (a.versions.len() + 1, a.parties.first().cloned().unwrap_or_default()));
            let filed = scan.map(|p| -> Result<Op> {
                let date = signed.as_deref().map(|d| day(Some(d))).transpose()?.unwrap_or(from);
                Ok(Op::File { sha256: file()?, date, name: crate::repo::slug(&party), ext: ext(&p.to_string_lossy()), of: Some(model::Of::Version(id.clone(), n)) })
            });
            let mut out = vec![Op::Amend { version: version.version(m, base.as_ref(), no_template)?, id }];
            out.extend(filed.transpose()?);
            Ok(out)
        }
        Cmd::Agreement { change: Some(AgreementCmd::Terminate { id, until }) } => one(Op::AgreementEnd { id, status: model::AgreementStatus::Terminated { on: day(until.as_deref())? } }),
        Cmd::Agreement { change: Some(AgreementCmd::Subsume { id, by, until }) } => one(Op::AgreementEnd { id, status: model::AgreementStatus::Subsumed { by, on: day(until.as_deref())? } }),
        Cmd::Agreement { change: Some(AgreementCmd::Remove { id }) } => one(Op::AgreementRemove { id }),
        Cmd::Comment { entry, text, number } => {
            let (entry, text) = match (text, &number) {
                (Some(t), None) => (Some(entry), t),
                (None, Some(_)) => (None, entry),
                _ => bail!("a comment names its bill or invoice and what it says"),
            };
            one(Op::Comment { of: input::debt_or_number(m, entry.as_deref(), number.as_deref())?, text })
        }
        Cmd::Uncomment { id } => one(Op::Uncomment { id: id.trim().parse()? }),
        // Outside the state (MODEL.md §10).
        Cmd::Corporate { change: Some(CorporateCmd::Add { .. } | CorporateCmd::Mkdir { .. } | CorporateCmd::Mv { .. } | CorporateCmd::Rm { .. }) } => Ok(vec![]),
        _ => bail!("not a command that changes the books"),
    }
}

/// A document filed, by its path or its hash, as `argv` names it.
fn filed(m: &Books, text: &str) -> String {
    m.documents.iter().find(|(h, d)| d.path(h) == text).map_or_else(|| text.to_string(), |(h, _)| h.clone())
}

/// A partner's lines: the name, then the address, a line each; given
/// empty, none.
/// `abo account move` of each pair of names, in turn.
pub(crate) fn moves(names: &[String], date: model::Date) -> Result<Vec<Op>> {
    anyhow::ensure!(!names.is_empty() && names.len().is_multiple_of(2), "accounts are moved in pairs, each its name and then its new one");
    Ok(names.chunks(2).map(|p| Op::AccountMove { from: p[0].clone(), to: p[1].clone(), date }).collect())
}

fn lines(name: String, address: Vec<String>) -> String {
    match &address[..] {
        [] => name,
        [one] if one.is_empty() => name,
        _ => format!("{name}\n{}", address.join("\n")),
    }
}

fn yes(v: Option<String>) -> Result<Option<bool>> {
    v.map(|v| match v.as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => bail!("{v}: yes or no"),
    })
    .transpose()
}
