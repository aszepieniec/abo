//! The invariants, MODEL.md §4: each a property of the state alone, named by
//! its number.

use super::*;
use super::answer::{self, hidden};
use super::explain::name;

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
    /// Whom an invoice under an agreement is to, not said: one of these, its
    /// parties.
    Party(Vec<Id>),
    /// An account named and not declared: `meant`, the one it is likely a
    /// slip of, or the account of which it is the account in a commodity;
    /// `under`, the one to declare before it; and whether an account can be
    /// so named at all.
    Undeclared { account: Account, meant: Option<Account>, under: Option<Account>, can: bool },
    /// An account named where another is what takes it.
    Instead(Account, Account),
    /// An account, in this commodity.
    In(Account, Commodity),
    /// A VAT account of the settings, where a debt is owed.
    Vat(Account),
    /// Postings as they are to be written: each in place of the one to its
    /// account given at a cost, or else beside those given.
    Written(Vec<String>),
    /// A document not filed, or filed as another entry's.
    Unfiled,
    /// A bill's posting of what is owed, which it lacks.
    Owing,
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

/// What is wrong with a state: the rule it breaks, by its code, and what
/// breaks it. `explain::said` writes it out, of books read or of a change
/// refused, and is the one place that does: a reason found here is the
/// reason said.
#[derive(Clone, Debug, PartialEq)]
pub struct Broken {
    pub code: &'static str,
    pub fault: Fault,
}

/// What a fault is of: named first where it is of the books, and left out
/// where the change refused brings it, which has nothing else to be of.
#[derive(Clone, Debug, PartialEq)]
pub enum Whose {
    Entry(EntryId),
    Document(Hash),
    Comment(usize),
    Statement(Account, Commodity, Date),
    Price(Commodity, Date),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// Said alike whatever brought it, naming no entry.
    Said(String, Subject),
    /// Said alike too, of a thing; the subject is the change's, where one
    /// brings it.
    Of(Whose, String, Subject),
    AccountNotDeclared(Account),
    CommodityNotDeclared(Commodity),
    /// In use, with accounts under it.
    InUseAbove(Account),
    /// `entry` posts `posted` to `account`, named after `named`.
    NamedAfter { entry: EntryId, account: Account, named: Commodity, posted: Commodity },
    /// The first a name the second had before, and what is amiss.
    Moved(Account, Account, String),
    /// A posting's amount, or its cost, past 8 places.
    Places(PostingRef, Amount, bool),
    Cost(PostingRef),
    PaidNothing(EntryId),
    /// What its postings sum to.
    Unbalanced(EntryId, String),
    NotInHome(PostingRef),
    /// The entry it names is none before it.
    NamesLater(EntryId, EntryId),
    SamePath(String),
    /// A second document names the entry; the first one's path.
    TwoDocuments(EntryId, String),
    NotOneLiability(EntryId),
    /// Dated before the one numbered before it.
    BeforeNumbered(EntryId, EntryId),
    /// Its printed number is another's.
    SameNumber(EntryId, EntryId),
    /// Its number of the year is another's.
    Takes(EntryId, EntryId, (i16, usize)),
    TakesNothing(EntryId, EntryId),
    PaysNone(EntryId, EntryId),
    Overpaid(EntryId),
    /// These reverse it, and stand, at the end of that day.
    ReversedTwiceOn(EntryId, Date, Vec<EntryId>),
    /// More was taken off it by the end of that day than it owed, by that much.
    OverpaidOn(EntryId, Date, Decimal),
    /// Posts to these accounts debts are on.
    OnDebts(EntryId, Vec<Account>),
    /// Reverts an invoice abo issued, or a credit note.
    RevertsIssued(EntryId, EntryId),
    ReversedTwice(EntryId, Vec<EntryId>),
    /// Reversed while these, which name it, stand.
    ReversedNamed(EntryId, Vec<EntryId>),
    ClearsNone((Account, Commodity, Date), PostingRef),
    ClearedTwice([(Account, Commodity, Date); 2], PostingRef),
    /// What it and those before it clear comes to this.
    Sum((Account, Commodity, Date), Decimal),
    /// An entry names a partner or an agreement there is none of.
    NamesNone(EntryId, &'static str, Id),
    /// Under, or about, an agreement, and to no party of it.
    NoParty(EntryId, Id, Option<Id>),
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

/// Every rule (MODEL.md §4): its code; what it says, in a few words, for
/// whoever reads the code; and the rules it needs, which it presumes to hold.
/// Each comes after those it needs, or this does not compile: so no rule
/// needs itself through others, and of the rules a change breaks, the first
/// here is always judged. Every rule needs I-D1 and I-K3, which `broken`
/// judges before any other.
const RULES: &[(&str, &str, &[&str])] = &[
    ("OP", "the change cannot be made as asked", &[]),
    ("I-D1", "dates in the years 1 to 9999", &[]),
    ("I-K3", "amounts below a million millions, and rates 0 to 100 percent", &[]),
    ("I-A1", "what is named is declared", &[]),
    ("I-A0", "an account's name is well formed", &["I-A1"]),
    ("I-A3", "a commodity is in an account's name only as its last part, of the account before it in that commodity, which holds it alone", &[]),
    ("I-A2", "postings go only to accounts with none under them but their accounts in commodities", &["I-A1", "I-A3"]),
    ("I-A4", "a name an account had before is that account's, and no other's", &[]),
    ("I-K0", "a commodity's name and places", &[]),
    ("I-K1", "no more than 8 places after the point", &["I-A1"]),
    ("I-K2", "a price is above nought, in another commodity", &[]),
    ("I-T2", "what names a partner or an agreement names one there is", &[]),
    ("I-I1", "an invoice has what it needs", &["I-T2"]),
    ("I-E0", "a description, one hledger reads as written", &["I-I1"]),
    ("I-E1", "an entry balances", &["I-I1"]),
    ("N4", "money moves through a money account; a write-off through income or expenses", &[]),
    ("I-P1", "a payment pays one debt that stands", &["N4"]),
    ("I-E2", "what something cost is in another commodity than it, and of the same sign", &["I-I1", "I-P1"]),
    ("I-R3", "nothing is reversed while an entry rests on it", &[]),
    ("I-R1", "an entry is reversed once at most, an invoice abo issued by a credit note", &[]),
    ("N2", "a closed period stays as it is", &[]),
    ("I-E3", "an entry refers only to entries before it, a payment to an earlier bill or invoice", &["N2"]),
    ("I-P2", "no debt is paid more than it owes", &["I-I1", "I-R3", "I-R1", "I-E3"]),
    ("I-E4", "an invoice's income and VAT are in the company's currency", &["I-A1"]),
    ("N14", "income, expenses and equity in another commodity have a price by their day", &["I-E4"]),
    // Of an entry reverted twice, what is held means nothing.
    ("I-E5", "an asset holds no commodity but the company's below nought, a liability none above, and what is nought is worth nothing", &["N2", "N14", "I-A1", "I-E1", "I-E2", "I-E4", "I-P2", "I-R1", "I-R3"]),
    ("I-B1", "a document is filed once, under a name of its own", &[]),
    ("I-B2", "a bill credits one liability account", &["I-A0", "I-A1", "I-A2", "I-E1"]),
    ("I-B3", "a supplier's number and due date", &[]),
    ("I-I2", "invoices are numbered in the order of their dates", &["N2", "I-E3"]),
    ("N16", "a debt takes no exchange gain or loss", &[]),
    ("I-I5", "an external invoice debits the receivable alone", &["N16"]),
    ("I-I6", "an external invoice's number is one of its own, as written", &[]),
    ("I-I7", "no number of a year is taken twice", &[]),
    ("I-C1", "the company's configuration is well formed", &[]),
    ("I-C2", "a payment option has what its kind needs", &[]),
    ("I-C3", "each account the configuration names is of its kind, an asset, a liability or income, and no figure in it is below nought", &["I-B2", "I-I5"]),
    ("I-P3", "the accounts that bills and invoices owe on take only bills, invoices and their payments", &["I-A1", "I-B2", "N4", "N16", "I-C3"]),
    ("I-S2", "a statement clears postings that are there to clear", &["I-A2"]),
    ("I-S3", "a statement's closing balance is the sum of every posting it and the account's earlier statements clear", &["I-A2"]),
    ("I-T1", "a partner's or an agreement's id is well formed", &[]),
    ("I-T3", "an agreement has its parties and versions", &[]),
    ("I-T4", "an invoice under an agreement goes to its party", &[]),
    ("I-T5", "agreements subsume no loop", &[]),
    ("I-N1", "a comment is on a bill or an invoice, issued by abo or not", &[]),
    ("N1", "nothing is dated after today", &[]),
    ("N3", "a payment or a write-off moves no VAT, and a credit realises no exchange difference", &[]),
    ("N6", "a closed period stays closed", &[]),
    ("N7", "nothing is booked on or before an account's statement", &[]),
    ("N8", "a bill is booked once", &["I-R3"]),
    ("N12", "an account holds one commodity at a time", &["I-A1", "I-A3", "I-E4"]),
];

/// The place of `code` in `RULES`, before `end`; `end` where it is not there.
const fn place(code: &str, end: usize) -> usize {
    let mut i = 0;
    while i < end {
        let (a, b) = (RULES[i].0.as_bytes(), code.as_bytes());
        let mut j = 0;
        while a.len() == b.len() && j < a.len() && a[j] == b[j] {
            j += 1;
        }
        if a.len() == b.len() && j == a.len() {
            return i;
        }
        i += 1;
    }
    end
}

const _: () = {
    let mut i = 0;
    while i < RULES.len() {
        assert!(place(RULES[i].0, i) == i, "a rule is there once");
        let mut j = 0;
        while j < RULES[i].2.len() {
            assert!(place(RULES[i].2[j], i) < i, "a rule comes after each it needs");
            j += 1;
        }
        i += 1;
    }
};

/// What a rule says, in a few words: MODEL.md says it in full, under the code.
pub fn rule(code: &str) -> &'static str {
    RULES.get(place(code, RULES.len())).map_or("a rule of the books", |r| r.1)
}

/// Whether the rule `code` is judged of a change that breaks `broken`: where
/// none it needs is among them (MODEL.md §5.7).
pub(super) fn judged(code: &str, broken: &[&str]) -> bool {
    RULES.get(place(code, RULES.len())).is_none_or(|r| !r.2.iter().any(|n| broken.contains(n)))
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
/// Read and written alike (I-A0).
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
            Kind::Debt(Debt::Issued { content, .. }) => {
                for l in &content.lines {
                    v.extend([l.quantity, l.unit_price]);
                }
                if let InvoiceVat::Charged { rate } = &content.vat {
                    v.push(*rate);
                }
                v.extend(content.home.as_ref().map(|h| h.price.quantity));
            }
            k => {
                for p in k.postings() {
                    v.push(p.amount.quantity);
                    v.extend(p.cost.as_ref().map(|c| c.quantity));
                }
            }
        }
    }
    v.extend(m.prices.values().map(|p| p.quantity));
    v.extend(m.statements.values().map(|s| s.balance));
    v
}

