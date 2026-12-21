//! The text abo writes, MODEL.md §7: `render` writes a state's text files.
//! Nothing reads them back.

use super::worth::{Lot, Settled};
use super::*;

/// Path in the books' directory to contents.
pub type Files = BTreeMap<String, String>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InvoiceFile {
    content: Content,
    pdf: Hash,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreditFile {
    note: String,
    pdf: Hash,
}

/// partners.toml.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartnersFile {
    partner: BTreeMap<Id, PartnerFile>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartnerFile {
    lines: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    tax_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    employee: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    shareholder: bool,
}

/// contracts/<id>.toml: dates as TOML writes them, unquoted.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContractFile {
    parties: Vec<Id>,
    status: StatusFile,
    #[serde(rename = "version")]
    versions: Vec<VersionFile>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum StatusFile {
    /// `active`.
    Word(String),
    Terminated { terminated: toml::value::Datetime },
    Subsumed { subsumed: Id, on: toml::value::Datetime },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionFile {
    from: toml::value::Datetime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until: Option<toml::value::Datetime>,
    /// The invoice template, by the invoice form's names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<BTreeMap<String, String>>,
}

fn tdate(d: Date) -> toml::value::Datetime {
    let date = toml::value::Date { year: d.year() as u16, month: d.month() as u8, day: d.day() as u8 };
    toml::value::Datetime { date: Some(date), time: None, offset: None }
}

fn contract_file(a: &Agreement) -> ContractFile {
    let status = match &a.status {
        AgreementStatus::Active => StatusFile::Word("active".into()),
        AgreementStatus::Terminated { on } => StatusFile::Terminated { terminated: tdate(*on) },
        AgreementStatus::Subsumed { by, on } => StatusFile::Subsumed { subsumed: by.clone(), on: tdate(*on) },
    };
    let versions = a
        .versions
        .iter()
        .map(|v| VersionFile { from: tdate(v.from), until: v.until.map(tdate), template: v.template.clone() })
        .collect();
    ContractFile { parties: a.parties.clone(), status, versions }
}

/// Padded to its commodity's places, never rounded: a state that breaks
/// I-K1 or I-A1 is written as it is, for `check` to report.
fn amount(m: &Books, a: &Amount) -> String {
    format!("{} {}", super::padded(a.quantity, m.places(&a.commodity)), a.commodity)
}

/// The amount ends at column 60, or two spaces after a long account.
fn posting_line(account: &str, amount: &str, tail: &str) -> String {
    let left = format!("    {account}");
    let pad = 60usize.saturating_sub(left.chars().count() + amount.len()).max(2);
    format!("{left}{}{amount}{tail}\n", " ".repeat(pad))
}

/// The files abo writes for `m` (MODEL.md §7).
pub fn render(m: &Books) -> Files {
    let mut f = Files::new();
    f.insert("abo.toml".into(), format!("{LOG_MARK}{}", toml::to_string(&m.config).expect("a config renders")));

    let mut sections = vec![];
    sections.push(m.accounts.iter().map(|a| format!("account {a}\n")).collect::<String>());
    // hledger wants the point even with no places after it: `1000. JPY`.
    sections.push(m.commodities.iter().map(|(c, p)| format!("commodity 1000.{} {c}\n", "0".repeat(*p as usize))).collect());
    sections.push(m.prices.iter().map(|((c, d), p)| format!("P {d} {c} {}\n", amount(m, p))).collect());
    sections.retain(|s| !s.is_empty());
    f.insert("journal/accounts.journal".into(), sections.join("\n"));

    // On one date, entries by id, then statements by account and commodity.
    type Place<'a> = (Date, u8, EntryId, &'a str, &'a str);
    let mut items: Vec<(Place, String)> = vec![];
    // A gap is no entry: its id is said by the ids around it, or, after the
    // last, by the next id main.journal gives.
    for (i, e) in m.entries.iter().enumerate().filter(|(_, e)| !matches!(e.kind, Kind::Gone)) {
        items.push(((e.date, 0, i + 1, "", ""), entry(m, i + 1, e, &mut f)));
    }
    for (key, s) in &m.statements {
        items.push(((key.2, 1, 0, &key.0, &key.1), statement(m, key, s)));
    }
    items.sort();
    let mut years: BTreeMap<i16, String> = BTreeMap::new();
    for ((d, ..), text) in items {
        years.entry(d.year()).or_default().push_str(&(text + "\n"));
    }
    let mut main = "include accounts.journal\n".to_string();
    // The names before, each read as the one now, in the entries after.
    // hledger reads an alias of those under the account too.
    main.extend(m.former().iter().filter(|(a, _)| m.renamed.iter().any(|r| r.from == **a)).map(|(a, now)| format!("alias {a} = {now}\n")));
    for (y, text) in years {
        main += &format!("include {y:04}.journal\n");
        f.insert(format!("journal/{y:04}.journal"), text);
    }
    if matches!(m.entries.last().map(|e| &e.kind), Some(Kind::Gone)) {
        main += &format!("; next id: {}\n", m.entries.len() + 1);
    }
    f.insert("journal/main.journal".into(), main);

    let invoices: String = m.documents.iter().filter_map(|(h, d)| Some(format!("{h} {} {}\n", d.path(h), d.invoice()?))).collect();
    if !invoices.is_empty() {
        f.insert("invoices/index".into(), invoices);
    }
    let bills: String = m.documents.iter().filter(|(_, d)| d.version().is_none() && d.invoice().is_none()).map(|(h, d)| format!("{h} {} {}\n", d.path(h), d.entry().map_or("-".into(), |id| id.to_string()))).collect();
    if !bills.is_empty() {
        f.insert("bills/index".into(), bills);
    }
    let contracts: String = m.documents.iter().filter_map(|(h, d)| Some(format!("{h} {} {}/{}\n", d.path(h), d.version()?.0, d.version()?.1))).collect();
    if !contracts.is_empty() {
        f.insert("contracts/index".into(), contracts);
    }
    if !m.partners.is_empty() {
        let partner = m.partners.iter().map(|(id, p)| (id.clone(), PartnerFile { lines: p.lines.clone(), tax_id: p.tax_id.clone(), employee: p.employee, shareholder: p.shareholder })).collect();
        f.insert("partners.toml".into(), toml::to_string(&PartnersFile { partner }).expect("partners render"));
    }
    for (id, a) in &m.agreements {
        f.insert(format!("contracts/{id}.toml"), toml::to_string(&contract_file(a)).expect("an agreement renders"));
    }
    f
}

fn entry(m: &Books, id: EntryId, e: &Entry, f: &mut Files) -> String {
    let mut tags: Vec<(&str, String)> = vec![("id", id.to_string())];
    let number = m.number_text(id).unwrap_or_default();
    let json = |n: &str| invoice_path(n, "json");
    // Derived, for hledger and a person reading: `tag:partner=acme`.
    let partner = m.partner_of(id).cloned();
    match &e.kind {
        Kind::Plain(_, link) => {
            tags.extend(link.agreement.clone().map(|a| ("agreement", a)));
            tags.extend(link.partner.clone().map(|p| ("partner", p)));
        }
        Kind::Debt(Debt::Received(more @ Received { side: Side::ToPay, .. })) => {
            tags.push(("bill", String::new()));
            if !more.number.is_empty() {
                tags.push(("number", more.number.clone()));
            }
            if let Some(d) = more.due {
                tags.push(("due", d.to_string()));
            }
            tags.extend(more.partner.clone().map(|p| ("partner", p)));
        }
        Kind::Debt(Debt::Issued { content, pdf, .. }) => {
            tags.push(("invoice", number.clone()));
            tags.extend(content.agreement.clone().map(|a| ("agreement", a)));
            tags.extend(partner.map(|p| ("partner", p)));
            let file = InvoiceFile { content: (**content).clone(), pdf: pdf.clone() };
            f.insert(json(&number), serde_json::to_string_pretty(&file).unwrap() + "\n");
        }
        Kind::Reversal { of, paper: Some(Paper::Issued { note, pdf, .. }), .. } => {
            tags.push(("invoice", number.clone()));
            tags.push(("credits", of.to_string()));
            let file = CreditFile { note: note.clone(), pdf: pdf.clone() };
            f.insert(json(&number), serde_json::to_string_pretty(&file).unwrap() + "\n");
        }
        Kind::Payment { of, .. } => tags.push(("pays", of.to_string())),
        Kind::Reversal { of, paper, .. } => {
            tags.push(("reverses", of.to_string()));
            if let Some(Paper::Received(n)) = paper {
                tags.push(("number", n.clone()));
            }
        }
        Kind::Debt(Debt::Received(more @ Received { side: Side::ToCollect, .. })) => {
            tags.push(("external-invoice", more.number.clone()));
            tags.extend(more.due.map(|d| ("due", d.to_string())));
            tags.extend(more.agreement.clone().map(|a| ("agreement", a)));
            tags.extend(more.partner.clone().map(|p| ("partner", p)));
        }
        // Not rendered: `render` passes gaps over.
        Kind::Gone => {}
    }
    let mut s = format!("{} {}\n", e.date, e.description);
    for (k, v) in tags {
        s += &if v.is_empty() { format!("    ; {k}:\n") } else { format!("    ; {k}: {v}\n") };
    }
    // Its comments, by id: each a tag, then its lines, a colon in them
    // written so that hledger reads no tag there (§7.2). Who wrote it is
    // the log's (§2.10); an opening's alone says it here (§9).
    for (cid, c) in m.comments.iter().filter(|(_, c)| c.of == id) {
        s += &format!("    ; comment: {cid}\n");
        for l in c.text.split('\n') {
            s += &if l.is_empty() { "    ;\n".to_string() } else { format!("    ;   {}\n", l.replace(':', &COLON.to_string())) };
        }
    }
    for (i, p) in e.kind.postings().iter().enumerate() {
        // hledger takes a total cost's sign from the amount: written unsigned.
        let mut cost = p.cost.as_ref().map(|c| format!(" @@ {}", amount(m, &Amount { quantity: c.quantity.abs(), commodity: c.commodity.clone() }))).unwrap_or_default();
        if let Some(s) = e.lots.get(&i) {
            cost += &format!("  ; lots: {}", lots(s));
        }
        s += &posting_line(&p.account, &amount(m, &p.amount), &cost);
    }
    s
}

/// The lots a posting took, each by the entry, posting and lot that put it
/// there, its day, how much of it and what that is worth; and those it put,
/// each its day, how much and what that is worth (§7.2).
fn lots(s: &Settled) -> String {
    let lot = |l: &Lot| format!("{} {} {}", l.day, l.quantity.normalize(), l.worth.normalize());
    let took = s.took.iter().map(|((e, n, i), l)| format!("{e}.{n}.{i} {}", lot(l)));
    took.chain(s.put.iter().map(lot)).collect::<Vec<_>>().join("; ")
}

/// One posting of nought, asserting the balance when the statement is whole.
fn statement(m: &Books, key: &(Account, Commodity, Date), s: &Statement) -> String {
    let balance = amount(m, &Amount { quantity: s.balance, commodity: key.1.clone() });
    let mut t = format!("{} Statement of {}\n    ; statement: {balance}\n", key.2, key.0);
    for r in &s.clears {
        t += &format!("    ; clears: {}.{}\n", r.entry, r.n);
    }
    // Of its account in the commodity too, where it has one: `=*`, with
    // what is under it, as the statement is of both (§2.6).
    let both = m.accounts.contains(&format!("{}:{}", m.now(&key.0), key.1));
    let assertion = match (m.whole(key), both) {
        (true, true) => format!(" =* {balance}"),
        (true, false) => format!(" = {balance}"),
        _ => String::new(),
    };
    t + &posting_line(&key.0, &amount(m, &Amount { quantity: Decimal::ZERO, commodity: key.1.clone() }), &assertion)
}

/// The tags abo writes under an entry's date line.
pub const TAGS: [&str; 14] = ["id", "bill", "number", "due", "partner", "pays", "reverses", "invoice", "agreement", "credits", "statement", "clears", "comment", "external-invoice"];

/// abo.toml's first line, in books that are the replay of their log: an
/// abo before the log refuses a key it does not know, and so every command
/// on them, which would write no line of the log (MODEL.md §7.5).
pub const LOG_MARK: &str = "log = \"abo.log\"\n";
