//! The text an abo before the log wrote, and read back as it read it
//! (MODEL.md §9): its `render`, notes and writers in the journal, and its
//! `read`, entries typed by hand and notes among abo's own. Called by
//! `abo upgrade` alone.

use crate::model::*;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Books as an abo before the log read them: the state, and the notes kept
/// in its files.
#[derive(Clone, Debug, PartialEq)]
pub struct Noted {
    pub books: Books,
    pub notes: Notes,
}

impl Noted {
    pub fn new(config: Config) -> Noted {
        Noted { books: Books::new(config), notes: Notes::default() }
    }
}

impl std::ops::Deref for Noted {
    type Target = Books;
    fn deref(&self) -> &Books {
        &self.books
    }
}

impl std::ops::DerefMut for Noted {
    fn deref_mut(&mut self) -> &mut Books {
        &mut self.books
    }
}

/// The journals' comments, which abo keeps and reads nothing of (MODEL.md
/// §2.11). Each line is held as written after its `;`, but those of a line
/// of its own between entries or declarations, held whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    /// An entry's, by its id.
    pub entries: BTreeMap<EntryId, EntryNotes>,
    /// The lines of their own after the last entry of a year's journal.
    pub ends: BTreeMap<i16, Vec<String>>,
    /// A declaration's, in journal/accounts.journal.
    pub decls: BTreeMap<Decl, DeclNotes>,
    /// The lines of their own after the last declaration.
    pub decls_end: Vec<String>,
}

/// An entry's comments: the lines of their own above it, its own comment,
/// and its postings', by their place in it from 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntryNotes {
    pub before: Vec<String>,
    pub on: Said,
    pub postings: BTreeMap<usize, Said>,
}

/// A comment as hledger reads one of an entry or a posting: on its line,
/// then on the indented lines under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub inline: Option<String>,
    pub lines: Vec<String>,
}

impl Said {
    pub fn is_empty(&self) -> bool {
        self.inline.is_none() && self.lines.is_empty()
    }
}

impl EntryNotes {
    pub fn is_empty(&self) -> bool {
        self.before.is_empty() && self.on.is_empty() && self.postings.values().all(Said::is_empty)
    }
}

/// A declaration in journal/accounts.journal.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Decl {
    Account(Account),
    Commodity(Commodity),
    Price(Commodity, Date),
}

/// A declaration's comments: the lines of their own above it, and its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeclNotes {
    pub before: Vec<String>,
    pub inline: Option<String>,
}

impl Notes {
}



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

