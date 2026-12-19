//! The text abo writes, MODEL.md §7: `render` writes a state's text files,
//! and `parse` reads them back, `parse(render(m)) = m`. Nothing reads abo's
//! files as the state but replay's opening (§9) and its cache (§5.4).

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
        StatusFile::Word(w) => return Err(format!("status {} is not active, terminated or subsumed", super::explain::shown(&w))),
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
    render_as(m, false)
}

/// `render`, each comment's writer written under its tag, as an opening
/// holds it (§9) and the state kept in `.abo/` does: `parse` reads it back.
pub fn render_signed(m: &Books) -> Files {
    render_as(m, true)
}

fn render_as(m: &Books, signed: bool) -> Files {
    let mut f = Files::new();
    let mut config = m.config.clone();
    short(&mut config.invoice.vat_rate);
    if let Vat::Flat { rate, .. } = &mut config.vat {
        short(rate);
    }
    f.insert("abo.toml".into(), format!("{LOG_MARK}{}", toml::to_string(&config).expect("a config renders")));

    let mut sections = vec![];
    // A moved one says where to: hledger reads it as the account's tag.
    sections.push(m.accounts.iter().map(|a| match m.moved.get(a) {
        Some(to) => format!("account {a}  ; moved: {to}\n"),
        None => format!("account {a}\n"),
    }).collect::<String>());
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
        items.push(((e.date, 0, i + 1, "", ""), entry(m, i + 1, e, &mut f, signed)));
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

fn entry(m: &Books, id: EntryId, e: &Entry, f: &mut Files, signed: bool) -> String {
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
        Kind::Debt(Debt::Issued { content, pdf }) => {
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
        Kind::Reversal { of, paper: Some(Paper::Issued { note, pdf }), .. } => {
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
        if signed {
            s += &match &c.by {
                Some(w) => format!("    ; by: {}\n{}    ; at: {}\n", w.by(), w.user.as_ref().map_or(String::new(), |u| format!("    ; user: {u}\n")), w.at()),
                None => "    ; by:\n".into(),
            };
        }
        for l in c.text.split('\n') {
            s += &if l.is_empty() { "    ;\n".to_string() } else { format!("    ;   {}\n", l.replace(':', &COLON.to_string())) };
        }
    }
    for (i, p) in m.postings(id).iter().enumerate() {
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

fn read_lots(t: &str, worth: Decimal) -> Option<Settled> {
    let mut s = Settled { worth, ..Settled::default() };
    for l in t.split("; ") {
        let w: Vec<&str> = l.split(' ').collect();
        let (of, [day, q, k]) = match w[..] {
            [of, a, b, c] => (Some(of), [a, b, c]),
            [a, b, c] => (None, [a, b, c]),
            _ => return None,
        };
        let lot = Lot { day: super::ymd(day)?, quantity: Decimal::from_str_exact(q).ok()?, worth: Decimal::from_str_exact(k).ok()? };
        match of {
            Some(of) => {
                let n: Vec<usize> = of.split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
                let [e, n, i] = n[..] else { return None };
                s.took.push(((e, n, i), lot));
            }
            None => s.put.push(lot),
        }
    }
    Some(s)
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

/// The tags abo writes under an entry's date line.
pub const TAGS: [&str; 14] = ["id", "bill", "number", "due", "partner", "pays", "reverses", "invoice", "agreement", "credits", "statement", "clears", "comment", "external-invoice"];

/// abo.toml's first line, in books that are the replay of their log: an
/// abo before the log refuses a key it does not know, and so every command
/// on them, which would write no line of the log (MODEL.md §7.5).
pub const LOG_MARK: &str = "log = \"abo.log\"\n";

/// The tags under a comment's that say who wrote it, as an opening holds
/// them (§9).
const WRITER: [&str; 3] = ["by", "user", "at"];

/// The state the files say, as `render` or `render_signed` writes it, or
/// every place they cannot be read. Read in no other form: the files of an
/// opening are those an older abo wrote, and `.abo/`'s are abo's own.
pub fn parse(f: &Files) -> Result<Books, Vec<String>> {
    let mut errs = vec![];
    // The mark of books that are a log's replay, a line left blank, so that
    // each line keeps its number.
    let unmarked = |t: &String| t.strip_prefix(LOG_MARK).map_or_else(|| t.clone(), |r| format!("\n{r}"));
    let config = match f.get("abo.toml").map(|t| toml::from_str::<Config>(&unmarked(t))) {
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
    let mut m = Books::new(config);
    let dec = |s: &str| Decimal::from_str_exact(s).map_err(|_| format!("{s:?} is not a number"));
    let date = |s: &str| super::ymd(s).ok_or(format!("{s:?} is not a date written yyyy-mm-dd"));
    let amt = |s: &str| -> Result<Amount, String> {
        let s = s.trim_end();
        let (q, c) = s.split_once(' ').ok_or(format!("{s:?} is not an amount"))?;
        Ok(Amount { quantity: dec(q)?, commodity: c.into() })
    };

    let accounts = f.get("journal/accounts.journal").map(String::as_str).unwrap_or("");
    for (i, line) in accounts.lines().enumerate() {
        let r = (|| -> Result<(), String> {
            if let Some(a) = line.strip_prefix("account ") {
                let (a, mark) = match a.split_once("  ; moved: ") {
                    Some((a, to)) => (a, Some(to)),
                    None => (a, None),
                };
                m.accounts.insert(a.into());
                if let Some(to) = mark {
                    m.moved.insert(a.into(), to.into());
                }
            } else if let Some(c) = line.strip_prefix("commodity ") {
                let (q, c) = c.split_once(' ').ok_or("not a commodity")?;
                let (_, places) = q.rsplit_once('.').ok_or("no point")?;
                m.commodities.insert(c.into(), places.len() as u32);
            } else if let Some(p) = line.strip_prefix("P ") {
                let (d, rest) = p.split_once(' ').ok_or("not a price")?;
                let (c, a) = rest.split_once(' ').ok_or("not a price")?;
                m.prices.insert((c.into(), date(d)?), amt(a)?);
            } else if !line.is_empty() {
                return Err("not an account, commodity or price".into());
            }
            Ok(())
        })();
        if let Err(e) = r {
            errs.push(format!("journal/accounts.journal:{}: {e}", i + 1));
        }
    }

    let main = f.get("journal/main.journal").map(String::as_str).unwrap_or("");
    let mut entries: BTreeMap<EntryId, Entry> = BTreeMap::new();
    for year in main.lines().filter_map(|l| l.strip_prefix("include ")).filter(|n| *n != "accounts.journal") {
        let name = format!("journal/{year}");
        let Some(text) = f.get(&name) else {
            errs.push(format!("{name}: missing, and journal/main.journal includes it"));
            continue;
        };
        let mut block: Vec<(usize, &str)> = vec![];
        for (i, line) in text.lines().enumerate().chain([(usize::MAX - 1, "")]) {
            if !line.is_empty() {
                block.push((i + 1, line));
                continue;
            }
            if block.is_empty() {
                continue;
            }
            let mut here = block[0].0;
            if let Err(e) = parse_block(f, &block, &mut m, &mut entries, &amt, &date, &mut here) {
                errs.push(format!("{name}:{here}: {e}"));
            }
            block.clear();
        }
    }
    // An id with no entry is a gap: given once, and taken back by undo.
    let next = match main.lines().find_map(|l| l.strip_prefix("; next id: ")).map(|n| n.trim().parse::<EntryId>()) {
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

    m.hold();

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
    for (name, text) in f.range("contracts/".to_string()..).take_while(|(k, _)| k.starts_with("contracts/")) {
        let Some(id) = name.strip_prefix("contracts/").and_then(|n| n.strip_suffix(".toml")).filter(|n| !n.contains('/')) else { continue };
        match toml::from_str::<ContractFile>(text).map_err(|e| (toml_line(text, &e), e.message().to_string())).and_then(|c| agreement_of(c).map_err(|e| (1, e))) {
            Ok(a) => drop(m.agreements.insert(id.into(), a)),
            Err((line, e)) => errs.push(format!("{name}:{line}: {e}")),
        }
    }
    if errs.is_empty() {
        Ok(m)
    } else {
        Err(errs)
    }
}

/// An entry or a statement, its lines as `render` writes them, read into
/// `m` and `entries`; `here` the line a problem is said at.
fn parse_block(
    f: &Files,
    block: &[(usize, &str)],
    m: &mut Books,
    entries: &mut BTreeMap<EntryId, Entry>,
    amt: &dyn Fn(&str) -> Result<Amount, String>,
    date: &dyn Fn(&str) -> Result<Date, String>,
    here: &mut usize,
) -> Result<(), String> {
    let (d, description) = block[0].1.split_once(' ').ok_or("not a date and a description")?;
    let d = date(d)?;
    let mut tags: Vec<(&str, &str)> = vec![];
    let (mut postings, mut lots) = (vec![], BTreeMap::new());
    // Its comments: an id, the lines under it, and who wrote it.
    let mut comments: Vec<(usize, Vec<String>, Vec<(&str, &str)>)> = vec![];
    for (at, line) in &block[1..] {
        *here = *at;
        if let Some(text) = line.strip_prefix("    ;   ").or_else(|| (*line == "    ;").then_some("")) {
            let (_, lines, _) = comments.last_mut().ok_or("a comment's line, under no `; comment:`")?;
            lines.push(text.replace(COLON, ":"));
        } else if let Some(c) = line.strip_prefix("    ; comment: ") {
            comments.push((c.trim().parse().map_err(|_| format!("{c:?} is not a comment's id"))?, vec![], vec![]));
        } else if let Some(t) = line.strip_prefix("    ; ") {
            let (k, v) = t.split_once(':').ok_or(format!("{line:?} is not a tag"))?;
            let any = !comments.is_empty();
            match comments.last_mut() {
                Some((_, lines, by)) if WRITER.contains(&k) && lines.is_empty() => by.push((k, v.trim())),
                _ if any => return Err(format!("{line:?}: a tag among an entry's comments")),
                _ => tags.push((k, v.trim_start())),
            }
        } else {
            let p = line.strip_prefix("    ").ok_or(format!("{line:?} is neither a tag nor a posting"))?;
            // The account's name ends at two spaces, and may hold `;`.
            let (account, rest) = p.split_once("  ").ok_or("not a posting")?;
            let rest = rest.trim();
            let (rest, kept) = rest.split_once("  ; lots: ").map_or((rest, None), |(r, l)| (r, Some(l)));
            // The assertion, `=` or `=*`, is what `whole` says.
            let rest = rest.split_once('=').map_or(rest, |(r, _)| r).trim();
            let (a, cost) = match rest.split_once(" @@ ") {
                Some((a, c)) => {
                    let a = amt(a.trim())?;
                    let c = amt(c.trim())?;
                    let q = if a.quantity < Decimal::ZERO { -c.quantity } else { c.quantity };
                    (a, Some(Amount { quantity: q, ..c }))
                }
                None => (amt(rest)?, None),
            };
            let p = Posting { account: account.into(), amount: a, cost };
            if let Some(l) = kept {
                lots.insert(postings.len(), read_lots(l, p.worth()).ok_or(format!("{l:?} says no lots"))?);
            }
            postings.push(p);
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
            Kind::Debt(Debt::Received(Received { side: Side::ToPay, postings, number: tag("number").unwrap_or_default().to_string(), due, partner: tag("partner").map(String::from), agreement: None }))
        }
        ["id", "pays"] => Kind::Payment { of: id(tag("pays").unwrap())?, postings },
        _ if may(&["id", "reverses"], &["number"]) => Kind::Reversal { of: id(tag("reverses").unwrap())?, paper: tag("number").map(|n| Paper::Received(n.into())), postings },
        _ if may(&["id", "external-invoice"], &["due", "agreement", "partner"]) => {
            Kind::Debt(Debt::Received(Received { side: Side::ToCollect, postings, number: tag("external-invoice").unwrap().to_string(), due: tag("due").map(date).transpose()?, partner: tag("partner").map(String::from), agreement: tag("agreement").map(String::from) }))
        }
        _ if may(&["id", "invoice"], &["agreement", "partner"]) => {
            let file: InvoiceFile = serde_json::from_str(read_json(tag("invoice").unwrap())?).map_err(|e| e.to_string())?;
            Kind::Debt(Debt::Issued { content: Box::new(file.content), pdf: file.pdf })
        }
        ["id", "invoice", "credits"] => {
            let file: CreditFile = serde_json::from_str(read_json(tag("invoice").unwrap())?).map_err(|e| e.to_string())?;
            Kind::Reversal { of: id(tag("credits").unwrap())?, postings, paper: Some(Paper::Issued { note: file.note, pdf: file.pdf }) }
        }
        _ if may(&["id"], &["agreement", "partner"]) => Kind::Plain(postings, Link { partner: tag("partner").map(String::from), agreement: tag("agreement").map(String::from) }),
        [] => return Err("an entry without an `; id:` line".into()),
        _ => return Err(format!("the tags {:?} say no kind of entry", tags.iter().map(|(k, _)| *k).collect::<Vec<_>>())),
    };
    let n = id(tag("id").unwrap())?;
    if entries.insert(n, Entry { date: d, description: description.into(), kind, lots }).is_some() {
        return Err(format!("two entries have id {n}"));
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
