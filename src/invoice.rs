//! An invoice's or credit note's PDF, made from what the model holds of it
//! with the books' template and typst. The layout lives in the template, not
//! here: typst lays out, and every figure is formatted here, once.

use crate::model::{self, grouped, Op};
use crate::store::{self, today, Refused, Store};
use crate::views::{invoices, Amount, Issued};
use anyhow::{bail, Context as _, Result};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the template reads. Everything is pre-formatted: typst does layout,
/// never arithmetic, so there is one place where rounding happens. Written to
/// `.abo/` for typst to read, never committed: the books keep the content.
#[derive(Serialize, Deserialize)]
pub struct Data {
    company: CompanyOut,
    pub customer: String,
    number: String,
    date: String,
    pub due: String,
    pub currency: String,
    pub reference: String,
    pub items: Vec<ItemOut>,
    net: String,
    pub vat_rate: String,
    vat: String,
    pub total: String,
    pub note: String,
    pub payment: Vec<PayOut>,
    /// On a credit note, the invoice it cancels and that invoice's date.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    credits: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    credits_date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub customer_tax_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vat_reason: String,
    /// What it is for, when for a period: `2026-01-01 – 2026-01-31`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub period: String,
    /// On an invoice in another commodity than the company's: the VAT in the
    /// company currency, and the price it was converted at.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    vat_home: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    vat_home_currency: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    vat_home_price: String,
    /// On a preview alone: what it says at its head, that it is no invoice.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    preview: String,
}

