//! The invariants, MODEL.md §4: each a property of the state alone, named by
//! its number.

use super::*;
use super::answer::{self, hidden};

#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    pub code: &'static str,
    pub what: String,
    /// What it is of, as data, for whoever words it again: `what` is a
    /// sentence, for a person, and nothing is read back out of it.
    pub of: Subject,
}

/// What a violation is of, where something words it again from that.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Subject {
    #[default]
    None,
    Account(Account),
    /// An account where it is declared: a name amiss (I-A0), or its mark,
    /// moved (I-A4).
    Mark(Account),
    Commodity(Commodity),
    /// A number past the bound.
    Number(Decimal),
    /// An invoice's total past the bound.
    Total(EntryId),
    /// A payment option, by its id, and the field of it that is wrong, as
    /// its question names it.
    Option(String, &'static str),
    /// An entry, by its id: where `read` finds it in the files.
    Entry(EntryId),
    /// A statement, by its account and date.
    Statement(Account, Date),
    /// What the operation was given that is missing or wrong, by its name.
    Field(&'static str),
    /// An account named and not declared: `meant`, the one it is likely a
    /// slip of, or the account of which it is the account in a commodity;
    /// `under`, the one to declare before it; and whether an account can be
    /// so named at all.
    Undeclared { account: Account, meant: Option<Account>, under: Option<Account>, can: bool },
    /// An account named where another is what takes it.
    Instead(Account, Account),
    /// An account, in this commodity.
    In(Account, Commodity),
    /// An account whose statement in this commodity shows the entry; and
    /// whether the entry is a debt's payment.
    Shown { account: Account, commodity: Commodity, paid: bool },
    /// A VAT account of the settings, where a debt is owed.
    Vat(Account),
    /// Postings as they are to be written: each in place of the one to its
    /// account given at a cost, or else beside those given.
    Written(Vec<String>),
    /// A document not filed, or filed as another entry's.
    Unfiled,
    /// A period closed, which is reopened first.
    Closed,
    /// An id no bill or invoice has.
    NoDebt,
    /// An account entries post to, which is why it stays.
    InUse(Account),
    /// A price wanted, of this, on that day or before.
    PriceBy(Commodity, Date),
    /// Commands, each its words, that do in turn what was meant, in place
    /// of the one refused.
    Do(Vec<Vec<String>>),
    /// Commands to run in turn before the one refused.
    First(Vec<Vec<String>>),
}

impl Violation {
    pub fn new(code: &'static str, what: String) -> Violation {
        Violation { code, what, of: Subject::None }
    }
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} ({}): {}", self.code, rule(self.code), self.what)
    }
}

/// What a rule says, in a few words, for whoever reads its code: MODEL.md
/// says it in full, under the code.
pub fn rule(code: &str) -> &'static str {
    match code {
        "OP" => "the change cannot be made as asked",
        "I-A0" => "an account's name is well formed",
        "I-A1" => "what is named is declared",
        "I-A2" => "postings go only to accounts with none under them but their accounts in commodities",
        "I-A3" => "a commodity is in an account's name only as its last part, of the account before it in that commodity, which holds it alone",
        "I-A4" => "an account moved names where it went: another account of its class, declared, taking postings, not moved itself",
        "I-K0" => "a commodity's name and places",
        "I-K1" => "no more than 8 places after the point",
        "I-K2" => "a price is above nought, in another commodity",
        "I-K3" => "amounts below a million millions",
        "I-D1" => "dates in the years 1 to 9999",
        "I-E0" => "a description, one hledger reads as written",
        "I-E1" => "an entry balances",
        "I-E2" => "what something cost is in another commodity than it, and of the same sign",
        "I-E3" => "an entry refers only to entries before it, a payment to an earlier bill or invoice",
        "I-E4" => "an invoice's income and VAT are in the company's currency",
        "I-B1" => "a document is filed once, under a name of its own",
        "I-B2" => "a bill credits one liability account",
        "I-B3" => "a supplier's number and due date",
        "I-I1" => "an invoice has what it needs",
        "I-I2" => "invoices are numbered in the order of their dates",
        "I-I5" => "an external invoice debits the receivable alone",
        "I-I6" => "an external invoice's number is one of its own, as written",
        "I-I7" => "no number of a year is taken twice",
        "I-P1" => "a payment pays one debt that stands",
        "I-P2" => "no debt is paid more than it owes",
        "I-P3" => "the accounts that bills and invoices owe on take only bills, invoices and their payments",
        "I-R1" => "an entry is reversed once at most, an invoice abo issued by a credit note",
        "I-R3" => "nothing is reversed while an entry names it",
        "I-S2" => "a statement clears postings that are there to clear",
        "I-S3" => "a statement's closing balance is the sum of every posting it and the account's earlier statements clear",
        "I-C1" => "the company's configuration is well formed",
        "I-C2" => "a payment option has what its kind needs",
        "I-C3" => "each account the configuration names is of its kind, an asset, a liability or income, and no figure in it is below nought",
        "I-T1" => "a partner's or an agreement's id is well formed",
        "I-T2" => "what names a partner or an agreement names one there is",
        "I-T3" => "an agreement has its parties and versions",
        "I-T4" => "an invoice under an agreement goes to its party",
        "I-T5" => "agreements subsume no loop",
        "I-N1" => "a comment is on a bill or an invoice, issued by abo or not",
        "N1" => "nothing is dated after today",
        "N2" => "a closed period stays as it is",
        "N3" => "VAT is posted only as the VAT method allows",
        "N4" => "money moves through a money account; a write-off through income or expenses",
        "N6" => "a closed period stays closed",
        "N7" => "nothing is booked on or before an account's statement",
        "N8" => "a bill is booked once",
        "N9" => "nothing a statement shows is reverted",
        "N10" => "an agreement's version in force for an invoice stays",
        "N11" => "an agreement not active stays as it is",
        "N12" => "an account holds one commodity at a time",
        "N13" => "a new account's name is written one way",
        "N14" => "income, expenses and equity in another commodity have a price by their day",
        "N15" => "nothing new is booked to an account moved",
        "N16" => "a debt takes no exchange gain or loss",
        _ => "a rule of the books",
    }
}

/// One line, nothing hidden.
pub fn text_ok(s: &str) -> bool {
    !s.chars().any(hidden)
}

/// Lines, newlines between them, nothing else hidden.
pub fn lines_ok(s: &str) -> bool {
    s.split('\n').all(text_ok)
}