/// Every date the state holds.
fn dates(m: &Books) -> Vec<Date> {
    let mut v: Vec<Date> = m.entries.iter().filter(|e| !matches!(e.kind, Kind::Gone)).map(|e| e.date).collect();
    v.extend(m.entries.iter().filter_map(|e| match &e.kind {
        Kind::Debt(Debt::Issued { .. }) => None,
        k => k.debt()?.due(),
    }));
    for e in &m.entries {
        if let Kind::Debt(Debt::Issued { content, .. }) = &e.kind {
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

/// What is wrong with the books `m`, said of them.
pub fn check(m: &Books) -> Vec<Violation> {
    broken(m).iter().flat_map(|b| super::explain::said(m, None, b)).collect()
}

/// What is wrong with the books `m`, as data.
pub(super) fn broken(m: &Books) -> Vec<Broken> {
    let said = |code: &'static str, what: String, of: Subject| Broken { code, fault: Fault::Said(what, of) };
    let big = grouped(Decimal::from(BOUND), 0, "", " ");
    // Four digits of year, as the files write it and hledger reads it.
    // Each one, not only the first, each once: `abo check` lists them all.
    let v: Vec<Broken> = dates(m).into_iter().filter(|d| !(1..=9999).contains(&d.year())).collect::<std::collections::BTreeSet<_>>().into_iter().map(|d| said("I-D1", format!("{d} is not in the years 1 to 9999"), Subject::None)).collect();
    if !v.is_empty() {
        return v;
    }
    // First, and alone: what follows computes with these.
    let v: Vec<Broken> = numbers(m).into_iter().filter(|q| q.abs() >= Decimal::from(BOUND)).map(|q| (q.to_string(), q)).collect::<BTreeMap<_, _>>().into_values().map(|q| said("I-K3", format!("{q} is too large: an amount is below {big}"), Subject::Number(q))).collect();
    if !v.is_empty() {
        return v;
    }
    let mut rates = vec![];
    for e in &m.entries {
        if let Kind::Debt(Debt::Issued { content, .. }) = &e.kind {
            if let InvoiceVat::Charged { rate } = content.vat {
                rates.push(rate);
            }
        }
    }
    let v: Vec<Broken> = rates.into_iter().filter(|r| *r < Decimal::ZERO || *r > Decimal::ONE_HUNDRED).map(|r| said("I-K3", format!("a rate of {r} percent is not 0 to 100"), Subject::None)).collect();
    if !v.is_empty() {
        return v;
    }
    // What is owed is paid in amounts, so it is bounded as they are.
    let mut v = vec![];
    for (i, e) in m.entries.iter().enumerate() {
        if let Some(made) = e.kind.made() {
            let past = |q: Decimal| q.abs() >= Decimal::from(BOUND);
            if [made.net, made.vat, made.total, made.home_net, made.home_vat].into_iter().any(past) || past(made.home_net + made.home_vat) {
                v.push(Broken { code: "I-K3", fault: Fault::Of(Whose::Entry(i + 1), format!("the invoice's total is not below {big} in magnitude"), Subject::Total(i + 1)) });
            }
        }
    }
    if !v.is_empty() {
        return v;
    }
    let mut v = vec![];
    macro_rules! no {
        ($code:literal, $fault:expr) => { v.push(Broken { code: $code, fault: $fault }) };
    }
    // Said alike, of nothing or of the subject given; and of a thing.
    macro_rules! say {
        (@of $of:expr, $code:literal, $($t:tt)*) => { no!($code, Fault::Said(format!($($t)*), $of)) };
        ($code:literal, $($t:tt)*) => { no!($code, Fault::Said(format!($($t)*), Subject::None)) };
    }
    macro_rules! whose {
        ($whose:expr, $code:literal, $($t:tt)*) => { no!($code, Fault::Of($whose, format!($($t)*), Subject::None)) };
    }
    let standing = m.standing();
    let postings = m.all_postings();
    let fits = |q: Decimal| round(q, 8) == q;

    // 3.1 Accounts and commodities.
    for a in &m.accounts {
        if !account_ok(a) {
            say!(@of Subject::Mark(a.clone()), "I-A0", "{}", super::explain::account_problem(a));
        }
    }
    let mut posted: BTreeSet<&str> = postings.iter().map(|(_, _, p)| p.account.as_str()).collect();
    let stated: Vec<Account> = m.statements.keys().map(|k| m.now(&k.0)).collect();
    posted.extend(stated.iter().map(String::as_str));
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
            no!("I-A1", Fault::AccountNotDeclared(a.to_string()));
        } else if !m.leaf(a) {
            no!("I-A2", Fault::InUseAbove(a.to_string()));
        }
    }
    // A commodity in an account's name: its last part alone, that of the
    // account before it in that commodity, which holds it alone (I-A3).
    for a in &m.accounts {
        let parts: Vec<&str> = a.split(':').collect();
        for (i, c) in parts.iter().enumerate().skip(1).filter(|(_, c)| m.is_commodity(c)) {
            let before = parts[..i].join(":");
            if i + 1 < parts.len() {
                say!(@of Subject::Account(a.to_string()), "I-A3", "{a} has {c}, a commodity, in its name before its last part; a commodity names only an account's account in it, {before}:{c}, which takes none under it");
            } else if !before.contains(':') {
                say!(@of Subject::Account(a.to_string()), "I-A3", "{a} is named after {c}, under the class {before}, and a class has no account in a commodity: an account in {c} is under an account of the class, {before}:<account>:{c}");
            } else if !m.accounts.contains(&before) {
                say!(@of Subject::Account(a.to_string()), "I-A3", "{a} is named after {c}, under {before}, which is not declared: an account named after a commodity is the account in it of the one it is under, so {before} is declared first");
            }
        }
    }
    // I-A4: a name an account had before is that account's: it is called by
    // another now, which is declared, and none is declared at the old name
    // or under it but its accounts in commodities.
    for (n, r) in m.renamed.iter().enumerate() {
        let (a, now) = (&r.from, m.now(&r.from));
        let under = format!("{a}:");
        let why = match () {
            _ if class(&r.to) != class(a) => Some(format!("{a} is called {} since {}, in another class; an account keeps its class", r.to, r.on)),
            // Said once of a name, by the day it was left last.
            _ if now == *a || m.renamed[n + 1..].iter().any(|x| x.from == *a) => None,
            _ if !m.accounts.contains(&now) => Some(format!("{a} is called {now}, which is not declared")),
            _ => m.accounts.iter().find(|x| *x == a || x.starts_with(&under)).map(|x| format!("{x} cannot be declared: {a} is what {now} was called until {}, and the books name it so; declare it under another name", r.on)),
        };
        if let Some(why) = why {
            no!("I-A4", Fault::Moved(a.clone(), now, why));
        }
    }
    // Named after a commodity, under an account declared: whether or not
    // that account is the one it is in that commodity of (base_of).
    let named = |a: &str| a.rsplit_once(':').filter(|(x, c)| m.is_commodity(c) && m.accounts.contains(*x)).map(|(_, c)| c.to_string());
    for (r, _, p) in &postings {
        if let Some(c) = named(&p.account).filter(|c| *c != p.amount.commodity) {
            no!("I-A3", Fault::NamedAfter { entry: r.entry, account: p.account.clone(), named: c, posted: p.amount.commodity.clone() });
        }
    }
    for (a, c, d) in m.statements.keys() {
        if let Some(n) = named(a).filter(|n| n != c) {
            say!(@of Subject::Account(a.clone()), "I-A3", "the statement of {a} on {d} is in {c}; {a} is named after {n} and holds it alone");
        }
    }
    let mut used: BTreeSet<&str> = postings.iter().flat_map(|(_, _, p)| [Some(&p.amount), p.cost.as_ref()]).flatten().chain(m.prices.values()).map(|a| a.commodity.as_str()).collect();
    used.extend(m.statements.keys().map(|k| k.1.as_str()));
    used.extend(m.prices.keys().map(|k| k.0.as_str()));
    used.insert(&m.config.company.currency);
    for e in &m.entries {
        if let Kind::Debt(Debt::Issued { content, .. }) = &e.kind {
            used.insert(&content.commodity);
            if let Some(h) = &content.home {
                used.insert(&h.price.commodity);
            }
        }
    }
    for c in used.into_iter().chain(lacking.iter().map(String::as_str)).collect::<BTreeSet<_>>() {
        if !m.commodities.contains_key(c) {
            no!("I-A1", Fault::CommodityNotDeclared(c.to_string()));
        }
    }
    for (c, p) in &m.commodities {
        if !commodity_ok(c) || *p > 8 {
            say!("I-K0", "{}", super::explain::commodity_problem(c, *p));
        }
    }
    // Eight places, whatever the commodity's: one yen is worth 0.0061 EUR.
    for ((c, d), p) in &m.prices {
        let of = || Whose::Price(c.clone(), *d);
        if !fits(p.quantity) {
            whose!(of(), "I-K1", "the price {} {} has more than 8 places", p.quantity, p.commodity);
        }
        if p.commodity == *c {
            whose!(of(), "I-K2", "the price of {c} is given in {c}; give it in another commodity");
        } else if p.quantity <= Decimal::ZERO {
            whose!(of(), "I-K2", "the price {} is not above nought", super::explain::amount(m, p.quantity, &p.commodity));
        }
    }
    for (r, _, p) in &postings {
        for (a, cost) in [(Some(&p.amount), false), (p.cost.as_ref(), true)] {
            if let Some(a) = a.filter(|a| !fits(a.quantity)) {
                no!("I-K1", Fault::Places(*r, a.clone(), cost));
            }
        }
    }
    for (key, s) in &m.statements {
        if !fits(s.balance) {
            whose!(Whose::Statement(key.0.clone(), key.1.clone(), key.2), "I-K1", "the balance {} {} has more than 8 places", s.balance.abs(), key.1);
        }
    }

    // 3.2 Entries.
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        if matches!(e.kind, Kind::Gone) {
            continue;
        }
        if !description_ok(&e.description) {
            whose!(Whose::Entry(id), "I-E0", "{}", super::explain::description_problem(&e.description));
        }
        let ps = m.postings(id);
        let home = &m.config.company.currency;
        let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
        for (i, p) in ps.iter().enumerate() {
            let a = p.cost.as_ref().unwrap_or(&p.amount);
            *sums.entry(&a.commodity).or_default() += a.quantity;
            // A worth may be nought, a share of a worth too small for a cent.
            let signed = |k: &Amount| k.quantity.is_zero() && k.commodity == *home || !p.amount.quantity.is_zero() && k.quantity.is_sign_negative() == p.amount.quantity.is_sign_negative();
            if p.cost.as_ref().is_some_and(|k| k.commodity == p.amount.commodity || !signed(k)) {
                no!("I-E2", Fault::Cost(PostingRef { entry: id, n: i + 1 }));
            }
        }
        // What a payment from money (N4) was given as paid is never nought.
        if matches!(e.kind, Kind::Payment { .. }) && !m.writes_off(id) && ps.get(1).is_some_and(|p| p.amount.quantity.is_zero()) && !ps[0].amount.quantity.is_zero() {
            no!("I-E2", Fault::PaidNothing(id));
        }
        if ps.len() < 2 {
            whose!(Whose::Entry(id), "I-E1", "an entry needs two postings or more");
        } else if sums.values().any(|s| !s.is_zero()) {
            let off: Vec<String> = sums
                .iter()
                .filter(|(_, s)| !s.is_zero())
                .map(|(c, s)| format!("{} {c}", super::padded(*s, m.places(c))))
                .collect();
            no!("I-E1", Fault::Unbalanced(id, off.join(" and ")));
        }
        // An invoice in another commodity is booked at its price in the
        // company's currency: its income and VAT are in it.
        let invoiced = matches!(e.kind, Kind::Debt(Debt::Issued { .. }) | Kind::Reversal { paper: Some(Paper::Issued { .. }), .. } | Kind::Debt(Debt::Received(Received { side: Side::ToCollect, .. })));
        if let Some(i) = ps.iter().position(|p| invoiced && !matches!(class(&p.account), "Assets") && p.amount.commodity != *home) {
            no!("I-E4", Fault::NotInHome(PostingRef { entry: id, n: i + 1 }));
        }
        if let Some(of) = e.kind.names() {
            match m.entry(of) {
                Some(n) if of < id && n.date <= e.date && !matches!(n.kind, Kind::Gone) => {}
                _ => no!("I-E3", Fault::NamesLater(id, of)),
            }
        }
    }

    for ((a, c, of), day, wrong) in m.amiss() {
        // One debt's part of its account, said as that debt's.
        let whose = of.map_or(a.clone(), |d| format!("{} on {a}", name(m, d)));
        use super::worth::Amiss;
        let what = match wrong {
            Amiss::Below(q) => {
                let (kind, side) = if class(&a) == "Assets" { ("an asset", "below") } else { ("a liability", "above") };
                format!("{whose} holds {} {c} on {day}, and {kind} holds nothing {side} nought of another commodity than the company's, on any day", super::grouped(q, m.places(&c), &c, " "))
            }
            // What it held in all is on its side: it is a part of it, given
            // out by an entry of that day, that one dated before it now takes.
            Amiss::Taken => format!("the entry on {whose} of {day} took {c} that an entry dated before it would now take first, and it stays as it was booked: date the new one {day} or after"),
            Amiss::Nought => format!("{whose} would hold no {c} on {day}, and something it is worth: what is nought is worth nothing"),
        };
        say!(@of Subject::Account(a.clone()), "I-E5", "{what}");
    }

    // 3.3 Bills.
    let mut documented: BTreeMap<EntryId, String> = BTreeMap::new();
    let mut paths = BTreeSet::new();
    for (h, d) in &m.documents {
        if !paths.insert(d.path(h)) {
            no!("I-B1", Fault::SamePath(d.path(h)));
        }
        let whose = || Whose::Document(h.clone());
        if !hash_ok(h) {
            whose!(whose(), "I-B1", "the document's hash is not 64 lower-case hex digits, a SHA-256");
        }
        if d.name.is_empty() {
            whose!(whose(), "I-B1", "an issuer is needed");
        } else if !slug_ok(&d.name) {
            whose!(whose(), "I-B1", "the issuer {} is not lower-case letters and digits, one dash between words", super::explain::shown(&d.name));
        }
        if d.ext.is_empty() {
            whose!(whose(), "I-B1", "an extension, such as pdf, is needed");
        } else if !d.ext.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
            whose!(whose(), "I-B1", "the extension {} is not lower-case letters and digits", super::explain::shown(&d.ext));
        }
        if let Some(of) = d.invoice() {
            let kind = m.entry(of).map(|e| &e.kind);
            let fits = match (&d.of, kind) {
                (Some(Of::External(_)), Some(Kind::Debt(Debt::Received(Received { side: Side::ToCollect, .. })))) => true,
                (Some(Of::Reversal(_)), Some(Kind::Reversal { of: r, .. })) => m.entry(*r).is_some_and(|e| e.kind.elsewhere().is_some()),
                _ => false,
            };
            if !fits {
                whose!(whose(), "I-B1", "{} is not an external invoice or its reversal, whose PDF it is said to be", name(m, of));
            } else if m.entries[of - 1].date != d.date {
                whose!(whose(), "I-B1", "{} is dated {}; its PDF cannot be dated {}", name(m, of), m.entries[of - 1].date, d.date);
            } else if d.name != number_name(kind.and_then(Kind::printed).unwrap_or("credit note")) {
                whose!(whose(), "I-B1", "the PDF of {} is named after the number it prints", name(m, of));
            }
            if let Some(first) = documented.insert(of, d.path(h)) {
                no!("I-B1", Fault::TwoDocuments(of, first));
            }
        }
        if let Some(of) = d.entry() {
            match m.entry(of) {
                Some(Entry { date, .. }) if m.takes_document(of) && *date < d.date => whose!(whose(), "I-B1", "{} is dated {date}; its document cannot be dated later, {}", name(m, of), d.date),
                Some(_) if m.takes_document(of) => {}
                None => whose!(whose(), "I-B1", "it is filed for entry {of}, which is not in the books"),
                _ => whose!(whose(), "I-B1", "{} is neither a bill, an entry booked by hand, nor a credit, which alone take a document", name(m, of)),
            }
            if let Some(first) = documented.insert(of, d.path(h)) {
                no!("I-B1", Fault::TwoDocuments(of, first));
            }
        }
    }
    for (i, e) in m.entries.iter().enumerate() {
        if let Kind::Debt(Debt::Received(more @ Received { side: Side::ToPay, .. })) = &e.kind {
            let n = &more.number;
            if !text_ok(n) || n.trim() != n || n.contains(',') {
                // Without every character the rule refuses, not the
                // control characters alone: a suggestion that is refused
                // again is none. Where nothing is left, none is made.
                let fit: String = n.chars().filter(|c| !hidden(*c) && !matches!(c, ',' | ' ')).collect();
                let such = if fit.is_empty() { String::new() } else { format!(", such as {fit}") };
                whose!(Whose::Entry(i + 1), "I-B3", "the supplier's number {} holds a comma or a hidden character, where hledger would end it: write it without{such}", super::explain::shown(n));
            }
            if let Some(d) = more.due.filter(|d| *d < e.date) {
                whose!(Whose::Entry(i + 1), "I-B3", "it would be due on {d}, before its own date, {}", e.date);
            }
        }
        if e.kind.owed(Side::ToPay) && m.debt(i + 1).is_none() {
            no!("I-B2", Fault::NotOneLiability(i + 1));
        }
    }

    // 3.4 Invoices.
    let mut last: BTreeMap<i16, EntryId> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        match &e.kind {
            Kind::Debt(Debt::Issued { content: c, pdf, made }) => {
                let (vat, total) = (made.vat, made.total);
                let charged = matches!(c.vat, InvoiceVat::Charged { .. });
                let texts = c.lines.iter().map(|l| l.description.as_str()).chain([c.reference.as_str()]).chain(c.pay_to.iter().flat_map(|p| p.lines.iter().chain([&p.label]).map(String::as_str)));
                let (customer, reason) = (c.customer.lines().next().unwrap_or_default().trim(), match &c.vat { InvoiceVat::Exempt { reason } => reason.trim(), _ => "-" });
                let nought = c.home.is_some() && !total.is_zero() && (made.home_net + made.home_vat).is_zero();
                // The first thing wrong, and what of it is asked for.
                let wrong = match () {
                    _ if c.lines.is_empty() => Some(("an invoice needs a line".into(), Subject::None)),
                    _ if c.lines.iter().any(|l| l.description.trim().is_empty()) => Some(("a line needs a description".into(), Subject::None)),
                    _ if total <= Decimal::ZERO => Some((format!("the lines come to {}, and an invoice comes to more than nought: what is taken back of one is a credit note", super::explain::amount(m, total, &c.commodity)), Subject::None)),
                    _ if c.due < e.date => Some(("the invoice would be due before its date".into(), Subject::None)),
                    _ if c.period.is_some_and(|p| p.to < p.from) => Some(("the period it is for ends before it begins".into(), Subject::None)),
                    _ if !text_ok(reason) => Some(("what the invoice says of VAT holds a hidden character".into(), Subject::None)),
                    _ if c.home.as_ref().is_some_and(|h| h.price.quantity <= Decimal::ZERO || h.price.commodity == c.commodity) => Some(("it converts at a price not above nought, or in its own commodity".into(), Subject::None)),
                    // As kept: nothing is worked out again, and compared.
                    _ if made.net + vat != total || made.amounts.len() != c.lines.len() => Some(("the total kept is not its net and its VAT, or its lines have not each an amount".into(), Subject::None)),
                    _ if nought => Some(("it comes to nought in the company's currency, at its price".into(), Subject::None)),
                    _ if class(&c.accounts.income) != "Income" => Some((format!("{} is not an income account, as what an invoice earns is booked to", c.accounts.income), Subject::None)),
                    _ if class(&c.accounts.receivable) != "Assets" || c.accounts.output.is_some() != charged => Some(("what is owed is booked to an asset, and VAT to an account only where it is charged".into(), Subject::None)),
                    _ if !hash_ok(pdf) => Some(("the PDF's hash is not a SHA-256".into(), Subject::None)),
                    _ if customer.is_empty() => Some(("a customer is needed".into(), m.under(id).and_then(|a| m.agreements.get(a)).map_or(Subject::Field("customer"), |a| Subject::Party(a.parties.clone())))),
                    _ if !lines_ok(&c.customer) => Some(("the customer's name or address holds a hidden character".into(), Subject::None)),
                    _ if !text_ok(&c.customer_tax_id) || !lines_ok(&c.note) || !texts.into_iter().all(text_ok) => Some(("a line, the reference, the note or the customer's tax number holds a hidden character".into(), Subject::None)),
                    _ => None,
                };
                if let Some((why, of)) = wrong {
                    no!("I-I1", Fault::Of(Whose::Entry(id), why, of));
                }
            }
            Kind::Reversal { of, paper: Some(Paper::Issued { note, pdf, .. }), .. } => {
                if !matches!(m.entry(*of), Some(Entry { kind: Kind::Debt(Debt::Issued { .. }), .. })) {
                    whose!(Whose::Entry(id), "I-I1", "{} is not an invoice", name(m, *of));
                } else if !lines_ok(note) {
                    whose!(Whose::Entry(id), "I-I1", "the note holds a hidden character");
                } else if !hash_ok(pdf) {
                    whose!(Whose::Entry(id), "I-I1", "the PDF's hash is not a SHA-256");
                }
            }
            _ => continue,
        }
        // The last of its own year: one of another year may come between.
        if let Some(l) = last.insert(e.date.year(), id).filter(|l| m.entries[l - 1].date > e.date) {
            no!("I-I2", Fault::BeforeNumbered(id, l));
        }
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
            Kind::Debt(Debt::Received(more @ Received { side: Side::ToCollect, .. })) => {
                if let Some(d) = more.due.filter(|d| *d < e.date) {
                    whose!(Whose::Entry(id), "I-I6", "it would be due on {d}, before its own date, {}", e.date);
                }
                Some(&more.number)
            }
            Kind::Reversal { of, paper: Some(Paper::Received(n)), .. } => {
                match m.entry(*of).map(|e| &e.kind) {
                    Some(Kind::Debt(Debt::Received(more @ Received { side: Side::ToCollect, .. }))) if fold(&more.number) == fold(n) => {
                        whose!(Whose::Entry(id), "I-I6", "the credit note prints the number of {}, which it reverses: it has one of its own", name(m, *of));
                    }
                    Some(Kind::Debt(Debt::Received(Received { side: Side::ToCollect, .. }))) => {}
                    _ => whose!(Whose::Entry(id), "I-I6", "{} was not written elsewhere: only an invoice written elsewhere is corrected by a credit note with a number of its own", name(m, *of)),
                }
                Some(n)
            }
            _ => None,
        };
        if let Some(n) = number {
            if n.is_empty() || !text_ok(n) || n.trim() != n || n.contains(',') {
                if n.trim().is_empty() {
                    whose!(Whose::Entry(id), "I-I6", "its number is empty: the number the invoice prints is needed");
                } else {
                    whose!(Whose::Entry(id), "I-I6", "the number {} holds a comma or a hidden character, where hledger would end it", super::explain::shown(n));
                }
            }
            if standing[id] && e.kind.elsewhere().is_some() {
                if let Some(other) = printed.insert(fold(n), id) {
                    no!("I-I6", Fault::SameNumber(id, other));
                }
            }
        }
        let taken = match &e.kind {
            Kind::Debt(Debt::Received(Received { side: Side::ToCollect, .. })) if standing[id] => m.claims(id),
            Kind::Reversal { paper: Some(Paper::Received(_)), .. } => m.claims(id),
            _ => m.number(id),
        };
        if let Some(k) = taken {
            if let Some(other) = numbers.insert(k, id) {
                no!("I-I7", Fault::Takes(id, other, k));
            }
        }
    }

    // 3.5 Payments.
    let reversed_after = |id: EntryId, of: EntryId| m.reversed_by(of, &standing).is_some_and(|r| r > id);
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        let Kind::Payment { of, .. } = e.kind else { continue };
        if !standing[id] {
            continue;
        }
        match m.debt(of) {
            Some(d) if standing[of] => {
                if !m.takes_off(id, &d).is_some_and(|q| q > Decimal::ZERO) {
                    no!("I-P1", Fault::TakesNothing(id, of));
                }
            }
            // Of the payment and what reversed the debt, the later is at
            // fault: that one by I-R3.
            _ if reversed_after(id, of) => {}
            _ => no!("I-P1", Fault::PaysNone(id, of)),
        }
    }
    // What is owed on each debt at the end of each day: never less than
    // nought. What a reversal gives back is owed again from its day on.
    let mut owed: BTreeMap<EntryId, BTreeMap<Date, Decimal>> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        let Some(of) = m.debt_of(i + 1) else { continue };
        let Some(d) = m.debt(of) else { continue };
        for p in m.postings(i + 1).iter().filter(|p| p.account == d.account && p.amount.commodity == d.owed.commodity) {
            *owed.entry(of).or_default().entry(e.date).or_default() += p.amount.quantity * d.sign;
        }
    }
    for (id, days) in owed {
        let mut left = Decimal::ZERO;
        let short = days.into_iter().find_map(|(on, q)| {
            left += q;
            (left < Decimal::ZERO).then_some((on, left))
        });
        if let Some((on, left)) = short {
            let over = standing[id] && m.debt(id).is_some_and(|d| m.paid(id, &standing) > d.owed.quantity);
            no!("I-P2", if over { Fault::Overpaid(id) } else { Fault::OverpaidOn(id, on, -left) });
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
            Kind::Payment { of, .. } => m.debt(*of),
            Kind::Reversal { .. } | Kind::Gone => continue,
            // Reversed, it moves nothing there with its reversal.
            Kind::Plain(..) if !standing[id] => continue,
            Kind::Plain(..) => None,
            // A debt.
            _ => m.debt(id),
        };
        let there: Vec<Account> = m.postings(id).into_iter().map(|p| p.account).filter(|a| on_debt(a)).collect();
        let at = |a: &Account| own.as_ref().is_some_and(|d| d.account == *a);
        // Those not its own, and its own posted to twice.
        let wrong: BTreeSet<&Account> = there.iter().filter(|a| !at(a) || there.iter().filter(|x| x == a).count() > 1).collect();
        if !wrong.is_empty() {
            no!("I-P3", Fault::OnDebts(id, wrong.into_iter().cloned().collect()));
        }
    }

    // 3.6 Reversals.
    let mut reversers: BTreeMap<EntryId, Vec<EntryId>> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        let id = i + 1;
        let target = |of| m.entry(of).map(|t| &t.kind);
        match &e.kind {
            Kind::Reversal { of, paper: None | Some(Paper::Received(_)), .. } if matches!(target(*of), Some(Kind::Debt(Debt::Issued { .. }) | Kind::Reversal { paper: Some(_), .. })) => {
                no!("I-R1", Fault::RevertsIssued(id, *of));
            }
            _ => {}
        }
        if let Some(of) = e.kind.reverses().filter(|_| standing[id]) {
            reversers.entry(of).or_default().push(id);
        }
    }
    let mut twice: BTreeSet<EntryId> = BTreeSet::new();
    for (of, by) in reversers.into_iter().filter(|(_, by)| by.len() > 1) {
        twice.insert(of);
        no!("I-R1", Fault::ReversedTwice(of, by));
    }
    // Nor twice at the end of any day: a reversal reverted stands until the
    // day it is reverted on. Only what was reversed more than once can be.
    let mut ever: BTreeMap<EntryId, Vec<EntryId>> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        if let Some(of) = e.kind.reverses() {
            ever.entry(of).or_default().push(i + 1);
        }
    }
    for (of, by) in ever.into_iter().filter(|(of, by)| by.len() > 1 && !twice.contains(of)) {
        let days: BTreeSet<Date> = by.iter().map(|r| m.entries[r - 1].date).collect();
        let first = days.into_iter().find_map(|day| {
            let on = m.standing_on(day);
            let by: Vec<EntryId> = by.iter().copied().filter(|&r| on[r]).collect();
            (by.len() > 1).then_some((day, by))
        });
        if let Some((day, by)) = first {
            no!("I-R1", Fault::ReversedTwiceOn(of, day, by));
        }
    }
    let mut named: BTreeMap<EntryId, Vec<EntryId>> = BTreeMap::new();
    for (i, e) in m.entries.iter().enumerate() {
        if let Some(of) = e.kind.names().filter(|of| standing[i + 1] && standing.get(*of) == Some(&false) && e.kind.reverses() != Some(*of) && (!matches!(e.kind, Kind::Payment { .. }) || reversed_after(i + 1, *of))) {
            named.entry(of).or_default().push(i + 1);
        }
    }
    for (of, by) in named {
        no!("I-R3", Fault::ReversedNamed(of, by));
    }

    // 3.7 Statements.
    let mut by_ref: BTreeMap<PostingRef, &(Account, Commodity, Date)> = BTreeMap::new();
    let lookup: BTreeMap<PostingRef, (Date, &Posting)> = postings.iter().map(|(r, d, p)| (*r, (*d, p))).collect();
    for (key, s) in &m.statements {
        for r in &s.clears {
            match lookup.get(r) {
                Some((d, p)) if m.same(&p.account, &key.0) && p.amount.commodity == key.1 && *d <= key.2 => {}
                _ => no!("I-S2", Fault::ClearsNone(key.clone(), *r)),
            }
            if let Some(other) = by_ref.insert(*r, key) {
                no!("I-S2", Fault::ClearedTwice([other.clone(), key.clone()], *r));
            }
        }
        // Of what it clears of its own account, in its commodity: I-S2 says the rest.
        let sum: Decimal = m.cleared_through(key).iter().filter_map(|r| lookup.get(r)).filter(|(_, p)| m.same(&p.account, &key.0) && p.amount.commodity == key.1).map(|(_, p)| p.amount.quantity).sum();
        if sum != s.balance {
            no!("I-S3", Fault::Sum(key.clone(), sum));
        }
    }

    // 4.10 Partners and agreements.
    v.extend(partners_and_agreements(m, &standing));

    // 4.11 Comments.
    for (id, c) in &m.comments {
        let whose = || Whose::Comment(*id);
        match m.entry(c.of).map(|e| &e.kind) {
            Some(Kind::Debt(_)) => {}
            Some(_) => whose!(whose(), "I-N1", "{} is neither a bill nor an invoice: a comment goes on one", name(m, c.of)),
            None => whose!(whose(), "I-N1", "{}", name(m, c.of)),
        }
        let long = c.text.chars().count();
        if c.text.trim().is_empty() {
            whose!(whose(), "I-N1", "the comment says nothing");
        } else if !lines_ok(&c.text) {
            whose!(whose(), "I-N1", "the comment holds a hidden character");
        } else if c.text.contains(COLON) {
            whose!(whose(), "I-N1", "the comment holds a {COLON}, which the journal writes for a colon: type a colon");
        } else if long > COMMENT_MAX {
            whose!(whose(), "I-N1", "the comment is {long} characters long, more than the {COMMENT_MAX} one may hold");
        }
    }

    // 3.8 Configuration.
    let c = &m.config;
    let co = &c.company;
    if co.name.trim().is_empty() {
        say!("I-C1", "the company needs a name");
    }
    for (key, t) in [("company.name", &co.name), ("company.tax_id", &co.tax_id), ("company.country", &co.country)] {
        if !text_ok(t) {
            say!("I-C1", "{key} holds a hidden character");
        }
    }
    if !lines_ok(&co.address) {
        say!("I-C1", "company.address holds a hidden character");
    }
    for (id, o) in &c.payment {
        let shown = super::explain::shown;
        let (what, field) = if let Some((field, why)) = option_problem(id, o) {
            let what = match field {
                "id" => format!("{} is not lower-case letters, digits and dashes, as a payment option's id is", shown(id)),
                // Its own kind's: a cash option's IBAN is another kind's field.
                "iban" if o.kind == PayKind::Bank && !o.iban.is_empty() => match answer::iban_read(&o.iban) {
                    answer::Iban::Ok(c) => format!("payment option {id}: the IBAN is written {c}"),
                    answer::Iban::Mistyped => format!("payment option {id}: {} is not an IBAN: its check digits do not match", shown(&o.iban)),
                    answer::Iban::Unshaped => format!("payment option {id}: {} is not an IBAN, such as CH93 0076 2011 6238 5295 7", shown(&o.iban)),
                },
                "bic" if o.kind == PayKind::Bank => match answer::bic(&o.bic) {
                    Ok(c) => format!("payment option {id}: the BIC is written {c}"),
                    Err(_) => format!("payment option {id}: {} is not a BIC, such as POFICHBEXXX", shown(&o.bic)),
                },
                _ => format!("payment option {id}: {why}"),
            };
            (what, field)
        } else if let Some((other, field)) = option_twin(&c.payment, id) {
            (format!("payment option {id}: {} is {}'s already: an option says once where money goes", if field == "iban" { "the IBAN" } else { "the wallet" }, shown(other)), field)
        } else {
            continue;
        };
        say!(@of Subject::Option(id.clone(), field), "I-C2", "{what}");
    }
    let mut kinds: Vec<(String, &Account, &str, &str)> = vec![("invoice.receivable".into(), &c.invoice.receivable, "Assets", "an asset"), ("invoice.income".into(), &c.invoice.income, "Income", "an income account")];
    kinds.extend(c.bill.payable.iter().map(|a| ("bill.payable".into(), a, "Liabilities", "a liability")));
    // The payable owes per commodity under it: it is not one of those.
    if let Some((under, cy)) = c.bill.payable.as_deref().and_then(|a| a.rsplit_once(':')).filter(|(_, cy)| m.commodities.contains_key(*cy)) {
        let name = m.now(under);
        say!("I-C3", "bill.payable names {under}:{cy}, its account in {cy}: the payable owes in an account for each commodity under it, so name {name}");
    }
    // The receivable is owed on in an account for each commodity, too.
    if let Some((under, cy)) = c.invoice.receivable.rsplit_once(':').filter(|(_, cy)| m.commodities.contains_key(*cy)) {
        let name = m.now(under);
        say!("I-C3", "invoice.receivable names {under}:{cy}, its account in {cy}: what customers owe is in an account for each commodity under it, so name {name}");
    }
    // VAT is booked in the company's currency, on an account of its own.
    let vat_keys: Vec<(&str, &Account)> = [("vat.input", &c.vat.input), ("vat.output", &c.vat.output)].into_iter().filter_map(|(k, a)| Some((k, a.as_ref()?))).collect();
    for (key, a) in &vat_keys {
        if let Some((under, cy)) = a.rsplit_once(':').filter(|(_, cy)| m.commodities.contains_key(*cy)) {
            say!("I-C3", "{key} names {a}, {under}'s account in {cy}: VAT is booked in {}, on an account of its own", c.company.currency);
        }
        if **a == c.invoice.income {
            say!("I-C3", "{key} names {a}, which invoice.income names too: VAT is booked on an account of its own");
        }
        if c.payment.is_empty() && **a == m.paid_from() {
            say!("I-C3", "{key} names {a}, which payments come from where no payment option names another: VAT is booked on an account of its own");
        }
    }
    kinds.extend(c.payment.iter().map(|(id, o)| (format!("payment.{id}.account"), &o.account, "Assets", "an asset")));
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
            say!(@of Subject::Vat(v.clone()), "I-C3", "{key} {}, which is the VAT account {v}, or under or above it: debts are owed on an account of their own", a.map(String::as_str).unwrap_or_default());
        }
    }
    // Nor one a debt is owed on already, a payable set before.
    let standing = m.standing();
    if let Some((v, a)) = (1..=m.entries.len()).filter(|&d| standing[d]).filter_map(|d| m.debt(d)).find_map(|d| vats.iter().find(|v| near(&d.account, v)).map(|v| (v.clone(), d.account))) {
        say!(@of Subject::Vat(v.clone()), "I-C3", "the VAT account {v} is, or is beside, {a}, which a debt is owed on: VAT is booked on an account of its own");
    }
    // Money arrives in an option's account: not one debts are owed on or VAT
    // is booked to, now or before, which no money moves through (N4).
    let money = m.money();
    for (id, o) in c.payment.iter().filter(|(_, o)| class(&o.account) == "Assets" && !money(&o.account)) {
        if c.vat.input.as_ref() == Some(&o.account) {
            say!("I-C3", "vat.input names {}, which payment.{id}.account names too: money moves through one, and VAT is booked on an account of its own", o.account);
            continue;
        }
        say!("I-C3", "payment.{id}.account names {}, where debts are owed or VAT is booked, which no money moves through: name the account money paid so arrives in", o.account);
    }
    for (key, a, _, k) in kinds.into_iter().filter(|(_, a, of, _)| class(a) != *of) {
        say!("I-C3", "{} names {}, which is not {k}", super::explain::shown(&key), super::explain::shown(a));
    }
    if c.invoice.terms_days < 0 {
        say!("I-C3", "the terms are {} days, below nought", c.invoice.terms_days);
    }
    if c.invoice.terms_days > 3650 {
        say!("I-C3", "the terms are {} days, more than ten years", c.invoice.terms_days);
    }
    if super::exchange(m, &c.invoice.income) {
        say!("I-C3", "invoice.income names {}, where abo books exchange differences itself: name the account sales are booked to", c.invoice.income);
    }
    for (key, a) in [("vat.input", &c.vat.input), ("vat.output", &c.vat.output)] {
        if let Some(a) = a.as_ref().filter(|a| super::exchange(m, a)) {
            say!("I-C3", "{key} names {a}, where abo books exchange differences itself: VAT is booked on an account of its own");
        }
    }
    v
}