/// A date, and nothing else: no time, no offset.
fn from_tdate(t: &toml::value::Datetime) -> Result<Date, String> {
    match (t.date, t.time, t.offset) {
        (Some(d), None, None) => jiff::civil::Date::new(d.year as i16, d.month as i8, d.day as i8).map_err(|_| format!("{t} is not a date")),
        _ => Err(format!("{t} is not a date alone")),
    }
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

fn agreement_of(f: ContractFile) -> Result<Agreement, String> {
    let status = match f.status {
        StatusFile::Word(w) if w == "active" => AgreementStatus::Active,
        StatusFile::Word(w) => return Err(format!("status {} is not active, terminated or subsumed", crate::model::shown(&w))),
        StatusFile::Terminated { terminated } => AgreementStatus::Terminated { on: from_tdate(&terminated)? },
        StatusFile::Subsumed { subsumed, on } => AgreementStatus::Subsumed { by: subsumed, on: from_tdate(&on)? },
    };
    let mut versions = vec![];
    for v in f.versions {
        versions.push(Version { from: from_tdate(&v.from)?, until: v.until.as_ref().map(from_tdate).transpose()?, template: v.template });
    }
    Ok(Agreement { parties: f.parties, status, versions })
}

/// `8.10` as `8.1`: in abo.toml and the .json files a number is written in
/// its shortest form, so that one value is one text.
fn short(d: &mut Decimal) {
    *d = d.normalize();
}

/// Padded to its commodity's places, never rounded: a state that breaks
/// I-K1 or I-A1 is written as it is, for `read` to report and `tidy` to keep.
fn amount(m: &Noted, a: &Amount) -> String {
    format!("{} {}", crate::model::padded(a.quantity, m.places(&a.commodity)), a.commodity)
}

/// The amount ends at column 60, or two spaces after a long account.
fn posting_line(account: &str, amount: &str, tail: &str) -> String {
    let left = format!("    {account}");
    let pad = 60usize.saturating_sub(left.chars().count() + amount.len()).max(2);
    format!("{left}{}{amount}{tail}\n", " ".repeat(pad))
}

pub fn render(m: &Noted) -> Files {
    let mut f = Files::new();
    let mut config = m.config.clone();
    short(&mut config.invoice.vat_rate);
    if let Vat::Flat { rate, .. } = &mut config.vat {
        short(rate);
    }
    f.insert("abo.toml".into(), toml::to_string(&config).expect("a config renders"));

    // Each declaration under the comments above it, and with its own.
    let decl = |d: Decl, line: String| {
        let n = m.notes.decls.get(&d);
        let before: String = n.map_or(&[][..], |n| &n.before).iter().map(|l| format!("{l}\n")).collect();
        let inline = n.and_then(|n| n.inline.as_deref()).map_or(String::new(), |t| format!("  ;{t}"));
        format!("{before}{line}{inline}\n")
    };
    let mut sections = vec![];
    // A moved one says where to: hledger reads it as the account's tag, and
    // its comment after the comma that ends the tag's value.
    sections.push(m.accounts.iter().map(|a| {
        let n = m.notes.decls.get(&Decl::Account(a.clone()));
        match (m.moved.get(a), n.and_then(|n| n.inline.as_deref())) {
            (Some(to), Some(t)) => {
                let before: String = n.map_or(&[][..], |n| &n.before).iter().map(|l| format!("{l}\n")).collect();
                format!("{before}account {a}  ; moved: {to},{t}\n")
            }
            (Some(to), None) => decl(Decl::Account(a.clone()), format!("account {a}  ; moved: {to}")),
            (None, _) => decl(Decl::Account(a.clone()), format!("account {a}")),
        }
    }).collect::<String>());
    // hledger wants the point even with no places after it: `1000. JPY`.
    sections.push(m.commodities.iter().map(|(c, p)| decl(Decl::Commodity(c.clone()), format!("commodity 1000.{} {c}", "0".repeat(*p as usize)))).collect());
    sections.push(m.prices.iter().map(|((c, d), p)| decl(Decl::Price(c.clone(), *d), format!("P {d} {c} {}", amount(m, p)))).collect());
    sections.retain(|s| !s.is_empty());
    let mut accounts = sections.join("\n");
    if !m.notes.decls_end.is_empty() {
        accounts += &format!("{}{}", if accounts.is_empty() { "" } else { "\n" }, m.notes.decls_end.iter().map(|l| format!("{l}\n")).collect::<String>());
    }
    f.insert("journal/accounts.journal".into(), accounts);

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
    for (y, lines) in &m.notes.ends {
        years.entry(*y).or_default().push_str(&lines.iter().map(|l| format!("{l}\n")).collect::<String>());
    }
    let mut main = "include accounts.journal\n".to_string();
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

fn entry(m: &Noted, id: EntryId, e: &Entry, f: &mut Files) -> String {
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
            let mut content = (**content).clone();
            for l in &mut content.lines {
                short(&mut l.quantity);
                short(&mut l.unit_price);
            }
            if let InvoiceVat::Charged { rate } = &mut content.vat {
                short(rate);
            }
            if let Some(h) = &mut content.home {
                short(&mut h.price.quantity);
            }
            let file = InvoiceFile { content, pdf: pdf.clone() };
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
    // Its comments: above it, on its date line and the lines under it, all
    // before its tags, so that none is read as one; then each posting's.
    let none = EntryNotes::default();
    let said = m.notes.entries.get(&id).unwrap_or(&none);
    let mut s: String = said.before.iter().map(|l| format!("{l}\n")).collect();
    s += &format!("{} {}{}\n", e.date, e.description, said.on.inline.as_deref().map_or(String::new(), |t| format!("  ;{t}")));
    s += &said.on.lines.iter().map(|l| format!("    ;{l}\n")).collect::<String>();
    for (k, v) in tags {
        s += &if v.is_empty() { format!("    ; {k}:\n") } else { format!("    ; {k}: {v}\n") };
    }
    // Its comments, by id: each a tag, then its lines, a colon in them
    // written so that hledger reads no tag there (§7.2).
    for (cid, c) in m.comments.iter().filter(|(_, c)| c.of == id) {
        s += &format!("    ; comment: {cid}\n");
        s += &match &c.by {
            Some(w) => format!("    ; by: {}\n{}    ; at: {}\n", w.by(), w.user.as_ref().map_or(String::new(), |u| format!("    ; user: {u}\n")), w.at()),
            None => "    ; by:\n".into(),
        };
        for l in c.text.split('\n') {
            s += &if l.is_empty() { "    ;\n".to_string() } else { format!("    ;   {}\n", l.replace(':', &COLON.to_string())) };
        }
    }
    for (i, p) in m.postings(id).iter().enumerate() {
        // hledger takes a total cost's sign from the amount: written unsigned.
        let cost = p.cost.as_ref().map(|c| format!(" @@ {}", amount(m, &Amount { quantity: c.quantity.abs(), commodity: c.commodity.clone() }))).unwrap_or_default();
        let n = said.postings.get(&i);
        let inline = n.and_then(|n| n.inline.as_deref()).map_or(String::new(), |t| format!("  ;{t}"));
        s += &posting_line(&p.account, &amount(m, &p.amount), &(cost + &inline));
        s += &n.map_or(&[][..], |n| &n.lines).iter().map(|l| format!("    ;{l}\n")).collect::<String>();
    }
    s
}

/// One posting of nought, asserting the balance when the statement is whole.
fn statement(m: &Noted, key: &(Account, Commodity, Date), s: &Statement) -> String {
    let balance = amount(m, &Amount { quantity: s.balance, commodity: key.1.clone() });
    let mut t = format!("{} Statement of {}\n    ; statement: {balance}\n", key.2, key.0);
    for r in &s.clears {
        t += &format!("    ; clears: {}.{}\n", r.entry, r.n);
    }
    // Of its account in the commodity too, where it has one: `=*`, with
    // what is under it, as the statement is of both (§2.6).
    let both = m.accounts.contains(&format!("{}:{}", key.0, key.1));
    let assertion = match (m.whole(key), both) {
        (true, true) => format!(" =* {balance}"),
        (true, false) => format!(" = {balance}"),
        _ => String::new(),
    };
    t + &posting_line(&key.0, &amount(m, &Amount { quantity: Decimal::ZERO, commodity: key.1.clone() }), &assertion)
}

/// The line of `text` a TOML error is at: where its span starts, or, past
/// the end, the last line.
fn toml_line(text: &str, e: &toml::de::Error) -> usize {
    let at = e.span().map_or(1, |r| text[..r.start.min(text.len())].matches('\n').count() + 1);
    at.min(text.lines().count().max(1))
}

/// A comment abo keeps none of, a statement's, read past: its file, line and
/// text. Said as a problem, and `abo tidy` waits until it is taken out
/// (MODEL.md §8).
type Note = (String, usize, String);

/// The blocks of a year's journal, each its lines with their numbers: one
/// ends at a blank line, a line of only spaces among them, or where the
/// next date line begins; a comment on a line of its own between them is
/// no part of one (`hand_comments` says it).
fn blocks(text: &str) -> Vec<Vec<(usize, &str)>> {
    let mut all = vec![];
    let mut block: Vec<(usize, &str)> = vec![];
    let c = commented(text);
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || c[i] || !line.starts_with(char::is_whitespace) {
            if !block.is_empty() {
                all.push(std::mem::take(&mut block));
            }
            if line.trim().is_empty() || c[i] {
                continue;
            }
        }
        block.push((i + 1, line));
    }
    if !block.is_empty() {
        all.push(block);
    }
    all
}

/// The comments on lines of their own in a year's journal, each with the
/// entry below it, by the line its block starts on: a statement passes
/// them on to the next. Those after the last entry, apart.
fn comments_above(text: &str) -> (BTreeMap<usize, Vec<String>>, Vec<String>) {
    let lines: Vec<&str> = text.lines().collect();
    let c = commented(text);
    let note = |from: usize, to: usize| (from..to).filter(|&i| c[i]).map(|i| lines[i].trim_end().to_string()).collect::<Vec<_>>();
    let mut by = BTreeMap::new();
    let mut pending: Vec<String> = vec![];
    let mut from = 0;
    for block in blocks(text) {
        let start = block[0].0;
        pending.extend(note(from, start - 1));
        from = block.last().map_or(start, |(at, _)| *at);
        if !block.iter().any(|(_, l)| l.starts_with("    ; statement: ")) && !pending.is_empty() {
            by.insert(start, std::mem::take(&mut pending));
        }
    }
    pending.extend(note(from.min(lines.len()), lines.len()));
    (by, pending)
}

fn parse_noting(f: &Files, hledger: Hledger) -> Result<(Noted, Vec<Note>), Vec<String>> {
    // A byte-order mark an editor put first is no part of the text: read
    // past, and not as abo writes it.
    // A year's journal is read in its form as hledger reads it: its
    // indentation and its whitespace at a line's end are form (MODEL §8).
    let f = &f
        .iter()
        .map(|(k, v)| {
            let v = v.strip_prefix('\u{feff}').unwrap_or(v);
            (k.clone(), if is_year(k) { formed(v) } else { v.to_string() })
        })
        .collect::<Files>();
    let mut errs = vec![];
    let mut notes: Vec<Note> = vec![];
    let config = match f.get("abo.toml").map(|t| toml::from_str::<Config>(t)) {
        Some(Ok(c)) => c,
        Some(Err(e)) => {
            let newer = if e.message().starts_with("unknown field") || e.message().starts_with("unknown variant") {
                ": this abo does not know it; if a newer abo wrote these books, update abo"
            } else {
                ""
            };
            return Err(vec![format!("abo.toml:{}: {}{newer}", toml_line(&f["abo.toml"], &e), e.message())]);
        }
        None => return Err(vec!["abo.toml: missing".into()]),
    };
    let mut m = Noted::new(config);
    let dec = |s: &str| Decimal::from_str_exact(s).map_err(|_| format!("{s:?} is not a number"));
    let date = |s: &str| crate::model::ymd(s).ok_or(format!("{s:?} is not a date written yyyy-mm-dd"));
    let amt = |s: &str| -> Result<Amount, String> {
        let s = s.trim_end();
        let (q, c) = s.split_once(' ').ok_or(format!("{s:?} is not an amount"))?;
        Ok(Amount { quantity: dec(q)?, commodity: c.into() })
    };

    // A comment on a line of its own, at the line's start, is kept above the
    // declaration that follows it; one on a declaration's line, as its own.
    // An indented one hledger reads as the comment of the declaration above
    // it, tags and all; and of a declaration written twice, hledger may read
    // either's comment: abo would have to choose, so both are refused (§2.11).
    let mut above: Vec<String> = vec![];
    let accounts = f.get("journal/accounts.journal").map(String::as_str).unwrap_or("");
    let c = commented(accounts);
    let mut first: BTreeMap<Decl, usize> = BTreeMap::new();
    for (i, raw) in accounts.lines().enumerate() {
        if c[i] {
            above.push(raw.trim_end().into());
            continue;
        }
        if raw.trim_start().starts_with(';') {
            errs.push(format!("journal/accounts.journal:{}: an indented comment line, which hledger reads as the comment of the declaration above it: abo keeps a declaration's note on its line, after `;`, or on lines of their own above it, begun by `;`, `#` or `*` at the line's start; mend it by hand", i + 1));
            continue;
        }
        let (line, inline) = match raw.starts_with("account ") {
            true => (raw, None),
            false => match raw.split_once(';') {
                Some((l, c)) => (l.trim_end(), Some(c.trim_end().to_string())),
                None => (raw.trim_end(), None),
            },
        };
        let mut decl: Option<(Decl, Option<String>)> = None;
        let r = (|| -> Result<(), String> {
            if let Some(a) = line.strip_prefix("account ") {
                // The name ends at two spaces, as hledger reads it; then its
                // comment, of which abo reads the `moved:` tag alone, and
                // writes no other (§7).
                // At two whitespace characters together, of any kind, as
                // hledger 1.50 ends it (one tab it keeps in the name, which
                // I-A0 refuses), spaces about it no part of it.
                let a = a.trim_start_matches(hs_space);
                let chars: Vec<(usize, char)> = a.char_indices().collect();
                let end = chars.windows(2).find(|w| hs_space(w[0].1) && hs_space(w[1].1)).map(|w| w[0].0);
                let (a, comment) = match end {
                    Some(i) => (a[..i].trim_end_matches(hs_space), a[i..].trim_matches(hs_space)),
                    None => (a.trim_end_matches(hs_space), ""),
                };
                m.accounts.insert(a.into());
                // Its comment, but for its mark: all of it, or what follows
                // the comma that ends the mark's value.
                let kept = comment.strip_prefix(';').map(|c| match c.trim_start_matches(hs_space).starts_with("moved:") {
                    true => c.split_once(',').map(|(_, r)| r.trim_end().to_string()),
                    false => Some(c.trim_end().to_string()),
                });
                decl = Some((Decl::Account(a.into()), kept.flatten()));
                match comment.strip_prefix(';') {
                    Some(c) => {
                        let mut to: Vec<&str> = tags(c).into_iter().filter(|(k, v)| *k == "moved" && !v.is_empty()).map(|(_, v)| v).collect();
                        to.dedup();
                        match to[..] {
                            [] => {}
                            [to] => drop(m.moved.insert(a.into(), to.into())),
                            _ => return Err(format!("{a} is marked moved to {}: one mark, naming where it went, is mended by hand", to.join(" and "))),
                        }
                    }
                    None if comment.is_empty() => {}
                    None => return Err("an account's name ends at two spaces, and only a comment follows".into()),
                }
            } else if let Some(c) = line.strip_prefix("commodity ") {
                let (q, c) = c.split_once(' ').ok_or("not a commodity")?;
                // The decimal mark, as hledger takes it: the last of a
                // point or a comma; `1.000,00` has 2 places, as has `1000.00`.
                let (_, places) = q.rsplit_once(['.', ',']).ok_or("no point")?;
                m.commodities.insert(c.into(), places.len() as u32);
                decl = Some((Decl::Commodity(c.into()), inline.clone()));
            } else if let Some(p) = line.strip_prefix("P ") {
                let (d, rest) = p.split_once(' ').ok_or("not a price")?;
                let (c, a) = rest.split_once(' ').ok_or("not a price")?;
                m.prices.insert((c.into(), date(d)?), amt(a)?);
                decl = Some((Decl::Price(c.into(), date(d)?), inline.clone()));
            } else if !line.is_empty() {
                return Err("not an account, commodity or price".into());
            }
            Ok(())
        })();
        if let Err(e) = r {
            errs.push(format!("journal/accounts.journal:{}: {e}", i + 1));
        }
        if let Some((d, _)) = &decl {
            if let Some(at) = first.get(d) {
                let what = match d {
                    Decl::Account(a) => format!("account {a}"),
                    Decl::Commodity(c) => format!("commodity {c}"),
                    Decl::Price(c, d) => format!("the price of {c} on {d}"),
                };
                errs.push(format!("journal/accounts.journal:{}: {what} is declared a second time, first at line {at}: one declaration, its notes on its line or above it, is mended by hand", i + 1));
                continue;
            }
            first.insert(d.clone(), i + 1);
        }
        // Held only where there is one, as an operation holds none.
        if let Some((d, inline)) = decl.filter(|(_, inline)| inline.is_some() || !above.is_empty()) {
            let n = m.notes.decls.entry(d).or_default();
            n.before.append(&mut above);
            if inline.is_some() {
                n.inline = inline;
            }
        }
    }
    m.notes.decls_end = above;

    let mut entries: BTreeMap<EntryId, Entry> = BTreeMap::new();
    for (name, text) in f.range("journal/".to_string()..).take_while(|(k, _)| k.starts_with("journal/")) {
        let year = name.strip_prefix("journal/").and_then(|n| n.strip_suffix(".journal")).filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()));
        if year.is_none() || !included(f, name) {
            continue;
        }
        let (mut over, end) = comments_above(text);
        if !end.is_empty() {
            m.notes.ends.insert(year.unwrap().parse().unwrap_or_default(), end);
        }
        for block in blocks(text) {
            if by_hand(&block) {
                continue;
            }
            let mut skipped = vec![];
            let before = over.remove(&block[0].0).unwrap_or_default();
            // Said at the line that cannot be read, else at the date line.
            let mut here = block[0].0;
            if let Err(e) = parse_block(f, &block, &mut m, &mut entries, &amt, &date, before, &mut skipped, &mut here) {
                errs.push(format!("{name}:{here}: {e}"));
            }
            notes.extend(skipped.into_iter().map(|(at, l)| (name.clone(), at, l.to_string())));
        }
    }
    // An id with no entry is a gap: given once, and taken back by undo.
    let next = f.get("journal/main.journal").and_then(|t| t.lines().find_map(|l| l.strip_prefix("; next id: "))).map(|n| n.trim().parse::<EntryId>());
    let next = match next {
        Some(Ok(n)) => n,
        Some(Err(_)) => {
            errs.push("journal/main.journal: the next id is not a number".into());
            0
        }
        None => 0,
    };
    for (id, e) in entries {
        while m.entries.len() + 1 < id {
            m.entries.push(Entry::gone().into());
        }
        m.entries.push(e.into());
    }
    while m.entries.len() + 1 < next {
        m.entries.push(Entry::gone().into());
    }
    // Before what is worked out from them: an invoice's version (§2.9).
    for (name, text) in f.range("contracts/".to_string()..).take_while(|(k, _)| k.starts_with("contracts/")) {
        let Some(id) = name.strip_prefix("contracts/").and_then(|n| n.strip_suffix(".toml")).filter(|n| !n.contains('/')) else { continue };
        match toml::from_str::<ContractFile>(text).map_err(|e| (toml_line(text, &e), e.message().to_string())).and_then(|c| agreement_of(c).map_err(|e| (1, e))) {
            Ok(a) => drop(m.agreements.insert(id.into(), a)),
            Err((line, e)) => errs.push(format!("{name}:{line}: {e}")),
        }
    }
    m.books.derive_invoices();
    m.books.derive_postings();
    // Entries typed by hand, as hledger reads them, after abo's: given the
    // next ids, which abo tidy writes them with.
    let over: BTreeMap<&String, BTreeMap<usize, Vec<String>>> = f.iter().filter(|(k, _)| read_year(f, k)).map(|(k, t)| (k, comments_above(t).0)).collect();
    let hand = hand_entries(f);
    // hledger's transactions, by the file and line each begins on: one in a
    // file included twice, read once.
    let reading = if hand.is_empty() { Ok(serde_json::Value::Null) } else { hledger() };
    let mut theirs: BTreeMap<(String, u64), &serde_json::Value> = BTreeMap::new();
    match &reading {
        Ok(v) => {
            for t in v.as_array().into_iter().flatten() {
                let at = &t["tsourcepos"][0];
                if let (Some(n), Some(l)) = (at["sourceName"].as_str(), at["sourceLine"].as_u64()) {
                    theirs.entry((n.to_string(), l)).or_insert(t);
                }
            }
        }
        Err(e) => errs.push(e.clone()),
    }
    for (name, at, block) in hand.into_iter().filter(|_| reading.is_ok()) {
        let before = over.get(&name).and_then(|o| o.get(&at)).cloned().unwrap_or_default();
        let head = block[0].1;
        let t = theirs.get(&(name.clone(), at as u64)).ok_or(format!("{head:?} is not an entry as hledger reads one: a date, such as 2026-01-05, and a description, the postings indented under it"));
        match t.and_then(|t| json_hand(t, head, before)) {
            Ok((e, said)) => {
                m.entries.push(e.into());
                if !said.is_empty() {
                    m.notes.entries.insert(m.entries.len(), said);
                }
            }
            Err(e) => errs.push(format!("{name}:{at}: {e}")),
        }
    }

    for index in ["bills/index", "contracts/index", "invoices/index"] {
        let contracts = index == "contracts/index";
        let invoices = index == "invoices/index";
        for (i, line) in f.get(index).map(String::as_str).unwrap_or("").lines().enumerate() {
            let r = (|| -> Result<(), String> {
                let [h, path, of] = line.split(' ').collect::<Vec<_>>()[..] else { return Err(format!("not a hash, a path and {}", if contracts { "a version" } else { "a bill" })) };
                let top = if contracts { "contracts/" } else if invoices { "invoices/" } else { "bills/" };
                let rest = path.strip_prefix(top).and_then(|p| p.split_once('/')).ok_or(format!("not a path under {top}"))?.1;
                let (stem, ext) = rest.rsplit_once('.').ok_or("no extension")?;
                let (d, stem) = stem.split_at_checked(10).ok_or("no date")?;
                let (name, _) = stem.strip_prefix('-').and_then(|s| s.rsplit_once('-')).ok_or("no name")?;
                let of = match (contracts, of) {
                    // An external invoice's PDF, or its credit note's: which,
                    // the entry it names says.
                    (false, e) if invoices => {
                        let id: EntryId = e.parse().map_err(|_| "not an entry")?;
                        Some(if m.entries.get(id.wrapping_sub(1)).is_some_and(|x| matches!(x.kind, Kind::Reversal { .. })) { Of::Reversal(id) } else { Of::External(id) })
                    }
                    (false, "-") => None,
                    (false, b) => Some(Of::Entry(b.parse().map_err(|_| "not an entry")?)),
                    (true, v) => {
                        let (a, n) = v.rsplit_once('/').ok_or("not an agreement and a version")?;
                        Some(Of::Version(a.into(), n.parse().map_err(|_| "not a version's number")?))
                    }
                };
                m.documents.insert(h.into(), Document { date: date(d)?, name: name.into(), ext: ext.into(), of });
                Ok(())
            })();
            if let Err(e) = r {
                errs.push(format!("{index}:{}: {e}", i + 1));
            }
        }
    }
    if let Some(text) = f.get("partners.toml") {
        match toml::from_str::<PartnersFile>(text) {
            Ok(p) => m.partners = p.partner.into_iter().map(|(id, p)| (id, Partner { lines: p.lines, tax_id: p.tax_id, employee: p.employee, shareholder: p.shareholder })).collect(),
            Err(e) => errs.push(format!("partners.toml:{}: {}", toml_line(text, &e), e.message())),
        }
    }
    if errs.is_empty() {
        Ok((m, notes))
    } else {
        Err(errs)
    }
}