/// Every Unicode space but U+0020, which hledger reads in an account's name
/// as U+0020.
pub(crate) fn other_space(c: char) -> bool {
    matches!(c, '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

/// Whether hledger reads `c` other than as written, standing at `place`
/// ("start", "middle" or "end") of a "DESCRIPTION" or an account
/// "SEGMENT". Not a reading of hledger's grammar: the table
/// `hledger_reads_these_characters` found by asking hledger 1.50.3 of every
/// character `hidden` lets through, and checks again.
pub fn hledger_changes(field: &str, place: &str, c: char) -> bool {
    let space = c == ' ' || other_space(c);
    match (field, place) {
        ("DESCRIPTION", "start") => space || matches!(c, '!' | '(' | '*' | ';'),
        ("DESCRIPTION", "middle") => c == ';',
        ("DESCRIPTION", "end") => space || c == ';',
        ("SEGMENT", "end") => space,
        _ => other_space(c),
    }
}

/// Each character of `s`, at its place, is one hledger reads as written.
fn hledger_reads(field: &str, s: &str) -> bool {
    let last = s.chars().count().saturating_sub(1);
    s.chars().enumerate().all(|(i, c)| {
        let places: &[&str] = match i {
            0 if last == 0 => &["start", "end"],
            0 => &["start"],
            i if i == last => &["end"],
            _ => &["middle"],
        };
        places.iter().all(|p| !hledger_changes(field, p, c))
    })
}

/// A segment of an account's name: a capital letter or a digit, then
/// letters, digits and dashes. Nothing hledger, git or a shell reads as
/// more than itself: no space, which with another ends the name; no `;`, a
/// comment; no `,`, the end of a tag's value; no `:`, between segments. And
/// no part begun by a small letter, so that one account is written one way.
/// Or a currency's sign alone, `€`: a commodity's, which names the account
/// that holds it beside another's, `Assets:Bank:€`.
/// Read and written alike (I-A0, N13).
pub fn segment_ok(s: &str) -> bool {
    let mut c = s.chars();
    let sign = s.chars().count() == 1 && commodity_ok(s);
    sign || c.next().is_some_and(|f| f.is_alphanumeric() && !f.is_lowercase()) && c.all(|x| x.is_alphanumeric() || x == '-')
}

/// Every segment as `segment_ok` has it, the class aside.
pub fn account_canonical(a: &str) -> bool {
    a.split(':').all(segment_ok)
}

/// `a` written so: in NFC, each part, and each word in it, begun by a
/// capital, what lies between words taken out, and a part left empty
/// dropped: `assets:petty cash` is `Assets:PettyCash`, `Expenses::-rent:`
/// `Expenses:Rent`. What `segment_ok` takes, whatever it is given, but for
/// a name with no letter or digit in it.
pub fn canonical_account(a: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    let capital = |w: &str| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let a: String = a.nfc().collect();
    a.split(':')
        .map(|s| s.split(|c: char| !(c.is_alphanumeric() || c == '-')).map(|w| capital(w.trim_start_matches('-'))).collect::<String>())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(":")
}

pub fn account_ok(a: &str) -> bool {
    account_canonical(a) && CLASSES.contains(&class(a))
}

/// Three or more capital letters, `EUR`; or a currency's sign alone, `$`
/// or `€`, which hledger takes as a commodity of its own, not as USD or EUR.
pub fn commodity_ok(c: &str) -> bool {
    let mut chars = c.chars();
    let sign = matches!((chars.next(), chars.next()), (Some(s), None) if unicode_general_category::get_general_category(s) == unicode_general_category::GeneralCategory::CurrencySymbol);
    sign || (c.len() >= 3 && c.bytes().all(|b| b.is_ascii_uppercase()))
}

/// What the journal's date line can hold and give back unchanged: not
/// empty, and what hledger reads as written.
pub fn description_ok(d: &str) -> bool {
    !d.is_empty() && text_ok(d) && hledger_reads("DESCRIPTION", d)
}

pub fn hash_ok(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Words of lower-case letters and digits, one dash between them.
pub(crate) fn slug_ok(s: &str) -> bool {
    s.split('-').all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// Below this in magnitude, with at most 8 places (I-K0), an amount has 20
/// digits of the 28 a `Decimal` holds: a sum of fewer than 10^8 is exact.
pub const BOUND: i64 = 1_000_000_000_000;

/// Every number the state holds: what the derived ones are computed from.
fn numbers(m: &Books) -> Vec<Decimal> {
    let mut v = vec![];
    for e in &m.entries {
        match &e.kind {
            Kind::Plain(ps, _) | Kind::Bill(ps, _) | Kind::Payment { postings: ps, .. } | Kind::External(ps, _) => {
                for p in ps {
                    v.push(p.amount.quantity);
                    v.extend(p.cost.as_ref().map(|c| c.quantity));
                }
            }
            Kind::Invoice { content, .. } => {
                for l in &content.lines {
                    v.extend([l.quantity, l.unit_price]);
                }
                if let InvoiceVat::Charged { rate } = &content.vat {
                    v.push(*rate);
                }
                v.extend(content.home.as_ref().map(|h| h.price.quantity));
            }
            Kind::CreditNote { .. } | Kind::Reversal { .. } | Kind::Gone => {}
        }
    }
    v.extend(m.prices.values().map(|p| p.quantity));
    v.extend(m.statements.values().map(|s| s.balance));
    v.push(m.config.invoice.vat_rate);
    if let Vat::Flat { rate, .. } = m.config.vat {
        v.push(rate);
    }
    v
}

/// Every date the state holds.
fn dates(m: &Books) -> Vec<Date> {
    let mut v: Vec<Date> = m.entries.iter().filter(|e| !matches!(e.kind, Kind::Gone)).map(|e| e.date).collect();
    v.extend(m.entries.iter().filter_map(|e| match &e.kind {
        Kind::Bill(_, more) => more.due,
        _ => None,
    }));
    for e in &m.entries {
        if let Kind::Invoice { content, .. } = &e.kind {
            v.push(content.due);
            v.extend(content.home.as_ref().map(|h| h.date));
            v.extend(content.period.iter().flat_map(|p| [p.from, p.to]));
        }
    }
    for a in m.agreements.values() {
        v.extend(a.ended_on());
        v.extend(a.versions.iter().flat_map(|x| [Some(x.from), x.until]).flatten());
    }
    v.extend(m.prices.keys().map(|k| k.1));
    v.extend(m.statements.keys().map(|k| k.2));
    v.extend(m.documents.values().map(|d| d.date));
    v.extend(m.config.company.closed_through);
    v
}

/// I-C2 of one payment option: what is wrong with it, if anything.
/// What is wrong with a payment option, and the field it is wrong in, as
/// the option's question names it.
pub fn option_problem(id: &str, o: &PayOption) -> Option<(&'static str, String)> {
    let kind = match o.kind {
        PayKind::Bank => "bank",
        PayKind::Cash => "cash",
        PayKind::Crypto => "crypto",
    };
    // What another kind has is not this one's: a cash option has no IBAN.
    let fields = [("holder", &o.holder), ("iban", &o.iban), ("bic", &o.bic), ("bank", &o.bank), ("network", &o.network), ("address", &o.address)];
    let theirs: &[&str] = match o.kind {
        PayKind::Bank => &["network", "address"],
        PayKind::Cash => &["holder", "iban", "bic", "bank", "network", "address"],
        PayKind::Crypto => &["holder", "iban", "bic", "bank"],
    };
    let needs = match o.kind {
        PayKind::Bank if o.iban.is_empty() && o.details.is_empty() => Some("an IBAN, or details such as an account number"),
        PayKind::Cash if o.details.is_empty() => Some("details, lines saying where and when"),
        PayKind::Crypto if o.network.is_empty() || o.address.is_empty() => Some("a network and an address"),
        _ => None,
    };
    // Where what is needed is missing: the first of them that is blank.
    let needed_in = match o.kind {
        PayKind::Bank => "iban",
        PayKind::Cash => "details",
        PayKind::Crypto if o.network.is_empty() => "network",
        PayKind::Crypto => "address",
    };
    let hidden_in = [("label", &o.label), ("holder", &o.holder), ("iban", &o.iban), ("bic", &o.bic), ("network", &o.network), ("address", &o.address)]
        .into_iter()
        .find(|(_, t)| !text_ok(t))
        .map(|(f, _)| f)
        .or_else(|| [("details", &o.details), ("bank", &o.bank)].into_iter().find(|(_, t)| !lines_ok(t)).map(|(f, _)| f));
    if let Err(e) = answer::option_id(id) {
        Some(("id", e))
    } else if let Some((field, _)) = fields.iter().find(|(f, v)| theirs.contains(f) && !v.is_empty()) {
        Some((field, format!("a {kind} option has no {field}")))
    } else if let Some(n) = needs {
        Some((needed_in, format!("a {kind} option needs {n}")))
    } else if !o.iban.is_empty() && answer::iban(&o.iban).as_ref() != Ok(&o.iban) {
        Some(("iban", answer::iban(&o.iban).err().unwrap_or_else(|| format!("{} is an IBAN not written in groups of four", o.iban))))
    } else if !o.bic.is_empty() && answer::bic(&o.bic).as_ref() != Ok(&o.bic) {
        Some(("bic", answer::bic(&o.bic).err().unwrap_or_else(|| format!("{} is a BIC not in capitals", o.bic))))
    } else {
        hidden_in.map(|f| (f, "it holds a hidden character".to_string()))
    }
}

/// I-C2 across options: another option that pays to the same IBAN as `id`,
/// or to the same wallet on the same network; and the field it is in.
pub fn option_twin<'a>(payment: &'a BTreeMap<String, PayOption>, id: &str) -> Option<(&'a str, &'static str)> {
    let o = payment.get(id)?;
    let to = |o: &PayOption| match o.kind {
        PayKind::Bank if !o.iban.is_empty() => Some(("iban", o.iban.clone())),
        PayKind::Crypto if !o.address.is_empty() => Some(("address", format!("{}\n{}", o.network, o.address))),
        _ => None,
    };
    let mine = to(o)?;
    payment.iter().filter(|(k, _)| k.as_str() != id).find(|(_, x)| to(x).as_ref() == Some(&mine)).map(|(k, _)| (k.as_str(), mine.0))
}

pub fn check(m: &Books) -> Vec<Violation> {
    // Four digits of year, as the files write it and hledger reads it.
    // Each one, not only the first, each once: `abo check` lists them all.
    let v: Vec<Violation> = dates(m).into_iter().filter(|d| !(1..=9999).contains(&d.year())).collect::<std::collections::BTreeSet<_>>().into_iter().map(|d| Violation::new("I-D1", format!("{d} is not in the years 1 to 9999"))).collect();
    if !v.is_empty() {
        return v;
    }
    // First, and alone: what follows computes with these.
    let v: Vec<Violation> = numbers(m).into_iter().filter(|q| q.abs() >= Decimal::from(BOUND)).map(|q| (q.to_string(), q)).collect::<BTreeMap<_, _>>().into_values().map(|q| Violation { code: "I-K3", what: format!("{q} is too large: an amount is below {BOUND}"), of: Subject::Number(q) }).collect();
    if !v.is_empty() {
        return v;
    }
    let mut rates = vec![m.config.invoice.vat_rate];
    if let Vat::Flat { rate, .. } = m.config.vat {
        rates.push(rate);
    }
    for e in &m.entries {
        if let Kind::Invoice { content, .. } = &e.kind {
            if let InvoiceVat::Charged { rate } = content.vat {
                rates.push(rate);
            }
        }
    }
    let v: Vec<Violation> = rates.into_iter().filter(|r| *r < Decimal::ZERO || *r > Decimal::ONE_HUNDRED).map(|r| Violation::new("I-K3", format!("a rate of {r} percent is not 0 to 100"))).collect();
    if !v.is_empty() {
        return v;
    }
    // What is owed is paid in amounts, so it is bounded as they are.
    let mut v = vec![];
    for (i, e) in m.entries.iter().enumerate() {
        if let Kind::Invoice { content, .. } = &e.kind {
            let big = |q: Decimal| q.abs() >= Decimal::from(BOUND);
            if m.checked_totals(content).is_none_or(|(net, _, total)| big(net) || big(total)) || m.checked_home_totals(content).is_none_or(|(net, vat)| big(net) || big(vat) || big(net + vat)) {
                v.push(Violation { code: "I-K3", what: format!("invoice {}'s total is not below {BOUND} in magnitude", i + 1), of: Subject::Total(i + 1) });
            }
        }
    }
    if !v.is_empty() {
        return v;
    }
    let mut v = vec![];
    macro_rules! no {
        (@of $of:expr, $code:literal, $($t:tt)*) => { v.push(Violation { code: $code, what: format!($($t)*), of: $of }) };
        ($code:literal, $($t:tt)*) => { v.push(Violation::new($code, format!($($t)*))) };
    }
    let standing = m.standing();
    let postings = m.all_postings();
    let fits = |q: Decimal| round(q, 8) == q;

    // 3.1 Accounts and commodities.
    for a in &m.accounts {
        if !account_ok(a) {
            no!(@of Subject::Mark(a.clone()), "I-A0", "{}", super::explain::account_problem(a));
        }
    }
    let mut posted: BTreeSet<&str> = postings.iter().map(|(_, _, p)| p.account.as_str()).collect();
    posted.extend(m.statements.keys().map(|k| k.0.as_str()));
    // The receivable is named, and debts are owed under it, one account
    // per commodity: it is declared, and may have those under it.
    let configured: Vec<Account> = m.config_accounts().into_iter().filter(|a| (*a != m.config.invoice.receivable && Some(a) != m.config.bill.payable.as_ref()) || !m.owes_per_commodity(a)).collect();
    posted.extend(configured.iter().map(String::as_str));
    // An account's account in a commodity not declared: the commodity is
    // what is lacking, said once, with the others.
    let mut lacking: BTreeSet<String> = BTreeSet::new();
    for a in &posted {
        if let Some((_, c)) = a.rsplit_once(':').filter(|_| !m.accounts.contains(*a) && m.base_of(a) != *a).filter(|(_, c)| !m.is_commodity(c)) {
            lacking.insert(c.to_string());
        } else if !m.accounts.contains(*a) {
            no!(@of Subject::Account(a.to_string()), "I-A1", "{a} is not declared, and is in use: posted to, recorded or named in abo.toml");
        } else if !m.leaf(a) {
            no!(@of Subject::Account(a.to_string()), "I-A2", "{a} is in use (posted to, recorded or named in abo.toml), and has accounts under it");
        }
    }
    // A commodity in an account's name: its last part alone, that of the
    // account before it in that commodity, which holds it alone (I-A3).
    for a in &m.accounts {
        let parts: Vec<&str> = a.split(':').collect();
        for (i, c) in parts.iter().enumerate().skip(1).filter(|(_, c)| m.is_commodity(c)) {
            let before = parts[..i].join(":");
            if i + 1 < parts.len() {
                no!(@of Subject::Account(a.to_string()), "I-A3", "{a} has {c}, a commodity, in its name before its last part; a commodity names only an account's account in it, {before}:{c}, which takes none under it");
            } else if !before.contains(':') {
                no!(@of Subject::Account(a.to_string()), "I-A3", "{a} is named after {c}, under the class {before}, and a class has no account in a commodity: an account in {c} is under an account of the class, {before}:<account>:{c}");
            } else if !m.accounts.contains(&before) {
                no!(@of Subject::Account(a.to_string()), "I-A3", "{a} is named after {c}, under {before}, which is not declared: an account named after a commodity is the account in it of the one it is under, so {before} is declared first");
            }
        }
    }
    // I-A4: an account moved names where it went: another account,
    // declared, and not moved itself, so that its successor takes postings.
    for (a, to) in &m.moved {
        let why = match () {
            _ if !m.accounts.contains(a) => Some(format!("{a} is marked moved, and is not declared")),
            _ if to == a => Some(format!("{a} is marked moved to itself")),
            _ if !m.accounts.contains(to) => Some(format!("{a} is marked moved to {to}, which is not declared")),
            _ if m.moved.contains_key(to) => Some(format!("{a} is marked moved to {to}, which is moved itself, to {}", m.moved[to])),
            _ if class(to) != class(a) => Some(format!("{a} is marked moved to {to}, in another class; an account keeps its class")),
            _ if !m.postable(to) => Some(format!("{a} is marked moved to {to}, which has accounts under it and takes no postings")),
            _ => None,
        };
        if let Some(why) = why {
            no!(@of Subject::Mark(a.clone()), "I-A4", "{why}");
        }
    }
    // Named after a commodity, under an account declared: whether or not
    // that account is the one it is in that commodity of (base_of).
    let named = |a: &str| a.rsplit_once(':').filter(|(x, c)| m.is_commodity(c) && m.accounts.contains(*x)).map(|(_, c)| c.to_string());
    for (r, _, p) in &postings {
        if let Some(c) = named(&p.account).filter(|c| *c != p.amount.commodity) {
            no!(@of Subject::Entry(r.entry), "I-A3", "{}, named after {c}, holds {c} alone; entry {} posts {} to it", p.account, r.entry, p.amount.commodity);
        }
    }
    for (a, c, d) in m.statements.keys() {
        if let Some(n) = named(a).filter(|n| n != c) {
            no!(@of Subject::Account(a.clone()), "I-A3", "the statement of {a} on {d} is in {c}; {a} is named after {n} and holds it alone");
        }
    }
    let mut amounts: Vec<&Amount> = vec![];
    for (_, _, p) in &postings {
        amounts.push(&p.amount);
        amounts.extend(&p.cost);
    }
    amounts.extend(m.prices.values());
    let mut used: BTreeSet<&str> = amounts.iter().map(|a| a.commodity.as_str()).collect();
    used.extend(m.statements.keys().map(|k| k.1.as_str()));
    used.extend(m.prices.keys().map(|k| k.0.as_str()));
    used.insert(&m.config.company.currency);
    for e in &m.entries {
        if let Kind::Invoice { content, .. } = &e.kind {
            used.insert(&content.commodity);
            if let Some(h) = &content.home {
                used.insert(&h.price.commodity);
            }
        }
    }
    for c in used.into_iter().chain(lacking.iter().map(String::as_str)).collect::<BTreeSet<_>>() {
        if !m.commodities.contains_key(c) {
            no!(@of Subject::Commodity(c.to_string()), "I-A1", "{c} is not declared, and is in use");
        }
    }
    for (c, p) in &m.commodities {
        if !commodity_ok(c) || *p > 8 {
            no!("I-K0", "{c} {p}: a commodity is three or more capital letters, or a currency's sign such as $, with 0 to 8 places");
        }
    }
    // Eight places, whatever the commodity's: one yen is worth 0.0061 EUR.
    for p in m.prices.values() {
        if !fits(p.quantity) {
            no!("I-K1", "a price of {} {} has more than 8 places", p.quantity.normalize(), p.commodity);
        }
    }
    for a in amounts.into_iter().filter(|a| !m.prices.values().any(|p| std::ptr::eq(p, *a))) {
        if !fits(a.quantity) {
            no!("I-K1", "{} {} has more than 8 places", a.quantity.normalize(), a.commodity);
        }
    }
    for (key, s) in &m.statements {
        if !fits(s.balance) {
            no!("I-K1", "the statement of {} on {} has more than 8 places", key.0, key.2);
        }
    }
    for ((c, d), p) in &m.prices {
        if p.quantity <= Decimal::ZERO || p.commodity == *c {
            no!("I-K2", "the price of {c} on {d} is above nought and in another commodity");
        }
    }

    // 3.2 Entries.
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        if matches!(e.kind, Kind::Gone) {
            continue;
        }
        if !description_ok(&e.description) {
            no!(@of Subject::Entry(id), "I-E0", "entry {id}'s description {:?} cannot be written on its date line", e.description);
        }
        let ps = m.postings(id);
        // What abo works out as a share of a cost the debt booked: a payment's
        // or write-off's part of the debt, and a credit's part of the debt's
        // VAT, each of which may be nought, the parts before having taken it
        // all; and what its reversal, or a reversal of that, gives back. Each
        // is on an account the debt posted to, in the commodity it posted, at
        // a cost in the commodity the debt was booked at.
        let mut taken = id;
        while let Some(Kind::Reversal { of, .. }) = m.entry(taken).map(|e| &e.kind) {
            if *of >= taken {
                break;
            }
            taken = *of;
        }
        // A cost typed, a payment's of a debt booked at none, is not one.
        let (shared, whole): (Vec<Posting>, Option<Commodity>) = match m.entry(taken).map(|e| &e.kind) {
            Some(Kind::Payment { of, .. }) => match super::ops::booked_whole(m, *of) {
                Some((_, k)) => (m.postings(*of), Some(k.commodity)),
                None => (vec![], None),
            },
            _ => (vec![], None),
        };
        let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
        for p in &ps {
            let a = p.cost.as_ref().unwrap_or(&p.amount);
            *sums.entry(&a.commodity).or_default() += a.quantity;
            if let Some(c) = &p.cost {
                let share = c.quantity.is_zero()
                    && !p.amount.quantity.is_zero()
                    && whole.as_ref() == Some(&c.commodity)
                    && shared.iter().any(|q| m.base_of(&q.account) == m.base_of(&p.account) && q.amount.commodity == p.amount.commodity);
                let same_sign = (c.quantity > Decimal::ZERO && p.amount.quantity > Decimal::ZERO)
                    || (c.quantity < Decimal::ZERO && p.amount.quantity < Decimal::ZERO)
                    || share;
                if c.commodity == p.amount.commodity || !same_sign {
                    no!(@of Subject::Entry(id), "I-E2", "entry {id}: a cost is in another commodity, with the amount's sign");
                }
            }
        }
        // What a payment from money (N4) was given as paid, where it takes
        // its part off the debt at a cost: a cost typed, never nought,
        // whatever share of the debt's cost the part takes (I-E2).
        if let Some(d) = match &e.kind {
            Kind::Payment { of, .. } => m.debt(*of),
            _ => None,
        } {
            let money = !m.writes_off(id);
            if let Some(c) = ps.iter().find(|p| p.account == d.account).and_then(|p| p.cost.as_ref()) {
                let paid = |p: &&Posting| p.account != d.account && p.cost.is_none() && p.amount.commodity == c.commodity && !super::ops::exchange(m, &p.account);
                if money && ps.iter().filter(paid).map(|p| p.amount.quantity).sum::<Decimal>().is_zero() {
                    no!(@of Subject::Entry(id), "I-E2", "entry {id}: what was paid is nought");
                }
            }
        }
        if ps.len() < 2 {
            no!(@of Subject::Entry(id), "I-E1", "entry {id} does not balance: it has fewer than two postings");
        } else if sums.values().any(|s| !s.is_zero()) {
            let off: Vec<String> = sums
                .iter()
                .filter(|(_, s)| !s.is_zero())
                .map(|(c, s)| format!("{} {c}", super::padded(*s, m.places(c))))
                .collect();
            no!(@of Subject::Entry(id), "I-E1", "entry {id} does not balance: its postings sum to {}, not nought", off.join(" and "));
        }
        // An invoice in another commodity is booked at its price in the
        // company's currency: its income and VAT are in it.
        let home = &m.config.company.currency;
        let invoiced = matches!(e.kind, Kind::Invoice { .. } | Kind::CreditNote { .. } | Kind::External(..));
        if let Some(p) = ps.iter().find(|p| invoiced && !matches!(class(&p.account), "Assets") && p.amount.commodity != *home) {
            no!(@of Subject::Entry(id), "I-E4", "{} posts {} {} to {}; an invoice's income and VAT are in the company currency, {home}", super::explain::name(m, id), p.amount.quantity, p.amount.commodity, p.account);
        }
        if let Some(of) = e.kind.names() {
            match m.entry(of) {
                Some(n) if of < id && n.date <= e.date && !matches!(n.kind, Kind::Gone) => {}
                _ => no!(@of Subject::Entry(id), "I-E3", "entry {id} names {of}, which is not an earlier entry dated on or before it"),
            }
        }
    }

    // 3.3 Bills.
    let mut documented = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for (h, d) in &m.documents {
        if !paths.insert(d.path(h)) {
            no!("I-B1", "two documents have the path {}", d.path(h));
        }
        if !hash_ok(h) || !slug_ok(&d.name) || d.ext.is_empty() || !d.ext.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
            no!("I-B1", "{} is not a document's path", d.path(h));
        }
        if let Some(of) = d.invoice() {
            let kind = m.entry(of).map(|e| &e.kind);
            let fits = match (&d.of, kind) {
                (Some(Of::External(_)), Some(Kind::External(..))) => true,
                (Some(Of::Reversal(_)), Some(Kind::Reversal { of: r, .. })) => matches!(m.entry(*r).map(|e| &e.kind), Some(Kind::External(..))),
                _ => false,
            };
            if !fits {
                no!("I-B1", "{} names {of}, which is not an external invoice or its reversal", d.path(h));
            } else if m.entries[of - 1].date != d.date {
                no!("I-B1", "{} is dated {}, and names entry {of}, dated {}; an invoice is dated as its PDF", d.path(h), d.date, m.entries[of - 1].date);
            } else if d.name != number_name(kind.and_then(Kind::printed).unwrap_or("credit note")) {
                no!("I-B1", "{} is not named after the number entry {of} prints", d.path(h));
            }
            if !documented.insert(of) {
                no!("I-B1", "two documents name entry {of}");
            }
        }
        if let Some(of) = d.entry() {
            match m.entry(of) {
                Some(Entry { date, .. }) if m.takes_document(of) && *date != d.date => no!("I-B1", "{} is dated {}, and names entry {of}, dated {date}; an entry is dated as its document", d.path(h), d.date),
                Some(_) if m.takes_document(of) => {}
                _ => no!("I-B1", "{} names {of}, which is neither a bill, an entry booked by hand, nor a credit", d.path(h)),
            }
            if !documented.insert(of) {
                no!("I-B1", "two documents name entry {of}");
            }
        }
    }
    for (i, e) in m.entries.iter().enumerate() {
        if let Kind::Bill(_, more) = &e.kind {
            if !text_ok(&more.number) || more.number.trim() != more.number || more.number.contains(',') {
                no!(@of Subject::Entry(i + 1), "I-B3", "bill {}'s number of the supplier's is not one line, trimmed, without a comma or anything hidden", i + 1);
            }
            if more.due.is_some_and(|d| d < e.date) {
                no!(@of Subject::Entry(i + 1), "I-B3", "bill {} is due before its own date", i + 1);
            }
        }
        if matches!(e.kind, Kind::Bill(..)) && m.debt(i + 1).is_none() {
            no!(@of Subject::Entry(i + 1), "I-B2", "bill {} credits not exactly one liability", i + 1);
        }
    }

    // 3.4 Invoices.
    let mut last: BTreeMap<i16, Date> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        match &e.kind {
            Kind::Invoice { content: c, pdf } => {
                let (_, vat, total) = m.totals(c);
                let charged = matches!(c.vat, InvoiceVat::Charged { .. });
                let texts = c.lines.iter().map(|l| l.description.as_str()).chain([c.reference.as_str()]).chain(c.pay_to.iter().flat_map(|p| p.lines.iter().chain([&p.label]).map(String::as_str)));
                let reason_ok = match &c.vat {
                    InvoiceVat::Exempt { reason } => !reason.trim().is_empty() && text_ok(reason),
                    _ => true,
                };
                let home_ok = c.home.as_ref().is_none_or(|h| h.price.quantity > Decimal::ZERO && h.price.commodity != c.commodity);
                let accounts_ok = class(&c.accounts.receivable) == "Assets"
                    && class(&c.accounts.income) == "Income"
                    && c.accounts.output.as_ref().is_none_or(|o| class(o) == "Liabilities" && charged);
                // The first thing wrong, said as the form would say it.
                let wrong = [
                    (c.lines.is_empty(), "has no lines"),
                    (c.lines.iter().any(|l| l.description.trim().is_empty()), "has a line without a description"),
                    (total <= Decimal::ZERO, "totals nought or less"),
                    // A rate so small its VAT rounds away is nought, which needs a reason.
                    (charged && vat <= Decimal::ZERO, "charges a VAT of nought; at 0% say why no VAT"),
                    (c.due < e.date, "is due before its date"),
                    (c.period.is_some_and(|p| p.to < p.from), "is for a period that ends before it begins"),
                    (!reason_ok, "is at 0% without saying why"),
                    (!home_ok, "converts at a price not above nought, or in its own commodity"),
                    (c.home.is_some() && !total.is_zero() && { let (n, v) = m.home_totals(c); (n + v).is_zero() }, "comes to nought in the company currency at its price"),
                    (!accounts_ok, "books to accounts of the wrong class"),
                    (!hash_ok(pdf), "has a PDF hash that is not a SHA-256"),
                    (!lines_ok(&c.customer) || c.customer.lines().next().is_none_or(|l| l.trim().is_empty()), "has no customer, or a hidden character in it"),
                    (!text_ok(&c.customer_tax_id) || !lines_ok(&c.note) || !texts.into_iter().all(text_ok), "holds a hidden character"),
                ];
                if let Some((_, why)) = wrong.iter().find(|(bad, _)| *bad) {
                    no!(@of Subject::Entry(id), "I-I1", "invoice {id} {why}");
                }
            }
            Kind::CreditNote { of, note, pdf } => {
                if !matches!(m.entry(*of), Some(Entry { kind: Kind::Invoice { .. }, .. })) {
                    no!("I-I1", "credit note {id} is not of an invoice");
                } else if !lines_ok(note) {
                    no!("I-I1", "credit note {id}'s note holds a hidden character");
                } else if !hash_ok(pdf) {
                    no!("I-I1", "credit note {id}'s PDF hash is not a SHA-256");
                }
            }
            _ => continue,
        }
        // The last of its own year: one of another year may come between.
        if last.get(&e.date.year()).is_some_and(|l| *l > e.date) {
            no!(@of Subject::Entry(id), "I-I2", "invoice {id} is dated before the one numbered before it");
        }
        last.insert(e.date.year(), e.date);
    }

    // External invoices, and their credit notes: a number of their own,
    // read back as written (I-I6); no number of a year claimed twice, nor
    // one abo gave (I-I7).
    let fold = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let mut printed: BTreeMap<String, EntryId> = BTreeMap::new();
    let mut numbers: BTreeMap<(i16, usize), EntryId> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        let number = match &e.kind {
            Kind::External(_, more) => {
                if more.due.is_some_and(|d| d < e.date) {
                    no!(@of Subject::Entry(id), "I-I6", "{} is due before its own date", super::explain::name(m, id));
                }
                Some(&more.number)
            }
            Kind::Reversal { of, number: Some(n) } => {
                match m.entry(*of).map(|e| &e.kind) {
                    Some(Kind::External(_, more)) if fold(&more.number) == fold(n) => {
                        no!(@of Subject::Entry(id), "I-I6", "reversal {id}'s credit note prints the number of {}, which it reverses", super::explain::name(m, *of));
                    }
                    Some(Kind::External(..)) => {}
                    _ => no!(@of Subject::Entry(id), "I-I6", "reversal {id} prints a credit note's number, and reverses no external invoice"),
                }
                Some(n)
            }
            _ => None,
        };
        if let Some(n) = number {
            if n.is_empty() || !text_ok(n) || n.trim() != n || n.contains(',') {
                no!(@of Subject::Entry(id), "I-I6", "entry {id}'s number is not one line, trimmed, not empty, without a comma or anything hidden");
            }
            if standing[id] && matches!(e.kind, Kind::External(..)) {
                if let Some(other) = printed.insert(fold(n), id) {
                    no!(@of Subject::Entry(id), "I-I6", "{} has the number {} has", super::explain::name(m, id), super::explain::name(m, other));
                }
            }
        }
        let taken = match &e.kind {
            Kind::External(..) if standing[id] => m.claims(id),
            Kind::Reversal { .. } => m.claims(id),
            _ => m.number(id),
        };
        if let Some(k) = taken {
            if let Some(other) = numbers.insert(k, id) {
                no!(@of Subject::Entry(id), "I-I7", "{} takes number {} of {}, which {} has", super::explain::name(m, id), k.1, k.0, super::explain::name(m, other));
            }
        }
    }

    // 3.5 Payments.
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        let Kind::Payment { of, .. } = e.kind else { continue };
        if !standing[id] {
            continue;
        }
        match m.debt(of) {
            Some(d) if standing[of] => {
                if !m.takes_off(id, &d).is_some_and(|q| q > Decimal::ZERO) {
                    no!(@of Subject::Entry(id), "I-P1", "payment {id} takes nothing off {of}");
                }
            }
            _ => no!(@of Subject::Entry(id), "I-P1", "payment {id} names {of}, which is not a debt that stands"),
        }
    }
    for id in 1..=m.entries.len() {
        if let Some(d) = m.debt(id).filter(|_| standing[id]) {
            if m.paid(id, &standing) > d.owed.quantity {
                no!("I-P2", "{id} is paid more than it owes");
            }
        }
    }

    // An account a debt stands on moves only through debts and their
    // payments: one whose debts are all reverted is free again.
    let on: BTreeSet<Account> = (1..=m.entries.len()).filter(|&d| standing[d]).filter_map(|d| m.debt(d)).map(|d| d.account).collect();
    // Its accounts in other commodities, beside it, too: `Assets:Receivable:USD`
    // by `Assets:Receivable:EUR`, before any debt is owed on it.
    let mut families: BTreeSet<&str> = on.iter().map(|a| m.base_of(a)).filter(|b| on.iter().all(|a| a != b)).collect();
    // The receivable and the payable, before any debt is on them: a plain
    // entry there would close them to every debt to come.
    let (receivable, payable) = (m.config.invoice.receivable.clone(), m.payable());
    families.extend([Some(receivable.as_str()), payable.as_deref()].into_iter().flatten().filter(|a| m.accounts.contains(*a)));
    let on_debt = |a: &str| on.contains(a) || families.contains(m.base_of(a));
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        let own = match &e.kind {
            Kind::Bill(..) | Kind::Invoice { .. } | Kind::External(..) => m.debt(id),
            Kind::Payment { of, .. } => m.debt(*of),
            Kind::Reversal { .. } | Kind::CreditNote { .. } | Kind::Gone => continue,
            // Reversed, it moves nothing there with its reversal.
            Kind::Plain(..) if !standing[id] => continue,
            Kind::Plain(..) => None,
        };
        let there: Vec<Posting> = m.postings(id).into_iter().filter(|p| on_debt(&p.account)).collect();
        if there.len() > 1 || there.iter().any(|p| own.as_ref().is_none_or(|d| d.account != p.account)) {
            no!(@of Subject::Entry(id), "I-P3", "entry {id} posts to an account debts are on, {}, and is not a debt or its payment: what is owed is booked as a bill or an invoice", there.iter().map(|p| p.account.as_str()).collect::<Vec<_>>().join(" and "));
        }
    }

    // 3.6 Reversals.
    let mut reversers: BTreeMap<EntryId, usize> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        let target = |of| m.entry(of).map(|t| &t.kind);
        match &e.kind {
            Kind::Reversal { of, .. } if matches!(target(*of), Some(Kind::Invoice { .. } | Kind::CreditNote { .. })) => {
                no!("I-R1", "{id} reverts {of}: an invoice is credited, a credit note stands")
            }
            _ => {}
        }
        if let Some(of) = e.kind.reverses().filter(|_| standing[id]) {
            *reversers.entry(of).or_default() += 1;
        }
    }
    for (of, n) in &reversers {
        if *n > 1 {
            no!("I-R1", "{of} is reversed by {n} standing entries");
        }
    }
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        if let Some(of) = e.kind.names() {
            if standing[id] && of < standing.len() && !standing[of] && e.kind.reverses() != Some(of) {
                no!("I-R3", "{of} is reversed while {id}, which names it, stands");
            }
        }
    }

    // 3.7 Statements.
    let mut by_ref: BTreeMap<PostingRef, (&str, &str, Date)> = BTreeMap::new();
    let lookup: BTreeMap<PostingRef, (Date, &Posting)> = postings.iter().map(|(r, d, p)| (*r, (*d, p))).collect();
    for (key, s) in &m.statements {
        for r in &s.clears {
            match lookup.get(r) {
                Some((d, p)) if m.same(&p.account, &key.0) && p.amount.commodity == key.1 && *d <= key.2 => {}
                _ => no!(@of Subject::Statement(key.0.clone(), key.2), "I-S2", "the statement of {} on {} clears {}.{}, not a posting to it on or before then", key.0, key.2, r.entry, r.n),
            }
            if let Some(other) = by_ref.insert(*r, (&key.0, &key.1, key.2)) {
                no!(@of Subject::Statement(key.0.clone(), key.2), "I-S2", "{}.{} is cleared by the statements of {} on {} and {}", r.entry, r.n, key.0, other.2, key.2);
            }
        }
        // Of what it clears of its own account, in its commodity: I-S2 says the rest.
        let sum: Decimal = m.cleared_through(key).iter().filter_map(|r| lookup.get(r)).filter(|(_, p)| m.same(&p.account, &key.0) && p.amount.commodity == key.1).map(|(_, p)| p.amount.quantity).sum();
        if sum != s.balance {
            no!(@of Subject::Statement(key.0.clone(), key.2), "I-S3", "the statement of {} on {} says {} {}; what it and earlier ones clear sums to {sum} {}", m.statement_of(&key.0, &key.1), key.2, s.balance, key.1, key.1);
        }
    }

    // 4.10 Partners and agreements.
    v.extend(partners_and_agreements(m, &standing, &|id| super::explain::name(m, id)));

    // 4.11 Comments.
    for (id, c) in &m.comments {
        if !matches!(m.entry(c.of).map(|e| &e.kind), Some(Kind::Bill(..) | Kind::Invoice { .. } | Kind::External(..))) {
            no!(@of Subject::Entry(c.of), "I-N1", "comment {id} is not on a bill or an invoice");
        }
        if c.text.trim().is_empty() || !lines_ok(&c.text) || c.text.contains(COLON) || c.text.chars().count() > COMMENT_MAX {
            no!(@of Subject::Entry(c.of), "I-N1", "comment {id} says nothing, holds a hidden character or a {COLON}, or is longer than {COMMENT_MAX} characters");
        }
    }

    // 3.8 Configuration.
    let c = &m.config;
    let co = &c.company;
    if co.name.trim().is_empty() || ![&co.name, &co.tax_id, &co.country].iter().all(|t| text_ok(t)) || !lines_ok(&co.address) {
        no!("I-C1", "the company has a name, and no text in the configuration holds a hidden character");
    }
    for (id, o) in &c.payment {
        if let Some((field, why)) = option_problem(id, o) {
            no!(@of Subject::Option(id.clone(), field), "I-C2", "payment option {id}: {why}");
        } else if let Some((other, field)) = option_twin(&c.payment, id) {
            no!(@of Subject::Option(id.clone(), field), "I-C2", "payment option {id} pays to where {other} does");
        }
    }
    let mut kinds = vec![(&c.invoice.receivable, "Assets"), (&c.invoice.income, "Income")];
    kinds.extend(c.bill.payable.iter().map(|a| (a, "Liabilities")));
    // The payable owes per commodity under it: it is not one of those.
    if c.bill.payable.as_deref().and_then(|a| a.rsplit_once(':')).is_some_and(|(_, cy)| m.commodities.contains_key(cy)) {
        no!("I-C3", "bill.payable names an account in a commodity");
    }
    match &c.vat {
        Vat::None => {}
        Vat::Flat { account, rate } => {
            kinds.push((account, "Liabilities"));
            if *rate <= Decimal::ZERO {
                no!("I-C3", "a flat rate is above nought");
            }
        }
        Vat::Effective { input, output } => kinds.extend([(input, "Assets"), (output, "Liabilities")]),
    }
    kinds.extend(c.payment.values().map(|o| (&o.account, "Assets")));
    // Debts are owed on the receivable and the payable, and no plain entry
    // posts there (I-P3): not a VAT account, which invoices, bills and
    // plain entries post to, nor one under or above one.
    let vats: Vec<String> = m.vat_accounts().into_iter().cloned().collect();
    let near = |a: &str, v: &str| a == v || a.strip_prefix(v).is_some_and(|r| r.starts_with(':')) || v.strip_prefix(a).is_some_and(|r| r.starts_with(':'));
    // The payable bill.payable names, or, unset, the one abo takes (§7.5).
    let payable = m.payable();
    let payable_key = if c.bill.payable.is_some() { "bill.payable names" } else { "bill.payable is not set, and the payable abo takes is" };
    for (key, a) in [("invoice.receivable names", Some(&c.invoice.receivable)), (payable_key, payable.as_ref())] {
        if let Some(v) = a.and_then(|a| vats.iter().find(|v| near(a, v))) {
            no!(@of Subject::Vat(v.clone()), "I-C3", "{key} {}, which is the VAT account {v}, or under or above it: debts are owed on an account of their own", a.map(String::as_str).unwrap_or_default());
        }
    }
    // Nor one a debt is owed on already, a payable set before.
    let standing = m.standing();
    if let Some((v, a)) = (1..=m.entries.len()).filter(|&d| standing[d]).filter_map(|d| m.debt(d)).find_map(|d| vats.iter().find(|v| near(&d.account, v)).map(|v| (v.clone(), d.account))) {
        no!(@of Subject::Vat(v.clone()), "I-C3", "the VAT account {v} is, or is beside, {a}, which a debt is owed on: VAT is booked on an account of its own");
    }
    // No account moved: the settings follow a move (N15).
    for a in m.config_accounts() {
        if let Some(to) = m.moved_to(&a) {
            no!("I-C3", "the settings name {a}, which was moved to {to}");
        }
    }
    // Money arrives in an option's account: not the receivable, nor input
    // VAT, which no money moves through (N4).
    let input = match &c.vat {
        Vat::Effective { input, .. } => Some(input),
        _ => None,
    };
    for (id, o) in &c.payment {
        let at = |a: &str| o.account == a || o.account.strip_prefix(a).is_some_and(|r| r.starts_with(':'));
        if at(&c.invoice.receivable) || input.is_some_and(|i| at(i)) {
            no!("I-C3", "payment option {id}'s account, {}, is the receivable or input VAT, which no money moves through", o.account);
        }
    }
    for (a, k) in kinds {
        if class(a) != k {
            no!("I-C3", "{a} is named where an {k} account is wanted");
        }
    }
    if c.invoice.terms_days < 0 {
        no!("I-C3", "terms are not below nought");
    }
    v
}