/// A partner's or an agreement's id (I-T1): one or more of a-z, 0-9 and `-`.
pub fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// I-T1 to I-T5.
fn partners_and_agreements(m: &Books, standing: &[bool]) -> Vec<Broken> {
    let mut v = vec![];
    macro_rules! no {
        (@fault $code:literal, $fault:expr) => { v.push(Broken { code: $code, fault: $fault }) };
        ($code:literal, $($t:tt)*) => { no!(@fault $code, Fault::Said(format!($($t)*), Subject::None)) };
    }
    // I-T1.
    for (id, p) in &m.partners {
        if !id_ok(id) {
            // Its own letters, as an id, where it has any.
            let like = Some(crate::repo::slug(id)).filter(|s| !s.is_empty()).unwrap_or_else(|| "acme".into());
            if id.trim().is_empty() {
                no!("I-T1", "a partner's id is needed: small letters, digits and dashes, no space, such as {like}");
            } else {
                no!("I-T1", "{} is not a partner's id: an id is small letters, digits and dashes, no space, such as {like}", super::explain::shown(id));
            }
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
        let links = match &e.kind {
            Kind::Plain(_, link) => (link.partner.as_ref(), link.agreement.as_ref()),
            k => k.debt().map_or((None, None), |d| (d.partner(), d.agreement())),
        };
        let named: Option<(&'static str, &Id)> = match links {
            (Some(p), _) if !partner(p) => Some(("partner", p)),
            (_, Some(a)) if !agreement(a) => Some(("agreement", a)),
            _ => None,
        };
        if let Some((what, x)) = named {
            no!(@fault "I-T2", Fault::NamesNone(id, what, x.clone()));
        }
        // The version it was issued under is one of its agreement's.
        if let Some((v, a)) = e.kind.debt().and_then(|d| Some((d.version()?, d.agreement()))) {
            if !a.and_then(|a| m.agreements.get(a)).is_some_and(|x| (1..=x.versions.len()).contains(&v)) {
                no!("I-T2", "{} is under version {v} of its agreement, and there is no such version", name(m, id));
            }
        }
    }
    for (id, a) in &m.agreements {
        for p in a.parties.iter().filter(|p| !partner(p)) {
            if p.trim().is_empty() {
                no!("I-T2", "agreement {id} names a party left blank: a partner's id is needed");
            } else {
                no!("I-T2", "agreement {id} has party {}, and there is no such partner", super::explain::shown(p));
            }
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
                } else if let Some((k, val)) = [("due_days", t.get("due_days").filter(|d| d.trim().parse::<u32>().is_err())), ("vat_rate", t.get("vat_rate").filter(|r| r.parse::<crate::cli::arg::Rate>().is_err()))].into_iter().find_map(|(k, v)| Some((k, v?))) {
                    let what = if k == "due_days" { "a whole number of days, as 30" } else { "a rate, as 8.1" };
                    no!("I-T3", "the invoice template of version {n} of agreement {id} has {k} {}, which is not {what}", super::explain::shown(val));
                } else if let Some(d) = t.get("due_days").and_then(|d| d.trim().parse::<u32>().ok()).filter(|d| *d > 3650) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} gives {d} days to pay, more than ten years");
                } else if let Some(r) = t.get("vat_rate").and_then(|r| r.parse::<crate::cli::arg::Rate>().ok()).map(|r| r.0).filter(|r| *r < Decimal::ZERO || *r > Decimal::ONE_HUNDRED) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} has a rate of {r} percent, not 0 to 100");
                } else if let (Some(r), Some(_)) = (t.get("vat_rate").and_then(|r| r.parse::<crate::cli::arg::Rate>().ok()).map(|r| r.0).filter(|r| !r.is_zero()), t.get("vat_reason").filter(|w| !w.trim().is_empty())) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} has a rate of {}% and a VAT reason, which says why none is charged: give one of the two", r.normalize());
                } else if let Some(cy) = t.get("currency").map(|c| c.trim()).filter(|cy| !cy.is_empty() && *cy != m.config.company.currency && !m.commodities.contains_key(*cy)) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} is in {cy}, which is not declared");
                } else if let Some(i) = t.get("income").map(|i| i.trim()).filter(|i| !i.is_empty() && (class(i) != "Income" || super::exchange(m, i) || !m.accounts.contains(&m.now(i)))) {
                    no!("I-T3", "the invoice template of version {n} of agreement {id} books sales to {i}: name a declared income account of its own");
                } else if let Some(l) = t.get("items").into_iter().flat_map(|i| i.lines()).filter(|l| !l.trim().is_empty()).find(|l| {
                    // Read as `--item` reads it.
                    l.parse::<crate::cli::arg::Line>().is_err()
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
        let Some((Some(a), to)) = m.entry(id).and_then(|e| e.kind.debt()).map(|d| (d.agreement(), d.partner())) else { continue };
        let Some(ag) = m.agreements.get(a) else { continue };
        if !to.is_some_and(|p| ag.parties.contains(p)) {
            no!(@fault "I-T4", Fault::NoParty(id, a.clone(), to.cloned()));
        }
    }
    // I-T4, of an entry booked by hand: about an agreement, and a partner
    // of it, if one.
    for id in 1..=m.entries.len() {
        let Some(Kind::Plain(_, Link { partner: Some(p), agreement: Some(a) })) = m.entry(id).map(|e| &e.kind) else { continue };
        if m.agreements.get(a).is_some_and(|ag| !ag.parties.contains(p)) {
            no!(@fault "I-T4", Fault::NoParty(id, a.clone(), Some(p.clone())));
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