/// Each note holding a tag hledger reads otherwise than abo (MODEL §2.11),
/// said at its line: a tag of abo's own, in a note of an entry or of an
/// account's declaration, and `type:` in the latter. The books are read;
/// abo changes nothing until it is taken out by hand.
fn own_tags(f: &Files) -> Vec<String> {
    let wait = "abo changes nothing until it is taken out by hand (MODEL §2.11)";
    fn own(c: &str) -> Option<&str> {
        tags(c).into_iter().map(|(k, _)| k).find(|k| TAGS.contains(k))
    }
    let mut out = vec![];
    for (name, text) in f.iter().filter(|(k, _)| read_year(f, k)) {
        for block in blocks(text) {
            // abo's: its tags and its comments' text, as `roles` reads them.
            let roles = roles(&block.iter().map(|(_, l)| *l).collect::<Vec<_>>());
            for (i, ((at, line), role)) in block.iter().zip(&roles).enumerate() {
                let note = match role {
                    _ if i == 0 => line.split_once(';').map(|(_, c)| c),
                    // What follows the comma that ends a tag's value is a note.
                    Role::Tag | Role::Comment => tag_end(line).1,
                    Role::Text => continue,
                    // The account's name ends at two spaces, and may hold `;`.
                    Role::Posting => line.trim_start().split_once("  ").and_then(|(_, r)| r.split_once(';')).map(|(_, c)| c),
                    Role::Note | Role::Head => line.trim_start().strip_prefix(';'),
                };
                if let Some(k) = note.and_then(own) {
                    out.push(format!("{name}:{at}: a note holds `{k}:`, a tag of abo's own, which hledger reads as abo's: write it without the colon; {wait}"));
                }
            }
        }
    }
    // An entry typed by hand into main.journal, as one in a year's
    // journal: a tag of abo's own on its date line, under it, or on a
    // posting (MODEL §8).
    for (name, _, block) in hand_entries(f).iter().filter(|(n, _, _)| n == "journal/main.journal") {
        for (i, (at, line)) in block.iter().enumerate() {
            let note = match line.trim_start().strip_prefix(';') {
                _ if i == 0 => line.split_once(';').map(|(_, c)| c),
                Some(c) => Some(c),
                None => line.trim_start().split_once("  ").and_then(|(_, r)| r.split_once(';')).map(|(_, c)| c),
            };
            if let Some(k) = note.and_then(own) {
                out.push(format!("{name}:{at}: an entry typed by hand holds `{k}:`, a tag of abo's own, which hledger reads as abo's: write it without the colon; {wait}"));
            }
        }
    }
    let c = f.get("journal/accounts.journal").map(|t| commented(t)).unwrap_or_default();
    for (i, line) in f.get("journal/accounts.journal").map(String::as_str).unwrap_or_default().lines().enumerate().filter(|(i, _)| !c.get(*i).copied().unwrap_or(false)) {
        let Some(rest) = line.strip_prefix("account ") else { continue };
        let Some((a, note)) = rest.split_once(';') else { continue };
        let a = a.trim_matches(hs_space);
        if tags(note).iter().any(|(k, _)| k.eq_ignore_ascii_case("type")) {
            out.push(format!("journal/accounts.journal:{}: {a} is given a type by its `type:` tag, which hledger reads and abo does not: abo takes an account's type from its name's first part; {wait}", i + 1));
        } else if let Some(k) = own(note) {
            out.push(format!("journal/accounts.journal:{}: a note holds `{k}:`, a tag of abo's own, which hledger reads as abo's: write it without the colon; {wait}", i + 1));
        }
    }
    out
}