/// A partner's or an agreement's id (I-T1): one or more of a-z, 0-9 and `-`.
pub fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// I-T1 to I-T5, each entry said as `who` names it: by its number or id in
/// books read, as "this invoice" in a refusal of the operation adding it.
pub(crate) fn partners_and_agreements(m: &Books, standing: &[bool], who: &dyn Fn(EntryId) -> String) -> Vec<Violation> {
    let mut v = vec![];
    macro_rules! no {
        (@of $of:expr, $code:literal, $($t:tt)*) => { v.push(Violation { code: $code, what: format!($($t)*), of: $of }) };
        ($code:literal, $($t:tt)*) => { v.push(Violation::new($code, format!($($t)*))) };
    }
    // I-T1.
    for (id, p) in &m.partners {
        if !id_ok(id) {
            no!("I-T1", "{} is not a partner's id: an id is small letters, digits and dashes, no space, such as {}", super::explain::shown(id), crate::repo::slug(id));
        }
        if !lines_ok(&p.lines) || p.lines.lines().next().is_none_or(|l| l.trim().is_empty()) {
            no!("I-T1", "partner {id} has no name on their first line, or a hidden character in what they say: a partner needs a name");
        }
        if !text_ok(&p.tax_id) {
            no!("I-T1", "partner {id}'s tax number is one line, with nothing hidden");
        }
    }
    for id in m.agreements.keys().filter(|id| !id_ok(id)) {
        no!("I-T1", "{} is not an agreement's id: one or more of a-z, 0-9 and -", super::explain::shown(id));
    }
    // contracts/index is the index of its documents: no agreement's.
    if m.agreements.contains_key("index") {
        no!("I-T1", "index is not an agreement's id: contracts/index lists the agreements' documents; name it otherwise, as index-1");
    }
    // I-T2: what names a partner or an agreement names one there is.
    let partner = |p: &str| m.partners.contains_key(p);
    let agreement = |a: &str| m.agreements.contains_key(a);
    for id in 1..=m.entries.len() {
        let Some(e) = m.entry(id) else { continue };
        let named: Option<(&str, &str)> = match &e.kind {
            Kind::Bill(_, BillMore { partner: Some(p), .. }) => (!partner(p)).then_some(("partner", p.as_str())),
            Kind::Invoice { content, .. } => match (&content.to, &content.agreement) {
                (Some(p), _) if !partner(p) => Some(("partner", p.as_str())),
                (_, Some(a)) if !agreement(a) => Some(("agreement", a.as_str())),
                _ => None,
            },
            Kind::Plain(_, Link { partner: p, agreement: a }) | Kind::External(_, ExternalMore { partner: p, agreement: a, .. }) => match (p, a) {
                (Some(p), _) if !partner(p) => Some(("partner", p.as_str())),
                (_, Some(a)) if !agreement(a) => Some(("agreement", a.as_str())),
                _ => None,
            },
            _ => None,
        };
        if let Some((what, x)) = named {
            no!(@of Subject::Entry(id), "I-T2", "{} names {what} {}, and there is none", who(id), super::explain::shown(x));
        }
    }
    for (id, a) in &m.agreements {
        for p in a.parties.iter().filter(|p| !partner(p)) {
            no!("I-T2", "agreement {id} has party {}, and there is no such partner", super::explain::shown(p));
        }
        if let AgreementStatus::Subsumed { by, .. } = &a.status {
            if !agreement(by) {
                no!("I-T2", "agreement {id} is subsumed by {}, and there is no such agreement", super::explain::shown(by));
            }
        }
    }
    for (h, d) in &m.documents {
        if let Some((a, n)) = d.version() {
            if !m.agreements.get(a).is_some_and(|x| (1..=x.versions.len()).contains(&n)) {
                no!("I-T2", "{} is the document of version {n} of agreement {}, and there is no such version", d.path(h), super::explain::shown(a));
            }
        }
    }
    // I-T3.
    for (id, a) in &m.agreements {
        if a.parties.is_empty() {
            no!("I-T3", "agreement {id} has no party");
        }
        let parties: BTreeSet<&Id> = a.parties.iter().collect();
        if parties.len() < a.parties.len() {
            no!("I-T3", "agreement {id} has a party twice");
        }
        if a.versions.is_empty() {
            no!("I-T3", "agreement {id} has no version");
        }
        for (i, x) in a.versions.iter().enumerate() {
            let n = i + 1;
            if i > 0 && x.from < a.versions[i - 1].from {
                no!("I-T3", "version {n} of agreement {id} takes effect on {}, before version {i}, on {}: give it a later --from", x.from, a.versions[i - 1].from);
            }
            if x.until.is_some_and(|u| u < x.from) {
                no!("I-T3", "version {n} of agreement {id} ends before it takes effect");
            }
            if let Some(t) = &x.template {
                if t.iter().any(|(k, val)| !text_ok(k) || !lines_ok(val)) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} holds a hidden character");
                } else if let Some(k) = t.keys().find(|k| !INVOICE_FIELDS.contains(&k.as_str())) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} has {}, which is not a field of the invoice form: {}", super::explain::shown(k), INVOICE_FIELDS.join(", "));
                } else if let Some(l) = t.get("items").into_iter().flat_map(|i| i.lines()).filter(|l| !l.trim().is_empty()).find(|l| {
                    let p: Vec<&str> = l.splitn(3, '|').collect();
                    p.len() < 3 || Decimal::from_str_exact(p[0].trim()).is_err() || Decimal::from_str_exact(p[1].trim()).is_err()
                }) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} has the line {}, which is not a quantity, a unit price and a description, as `2|120.00|Hosting`", super::explain::shown(l));
                }
            }
        }
        if let (Some(end), Some(first)) = (a.ended_on(), a.versions.first()) {
            if end.tomorrow().is_ok_and(|d| d < first.from) {
                no!("I-T3", "agreement {id} would end on {end}, before it begins on {}: its last day is {} or later, so it is ended then or later, or replaced by one that takes effect on {0} or later", first.from, first.from.yesterday().map_or(String::new(), |d| d.to_string()));
            }
        }
    }
    // I-T4: an invoice under an agreement is to one of its parties, on
    // any day: the agreement's period limits none.
    for id in 1..standing.len() {
        let (a, to) = match m.entry(id).map(|e| &e.kind) {
            Some(Kind::Invoice { content, .. }) => (&content.agreement, &content.to),
            Some(Kind::External(_, more)) => (&more.agreement, &more.partner),
            _ => continue,
        };
        let Some(a) = a else { continue };
        let Some(ag) = m.agreements.get(a) else { continue };
        match to {
            None => no!(@of Subject::Entry(id), "I-T4", "{} is issued under agreement {a}, and to no partner; it is to one of its parties", who(id)),
            Some(p) if !ag.parties.contains(p) => no!(@of Subject::Entry(id), "I-T4", "{} is issued under agreement {a}, to {p}, who is not a party to it: {}", who(id), ag.parties.join(", ")),
            _ => {}
        }
    }
    // I-T4, of an entry booked by hand: about an agreement, and a partner
    // of it, if one.
    for id in 1..=m.entries.len() {
        let Some(Kind::Plain(_, Link { partner: Some(p), agreement: Some(a) })) = m.entry(id).map(|e| &e.kind) else { continue };
        if let Some(ag) = m.agreements.get(a).filter(|ag| !ag.parties.contains(p)) {
            no!(@of Subject::Entry(id), "I-T4", "{} is about agreement {a} and partner {p}, who is not a party to it: {}", who(id), ag.parties.join(", "));
        }
    }
    // I-T5: no agreement is subsumed, through others, by itself.
    for id in m.agreements.keys() {
        let mut at = id;
        let mut seen = BTreeSet::new();
        while let Some(AgreementStatus::Subsumed { by, .. }) = m.agreements.get(at).map(|a| &a.status) {
            if by == id {
                no!("I-T5", "agreement {id} is subsumed, through others or directly, by itself");
                break;
            }
            if !seen.insert(by) {
                break;
            }
            at = by;
        }
    }
    v
}

/// Every rule MODEL.md defines is said in words where its code is shown.
#[test]
fn every_rule_is_said_in_words() {
    let model = include_str!("../../MODEL.md");
    let codes = model.lines().filter_map(|l| l.strip_prefix("- **")?.split_once("**").map(|(c, rest)| (c, rest)));
    for (code, _) in codes.filter(|(c, rest)| (c.starts_with("I-") || c.starts_with('N')) && !rest.contains("is now")) {
        assert_ne!(rule(code), "a rule of the books", "{code} has no words in rule()");
    }
    assert_ne!(rule("OP"), "a rule of the books");
}