#[derive(Serialize, Deserialize)]
pub struct PayOut {
    pub label: String,
    details: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct CompanyOut {
    name: String,
    country: String,
    address: String,
    tax_id: String,
    /// The payment options as one line, for templates copied into books
    /// before there were `payment` tables: they print it after "to".
    payment: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ItemOut {
    pub description: String,
    pub quantity: String,
    pub unit: String,
    amount: String,
}

/// What the template of invoice or credit note `id` reads, and whether it
/// is a credit note.
fn data_of(m: &crate::model::Books, id: usize) -> Result<(Data, bool)> {
    use crate::model::{Debt, InvoiceVat, Kind, Paper};
    let e = m.entry(id).with_context(|| format!("there is no entry {id}"))?;
    let number = m.number_text(id).with_context(|| format!("entry {id} is not an invoice or a credit note"))?;
    let (invoice, note) = match &e.kind {
        Kind::Debt(Debt::Issued { content, .. }) => (id, content.note.clone()),
        Kind::Reversal { of, paper: Some(Paper::Issued { note, .. }), .. } => (*of, note.clone()),
        _ => bail!("entry {id} is not an invoice or a credit note"),
    };
    let credit = invoice != id;
    let inv = m.entry(invoice).context("the invoice is not there")?;
    let Kind::Debt(Debt::Issued { content: c, made, .. }) = &inv.kind else { bail!("entry {invoice} is not an invoice") };
    let places = m.places(&c.commodity);
    let sign = if credit { -Decimal::ONE } else { Decimal::ONE };
    let cur = c.commodity.as_str();
    let fmt = |d: Decimal| stated(d * sign, places, cur);
    let items = c
        .lines
        .iter()
        .zip(&made.amounts)
        .map(|(l, amount)| ItemOut {
            description: l.description.clone(),
            quantity: (l.quantity * sign).normalize().to_string(),
            unit: price(l.unit_price, places, cur),
            amount: fmt(*amount),
        })
        .collect();
    let (rate, reason, home) = match &c.vat {
        InvoiceVat::NotRegistered => (Decimal::ZERO, String::new(), None),
        InvoiceVat::Exempt { reason } => (Decimal::ZERO, reason.clone(), None),
        InvoiceVat::Charged { rate } => (*rate, String::new(), c.home.as_ref().filter(|_| !made.vat.is_zero())),
    };
    let currency = &m.config.company.currency;
    let co = &m.config.company;
    let pay: Vec<PayOut> = if credit { vec![] } else { c.pay_to.iter().map(|p| PayOut { label: p.label.clone(), details: p.lines.clone() }).collect() };
    let data = Data {
        company: CompanyOut {
            name: co.name.clone(),
            country: co.country.clone(),
            address: co.address.clone(),
            tax_id: co.tax_id.clone(),
            payment: pay.iter().map(|p| std::iter::once(p.label.clone()).chain(p.details.clone()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join("; or "),
        },
        customer: c.customer.clone(),
        number: number.clone(),
        date: e.date.to_string(),
        due: if credit { String::new() } else { c.due.to_string() },
        currency: c.commodity.clone(),
        reference: c.reference.clone(),
        items,
        net: fmt(made.net),
        vat_rate: rate.normalize().to_string(),
        vat: fmt(made.vat),
        total: fmt(made.total),
        note,
        payment: pay,
        credits: if credit { m.number_text(invoice).unwrap_or_default() } else { String::new() },
        credits_date: if credit { inv.date.to_string() } else { String::new() },
        customer_tax_id: c.customer_tax_id.clone(),
        vat_reason: reason,
        period: c.period.map(|p| format!("{} – {}", p.from, p.to)).unwrap_or_default(),
        vat_home: home.map(|_| stated(made.home_vat * sign, m.places(currency), currency)).unwrap_or_default(),
        vat_home_currency: home.map(|_| currency.clone()).unwrap_or_default(),
        vat_home_price: home.map(|h| format!("1 {} = {} {}, {}", c.commodity, price(h.price.quantity, m.places(&h.price.commodity), &h.price.commodity), h.price.commodity, h.date)).unwrap_or_default(),
        preview: String::new(),
    };
    Ok((data, credit))
}

/// The PDF of invoice or credit note `id` as the model holds it, made with
/// the books' template: its bytes, and the template's path when it is to be
/// committed with it, with its text: abo's own, where the books held none,
/// so that they hold what the PDF was made from.
pub fn pdf_of(root: &Path, at: &str, m: &crate::model::Books, id: usize) -> Result<(Vec<u8>, Option<(&'static str, &'static str)>, Vec<String>)> {
    let (data, credit) = data_of(m, id)?;
    let (rel, src, data_rel) = if credit { (CREDIT_TEMPLATE_REL, CREDIT_TEMPLATE, CREDIT_DATA_REL) } else { (TEMPLATE_REL, TEMPLATE, DATA_REL) };
    // One there and not committed: what the PDF is made from is in the
    // books before it is made, so that the log makes the same PDF (G-O8).
    template_ok(root, at, rel)?;
    let out = root.join(".abo/made.pdf");
    let seeded = crate::pdf::compile(root, rel, src, data_rel, &data, &out)?;
    let bytes = std::fs::read(&out)?;
    let _ = std::fs::remove_file(&out);
    Ok((bytes, seeded.then_some((rel, src)), if seeded { vec![] } else { unprinted(root, rel, &data) }))
}

fn unprinted(root: &Path, template: &str, data: &Data) -> Vec<String> {
    let text = std::fs::read_to_string(root.join(template)).unwrap_or_default();
    [
        ("customer_tax_id", &data.customer_tax_id, "the customer's tax number"),
        ("vat_reason", &data.vat_reason, "why no VAT is charged"),
        ("period", &data.period, "the period it is for"),
        ("vat_home", &data.vat_home, "the VAT in the company currency"),
    ]
    .into_iter()
    .filter(|(field, value, _)| !value.is_empty() && !text.contains(field))
    .map(|(field, _, what)| {
        format!(
            "{template} does not print {what} (`{field}`): it is older than that. \
             Add it as abo's own template does, or take the file out and commit that, to have abo's put back on the next one."
        )
    })
    .collect()
}

/// Rounded commercially, stated to exactly `places` and thousands set apart:
/// 0.0005 BTC is 0.00050000 on the invoice, nothing is "EUR 0", and 52000 CHF
/// is 52'000.00. The same on an invoice and on the credit note that cancels it.
fn stated(d: Decimal, places: u32, commodity: &str) -> String {
    grouped(d, places, commodity, "\u{202F}")
}

/// A price per unit: to the commodity's places, or to its own where it has
/// more, so nothing is rounded away (1234.567 stays 1234.567).
fn price(d: Decimal, places: u32, commodity: &str) -> String {
    stated(d, places.max(d.normalize().scale()), commodity)
}

const TEMPLATE_REL: &str = "templates/invoice.typ";
const DATA_REL: &str = ".abo/invoice.json";
const CREDIT_TEMPLATE_REL: &str = "templates/credit-note.typ";
const CREDIT_DATA_REL: &str = ".abo/credit-note.json";
const CREDIT_TEMPLATE: &str = include_str!("credit-note.typ");
const TEMPLATE: &str = include_str!("invoice.typ");

/// The PDF the invoice `words` ask for would have, with the number it would
/// take, the books it would leave, and what was asked: the PDF is written
/// to `out` and nothing else: nothing booked, numbered or committed, and
/// nothing left in the books. Across every page, PREVIEW, whatever template
/// the books hold; abo's own says at its head that it is no invoice.
pub fn preview(s: &Store, words: &[String], out: &Path) -> Result<(String, model::Books, Op)> {
    let [op @ Op::Invoice { .. }] = &s.asked(words, None)?.ops[..] else { anyhow::bail!("not an invoice") };
    let op = op.clone();
    let given = || [crate::command::argv(&op, &s.books), vec![format!("--preview={}", out.display())]].concat();
    let trial = model::apply(&s.books, &op, today()?).map_err(|v| s.offered(Refused::of(v), given()))?;
    let id = trial.entries.len();
    let number = trial.number_text(id).context("what would be issued is not numbered")?;
    // A command only tried writes nothing, the person's file least of all.
    if crate::store::trying() {
        return Ok((number, trial, op));
    }
    let (mut data, _) = data_of(&trial, id)?;
    data.preview = "PREVIEW - not an invoice".into();
    let root = &s.root;
    std::fs::create_dir_all(root.join(".abo"))?;
    // The books' template if they hold one; abo's own otherwise, kept in
    // .abo/, which git ignores, so that a preview seeds nothing.
    template_ok(root, &s.at(), TEMPLATE_REL)?;
    let template = match root.join(TEMPLATE_REL).exists() {
        true => format!("/{TEMPLATE_REL}"),
        false => {
            crate::pdf::scratch(&root.join(".abo/preview-invoice.typ"), TEMPLATE.as_bytes())?;
            "/.abo/preview-invoice.typ".to_string()
        }
    };
    crate::pdf::scratch(&root.join(DATA_REL), &serde_json::to_vec_pretty(&data)?)?;
    let wrapper = root.join(".abo/preview.typ");
    crate::pdf::scratch(
        &wrapper,
        format!("#set page(background: rotate(-40deg, text(size: 120pt, weight: \"bold\", fill: rgb(200, 0, 0, 60))[PREVIEW]))\n#include \"{template}\"\n").as_bytes(),
    )?;
    // Into a directory not yet made, as a report's PDF goes.
    if let Some(d) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    crate::pdf::typst(root, &wrapper, out)?;
    Ok((number, trial, op))
}

/// What invoice or credit note `id` comes to; nought where it is neither.
pub(crate) fn total(b: &model::Books, id: model::EntryId) -> Amount {
    let all = today().map(|d| invoices(b, d)).unwrap_or_default();
    all.into_iter().find(|i| i.entry == id).map(|r| r.total).unwrap_or_else(|| Amount::new(b, Decimal::ZERO, &b.config.company.currency))
}

/// Issue the invoice or the credit note `words` ask for: its number and its
/// PDF made as the change is (`Store::make`). With what was asked.
pub fn issue(s: &mut Store, words: Vec<String>) -> Result<(Issued, Op)> {
    let store::Made { commit, mut ops } = s.make(words, None)?;
    let op = ops.pop().context("nothing was asked for")?;
    let id = s.books.entries.len();
    let number = s.books.number_text(id).context("what was issued is not numbered")?;
    let total = total(&s.books, id);
    Ok((Issued { entry: id, pdf: model::invoice_path(&number, "pdf"), number, total, commit: commit.unwrap_or_default(), warnings: s.warned().to_vec() }, op))
}

#[cfg(test)]
mod tests {
    use super::price;
    use rust_decimal::Decimal;

    /// A unit price at the commodity's places, finer only where the price
    /// itself is: not as typed.
    #[test]
    fn a_unit_price_is_stated_to_its_places() {
        let p = |s: &str| price(s.parse::<Decimal>().unwrap(), 2, "EUR").replace('\u{202F}', " ");
        assert_eq!(p("10"), "10.00");
        assert_eq!(p("10.10000"), "10.10");
        assert_eq!(p("10.123"), "10.123");
    }
}

/// The templates on disk as an invoice or a preview may use them: as commit
/// `at` holds them, so that what the PDF is made from is in the books, and the
/// log makes the same PDF (G-O8): what is issued cannot be taken back.
fn template_ok(root: &Path, at: &str, rel: &str) -> Result<()> {
    // Said here by name: the system's words for it name no path.
    if std::fs::symlink_metadata(root.join("templates")).is_ok_and(|m| !m.is_dir()) {
        anyhow::bail!("templates is a file, where the books keep their templates in a directory of that name: move it out of the books");
    }
    if root.join(rel).is_dir() {
        anyhow::bail!("{rel} is a directory, where the books keep the template itself, a file: move it out of the books");
    }
    let held = crate::files::tree(root, at)?;
    let loose = crate::repo::git_in(root, &["ls-files", "--others", "-z", "--", "templates"]).unwrap_or_default();
    let mut all: std::collections::BTreeSet<String> = held.keys().filter(|p| p.starts_with("templates/")).cloned().collect();
    all.extend(loose.split('\0').filter(|f| !f.is_empty()).map(String::from));
    all.insert(rel.into());
    let disk = crate::files::on_disk(root, all.iter())?;
    // One gone from disk is the books' own still, and written again: nobody
    // wrote another, and abo's own is not to be used in its place.
    let gone: Vec<String> = held.keys().filter(|p| p.starts_with("templates/") && std::fs::symlink_metadata(root.join(p)).is_err()).cloned().collect();
    if !gone.is_empty() {
        for (p, b) in gone.iter().zip(crate::corporate::blobs(root, at, &gone)?) {
            crate::store::put(root, p, &b)?;
        }
    }
    match all.iter().find(|p| disk.get(p.as_str()).is_some_and(|d| held.get(*p).is_none_or(|b| b.oid != *d))) {
        None => Ok(()),
        Some(f) => {
            anyhow::bail!("{f} is not as the books hold it, and the invoice would be made from it: commit it yourself first, so that what the PDF is made from is in the books, or put it back as they hold it")
        }
    }
}