/// A block of a year's journal that abo did not write: no `; id:` and no
/// statement, which every block abo writes has.
/// The tags abo writes.
pub const TAGS: [&str; 14] = ["id", "bill", "number", "due", "partner", "pays", "reverses", "invoice", "agreement", "credits", "statement", "clears", "comment", "external-invoice"];

/// The tags abo writes under a comment's, of who wrote it and when: tags
/// there alone, so that a note elsewhere may hold them (MODEL.md §2.10).
const WRITER: [&str; 3] = ["by", "user", "at"];

fn by_hand(block: &[(usize, &str)]) -> bool {
    !block.iter().take_while(|(_, l)| !posted(l)).any(|(_, l)| l.starts_with("    ; id: ") || l.starts_with("    ; statement: "))
}

/// Of `l`, a line under a comment's tag, the line of its text it holds, if
/// it is one: `    ;   <line>`, or `    ;` for a blank one (MODEL.md §7.2).
/// The whitespace before its `;` hledger passes over, and so does abo:
/// four spaces are canonical, other is form.
pub fn comment_text(l: &str) -> Option<&str> {
    let c = l.strip_prefix([' ', '\t'])?.trim_start_matches([' ', '\t']).strip_prefix(';')?;
    if c.is_empty() { Some("") } else { c.strip_prefix("   ") }
}

/// What a line of an entry's block is to abo (MODEL.md §2.11, §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A line of its own above the date line, or the date line.
    Head,
    /// A note: the entry's, or a posting's.
    Note,
    /// One of the entry's tags, `; id:` among them.
    Tag,
    /// A comment's tag, `; comment: N`.
    Comment,
    /// A line of the text of the comment whose tag is above it.
    Text,
    /// A posting, or a line under the date line that is no comment.
    Posting,
}

/// Each line of `block`, a block of a year's journal in its form (`formed`),
/// as abo reads it: one reading for parse, check, tidy and restore (MODEL.md
/// §2.11, §7.2, §8). The tags are the lines from `; id:`, or `; statement:`,
/// to the first posting whose key is a tag of abo's own; a comment's text is
/// the lines of a comment's text under its tag, tags between passed over; any
/// other comment line is a note, and ends the text.
pub fn roles(block: &[&str]) -> Vec<Role> {
    let date = block.iter().position(|l| !l.starts_with([' ', '\t', ';', '#', '*'])).unwrap_or(block.len());
    let (mut ours, mut posted, mut open) = (false, false, false);
    block
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if i <= date {
                return Role::Head;
            }
            if !l.trim_start().starts_with(';') {
                posted = true;
                return Role::Posting;
            }
            if posted {
                return Role::Note;
            }
            ours |= l.starts_with("    ; id: ") || l.starts_with("    ; statement: ");
            if !ours {
                return Role::Note;
            }
            if l.starts_with("    ; comment: ") {
                open = true;
                return Role::Comment;
            }
            if l.strip_prefix("    ; ").and_then(|t| t.split_once(':')).is_some_and(|(k, _)| TAGS.contains(&k) || (open && WRITER.contains(&k))) {
                return Role::Tag;
            }
            if open && comment_text(l).is_some() {
                return Role::Text;
            }
            open = false;
            Role::Note
        })
        .collect()
}

/// A year's journal `text` as hledger reads its form (MODEL.md §8): each
/// line of a block indented by any spaces and tabs, indented by four
/// spaces, as abo writes it; and each line's whitespace at its end taken
/// off, as a comment's text has none (§5). A line under a date line and
/// above its first posting that hledger reads as one of abo's tags, as
/// `; comment:2` or `;id: 1`, written as abo writes a tag, `; comment: 2`:
/// the spaces about its colon are form, and so is a comma ending its value,
/// as hledger reads it (`; comment: 1,`); one whose `;` is followed by three
/// spaces or more is a line of a comment's text in its form, and is as it
/// is (§7.2). A line of a comment, or blank, is as it is. The lines keep
/// their numbers.
pub fn formed(text: &str) -> String {
    let c = commented(text);
    let mut posting = true;
    text.split_inclusive('\n')
        .enumerate()
        .map(|(i, l)| {
            let (body, end) = l.strip_suffix('\n').map_or((l, ""), |b| (b, "\n"));
            if c.get(i).copied().unwrap_or(false) || body.trim().is_empty() {
                return l.to_string();
            }
            let body = body.trim_end_matches([' ', '\t']);
            if !body.starts_with([' ', '\t']) {
                posting = false;
                return format!("{body}{end}");
            }
            let body = body.trim_start_matches([' ', '\t']);
            posting |= posted(&format!(" {body}"));
            if let Some(tag) = Some(body).filter(|_| !posting).and_then(tag_form) {
                return format!("    {tag}{end}");
            }
            format!("    {body}{end}")
        })
        .collect()
}

/// `body`, a line under a date line with its indentation taken off, as abo
/// writes the tag of its own hledger reads there: `; <name>: <value>`.
fn tag_form(body: &str) -> Option<String> {
    let c = body.strip_prefix(';')?;
    if c.starts_with("   ") {
        return None;
    }
    let (name, value) = c.trim_start_matches(hs_space).split_once(':')?;
    if !TAGS.contains(&name) {
        return None;
    }
    // Its value ends at a comma, as hledger reads it: what follows, blank,
    // is form; else it is kept after the comma (`tag_end`).
    let (value, rest) = value.split_once(',').unwrap_or((value, ""));
    let (value, rest) = (value.trim_matches(hs_space), rest.trim_matches(hs_space));
    let tag = if value.is_empty() { format!("; {name}:") } else { format!("; {name}: {value}") };
    Some(if rest.is_empty() { tag } else { format!("{tag}, {rest}") })
}

/// `l`, a line `roles` reads as a tag or a comment's tag, in its form
/// (`formed`), cut at the comma that ends its value, as hledger reads every
/// tag's (MODEL.md §7.2): the tag, and what follows the comma, if anything
/// does. That is read as a note, so the entry differs from abo's last
/// commit (§7.2, §8 P3).
pub fn tag_end(l: &str) -> (&str, Option<&str>) {
    match l.split_once(',') {
        Some((t, r)) => (t.trim_end(), Some(r.trim()).filter(|r| !r.is_empty())),
        None => (l, None),
    }
}

/// Whether `l`, a line of a block, is a posting's: indented, and no
/// comment. An entry's tags are on the lines between its date line and its
/// first posting; a comment line under a posting is that posting's note,
/// never one of the entry's tags (MODEL §2.11).
pub fn posted(l: &str) -> bool {
    l.starts_with([' ', '\t']) && !l.trim().is_empty() && !l.trim_start().starts_with(';')
}

/// Every entry typed by hand into the journal, as hledger reads one: in a
/// year's file, a block abo did not write; in main.journal, a line begun by
/// neither `include` nor `;`, and the indented lines under it. Each with its
/// file, the line it starts on, and its lines.
pub(crate) fn hand_entries(f: &Files) -> Vec<(String, usize, Vec<(usize, &str)>)> {
    let mut found = vec![];
    for (name, text) in f.range("journal/".to_string()..).take_while(|(k, _)| k.starts_with("journal/")) {
        let year = read_year(f, name);
        let main = name == "journal/main.journal";
        if !year && !main {
            continue;
        }
        if year {
            found.extend(blocks(text).into_iter().filter(|b| by_hand(b)).map(|b| (name.clone(), b[0].0, b)));
            continue;
        }
        let mut block: Vec<(usize, &str)> = vec![];
        let c = commented(text);
        for (i, line) in text.lines().chain([""]).enumerate() {
            // A comment, a block's line too, is said by `hand_comments`.
            if c.get(i).copied().unwrap_or(false) {
                continue;
            }
            let starts = main && !line.is_empty() && !line.starts_with(char::is_whitespace);
            let ends = line.trim().is_empty() || starts;
            if ends && !block.is_empty() && (main || by_hand(&block)) && !block.iter().all(|(_, l)| comment_line(l)) {
                found.push((name.clone(), block[0].0, std::mem::take(&mut block)));
            }
            if ends {
                block.clear();
            }
            match main {
                true if starts && !is_include(line) && !comment_line(line) => block.push((i + 1, line)),
                true if !block.is_empty() && !line.trim().is_empty() => block.push((i + 1, line)),
                false if !line.trim().is_empty() => block.push((i + 1, line)),
                _ => {}
            }
        }
    }
    found
}

/// Each entry typed by hand whose comments hold an `id:` tag, which
/// hledger reads as abo's: an entry with an id abo's last commit does not
/// hold, as abo's last commit holds none typed by hand (MODEL §8). Its
/// file, the line it starts on, and its lines.
pub fn hand_ids(f: &Files) -> Vec<(String, usize, String)> {
    let id = |l: &str| l.split_once(';').is_some_and(|(_, c)| tags(c).iter().any(|(k, _)| *k == "id"));
    hand_entries(f)
        .into_iter()
        .filter(|(_, _, b)| b.iter().take_while(|(_, l)| !posted(l)).any(|(_, l)| id(l)))
        .map(|(n, at, b)| (n, at, b.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("\n")))
        .collect()
}

/// A line hledger reads as a comment: begun by `;`, `#` or `*`.
fn comment_line(l: &str) -> bool {
    l.starts_with([';', '#', '*'])
}

/// Which lines of `text` hledger reads as comments: each on a line of its
/// own, and those from a `comment` line to an `end comment` line, those two
/// included. One never ended, or ended by a line hledger cannot read, `end
/// comment ; x`, is none: hledger would read the rest of the file as one,
/// abo's entries in it, or not at all; abo reads the lines, and says what
/// it cannot read.
pub(crate) fn commented(text: &str) -> Vec<bool> {
    let lines: Vec<&str> = text.lines().collect();
    let mut c: Vec<bool> = lines.iter().map(|l| comment_line(l)).collect();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim_end() == "comment" {
            if let Some(e) = (i + 1..lines.len()).find(|&j| lines[j].starts_with("end comment")) {
                if lines[e].trim_end() == "end comment" {
                    c[i..=e].iter_mut().for_each(|x| *x = true);
                }
                i = e;
            } else {
                break;
            }
        }
        i += 1;
    }
    c
}

/// Every comment typed by hand into main.journal, which keeps none: a line
/// hledger reads as one, but for the next id abo writes there. Each with its
/// file and line.
fn hand_comments(f: &Files) -> Vec<(String, usize, &str)> {
    f.range("journal/".to_string()..)
        .take_while(|(k, _)| k.starts_with("journal/"))
        .filter(|(k, _)| *k == "journal/main.journal")
        // A comment on a line of its own, or after an `include` or an
        // entry's or a statement's date line: a description holds no `;`.
        // On a line of its own, or after an `include`: an entry typed there
        // keeps its own, as one in a year's journal does.
        .flat_map(|(name, text)| {
            let c = commented(text);
            text.lines().enumerate().filter(move |(i, l)| (c[*i] && !l.starts_with("; next id: ")) || (is_include(l) && l.contains(';'))).map(move |(i, l)| (name.clone(), i + 1, l))
        })
        .collect()
}

/// hledger's reading of the books' journals, `hledger print -O json`, its
/// transactions' places named as the books name files, `journal/2026.journal`;
/// or why it cannot read them, as a problem.
pub type Hledger<'a> = &'a dyn Fn() -> Result<serde_json::Value, String>;

/// An amount in hledger's JSON.
fn json_amount(a: &serde_json::Value) -> Option<Amount> {
    let q = &a["aquantity"];
    let quantity = crate::statement::decimal(q).ok()?;
    Some(Amount { quantity, commodity: a["acommodity"].as_str()?.into() })
}

/// A comment as hledger reads one, its first line on the line it is on,
/// empty if none: kept as abo writes one, after `; `.
fn json_said(c: &serde_json::Value) -> Said {
    let c = c.as_str().unwrap_or_default();
    let mut lines = c.lines().map(|l| format!(" {l}").trim_end().to_string());
    let inline = lines.next().filter(|l| !l.is_empty());
    Said { inline, lines: lines.collect() }
}

/// An entry typed by hand, `head` its date line, as hledger reads it: its
/// meaning is hledger's, transaction `t` of `hledger print -O json`, so that
/// abo and hledger read it alike (MODEL.md §8). What abo keeps elsewhere, or
/// not at all, is refused, not dropped.
fn json_hand(t: &serde_json::Value, head: &str, before: Vec<String>) -> Result<(Entry, EntryNotes), String> {
    let date = t["tdate"].as_str().and_then(crate::model::ymd).ok_or(format!("{head:?} has no date hledger reads"))?;
    if let Some(d) = t["tdate2"].as_str() {
        return Err(format!("{head:?}: abo keeps one date of an entry; take the second, ={d}, out"));
    }
    if t["tcode"].as_str().is_some_and(|c| !c.is_empty()) {
        return Err(format!("{head:?}: abo gives an entry no code; take the code out"));
    }
    let mut said = EntryNotes { before, on: json_said(&t["tcomment"]), postings: BTreeMap::new() };
    let mut postings = vec![];
    for p in t["tpostings"].as_array().into_iter().flatten() {
        let account = p["paccount"].as_str().unwrap_or_default();
        if p["ptype"] != "RegularPosting" {
            return Err(format!("{head:?}: {account}: abo books no virtual posting; every posting is real, and the entry balances"));
        }
        if !p["pbalanceassertion"].is_null() {
            return Err(format!("{head:?}: {account}: abo takes no balance assertion or assignment; write the amount the posting moves, and record a statement's balance with `abo record`"));
        }
        // A name hledger read an amount or a space into: said as abo post says it.
        if account.contains(|c: char| hs_space(c) || c == '=') {
            crate::input::postings_in(None, [account]).map_err(|e| format!("{head:?}: {e}"))?;
        }
        let amounts = p["pamount"].as_array().cloned().unwrap_or_default();
        let note = json_said(&p["pcomment"]);
        if !note.is_empty() {
            said.postings.insert(postings.len(), note);
        }
        let mut read = 0;
        for a in &amounts {
            let amount = json_amount(a).ok_or(format!("{head:?}: {account}: an amount hledger reads that abo cannot hold"))?;
            if amount.commodity.is_empty() {
                return Err(format!("{head:?}: {account}: {} names no commodity, and hledger reads it as an amount of none: write it with its commodity, such as {} EUR", amount.quantity, amount.quantity));
            }
            // A cost, its total signed as the amount, `@` or `@@`.
            let cost = a["acost"].as_object().map(|k| -> Result<Amount, String> {
                let c = json_amount(&k["contents"]).ok_or(format!("{head:?}: {account}: a cost hledger reads that abo cannot hold"))?;
                let total = if k["tag"] == "UnitCost" { c.quantity.abs() * amount.quantity.abs() } else { c.quantity.abs() };
                Ok(Amount { quantity: if amount.quantity < Decimal::ZERO { -total } else { total }, ..c })
            });
            postings.push(Posting { account: account.into(), amount, cost: cost.transpose()? });
            read += 1;
        }
        if read == 0 {
            return Err(format!("{head:?}: {account} leaves its amount out, and the other postings balance without it, so it moves nothing: take it out, or write its amount with its commodity"));
        }
    }
    Ok((Entry { date, description: t["tdescription"].as_str().unwrap_or_default().into(), kind: Kind::Plain(postings, Link::default()), lots: BTreeMap::new() }, said))
}

fn parse_block<'a>(
    f: &Files,
    block: &[(usize, &'a str)],
    m: &mut Noted,
    entries: &mut BTreeMap<EntryId, Entry>,
    amt: &dyn Fn(&str) -> Result<Amount, String>,
    date: &dyn Fn(&str) -> Result<Date, String>,
    before: Vec<String>,
    notes: &mut Vec<(usize, &'a str)>,
    here: &mut usize,
) -> Result<(), String> {
    // Its own comment, on its date line and the lines under it before its
    // id; a posting's, after its amount and under it (MODEL.md §2.11).
    let (head, inline) = match block[0].1.split_once(';') {
        Some((h, c)) => (h.trim_end(), Some(c.trim_end().to_string())),
        None => (block[0].1, None),
    };
    let mut said = EntryNotes { before, on: Said { inline, lines: vec![] }, postings: BTreeMap::new() };
    // A statement keeps none: its comments are read past, and said.
    let mut seen: Vec<(usize, &'a str)> = said.on.inline.iter().map(|_| block[0]).collect();
    let (d, description) = head.split_once(' ').ok_or("not a date and a description")?;
    let d = date(d)?;
    let mut tags: Vec<(&str, &str)> = vec![];
    let mut postings = vec![];
    // Its comments: an id, and the lines under it.
    let mut comments: Vec<(usize, Vec<String>, Vec<(&str, &str)>)> = vec![];
    // A tag abo writes: its key one of these, before the postings, among
    // the comments abo keeps too. Any other line hledger reads as a comment
    // is one abo keeps none of, read past.
    let lines: Vec<&str> = block.iter().map(|(_, l)| *l).collect();
    let roles = roles(&lines);
    for ((at, line), role) in block[1..].iter().zip(&roles[1..]) {
        *here = *at;
        // An id is a number: one that is none is said as such, before
        // anything after it.
        // A tag's value ends at a comma; what follows is a note.
        let whole: &'a str = line;
        let (line, rest) = match role {
            Role::Tag | Role::Comment => tag_end(whole),
            _ => (whole, None),
        };
        if let Some(r) = rest {
            seen.push((*at, whole));
            said.on.lines.push(format!(" {r}"));
        }
        if let Some(v) = line.strip_prefix("    ; id: ").map(str::trim).filter(|v| v.parse::<EntryId>().is_err() && *role == Role::Tag) {
            return Err(format!("`; id: {v}` gives no id: abo gives each entry a number; `abo restore` takes out an entry with an id abo's last commit does not hold"));
        }
        let note = line.trim_start().strip_prefix(';').map(|t| t.trim_end().to_string());
        match role {
            Role::Text => {
                if let (Some(t), Some((_, lines, _))) = (comment_text(line), comments.last_mut()) {
                    lines.push(t.replace(COLON, ":"));
                }
            }
            Role::Comment => {
                let c = line.strip_prefix("    ; comment: ").unwrap_or_default();
                comments.push((c.trim().parse().map_err(|_| format!("{c:?} is not a comment's id"))?, vec![], vec![]));
            }
            Role::Tag => {
                if let Some((k, v)) = line.strip_prefix("    ; ").and_then(|t| t.split_once(':')) {
                    match comments.last_mut() {
                        Some((_, _, by)) if WRITER.contains(&k) => by.push((k, v.trim())),
                        _ => tags.push((k, v.trim_start())),
                    }
                }
            }
            Role::Note | Role::Head => {
                let t = note.unwrap_or_default();
                seen.push((*at, line));
                match postings.len() {
                    0 => said.on.lines.push(t),
                    n => said.postings.entry(n - 1).or_default().lines.push(t),
                }
            }
            Role::Posting => {
                let Some(p) = line.strip_prefix("    ") else { return Err(format!("{line:?} is neither a tag nor a posting")) };
                // The account's name ends at two spaces, and may hold `;`.
                let (account, rest) = p.split_once("  ").ok_or("not a posting")?;
                let rest = match rest.split_once(';') {
                    Some((r, c)) => {
                        seen.push((*at, line));
                        said.postings.entry(postings.len()).or_default().inline = Some(c.trim_end().to_string());
                        r
                    }
                    None => rest,
                };
                let rest = rest.trim();
                // The assertion, in any of hledger's forms (`=`, `==`, `=*`,
                // `==*`), is what `whole` says; render writes it back.
                let rest = rest.split_once('=').map_or(rest, |(r, _)| r);
                // A lot's price or date, `{…}` or `[…]`, hledger reads past.
                let mut plain = String::new();
                let mut depth = 0;
                for c in rest.chars() {
                    match c {
                        '{' | '[' => depth += 1,
                        '}' | ']' if depth > 0 => depth -= 1,
                        _ if depth == 0 => plain.push(c),
                        _ => {}
                    }
                }
                // A cost, `@@` its total or `@` each unit's, with a space or none.
                let (a, cost) = match plain.split_once('@') {
                    Some((a, c)) => {
                        let a = amt(a.trim())?;
                        let (total, c) = match c.strip_prefix('@') {
                            Some(c) => (true, amt(c.trim())?),
                            None => (false, amt(c.trim())?),
                        };
                        let q = if total { c.quantity } else { c.quantity * a.quantity.abs() };
                        (a, Some(Amount { quantity: q, ..c }))
                    }
                    None => (amt(plain.trim())?, None),
                };
                let cost = cost.map(|c| Amount { quantity: if a.quantity < Decimal::ZERO { -c.quantity } else { c.quantity }, ..c });
                postings.push(Posting { account: account.into(), amount: a, cost });
            }
        }
    }
    // What follows is the entry's, said at its date line.
    *here = block[0].0;
    let tag = |k: &str| tags.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
    let id = |v: &str| v.parse::<EntryId>().map_err(|_| format!("{v:?} is not an entry"));
    if let Some(balance) = tag("statement") {
        let balance = amt(balance)?;
        let account = postings.first().ok_or("a statement has its posting")?.account.clone();
        let mut clears = BTreeSet::new();
        for (k, v) in &tags {
            match *k {
                "statement" => {}
                "clears" => {
                    let (e, n) = v.split_once('.').ok_or("not a posting")?;
                    clears.insert(PostingRef { entry: id(e)?, n: n.parse().map_err(|_| "not a posting")? });
                }
                _ => return Err(format!("a statement has no {k} tag")),
            }
        }
        m.statements.insert((account, balance.commodity, d), Statement { balance: balance.quantity, clears });
        notes.extend(seen);
        return Ok(());
    }
    let read_json = |number: &str| -> Result<&String, String> {
        let path = invoice_path(number, "json");
        f.get(&path).ok_or(format!("{path} is missing"))
    };
    let names: Vec<&str> = tags.iter().map(|(k, _)| *k).collect();
    // The kind's own tags, then those it may have, in their order: the
    // agreement and partner of an invoice are derived, and read past.
    let may = |own: &[&str], then: &[&str]| names.len() >= own.len() && names[..own.len()] == *own && {
        let mut rest = then.iter();
        names[own.len()..].iter().all(|n| rest.any(|t| t == n))
    };
    let kind = match names[..] {
        _ if may(&["id", "bill"], &["number", "due", "partner"]) => {
            let due = tag("due").map(date).transpose()?;
            Kind::Debt(Debt::Received(Received { side: Side::ToPay, postings, number: tag("number").unwrap_or_default().to_string(), due, partner: tag("partner").map(String::from), agreement: None, version: None }))
        }
        ["id", "pays"] => Kind::Payment { of: id(tag("pays").unwrap())?, postings },
        _ if may(&["id", "reverses"], &["number"]) => Kind::Reversal { of: id(tag("reverses").unwrap())?, paper: tag("number").map(|n| Paper::Received(n.into())), postings: vec![] },
        _ if may(&["id", "external-invoice"], &["due", "agreement", "partner"]) => {
            Kind::Debt(Debt::Received(Received { side: Side::ToCollect, postings, number: tag("external-invoice").unwrap().to_string(), due: tag("due").map(date).transpose()?, partner: tag("partner").map(String::from), agreement: tag("agreement").map(String::from), version: None }))
        }
        _ if may(&["id", "invoice"], &["agreement", "partner"]) => {
            let file: InvoiceFile = serde_json::from_str(read_json(tag("invoice").unwrap())?).map_err(|e| e.to_string())?;
            Kind::Debt(Debt::Issued { content: Box::new(file.content), pdf: file.pdf, made: Default::default() })
        }
        ["id", "invoice", "credits"] => {
            let file: CreditFile = serde_json::from_str(read_json(tag("invoice").unwrap())?).map_err(|e| e.to_string())?;
            Kind::Reversal { of: id(tag("credits").unwrap())?, postings: vec![], paper: Some(Paper::Issued { number: String::new(), note: file.note, pdf: file.pdf }) }
        }
        _ if may(&["id"], &["agreement", "partner"]) => Kind::Plain(postings, Link { partner: tag("partner").map(String::from), agreement: tag("agreement").map(String::from) }),
        [] => return Err("an entry without an `; id:` line: abo writes an id, and what kind of entry it is, under every entry's date line".into()),
        _ => return Err(format!("the tags {:?} say no kind of entry", tags.iter().map(|(k, _)| *k).collect::<Vec<_>>())),
    };
    let n = id(tag("id").unwrap())?;
    if entries.insert(n, Entry { date: d, description: description.into(), kind, lots: BTreeMap::new() }).is_some() {
        return Err(format!("two entries have id {n}"));
    }
    if !said.is_empty() {
        m.notes.entries.insert(n, said);
    }
    for (cid, lines, by) in comments {
        let said = |k: &str| by.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        let by = match (said("by").unwrap_or_default(), said("at")) {
            ("", None) if said("user").is_none() => None,
            (w, at) => Some(Writer::read(w, said("user"), at.unwrap_or_default()).ok_or(format!("`; by: {w}` and `; at: {}` do not say who wrote comment {cid}, and when, as abo writes it", at.unwrap_or_default()))?),
        };
        if m.comments.insert(cid, Comment { of: n, text: lines.join("\n"), by }).is_some() {
            return Err(format!("two comments have id {cid}"));
        }
    }
    Ok(())
}

/// `read`, an entry typed by hand read as `hledger` reads it.
pub fn read_with(f: &Files, hledger: Hledger) -> (Option<Noted>, Vec<String>) {
    let (m, read_past) = match parse_noting(f, hledger) {
        Ok(m) => m,
        Err(e) => return (None, e),
    };
    // One reading of a block for parse and for what is said of it: a year's
    // journal in its form as hledger reads it, its id line as every line
    // (MODEL §8). The text as it is, compared with abo's below.
    let raw = f;
    let formed_files: Files = f.iter().map(|(k, v)| (k.clone(), if is_year(k) { formed(v.strip_prefix('\u{feff}').unwrap_or(v)) } else { v.clone() })).collect();
    let f = &formed_files;
    let first_by_hand = m.entries.len() + 1 - hand_entries(f).len();
    // A rule an entry typed by hand breaks is no problem: the upgrade
    // takes it to the hand journal (MODEL §9, 1). The books checked
    // without those entries, but where a number or date is out of range.
    let mut violations = check(&m);
    if !violations.iter().any(|v| matches!(v.code, "I-K3" | "I-D1")) {
        let mut k = m.books.clone();
        k.entries.truncate(first_by_hand - 1);
        violations = check(&k);
    }
    let mut problems: Vec<String> = violations.iter().map(|v| place(f, &v.of, first_by_hand).map_or_else(|| v.to_string(), |at| format!("{at}: {v}"))).collect();
    // A number or date out of range is reported alone: rendering computes
    // with them.
    if violations.iter().any(|v| matches!(v.code, "I-K3" | "I-D1")) {
        return (Some(m), problems);
    }
    // An entry typed by hand is named, and where abo tidy writes it; the
    // files it changes are not as abo writes them for that alone.
    let hand = hand_entries(f);
    let first = m.entries.len() + 1 - hand.len();
    for (k, (name, at, block)) in hand.iter().enumerate() {
        let id = first + k;
        let year = m.entry(id).map_or(0, |e| e.date.year());
        let mark = block[0].1.split_whitespace().nth(1).filter(|w| matches!(*w, "*" | "!")).map_or(String::new(), |m| format!(", without its mark {m}: abo marks no entry, and clears a posting by the statement `abo record` records"));
        let mark = match block[1..].iter().find_map(|(_, l)| l.trim_start().chars().next().filter(|c| matches!(c, '*' | '!'))) {
            Some(m) if mark.is_empty() => format!(", without the mark {m} on its posting: abo marks no posting by hand, and clears one by the statement `abo record` records"),
            _ => mark,
        };
        problems.push(format!("{name}:{at}: not as abo writes it: {:?} is an entry abo did not write; `abo tidy` takes it in as entry {id}, in journal/{year:04}.journal{mark}", block[0].1));
    }
    let owns = own_tags(f);
    problems.extend(owns.iter().cloned());
    let notes = hand_comments(f);
    for (name, at, line) in &notes {
        problems.push(format!("{name}:{at}: not as abo writes it: {line:?} is a comment, and abo keeps none in main.journal; move it into a year's journal, or take it out by hand"));
    }
    for (name, at, line) in &read_past {
        problems.push(format!("{name}:{at}: not as abo writes it: {line:?} holds a comment, and abo keeps none on a statement; take it out by hand"));
    }
    // An invoice abo issued keeps the number it was issued with (G-I3).
    // abo's numbers follow from the claims external invoices make: one
    // mended by hand that claims an issued number, or frees one an earlier
    // issued invoice skipped, would number issued ones anew. Said, and not
    // what follows from numbering them anew, which tidy would write.
    let mut renumbered = false;
    for (name, text) in f.iter().filter(|(k, _)| read_year(f, k)) {
        for block in blocks(text) {
            let said: Vec<(usize, &str, &str)> = block.iter().take_while(|(_, l)| !posted(l)).filter_map(|(at, l)| l.trim_start().strip_prefix(';').map(|c| (*at, c))).flat_map(|(at, c)| tags(c).into_iter().map(move |(k, v)| (at, k, v))).collect();
            let (Some(id), Some(&(at, _, issued))) = (said.iter().find(|t| t.1 == "id").and_then(|t| t.2.parse::<usize>().ok()), said.iter().find(|t| t.1 == "invoice")) else { continue };
            let Some(now) = m.number_text(id).filter(|n| n != issued) else { continue };
            renumbered = true;
            let claims = issued.split_once('-').and_then(|(y, n)| Some((y.parse::<i16>().ok()?, n.parse::<usize>().ok()?)));
            match (claims, (1..=m.entries.len()).find(|&o| claims.is_some() && m.claims(o) == claims)) {
                (Some((y, n)), Some(other)) => problems.push(format!(
                    "{name}:{at}: I-I7 ({}): {} claims number {n} of {y}, which entry {id} was issued with, as {issued}; abo would number it {now}, but an issued invoice never changes: mend the number of {} by hand, and commit that",
                    crate::model::rule("I-I7"),
                    crate::model::name(&m, other),
                    crate::model::name(&m, other),
                )),
                _ => problems.push(format!(
                    "{name}:{at}: entry {id} says it was issued as invoice {issued}, and abo numbers it {now}; an issued invoice never changes, so one was changed by hand: this invoice's number and files, or an external invoice's number or date; put back what changed (git log -p shows it), and commit that"
                )),
            }
        }
    }
    let canonical = render(&m);
    // The rule for every comment, wherever it stands (MODEL.md §8): what
    // parse read past is said above; any other line that holds what
    // hledger or TOML reads as a comment, and that abo would not write back,
    // is one abo would drop, and `abo tidy` waits until it is taken out.
    let ours: std::collections::HashSet<&str> = canonical.values().flat_map(|c| c.lines()).collect();
    let mut dropped = false;
    for (name, text) in f {
        // A journal's are kept, or said already: main.journal's by
        // `hand_comments`, a statement's as read past.
        if !name.ends_with(".toml") {
            continue;
        }
        for (i, line) in text.lines().enumerate() {
            if toml_comment(line) && !ours.contains(line) {
                dropped = true;
                problems.push(format!("{name}:{}: not as abo writes it: {line:?} is a comment, and abo keeps none there; take it out by hand", i + 1));
            }
        }
    }
    if renumbered || dropped || !hand.is_empty() || !owns.is_empty() || !notes.is_empty() || !read_past.is_empty() {
        return (Some(m), problems);
    }
    let f = raw;
    for name in canonical.keys().chain(f.keys().filter(|k| !canonical.contains_key(*k))) {
        match (f.get(name), canonical.get(name)) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) if name == "abo.toml" && !a.contains('\r') && at_defaults_dropped(a, b) == *b => {}
            (Some(a), Some(b)) => {
                // Where they first differ; past the end of the file — a last
                // line missing, or its newline — is its last line.
                // The same lines, but for a carriage return: the line that has it.
                let at = a.lines().zip(b.lines()).position(|(x, y)| x != y).or_else(|| a.split('\n').position(|l| l.ends_with('\r'))).unwrap_or(a.lines().count().min(b.lines().count()));
                let line = (at + 1).min(a.lines().count().max(1));
                let how = differs(a, b, at);
                let derived = if how.starts_with(": abo writes a blank line") || how.ends_with("is form") || how.ends_with("from abo's history") { String::new() } else { derived(a, line - 1) };
                problems.push(format!("{name}:{line}: not as abo writes it{how}{derived}"));
            }
            (None, _) => problems.push(format!("{name}: missing")),
            // A journal of its own, included by hand: tidying would take
            // it out, and what it says with it.
            // (A year's abo reads whole: an entry there is taken in where
            // its date puts it, and what is left is space.)
            (Some(t), None) if is_year(name) && !t.trim().is_empty() && !included(f, name) => problems.push(format!("{name}: not as abo writes it: journal/main.journal does not include it, so neither abo nor hledger reads it, and `abo tidy` waits, as it would take it out with all it says: add `include {}` to journal/main.journal by hand, and commit it", name.strip_prefix("journal/").unwrap_or(name))),
            (Some(t), None) if name.starts_with("journal/") && !t.trim().is_empty() && !is_year(name) => problems.push(format!("{name}: abo writes no such file, and `abo tidy` waits, as it would take it out with all it says: type its entries into journal/<year>.journal, or take it out by hand")),
            (_, None) => problems.push(format!("{name}: says nothing abo would write")),
        }
    }
    (Some(m), problems)
}

/// How a file's text differs from abo's at line `at` (from 0), the first
/// where they differ, or past the end of the shorter: what each says there.
fn differs(a: &str, b: &str, at: usize) -> String {
    // In backquotes, as typed: a quote is not escaped; a tab or another
    // control character is, so that nothing in the line is unseen.
    let q = |l: &str| format!("`{}`", l.chars().map(|c| if c.is_control() { c.escape_debug().to_string() } else { c.to_string() }).collect::<String>());
    // Split at newlines alone, so that a carriage return shows, as `\r`.
    match (a.split('\n').nth(at).filter(|l| !l.is_empty() || at + 1 < a.split('\n').count()), b.split('\n').nth(at).filter(|l| !l.is_empty() || at + 1 < b.split('\n').count())) {
        // Entries begin at their date lines; the blank line between them
        // is form alone (MODEL.md §7.2).
        (Some(x), Some("")) if !x.trim().is_empty() => format!(": abo writes a blank line above {}", q(x)),
        // A comment written by an abo before its writer was (MODEL.md §2.10).
        (Some(x), Some("    ; by:")) if !x.trim_start().starts_with("; by:") => ": the comment above does not say who wrote it; `abo tidy` writes that, from abo's history".into(),
        // Whitespace hledger reads as form (§8): said as such.
        (Some(x), Some(y)) if formed(x).trim_end() == y => format!(": it says {}, where abo writes {}, which hledger reads alike: its indentation, or space at its end, is form", q(x), q(y)),
        (Some(x), Some(y)) => format!(": it says {}, where abo writes {}", q(x), q(y)),
        (Some(x), None) => format!(": {} and what follows it abo does not write", q(x)),
        (None, Some(y)) => format!(": abo writes {} after it", q(y)),
        // The same lines: a newline at the end, or a carriage return.
        (None, None) => ": its line endings are not abo's (a newline at the end, or a carriage return)".into(),
    }
}

/// abo.toml with every line dropped that `canonical` does not hold and that
/// says what the file says without it: a key at its default, written out
/// by an abo from before that key was left out at its default (MODEL.md
/// §7.5). The next change abo makes writes the file without them.
fn at_defaults_dropped(text: &str, canonical: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let config = toml::from_str::<Config>(text).ok();
    let mut keep = vec![true; lines.len()];
    for i in 0..lines.len() {
        if canonical.lines().any(|l| l == lines[i]) || !lines[i].contains(" = ") {
            continue;
        }
        keep[i] = false;
        let without: String = lines.iter().zip(&keep).filter(|(_, k)| **k).map(|(l, _)| format!("{l}\n")).collect();
        keep[i] = config.is_some() && toml::from_str::<Config>(&without).ok() != config;
    }
    let mut out: String = lines.iter().zip(&keep).filter(|(_, k)| **k).map(|(l, _)| format!("{l}\n")).collect();
    if !text.ends_with('\n') {
        out.pop();
    }
    out
}

/// Where in the files a violation is: an entry's date line, or the first
/// line that posts to an account, records a statement of it, or names it in
/// abo.toml.
fn place(f: &Files, of: &crate::model::Subject, first_by_hand: EntryId) -> Option<String> {
    use crate::model::Subject;
    let journals = || f.iter().filter(|(k, _)| k.starts_with("journal/") && *k != "journal/accounts.journal" && *k != "journal/main.journal");
    match of {
        // Typed by hand, where it was typed.
        Subject::Entry(id) if *id >= first_by_hand => hand_entries(f).get(id - first_by_hand).map(|(name, at, _)| format!("{name}:{at}")),
        Subject::Entry(id) => {
            let tag = format!("    ; id: {id}");
            journals().find_map(|(name, text)| {
                let lines: Vec<&str> = text.lines().collect();
                // Its tag, between its date line and its first posting.
                let start = |at: usize| (0..at).rev().find(|&i| !lines[i].starts_with(' ')).unwrap_or(at);
                let at = (0..lines.len()).find(|&i| lines[i] == tag && !lines[start(i)..i].iter().any(|l| posted(l)))?;
                let start = start(at);
                Some(format!("{name}:{}", start + 1))
            })
        }
        Subject::Account(a) => journals()
            .find_map(|(name, text)| {
                let i = text.lines().position(|l| l.strip_prefix("    ").and_then(|l| l.strip_prefix(a.as_str())).is_some_and(|rest| rest.starts_with("  ") || rest.is_empty()))?;
                Some(format!("{name}:{}", i + 1))
            })
            .or_else(|| {
                let i = f.get("abo.toml")?.lines().position(|l| l.contains(&format!("\"{a}\"")))?;
                Some(format!("abo.toml:{}", i + 1))
            })
            // Else where it is declared: a name amiss itself (I-A3).
            .or_else(|| {
                let i = f.get("journal/accounts.journal")?.lines().position(|l| l.strip_prefix("account ").is_some_and(|r| r.trim_end() == a))?;
                Some(format!("journal/accounts.journal:{}", i + 1))
            }),
        // A mark is on the declaration of the account moved.
        Subject::Mark(a) => {
            let i = f.get("journal/accounts.journal")?.lines().position(|l| l.strip_prefix("account ").and_then(|r| r.strip_prefix(a.as_str())).is_some_and(|r| r.is_empty() || r.starts_with(char::is_whitespace)))?;
            Some(format!("journal/accounts.journal:{}", i + 1))
        }
        Subject::Statement(a, d) => {
            let head = format!("{d} Statement of {a}");
            journals().find_map(|(name, text)| Some(format!("{name}:{}", text.lines().position(|l| l == head)? + 1)))
        }
        _ => None,
    }
}

/// The offer of `abo tidy` to write back what a change typed into what abo
/// derives changed: tried, as every offer, and struck, or said with what it
/// runs after, where tidy would refuse (§8).
pub const TIDY_BACK: &str = ", or `abo tidy` writes them back";

/// Of a line that differs from what abo writes: whether it lies in an entry
/// whose postings abo derives — an invoice's, a credit note's, a
/// reversal's — which no hand edit changes, said so.
fn derived(text: &str, at: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return String::new();
    }
    let Some(start) = (0..=at.min(lines.len().saturating_sub(1))).rev().find(|&i| !lines[i].starts_with(' ')) else { return String::new() };
    let block = lines[start + 1..].iter().take_while(|l| l.starts_with(' '));
    for l in block {
        if l.starts_with("    ; invoice:") {
            return format!(": an invoice's or credit note's postings follow from what it says (its .json), so a change typed here changes nothing: take it out (git restore){TIDY_BACK}");
        }
        if l.starts_with("    ; reverses:") {
            return format!(": a reversal's postings follow from the entry it reverses, so a change typed here changes nothing: take it out (git restore){TIDY_BACK}");
        }
    }
    String::new()
}

/// Whether `name` is a year's journal, `journal/2026.journal`.
fn is_year(name: &str) -> bool {
    name.strip_prefix("journal/").and_then(|n| n.strip_suffix(".journal")).is_some_and(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))
}

thread_local! {
    /// The files hledger reads from main.journal, as `hledger files` lists
    /// them, where the store asked it: whether a year is included is then
    /// hledger's answer, not abo's reading of include paths.
    static HLEDGER_READS: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// `read`, with whether a year is included taken from `files`, the paths
/// hledger reads, `journal/2026.journal` for each year.
pub fn read_as_hledger_includes(f: &Files, files: Option<Vec<String>>, hledger: Hledger) -> (Option<Noted>, Vec<String>) {
    HLEDGER_READS.with(|h| *h.borrow_mut() = files);
    let r = read_with(f, hledger);
    HLEDGER_READS.with(|h| *h.borrow_mut() = None);
    r
}

/// Whether `name`, a year's journal, is read: as hledger reads it, through
/// an `include` in main.journal.
fn included(f: &Files, name: &str) -> bool {
    if let Some(listed) = HLEDGER_READS.with(|h| h.borrow().as_ref().map(|l| l.iter().any(|x| x == name))) {
        return listed;
    }
    let file = name.strip_prefix("journal/").unwrap_or(name);
    let c = f.get("journal/main.journal").map(|t| commented(t)).unwrap_or_default();
    f.get("journal/main.journal").is_some_and(|t| {
        t.lines().enumerate().filter(|(i, _)| !c[*i]).filter_map(|(_, l)| l.strip_prefix("include")).filter(|r| r.starts_with(hs_space)).any(|r| {
            // As hledger reads the path: from main.journal's directory, `./`
            // or not, a glob's `*` and `?` matching within a name.
            let mut path = r.split(';').next().unwrap_or_default().trim_matches(hs_space);
            while let Some(p) = path.strip_prefix("./") {
                path = p;
            }
            glob(path, file)
        })
    })
}

/// Whether `line` is an `include`, the word and a space or tab after it.
fn is_include(line: &str) -> bool {
    line.strip_prefix("include").is_some_and(|r| r.starts_with(hs_space))
}

/// Whether `name` matches `pattern`: `*` any run of characters, `?` one.
fn glob(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    // ponytail: the textbook backtracking match; names here are short.
    fn at(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|k| at(&p[1..], &n[k..])),
            Some('?') => !n.is_empty() && at(&p[1..], &n[1..]),
            Some(c) => n.first() == Some(c) && at(&p[1..], &n[1..]),
        }
    }
    at(&p, &n)
}

/// A year's journal that is read: one main.journal includes.
fn read_year(f: &Files, name: &str) -> bool {
    is_year(name) && included(f, name)
}

/// Whether TOML reads a comment in `line`: a `#` outside a string.
pub(crate) fn toml_comment(line: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in line.chars() {
        match (quote, c) {
            (Some('"'), '\\') if !escaped => {
                escaped = true;
                continue;
            }
            (Some(q), c) if c == q && !escaped => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') => return true,
            _ => {}
        }
        escaped = false;
    }
    false
}

/// What hledger, in Haskell, takes for a space (`isSpace`): a tab to a
/// carriage return, a space, a no-break space, and the other spaces of
/// Unicode's Zs; not U+0085, U+2028 or U+2029, which Rust's would take.
fn hs_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

/// A comment's tags, as hledger 1.50 reads them: a name, a word with no
/// colon or space in it, that begins the comment, follows a space, follows
/// the comma that ends a tag's value, or follows a colon with no name before
/// it; then a colon. Its value runs to the next comma, and holds no tag.
fn tags(comment: &str) -> Vec<(&str, &str)> {
    let mut v = vec![];
    let mut at = 0;
    while at < comment.len() {
        let rest = &comment[at..];
        let word_end = rest.find(|c: char| hs_space(c) || c == ':').unwrap_or(rest.len());
        let word = &rest[..word_end];
        // A colon with no name before it: past it, as hledger reads on.
        if word.is_empty() && rest.starts_with(':') {
            at += 1;
            continue;
        }
        if rest[word_end..].starts_with(':') && !word.is_empty() {
            // A tag: its value to the next comma, then a name may follow.
            let value = &rest[word_end + 1..];
            let end = value.find(',').unwrap_or(value.len());
            v.push((word, value[..end].trim_matches(hs_space)));
            at += word_end + 1 + end + 1;
        } else {
            // Not one: on past the next space, whatever its width in bytes.
            at += rest.char_indices().find(|(_, c)| hs_space(*c)).map_or(rest.len(), |(i, c)| i + c.len_utf8());
        }
    }
    v
}

/// The text files under `root`, each year's journal in its form as hledger
/// reads it, as `read_with` reads them.
pub(crate) fn read_files_formed(root: &std::path::Path) -> anyhow::Result<Files> {
    let f = crate::store::text_files(root)?;
    Ok(f.iter().map(|(k, v)| (k.clone(), if is_year(k) { formed(v.strip_prefix('\u{feff}').unwrap_or(v)) } else { v.clone() })).collect())
}
