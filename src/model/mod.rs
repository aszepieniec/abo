//! The books as MODEL.md defines them, executable: the state, what is derived
//! from it, its invariants (`check`), its operations (`apply`), and its one
//! text (`render`). The tests are the document's claims (§11).
//!
//! Each fact is held once. A field is an input — something said from outside
//! that nothing else determines — or a check — a number from outside that is
//! compared with what the state determines: a statement's balance, a PDF's
//! hash, a document's hash. Everything else is a function below.
//!
//! Not yet what the commands use: that is the next step.
#![allow(dead_code, unused_imports)]

pub mod answer;
pub mod change;
mod check;
mod explain;
pub mod object;
mod ops;
mod revert;
mod text;
mod worth;
#[cfg(any(test, feature = "testkit"))]
pub mod tests;

pub use answer::hidden;
pub use check::{account_canonical, account_ok, canonical_account, check, commodity_ok, rule, option_problem, Subject, Violation};
pub use explain::{name, near};
pub(crate) use explain::shown;
pub use ops::{apply, apply_in_place, bill_number_key, key_known, key_meant, shape, suffixed, suffixed_on, undo, InvoiceMore, Op, Shape, BILL_WEEK, EXCHANGE_GAINS, EXCHANGE_LOSSES, exchange};
pub use revert::resting_on;
pub use text::{render, Files, TAGS};

pub use jiff::civil::Date;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// An entry's place in `entries`, from 1.
pub type EntryId = usize;
/// SHA-256, 64 lower-case hex digits.
pub type Hash = String;
/// Segments joined by `:`, the first a class (I-A0).
pub type Account = String;
/// Accounts by a name each had before, and what each is called now.
pub type Accounts = BTreeMap<Account, Account>;
/// Three or more capital letters, or a currency's sign alone (I-K0).
pub type Commodity = String;
/// A partner's or an agreement's: a-z, 0-9 and `-` (I-T1).
pub type Id = String;

pub const CLASSES: [&str; 5] = ["Assets", "Liabilities", "Equity", "Income", "Expenses"];

#[derive(Clone, Debug, PartialEq)]
pub struct Books {
    pub config: Config,
    pub accounts: BTreeSet<Account>,
    /// Every commodity, with its places.
    pub commodities: BTreeMap<Commodity, u32>,
    /// What one unit of a commodity was worth on a date, in another.
    pub prices: BTreeMap<(Commodity, Date), Amount>,
    /// Entry `id` is `entries[id - 1]`. Only appended; undo removes the last.
    /// Shared between a state and the next, which copies no entry of it:
    /// replay applies thousands of operations in turn (MODEL.md §5.4).
    pub entries: Vec<std::sync::Arc<Entry>>,
    /// One per account, commodity and date.
    pub statements: BTreeMap<(Account, Commodity, Date), Statement>,
    /// Bills' and agreements' documents, by their hash.
    pub documents: BTreeMap<Hash, Document>,
    /// Whom invoices go to and bills come from (MODEL.md §2.9).
    pub partners: BTreeMap<Id, Partner>,
    /// Contracts with partners, in versions (§2.9).
    pub agreements: BTreeMap<Id, Agreement>,
    /// What people said of bills and invoices, by the comment's id (§2.10).
    pub comments: BTreeMap<usize, Comment>,
    /// Each account that entries or statements name, called otherwise since:
    /// the day, the name before and the name after, in the order made
    /// (§5.1). An entry keeps the name it was booked under; `postings` gives
    /// it as it is called now.
    pub renamed: Vec<Renamed>,
    /// The lots of what is held and owed in other commodities than the
    /// company's: what the entries took and put (§2.3).
    pub holdings: std::sync::Arc<worth::Holdings>,
}

/// What someone said of a bill or an invoice: written under its entry,
/// with who said it and when (MODEL.md §2.10). It moves nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Comment {
    /// The bill or invoice it is on.
    pub of: EntryId,
    /// Lines, not empty.
    pub text: String,
    /// The author of the commit `comment` made; none where the journal
    /// does not say it.
    pub by: Option<Writer>,
}

/// Who wrote a comment, and when: the author of the commit `comment`
/// made, as git took it, and that commit's author date.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Writer {
    pub name: String,
    pub email: String,
    /// The gateway's name for them, where it gave one.
    pub user: Option<String>,
    /// Seconds since 1970-01-01 UTC.
    pub time: i64,
    /// The offset from UTC as git writes it: +0200.
    pub tz: String,
}

impl Writer {
    /// The date as written after `; at:`, as git's `%ai` writes it:
    /// `2026-12-13 10:00:00 +0100`.
    pub fn at(&self) -> String {
        let offset = jiff::fmt::strtime::parse("%z", &self.tz).ok().and_then(|t| t.offset()).unwrap_or(jiff::tz::Offset::UTC);
        jiff::Timestamp::from_second(self.time).map_or_else(|_| String::new(), |t| t.to_zoned(jiff::tz::TimeZone::fixed(offset)).strftime("%Y-%m-%d %H:%M:%S %z").to_string())
    }

    /// Who and when, from what `; by:` and `; at:` say; none where they
    /// say otherwise than `at` and `Writer::by` write.
    pub fn read(by: &str, user: Option<&str>, at: &str) -> Option<Writer> {
        let (name, email) = by.strip_suffix('>')?.split_once(" <")?;
        let t = jiff::fmt::strtime::parse("%Y-%m-%d %H:%M:%S %z", at).ok()?;
        let o = t.offset()?.seconds();
        let tz = format!("{}{:02}{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 3600, o.abs() % 3600 / 60);
        let w = Writer { name: name.into(), email: email.into(), user: user.map(String::from), time: t.to_timestamp().ok()?.as_second(), tz };
        (w.at() == at && w.by() == by && w.unwritable().is_none()).then_some(w)
    }

    /// What of theirs no line of the log can hold, if anything: a tab,
    /// which ends a field, or a newline, which ends the line (MODEL §5.4).
    pub fn unwritable(&self) -> Option<&str> {
        let bad = |t: &str| t.contains(['\t', '\n', '\r']);
        [&self.name, &self.email].into_iter().chain(&self.user).map(String::as_str).find(|t| bad(t))
    }

    /// As written after `; by:`: `Name <email>`.
    pub fn by(&self) -> String {
        format!("{} <{}>", self.name, self.email)
    }
}

/// What a comment's text holds in the journal for a colon, which hledger
/// would read, after a word, as a tag: U+A789, a letter that looks like one.
pub const COLON: char = '\u{A789}';

/// The most characters a comment holds: its command goes into its commit's
/// message, which git takes as one argument.
pub const COMMENT_MAX: usize = 10_000;

/// Someone the company invoices or is billed by, pays or is paid by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Partner {
    /// Their name, then their address, if given, as an invoice prints them.
    pub lines: String,
    /// As an invoice prints it; empty where none is given.
    pub tax_id: String,
    /// One the company employs.
    pub employee: bool,
    /// One who holds shares in the company.
    pub shareholder: bool,
}

/// A contract between the company and one or more partners.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Agreement {
    /// The partners party to it, as given.
    pub parties: Vec<Id>,
    pub status: AgreementStatus,
    /// In the order added; never changed. Version n is `versions[n - 1]`.
    pub versions: Vec<Version>,
}

/// What became of an agreement. Called Status in MODEL.md; a debt's
/// `Status` has the name here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AgreementStatus {
    Active,
    /// Its last day.
    Terminated { on: Date },
    /// Replaced by another, which holds what it agreed from the day after.
    Subsumed { by: Id, on: Date },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Version {
    /// When it takes effect: any day.
    pub from: Date,
    /// The agreement's last day, if it ends.
    pub until: Option<Date>,
    /// What an invoice issued under it starts from: the invoice form's
    /// fields, by their names (`INVOICE_FIELDS`); none blank. None: nothing
    /// to start from.
    pub template: Option<BTreeMap<String, String>>,
}

/// A template's fields, by the invoice form's names.
pub const INVOICE_FIELDS: [&str; 8] = ["items", "reference", "note", "currency", "vat_rate", "vat_reason", "income", "due_days"];

/// Both days included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Period {
    pub from: Date,
    pub to: Date,
}


/// What a document is the document of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Of {
    /// A bill, or an entry booked by hand: a receipt, a trade's record.
    Entry(EntryId),
    /// An external invoice: its PDF as sent.
    External(EntryId),
    /// The reversal of an external invoice: its credit note's PDF as sent.
    Reversal(EntryId),
    /// An agreement, and the place of the version it is of, from 1.
    Version(Id, usize),
}


#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amount {
    #[serde(serialize_with = "short")]
    pub quantity: Decimal,
    pub commodity: Commodity,
}

/// An account given another name, on a day (§5.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Renamed {
    pub on: Date,
    pub from: Account,
    pub to: Account,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Entry {
    pub date: Date,
    pub description: String,
    pub kind: Kind,
    /// Of its postings to what is held or owed in another commodity, by
    /// their places, the lots each took and put: not of one that put in all
    /// of itself on its day, and took none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lots: BTreeMap<usize, worth::Settled>,
    /// The places of its postings of VAT: to a VAT account of the settings
    /// it was booked under, or taking back such a posting (§2.3).
    pub vat: BTreeSet<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "PostingText", try_from = "PostingText")]
pub struct Posting {
    pub account: Account,
    pub amount: Amount,
    /// Of an amount in another commodity than the company's, what it is
    /// worth in the company's, settled when it is booked (§2.3); in an
    /// operation, what was typed: what the whole of it was exchanged for.
    pub cost: Option<Amount>,
}

/// A posting as the log writes it: its amounts as `12.5 EUR`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PostingText {
    account: Account,
    amount: String,
    worth: Option<String>,
}

impl From<Posting> for PostingText {
    fn from(p: Posting) -> Self {
        let text = |a: &Amount| format!("{} {}", a.quantity.normalize(), a.commodity);
        PostingText { amount: text(&p.amount), worth: p.cost.as_ref().map(text), account: p.account }
    }
}

impl TryFrom<PostingText> for Posting {
    type Error = String;

    fn try_from(t: PostingText) -> Result<Self, String> {
        let read = |s: &str| {
            let (q, c) = s.split_once(' ')?;
            Some(Amount { quantity: Decimal::from_str_exact(q).ok()?, commodity: c.into() })
        };
        let read = |s: &String| read(s).ok_or_else(|| format!("{s} is not an amount"));
        Ok(Posting { amount: read(&t.amount)?, cost: t.worth.as_ref().map(read).transpose()?, account: t.account })
    }
}

/// What an entry is. Only the kinds a person writes the postings of hold
/// them; the others' postings follow from what they hold (`Books::postings`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Kind {
    /// Booked by hand: anything that balances. Whom and what it is about,
    /// if said.
    Plain(Vec<Posting>, Link),
    /// What is owed: a bill, or an invoice, whoever wrote it.
    Debt(Debt),
    /// Takes something off debt `of`.
    /// `credit`: a price reduced, its VAT taken back with it (N3).
    Payment { of: EntryId, postings: Vec<Posting>, credit: bool },
    /// The opposite of `of`; with its paper, where it is a credit note.
    Reversal { of: EntryId, postings: Vec<Posting>, paper: Option<Paper> },
    /// An id given and taken back by undo: no entry, and no other entry
    /// ever has it (MODEL.md §2.3).
    Gone,
}

/// Something owed (MODEL.md §2.4). What is asked of a debt is asked of all:
/// its side, its day, whose it is. Who wrote it decides what abo guarantees
/// of its number and its PDF, and nothing else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Debt {
    /// Written by abo: an invoice, its PDF's hash (a check), and what abo
    /// worked out as it issued it.
    Issued { content: Box<Content>, pdf: Hash, made: Box<Made> },
    /// Written elsewhere, and booked as it says: a supplier's bill, or an
    /// invoice of the company's that abo did not issue.
    Received(Received),
}

/// What abo worked out of an invoice as it issued it, and printed and booked
/// (§2.4): kept, and worked out by nothing that reads it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Made {
    /// `2026-0001`.
    pub number: String,
    /// Of the agreement it is under, the version in force on the day it is
    /// for, from 1; none where none was.
    pub version: Option<usize>,
    /// What each line comes to, in the order of the lines.
    #[serde(serialize_with = "shorts")]
    pub amounts: Vec<Decimal>,
    #[serde(serialize_with = "short")]
    pub net: Decimal,
    #[serde(serialize_with = "short")]
    pub vat: Decimal,
    #[serde(serialize_with = "short")]
    pub total: Decimal,
    /// The net and the VAT in the company's currency.
    #[serde(serialize_with = "short")]
    pub home_net: Decimal,
    #[serde(serialize_with = "short")]
    pub home_vat: Decimal,
    pub postings: Vec<Posting>,
}

/// Who owes a debt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Side {
    /// The company.
    ToPay,
    /// A customer.
    ToCollect,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Received {
    pub side: Side,
    pub postings: Vec<Posting>,
    /// As printed: one line, trimmed, nothing hidden, no comma. Empty on a
    /// bill that gives none.
    pub number: String,
    /// On or after its own date.
    pub due: Option<Date>,
    pub partner: Option<Id>,
    pub agreement: Option<Id>,
    /// Of that agreement, the version in force on its date when it was
    /// booked, from 1; none where none was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<usize>,
}

/// The credit note a reversal is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Paper {
    /// Issued by abo: its number, what it says, and its PDF's hash (a check).
    Issued { number: String, note: String, pdf: Hash },
    /// Written elsewhere, by the number it prints.
    Received(String),
}

impl Debt {
    pub fn side(&self) -> Side {
        match self {
            Debt::Issued { .. } => Side::ToCollect,
            Debt::Received(r) => r.side,
        }
    }

    pub fn due(&self) -> Option<Date> {
        match self {
            Debt::Issued { content, .. } => Some(content.due),
            Debt::Received(r) => r.due,
        }
    }

    pub fn partner(&self) -> Option<&Id> {
        match self {
            Debt::Issued { content, .. } => content.to.as_ref(),
            Debt::Received(r) => r.partner.as_ref(),
        }
    }

    pub fn agreement(&self) -> Option<&Id> {
        match self {
            Debt::Issued { content, .. } => content.agreement.as_ref(),
            Debt::Received(r) => r.agreement.as_ref(),
        }
    }

    /// The version of its agreement it was issued or booked under.
    pub fn version(&self) -> Option<usize> {
        match self {
            Debt::Issued { made, .. } => made.version,
            Debt::Received(r) => r.version,
        }
    }
}

/// What an entry booked by hand may say it is about: a partner, and an
/// agreement, each if given; with both, the partner is a party to it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Link {
    pub partner: Option<Id>,
    pub agreement: Option<Id>,
}

/// What an external invoice prints besides its postings: its number, as
/// printed; when it is due; whom it is to, and under what agreement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExternalMore {
    /// One line, trimmed, not empty, nothing hidden, no comma.
    pub number: String,
    /// On or after its own date.
    pub due: Option<Date>,
    pub partner: Option<Id>,
    pub agreement: Option<Id>,
}

/// What a bill may say besides its postings, each as the supplier gives it,
/// or nothing: the supplier's own number for it, and the day it is due.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BillMore {
    /// One line, nothing hidden; empty where none is given.
    pub number: String,
    /// On or after the bill's own date.
    pub due: Option<Date>,
    /// Who sent it.
    pub partner: Option<Id>,
}

/// What a statement says of an account in a commodity on a date: its
/// balance (a check), and the postings it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Statement {
    #[serde(serialize_with = "short")]
    pub balance: Decimal,
    pub clears: BTreeSet<PostingRef>,
}

impl From<PostingRef> for (usize, usize) {
    fn from(r: PostingRef) -> Self {
        (r.entry, r.n)
    }
}

impl From<(usize, usize)> for PostingRef {
    fn from((entry, n): (usize, usize)) -> Self {
        PostingRef { entry, n }
    }
}

/// Posting `n` of entry `entry`, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "(usize, usize)", from = "(usize, usize)")]
pub struct PostingRef {
    pub entry: EntryId,
    pub n: usize,
}

/// A supplier's bill as received, or an agreement's contract or amendment
/// as signed, kept as it came. Its path follows from these and its hash
/// (`path`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Document {
    pub date: Date,
    /// Lower-case letters, digits and dashes: the issuer, as the path says it.
    pub name: String,
    /// `pdf`, `jpg`: lower-case letters and digits.
    pub ext: String,
    /// What it is the document of; none: a bill not booked yet.
    pub of: Option<Of>,
    /// The bills it was the document of before, reverted, the latest last:
    /// one that stands again has it again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub was: Vec<EntryId>,
}

/// What an invoice says. What follows from it is in `Made`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Content {
    /// The partner it is issued to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Id>,
    /// The agreement it is issued under; then `to` is one of its parties.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreement: Option<Id>,
    /// What it is for, when it is for a period: printed; under an
    /// agreement, its first day picks the version (`Books::invoice_day`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
    /// Name, then address, newlines between lines. The name is not blank.
    pub customer: String,
    /// Printed under the address, as cross-border invoices need it.
    #[serde(default)]
    pub customer_tax_id: String,
    pub commodity: Commodity,
    /// In another commodity than the company's: the price it is booked at
    /// in the company's, and its VAT stated at (I-E4).
    #[serde(default)]
    pub home: Option<Price>,
    pub lines: Vec<Line>,
    pub vat: InvoiceVat,
    pub due: Date,
    pub pay_to: Vec<PayOut>,
    pub reference: String,
    pub note: String,
    /// The accounts its entry posts to, as configured when it was issued.
    pub accounts: InvoiceAccounts,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub description: String,
    #[serde(serialize_with = "short")]
    pub quantity: Decimal,
    #[serde(serialize_with = "short")]
    pub unit_price: Decimal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InvoiceVat {
    /// Issued while not VAT registered: it says nothing of VAT.
    NotRegistered,
    /// Registered, charging none, and why.
    Exempt { reason: String },
    /// Charged at `rate` percent.
    Charged {
        #[serde(serialize_with = "short")]
        rate: Decimal,
    },
}

/// One unit of the invoice's commodity was worth `price` on `date`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub date: Date,
    pub price: Amount,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvoiceAccounts {
    pub receivable: Account,
    pub income: Account,
    /// Output VAT, when the VAT charged is booked apart from income.
    pub output: Option<Account>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PayOut {
    pub label: String,
    pub lines: Vec<String>,
}

/// Whether `t` is its type's default: a key added to abo.toml after its
/// first format is written only when not (MODEL.md §7.5).
fn is_default<T: Default + PartialEq>(t: &T) -> bool {
    *t == T::default()
}

/// abo.toml.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub company: Company,
    #[serde(default, skip_serializing_if = "is_default")]
    pub vat: Vat,
    pub invoice: InvoiceCfg,
    #[serde(default, skip_serializing_if = "is_default")]
    pub bill: BillCfg,
    #[serde(default)]
    pub payment: BTreeMap<String, PayOption>,
}

/// `[bill]`: added after the first format, so written only when set.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BillCfg {
    /// Where a bill paid when it came is owed (`Books::payable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payable: Option<Account>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Company {
    pub name: String,
    pub currency: Commodity,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub tax_id: String,
    #[serde(default)]
    pub country: String,
    pub closed_through: Option<Date>,
    /// What a commodity exchanged back cost, of what was taken in at
    /// different costs: the gain realised is what it fetched less that.
    /// Added after the first format: written only when not its default
    /// (MODEL.md §7.5).
    #[serde(default, skip_serializing_if = "is_default")]
    pub cost_method: CostMethod,
}

/// Of a commodity taken in at different costs, which is given out first:
/// the earliest, `fifo`; or a part of all of it, at their average cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CostMethod {
    #[default]
    Fifo,
    Average,
}

/// `[vat]`: where VAT given is booked, what an invoice charges to
/// `output`, what a bill's total holds to `input`. abo works out no VAT of
/// its own and judges none: the rate an invoice charges is given each time,
/// and a bill's VAT is typed (MODEL.md §2.6).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "VatRead")]
pub struct Vat {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Account>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Account>,
}

/// `[vat]` as any abo wrote it: before 2026-12-22 with a method, `none`,
/// `flat` with a rate and the account VAT charged was owed on, or
/// `effective`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VatRead {
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    rate: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    account: Option<Account>,
    #[serde(default)]
    input: Option<Account>,
    #[serde(default)]
    output: Option<Account>,
}

impl From<VatRead> for Vat {
    fn from(v: VatRead) -> Vat {
        // What a VAT method once said is no longer held: VAT is as given.
        let _ = (v.method, v.rate);
        Vat { input: v.input, output: v.output.or(v.account) }
    }
}

/// A key abo wrote once and reads no more.
fn ignored<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(drop)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvoiceCfg {
    pub receivable: Account,
    pub income: Account,
    pub terms_days: i64,
    /// The rate invoices charged unless given another, before 2026-12-22.
    #[serde(default, rename = "vat_rate", deserialize_with = "ignored", skip_serializing)]
    pub old_rate: (),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PayKind {
    #[default]
    Bank,
    Cash,
    Crypto,
}

/// A payment option; its id is its key in `Config::payment`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PayOption {
    pub kind: PayKind,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub holder: String,
    #[serde(default)]
    pub iban: String,
    #[serde(default)]
    pub bic: String,
    #[serde(default)]
    pub network: String,
    #[serde(default)]
    pub address: String,
    /// The bank's name and address, newlines between lines.
    #[serde(default)]
    pub bank: String,
    #[serde(default)]
    pub details: String,
    /// Where money paid this way arrives.
    pub account: Account,
}

/// What an edit gives an option: each field given, or not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptionChange {
    pub kind: Option<PayKind>,
    pub label: Option<String>,
    pub holder: Option<String>,
    pub iban: Option<String>,
    pub bic: Option<String>,
    pub bank: Option<String>,
    pub network: Option<String>,
    pub address: Option<String>,
    pub details: Option<String>,
    pub account: Option<String>,
}

impl OptionChange {
    /// Every field of `o`: the change that makes an option it.
    pub fn all(o: &PayOption) -> OptionChange {
        let s = |v: &String| Some(v.clone());
        OptionChange {
            kind: Some(o.kind),
            label: s(&o.label),
            holder: s(&o.holder),
            iban: s(&o.iban),
            bic: s(&o.bic),
            bank: s(&o.bank),
            network: s(&o.network),
            address: s(&o.address),
            details: s(&o.details),
            account: s(&o.account),
        }
    }
}

impl PayKind {
    /// Where money paid this way arrives, unless said.
    pub fn account(self) -> &'static str {
        match self {
            PayKind::Bank => "Assets:Bank",
            PayKind::Cash => "Assets:Cash",
            PayKind::Crypto => "Assets:Crypto",
        }
    }
}

impl PayOption {
    /// An option of `kind`, its money arriving where that kind's does.
    pub fn new(kind: PayKind) -> PayOption {
        PayOption { kind, account: kind.account().into(), ..Default::default() }
    }

    /// `self` with what `c` gives put over it. Another kind starts with
    /// only what every kind has: name, further lines, account; a name or an
    /// account that was the old kind's default becomes the new one's.
    pub fn changed(self, c: OptionChange) -> PayOption {
        let mut o = match c.kind {
            Some(kind) if kind != self.kind => PayOption {
                kind,
                label: if self.label == (PayOption { kind: self.kind, network: self.network.clone(), ..Default::default() }).printed().label { String::new() } else { self.label },
                details: self.details,
                account: if self.account == self.kind.account() { kind.account().to_string() } else { self.account },
                ..Default::default()
            },
            _ => self,
        };
        // A label the old network's own, a crypto option's default, follows
        // the network, unless a label is given.
        if c.label.is_none() && o.kind == PayKind::Crypto && c.network.as_ref().is_some_and(|n| *n != o.network) && o.label == o.network {
            o.label = String::new();
        }
        let given = [
            (c.label, &mut o.label),
            (c.holder, &mut o.holder),
            (c.iban, &mut o.iban),
            (c.bic, &mut o.bic),
            (c.bank, &mut o.bank),
            (c.network, &mut o.network),
            (c.address, &mut o.address),
            (c.details, &mut o.details),
            (c.account, &mut o.account),
        ];
        for (v, field) in given {
            if let Some(v) = v {
                *field = v;
            }
        }
        o
    }

    /// As abo.toml keeps it: trimmed, an IBAN in groups of four, a BIC in
    /// capitals, lines without blank ones; what is not an IBAN or a BIC is
    /// left for I-C2 to refuse.
    pub fn canonical(self) -> PayOption {
        let one = |s: &str| s.trim().to_string();
        let lines = |s: &str| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        let iban = if self.iban.trim().is_empty() { String::new() } else { answer::iban(&self.iban).unwrap_or_else(|_| one(&self.iban)) };
        let bic = if self.bic.trim().is_empty() { String::new() } else { answer::bic(&self.bic).unwrap_or_else(|_| one(&self.bic)) };
        PayOption {
            kind: self.kind,
            label: one(&self.label),
            holder: one(&self.holder),
            iban,
            bic,
            network: one(&self.network),
            address: one(&self.address),
            bank: lines(&self.bank),
            details: lines(&self.details),
            account: one(&self.account),
        }
    }

    /// What an invoice prints of it: its label, the kind's when it has none,
    /// and a line each for what it says.
    pub fn printed(&self) -> PayOut {
        let label = match (self.label.is_empty(), self.kind) {
            (false, _) => self.label.clone(),
            (true, PayKind::Bank) => "Bank transfer".into(),
            (true, PayKind::Cash) => "Cash".into(),
            (true, PayKind::Crypto) => self.network.clone(),
        };
        let named = |n: &str, v: &str| (!v.is_empty()).then(|| format!("{n}: {v}"));
        let lines = [named("Account holder", &self.holder), named("IBAN", &self.iban), named("BIC", &self.bic)]
            .into_iter()
            .flatten()
            .chain(self.bank.lines().map(String::from))
            .chain([named("Network", &self.network), named("Address", &self.address)].into_iter().flatten())
            .chain(self.details.lines().map(String::from))
            .collect();
        PayOut { label, lines }
    }
}

/// A debt's account, what it owes there, and the sign of its own posting
/// there: +1 for an invoice's receivable, -1 for a bill's liability.
/// What a debt has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    PartPaid,
    Settled,
    /// Nothing open, and some of it written off rather than paid.
    WrittenOff,
    /// Nothing open, and nothing paid: all of it credited.
    Credited,
    Cancelled,
}

impl Status {
    /// As a list says it, and the JSON.
    pub fn word(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::PartPaid => "part paid",
            Status::Settled => "settled",
            Status::WrittenOff => "written off",
            Status::Credited => "credited",
            Status::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Owed {
    pub account: Account,
    pub owed: Amount,
    pub sign: Decimal,
}

/// A bill paid when it came, written as one entry: what it is booked as,
/// a bill and its payment (`Books::paid_at_once`).
#[derive(Clone, Debug, PartialEq)]
pub struct PaidAtOnce {
    /// The bill's postings: the money account's taken off, the liability
    /// credited with all it owes.
    pub postings: Vec<Posting>,
    /// The money account it was paid from.
    pub from: Account,
    /// What the payment takes off the debt, in the debt's commodity.
    pub amount: Decimal,
    /// What was paid, when in another commodity than the debt's.
    pub cost: Option<Amount>,
    /// Paid from more than one account, in the debt's commodity: the other
    /// payments, each account's and what it took off.
    pub also: Vec<(Account, Decimal)>,
}

/// The country codes of ISO 3166, and the two the EU's VAT numbers use
/// besides: EL for Greece, XI for Northern Ireland.
const COUNTRIES: [&str; 251] = ["AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ", "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS", "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN", "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM", "DO", "DZ", "EC", "EE", "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF", "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM", "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM", "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK", "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA", "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG", "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW", "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS", "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO", "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI", "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW", "EL", "XI"];

/// A date written `yyyy-mm-dd`, and no other way: not `20260930`, not with
/// a time or a zone, which jiff's own parser takes.
pub fn ymd(s: &str) -> Option<Date> {
    let b = s.as_bytes();
    let form = b.len() == 10 && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() });
    form.then(|| s.parse().ok()).flatten()
}

#[test]
fn dates_are_written_yyyy_mm_dd() {
    assert_eq!(ymd("2026-09-30"), Some(jiff::civil::date(2026, 9, 30)));
    for s in ["20260930", "2026-9-30", "2026-09-3", "2026-09-30T12:00", "2026-09-30 12:00", "+002026-09-30", "2026-09-30[UTC]", "2026-02-30", " 2026-09-30", "30.09.2026"] {
        assert_eq!(ymd(s), None, "{s}");
    }
}

/// The country a tax number names, as an EU VAT number does: a country's
/// code, then a digit — `IE` of `IE6388047V` — or Austria's `ATU` and
/// Switzerland's `CHE`. None for a number that names none: `TAX-123`.
pub fn country(tax_id: &str) -> Option<&str> {
    let t = tax_id.trim();
    let two = t.get(..2)?;
    let next = t[2..].chars().next()?;
    let marked = next.is_ascii_digit() || (two, next) == ("AT", 'U') || (two, next) == ("CH", 'E');
    (COUNTRIES.contains(&two) && marked).then_some(two)
}

pub fn class(a: &str) -> &str {
    a.split(':').next().unwrap_or("")
}

/// A number in its shortest form, `8.1` for `8.10`, so that one number is
/// one text.
pub(crate) fn short<S: serde::Serializer>(d: &Decimal, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(&d.normalize())
}

/// Numbers, each so.
fn shorts<S: serde::Serializer>(v: &[Decimal], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(v.iter().map(|d| d.normalize().to_string()))
}

/// Commercial rounding: half away from nought.
pub fn round(d: Decimal, places: u32) -> Decimal {
    d.round_dp_with_strategy(places, RoundingStrategy::MidpointAwayFromZero)
}

/// `q` at `price` each: what abo works out of an amount and a price, to the
/// 8 places a figure has at most (I-K1). abo multiplies the two nowhere else.
pub fn times(q: Decimal, price: Decimal) -> Option<Decimal> {
    q.checked_mul(price).map(|k| round(k, 8))
}

/// `q` written to `places` at least, every digit it has kept: padded,
/// never rounded (I-K1).
pub fn padded(q: Decimal, places: u32) -> Decimal {
    let mut q = if q.is_zero() { Decimal::ZERO } else { q.normalize() };
    if q.scale() < places {
        q.rescale(places);
    }
    q
}

/// `q` as people read it: rounded to `places` and written to them, its
/// thousands set apart by an apostrophe in CHF, as the Swiss write it, and
/// otherwise by `space` — a page passes one that does not break. Never a
/// comma or a point, which mean the decimal mark somewhere.
pub fn grouped(q: Decimal, places: u32, commodity: &str, space: &str) -> String {
    let mut q = round(q, places);
    q.rescale(places);
    let text = q.abs().to_string();
    let (whole, part) = text.split_once('.').map_or((text.as_str(), None), |(w, p)| (w, Some(p)));
    let apart = if commodity == "CHF" { "'" } else { space };
    let mut out = String::from(if q.is_sign_negative() && !q.is_zero() { "-" } else { "" });
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push_str(apart);
        }
        out.push(c);
    }
    if let Some(p) = part {
        out = format!("{out}.{p}");
    }
    out
}

#[test]
fn thousands_are_set_apart_by_an_apostrophe_in_chf_and_a_space_else() {
    let d = |s: &str| s.parse::<Decimal>().unwrap();
    assert_eq!(grouped(d("1234567.891"), 2, "CHF", " "), "1'234'567.89");
    assert_eq!(grouped(d("-1234567.5"), 2, "EUR", " "), "-1 234 567.50");
    assert_eq!(grouped(d("999"), 0, "EUR", " "), "999");
    assert_eq!(grouped(d("-0.001"), 2, "EUR", " "), "0.00");
    assert_eq!(grouped(d("0.12345678"), 8, "BTC", " "), "0.12345678");
}

impl Posting {
    pub fn new(account: &str, quantity: Decimal, commodity: &str) -> Posting {
        Posting { account: account.into(), amount: Amount { quantity, commodity: commodity.into() }, cost: None }
    }

    /// In the company's currency: its amount in it, else its worth.
    pub fn worth(&self) -> Decimal {
        self.cost.as_ref().unwrap_or(&self.amount).quantity
    }

    pub(crate) fn negated(&self) -> Posting {
        let neg = |a: &Amount| Amount { quantity: -a.quantity, commodity: a.commodity.clone() };
        Posting { account: self.account.clone(), amount: neg(&self.amount), cost: self.cost.as_ref().map(neg) }
    }
}

impl Entry {
    /// A gap: an id given and taken back.
    pub fn gone() -> Entry {
        Entry { date: jiff::civil::date(1, 1, 1), description: String::new(), kind: Kind::Gone, lots: BTreeMap::new(), vat: BTreeSet::new() }
    }
}

impl Kind {
    /// Its postings.
    pub fn postings(&self) -> &[Posting] {
        match self {
            Kind::Plain(p, _) | Kind::Debt(Debt::Received(Received { postings: p, .. })) => p,
            Kind::Payment { postings, .. } | Kind::Reversal { postings, .. } => postings,
            Kind::Debt(Debt::Issued { made, .. }) => &made.postings,
            Kind::Gone => &[],
        }
    }

    pub(crate) fn postings_mut(&mut self) -> Option<&mut Vec<Posting>> {
        match self {
            Kind::Plain(p, _) | Kind::Debt(Debt::Received(Received { postings: p, .. })) => Some(p),
            Kind::Payment { postings, .. } | Kind::Reversal { postings, .. } => Some(postings),
            Kind::Debt(Debt::Issued { made, .. }) => Some(&mut made.postings),
            Kind::Gone => None,
        }
    }

    pub fn debt(&self) -> Option<&Debt> {
        match self {
            Kind::Debt(d) => Some(d),
            _ => None,
        }
    }

    /// Whether it is a debt, owed by `side`.
    pub fn owed(&self, side: Side) -> bool {
        self.debt().is_some_and(|d| d.side() == side)
    }

    /// What an invoice abo issued says, if it is one.
    pub fn issued(&self) -> Option<&Content> {
        match self {
            Kind::Debt(Debt::Issued { content, .. }) => Some(content),
            _ => None,
        }
    }

    /// An invoice of the company's that abo did not issue.
    pub fn elsewhere(&self) -> Option<&Received> {
        match self {
            Kind::Debt(Debt::Received(r)) if r.side == Side::ToCollect => Some(r),
            _ => None,
        }
    }

    /// The hash of the PDF abo made of it: of an invoice or a credit note.
    pub fn pdf(&self) -> Option<&Hash> {
        match self {
            Kind::Debt(Debt::Issued { pdf, .. }) | Kind::Reversal { paper: Some(Paper::Issued { pdf, .. }), .. } => Some(pdf),
            _ => None,
        }
    }

    /// The invoice a credit note abo issued cancels.
    pub fn credits(&self) -> Option<EntryId> {
        match self {
            // Abo's, or one written elsewhere: the customer has it (I-R1).
            Kind::Reversal { of, paper: Some(_), .. } => Some(*of),
            _ => None,
        }
    }

    /// The entry this one names.
    pub fn names(&self) -> Option<EntryId> {
        match self {
            Kind::Payment { of, .. } | Kind::Reversal { of, .. } => Some(*of),
            Kind::Plain(..) | Kind::Debt(_) | Kind::Gone => None,
        }
    }

    /// The entry this one reverses.
    pub fn reverses(&self) -> Option<EntryId> {
        match self {
            Kind::Reversal { of, .. } => Some(*of),
            _ => None,
        }
    }

    /// The number an invoice written elsewhere, or its credit note, prints.
    pub fn printed(&self) -> Option<&str> {
        match self {
            Kind::Reversal { paper: Some(Paper::Received(number)), .. } => Some(number),
            k => k.elsewhere().map(|r| r.number.as_str()),
        }
    }

    /// What abo worked out of an invoice it issued, if it is one.
    pub fn made(&self) -> Option<&Made> {
        match self {
            Kind::Debt(Debt::Issued { made, .. }) => Some(made),
            _ => None,
        }
    }

    /// The number abo gave an invoice or a credit note it issued.
    pub fn given(&self) -> Option<&str> {
        match self {
            Kind::Debt(Debt::Issued { made, .. }) => Some(&made.number),
            Kind::Reversal { paper: Some(Paper::Issued { number, .. }), .. } => Some(number),
            _ => None,
        }
    }

    /// Numbered in the invoices' series: what abo issued.
    pub fn numbered(&self) -> bool {
        self.pdf().is_some()
    }
}

/// The number in `year` that a printed number claims: the year, then
/// digits, with something but letters and digits between them (§2.7).
pub fn claimed(printed: &str, year: i16) -> Option<(i16, usize)> {
    let rest = printed.strip_prefix(&format!("{year:04}"))?;
    let digits = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
    (digits.len() < rest.len() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
        .filter(|n| *n > 0)
        .map(|n| (year, n))
}

/// The name an external invoice's PDF is filed under, from its number: its
/// letters and digits folded to ASCII and lower case, each run of anything
/// else one `-`, none at either end; `invoice` where nothing is left.
pub fn number_name(number: &str) -> String {
    let s = crate::repo::slug(number);
    if s.is_empty() { "invoice".into() } else { s }
}

/// An invoice's or credit note's file, by its number: `invoices/2026/
/// 2026-0001.pdf`, and its `.json` beside it.
pub fn invoice_path(number: &str, ext: &str) -> String {
    format!("invoices/{}/{number}.{ext}", number.get(..4).unwrap_or_default())
}

impl Document {
    /// `bills/2026/2026-09-21-acme-1a2b3c4d.pdf`; an agreement's,
    /// `contracts/acme-hosting/2026-01-05-acme-1a2b3c4d.pdf`.
    pub fn path(&self, sha256: &str) -> String {
        let dir = match &self.of {
            Some(Of::Version(a, _)) => format!("contracts/{a}"),
            Some(Of::External(_) | Of::Reversal(_)) => format!("invoices/{:04}", self.date.year()),
            _ => format!("bills/{:04}", self.date.year()),
        };
        format!("{dir}/{}-{}-{}.{}", self.date, self.name, sha256.chars().take(8).collect::<String>(), self.ext)
    }

    /// The entry it is the document of, if one: a bill or a plain entry.
    pub fn entry(&self) -> Option<EntryId> {
        match self.of {
            Some(Of::Entry(b)) => Some(b),
            _ => None,
        }
    }

    /// The external invoice, or its credit note, it is the document of.
    pub fn invoice(&self) -> Option<EntryId> {
        match self.of {
            Some(Of::External(id) | Of::Reversal(id)) => Some(id),
            _ => None,
        }
    }

    /// The agreement and version it is the document of, if one.
    pub fn version(&self) -> Option<(&str, usize)> {
        match &self.of {
            Some(Of::Version(a, n)) => Some((a, *n)),
            _ => None,
        }
    }
}


impl Agreement {
    /// The place, from 1, of the version in force on `day`: the last added
    /// of those whose `from` is on or before it.
    pub fn in_force(&self, day: Date) -> Option<usize> {
        self.versions.iter().rposition(|v| v.from <= day).map(|i| i + 1)
    }

    /// The day its status ends it on, if it has ended.
    pub fn ended_on(&self) -> Option<Date> {
        match &self.status {
            AgreementStatus::Active => None,
            AgreementStatus::Terminated { on } | AgreementStatus::Subsumed { on, .. } => Some(*on),
        }
    }

    /// The earlier of what its terms say of when it ends — the last
    /// version's `until` — and the day its status ended it, where either is.
    pub fn last_day(&self) -> Option<Date> {
        [self.versions.last().and_then(|v| v.until), self.ended_on()].into_iter().flatten().min()
    }

    /// The template of the version in force on `day`.
    pub fn template_on(&self, day: Date) -> Option<&BTreeMap<String, String>> {
        self.versions.get(self.in_force(day)?.checked_sub(1)?)?.template.as_ref()
    }
}

impl Books {
    pub fn new(config: Config) -> Books {
        Books {
            config,
            accounts: BTreeSet::new(),
            commodities: BTreeMap::new(),
            prices: BTreeMap::new(),
            entries: vec![],
            statements: BTreeMap::new(),
            documents: BTreeMap::new(),
            partners: BTreeMap::new(),
            agreements: BTreeMap::new(),
            comments: BTreeMap::new(),
            renamed: vec![],
            holdings: Default::default(),
        }
    }

    /// What the account `a` is called now: the name it was given last, or,
    /// of an account in a commodity, that of the one it is of. A name never
    /// changed is itself.
    pub fn now(&self, a: &str) -> Account {
        self.called(a, |a| self.renamed.iter().fold(a.to_string(), |x, r| self.step(&x, &r.from, &r.to)))
    }

    /// `x` once `from` is called `to`: an account in a commodity moves with
    /// the one it is of, a name given it by an earlier move too.
    fn step(&self, x: &str, from: &str, to: &str) -> Account {
        match x.strip_prefix(from).and_then(|c| c.strip_prefix(':')) {
            _ if x == from => to.to_string(),
            Some(c) if self.is_commodity(c) => format!("{to}:{c}"),
            _ => x.to_string(),
        }
    }

    /// What the account called `a` now was called at the end of `day`.
    pub fn name_on(&self, a: &str, day: Date) -> Account {
        self.called(a, |a| self.renamed.iter().rev().filter(|r| r.on > day).fold(a.to_string(), |x, r| self.step(&x, &r.to, &r.from)))
    }

    fn called(&self, a: &str, name: impl Fn(&str) -> Account) -> Account {
        if self.renamed.is_empty() {
            return a.to_string();
        }
        let whole = name(a);
        match a.rsplit_once(':').filter(|(_, c)| whole == a && self.is_commodity(c)) {
            Some((x, c)) => format!("{}:{c}", name(x)),
            None => whole,
        }
    }

    /// `former`, held: what a question's default of a usual name is.
    pub fn names_before(&self) -> BTreeMap<Account, Account> {
        self.former().into_iter().map(|(a, now)| (a.to_string(), now)).collect()
    }

    /// The names accounts had before and have no more, each with what it is
    /// called now, their accounts in a commodity among them: `Assets:Old:USD`
    /// of `Assets:New:USD`.
    pub fn former(&self) -> BTreeMap<Account, Account> {
        let bare: Vec<(Account, Account)> = self.renamed.iter().map(|r| (r.from.clone(), self.now(&r.from))).filter(|(a, now)| a != now).collect();
        let of = |(was, now): &(Account, Account)| {
            let in_commodity = self.accounts.iter().filter(|a| a.len() > now.len() && self.base_of(a) == now);
            in_commodity.map(|a| (format!("{was}{}", &a[now.len()..]), a.clone())).collect::<Vec<_>>()
        };
        let more: Vec<_> = bare.iter().flat_map(of).collect();
        more.into_iter().chain(bare).collect()
    }

    /// The agreement invoice `id` is issued under.
    pub fn under(&self, id: EntryId) -> Option<&Id> {
        self.entry(id)?.kind.debt()?.agreement()
    }

    /// The agreement entry `id` names: an invoice's, issued under it, or
    /// one booked by hand about it.
    pub fn agreement_of(&self, id: EntryId) -> Option<&Id> {
        match &self.entry(id)?.kind {
            Kind::Plain(_, link) => link.agreement.as_ref(),
            _ => self.under(id),
        }
    }

    /// The day invoice `id` is for: its period's first, if it has one, else
    /// its date. Under an agreement it was issued under the version in force
    /// then: November's, sent in December, under November's terms.
    pub fn invoice_day(&self, id: EntryId) -> Option<Date> {
        match &self.entry(id)?.kind {
            Kind::Debt(Debt::Issued { content, .. }) => Some(content.period.map_or(self.entries[id - 1].date, |p| p.from)),
            Kind::Debt(Debt::Received(r)) if r.side == Side::ToCollect => Some(self.entries[id - 1].date),
            _ => None,
        }
    }

    /// The standing invoices issued under agreement `a`, in the order issued.
    pub fn invoices_under(&self, a: &str, standing: &[bool]) -> Vec<EntryId> {
        (1..=self.entries.len()).filter(|&id| standing[id] && self.under(id).is_some_and(|x| x == a)).collect()
    }

    /// `partner(e)` of MODEL.md §2.7: of a bill, its partner; of an
    /// invoice, the partner its `to` names; of a credit note, a payment or a
    /// reversal, that of the entry it names.
    pub fn partner_of(&self, id: EntryId) -> Option<&Id> {
        match &self.entry(id)?.kind {
            Kind::Plain(_, link) => link.partner.as_ref(),
            k => match k.debt() {
                Some(d) => d.partner(),
                None => self.partner_of(k.names().filter(|of| *of < id)?),
            },
        }
    }

    /// The agreements partner `p` is a party to.
    pub fn agreements_of(&self, p: &str) -> Vec<&Id> {
        self.agreements.iter().filter(|(_, a)| a.parties.iter().any(|x| x == p)).map(|(id, _)| id).collect()
    }

    /// `owed_to(p, c)` and `owed_by(p, c)`: what is open on the standing
    /// bills, and on the standing invoices, whose partner is `p`, by
    /// commodity, nought left out.
    pub fn owed(&self, p: &str) -> (BTreeMap<Commodity, Decimal>, BTreeMap<Commodity, Decimal>) {
        let standing = self.standing();
        let (mut to, mut by) = (BTreeMap::new(), BTreeMap::new());
        for id in 1..=self.entries.len() {
            let (Some(debt), true) = (self.debt(id), self.partner_of(id).is_some_and(|x| x == p)) else { continue };
            let open = self.open(id, &standing);
            let side = if self.is_to_pay(id) { &mut to } else { &mut by };
            *side.entry(debt.owed.commodity).or_insert(Decimal::ZERO) += open;
        }
        to.retain(|_, q: &mut Decimal| !q.is_zero());
        by.retain(|_, q: &mut Decimal| !q.is_zero());
        (to, by)
    }

    /// The entry with this id: none for a gap, an id taken back by undo.
    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.get(id.checked_sub(1)?).map(|e| &**e).filter(|e| !matches!(e.kind, Kind::Gone))
    }

    pub fn places(&self, c: &str) -> u32 {
        self.commodities.get(c).copied().unwrap_or(0)
    }

    /// An entry's postings, each account as it is called now.
    pub fn postings(&self, id: EntryId) -> Vec<Posting> {
        self.entry(id).map(|e| e.kind.postings().iter().map(|p| self.named_now(p)).collect()).unwrap_or_default()
    }

    fn named_now(&self, p: &Posting) -> Posting {
        Posting { account: self.now(&p.account), ..p.clone() }
    }

    /// The number in its year that entry `id`, an external invoice or its
    /// credit note, claims (§2.7): its printed number read as its date's
    /// year, then digits, anything but letters and digits between them.
    /// `2026-003` and `2026/0003` claim 3 of 2026; `INV-77` none.
    pub fn claims(&self, id: EntryId) -> Option<(i16, usize)> {
        let e = self.entry(id)?;
        claimed(e.kind.printed()?, e.date.year())
    }

    /// An invoice's or credit note's number, abo's: its year, and its place
    /// in it, as it was given (§2.7).
    pub fn number(&self, id: EntryId) -> Option<(i16, usize)> {
        let (y, n) = self.entry(id)?.kind.given()?.split_once('-')?;
        Some((y.parse().ok()?, n.parse().ok()?))
    }

    /// The number an invoice or credit note goes by: abo's, or the one an
    /// external invoice or its credit note prints.
    pub fn number_text(&self, id: EntryId) -> Option<String> {
        let k = &self.entry(id)?.kind;
        k.given().or_else(|| k.printed()).map(String::from)
    }

    /// The number the next invoice or credit note of `year` takes: the
    /// lowest above nought that no entry of the year claims or has (§2.7).
    /// What one has that is issued, its entry keeps.
    pub fn next_number(&self, year: i16) -> String {
        let taken: BTreeSet<usize> = (1..=self.entries.len()).filter(|&id| self.entries[id - 1].date.year() == year).filter_map(|id| self.claims(id).or_else(|| self.number(id))).map(|(_, n)| n).collect();
        format!("{year:04}-{:04}", (1..).find(|n| !taken.contains(n)).unwrap_or_default())
    }


    /// The account an account named after a commodity is under, whose
    /// account in that commodity it is: `Assets:Bank` of `Assets:Bank:CHF`,
    /// when that is declared; any other account, itself.
    pub fn base_of<'a>(&self, a: &'a str) -> &'a str {
        match a.rsplit_once(':') {
            // A commodity declared: `Assets:Bank:ZKB`, ZKB none, is an
            // account of its own.
            // Nor one beside an account of the parent's own, `Assets:Bank:Savings`:
            // the parent is then posted to nowhere (I-A2), and this is a leaf.
            Some((x, c)) if (self.commodities.contains_key(c) || c == self.config.company.currency) && self.accounts.contains(x) && self.in_commodities_only(x) => x,
            _ => a,
        }
    }

    /// Whether every account under `x` is `x` in a commodity.
    fn in_commodities_only(&self, x: &str) -> bool {
        let from = format!("{x}:");
        self.accounts.range(from.clone()..).take_while(|b| b.starts_with(&from)).all(|b| b[from.len()..].split(':').next().is_some_and(|c| !b[from.len()..].contains(':') && (self.commodities.contains_key(c) || c == self.config.company.currency)))
    }

    /// Whether debts may be owed on `a`, or under it, per commodity: it is
    /// declared, and what is under it is named after a commodity.
    pub fn owes_per_commodity(&self, a: &str) -> bool {
        self.accounts.contains(a) && self.accounts.iter().filter(|b| b.len() > a.len() && b.starts_with(a) && b.as_bytes()[a.len()] == b':').all(|b| self.base_of(b) == a)
    }

    /// Whether `a` can be posted to: declared, and a leaf (I-A2).
    pub fn postable(&self, a: &str) -> bool {
        (self.accounts.contains(a) || self.base_of(a) != a && a.rsplit_once(':').is_some_and(|(_, c)| self.is_commodity(c))) && self.leaf(a)
    }

    /// What a statement of account `a`, in `c`, is of, said: `Assets:Bank`,
    /// or `Assets:Bank in CHF` for one of `Assets:Bank:CHF` or in another
    /// commodity than the company's.
    pub fn statement_of(&self, a: &str, c: &str) -> String {
        let base = self.base_of(a);
        // Or one with accounts in commodities under it: which is meant, said.
        let several = self.accounts.iter().any(|b| b.strip_prefix(base).is_some_and(|r| r.starts_with(':')) && self.base_of(b) == base);
        match base != a || c != self.config.company.currency || several {
            true => format!("{base} in {c}"),
            false => a.to_string(),
        }
    }

    /// Whether `c` is a commodity of the books: declared, or the company's.
    pub fn is_commodity(&self, c: &str) -> bool {
        self.commodities.contains_key(c) || c == self.config.company.currency
    }

    /// Whether every account declared under `a` is its account in a
    /// commodity, `a:C` with `C` declared: those hold what `a` would hold
    /// in `C`, so `a` is posted to all the same (I-A2).
    pub fn leaf(&self, a: &str) -> bool {
        self.accounts.iter().filter(|b| b.len() > a.len() && b.starts_with(a) && b.as_bytes()[a.len()] == b':').all(|b| self.is_commodity(&b[a.len() + 1..]))
    }

    /// One `c` in the company's currency on `d` (`price`).
    pub fn rate(&self, c: &str, d: Date) -> Option<Decimal> {
        self.price(c, d).map(|(_, r)| r)
    }

    /// One `c` in the company's currency on `d`, and the day of the oldest
    /// price it is worked out from: the latest price of each commodity in
    /// another on or before `d`, multiplied along the fewest that lead from
    /// `c` to that currency. Those declared first; where none of them do, a
    /// price of the one in the other also as the other in the one. As
    /// hledger values by `-X`, so that an entry is booked at what a report
    /// shows (MODEL.md §2.2).
    pub fn price(&self, c: &str, d: Date) -> Option<(Date, Decimal)> {
        let home = self.config.company.currency.as_str();
        if c == home {
            return Some((d, Decimal::ONE));
        }
        // ponytail: every price read at each call; keep the latest by day if books hold very many
        let mut latest: BTreeMap<(&str, &str), (Date, Decimal)> = BTreeMap::new();
        for ((of, day), p) in self.prices.iter().filter(|((_, day), _)| *day <= d) {
            latest.insert((of, &p.commodity), (*day, p.quantity));
        }
        if let Some(p) = latest.get(&(c, home)) {
            return Some(*p);
        }
        let mut edges: Vec<(&str, &str, Date, Decimal)> = latest.iter().map(|((of, to), (day, q))| (*of, *to, *day, *q)).collect();
        let declared = edges.len();
        edges.extend(latest.iter().filter(|(_, (_, q))| !q.is_zero()).map(|((of, to), (day, q))| (*to, *of, *day, Decimal::ONE / *q)));
        // Fewest first, those of one length in the order of their prices.
        let along = |edges: &[(&str, &str, Date, Decimal)]| {
            let mut seen = BTreeSet::from([c]);
            let mut ends = vec![(c, d, Decimal::ONE)];
            while !ends.is_empty() {
                let mut next = vec![];
                for (at, day, r) in ends {
                    for (_, to, of, q) in edges.iter().filter(|e| e.0 == at) {
                        let Some(r) = r.checked_mul(*q) else { continue };
                        let on = day.min(*of);
                        if *to == home {
                            return Some((on, r));
                        }
                        if seen.insert(*to) {
                            next.push((*to, on, r));
                        }
                    }
                }
                ends = next;
            }
            None
        };
        along(&edges[..declared]).or_else(|| along(&edges))
    }

    /// Of a commodity with no price in the company's currency on `d`, the
    /// one to price in it: itself, or, where it has a price that day, which
    /// there is one of, what that is in, and so on.
    pub fn unpriced_in(&self, c: &str, d: Date) -> Commodity {
        let (mut at, mut seen) = (c.to_string(), BTreeSet::new());
        while let Some(p) = self.prices.get(&(at.clone(), d)) {
            if !seen.insert(at.clone()) {
                return c.to_string();
            }
            at = p.commodity.clone();
        }
        at
    }

    /// Whether entry `id` takes a document (I-B1): a bill, an entry booked
    /// by hand, or a credit, its credit note. A credit is held as a
    /// write-off: a payment that takes what it takes off its debt to income
    /// or an expense, as no payment from money does (N4).
    pub fn takes_document(&self, id: EntryId) -> bool {
        match self.entry(id).map(|e| &e.kind) {
            Some(Kind::Plain(..) | Kind::Debt(Debt::Received(Received { side: Side::ToPay, .. }))) => true,
            Some(Kind::Payment { postings, .. }) => postings.get(1).is_some_and(|p| matches!(class(&p.account), "Income" | "Expenses")),
            _ => false,
        }
    }

    /// What `a`'s own postings hold, commodity by commodity, none nought.
    pub fn held(&self, a: &str) -> BTreeMap<Commodity, Decimal> {
        self.held_on(a, None)
    }

    /// What `a`'s own balance holds at the end of each day it moves, in
    /// order: the days on which it holds more than one commodity are those
    /// N12 refuses to bring about.
    pub fn holdings(&self, a: &str) -> Vec<(Date, BTreeSet<Commodity>)> {
        let mut ps: Vec<(Date, Posting)> = self.all_postings().into_iter().filter(|(_, _, p)| p.account == a).map(|(_, d, p)| (d, p)).collect();
        ps.sort_by_key(|(d, _)| *d);
        let mut balance: BTreeMap<Commodity, Decimal> = BTreeMap::new();
        let mut out: Vec<(Date, BTreeSet<Commodity>)> = vec![];
        for (d, p) in ps {
            *balance.entry(p.amount.commodity).or_insert(Decimal::ZERO) += p.amount.quantity;
            let now: BTreeSet<Commodity> = balance.iter().filter(|(_, q)| !q.is_zero()).map(|(c, _)| c.clone()).collect();
            match out.last_mut() {
                Some((last, held)) if *last == d => *held = now,
                _ => out.push((d, now)),
            }
        }
        out
    }

    /// `held`, of the postings dated on or before `date`, if one is given.
    pub fn held_on(&self, a: &str, date: Option<Date>) -> BTreeMap<Commodity, Decimal> {
        let mut held = BTreeMap::new();
        for (_, _, p) in self.all_postings().into_iter().filter(|(_, d, p)| p.account == a && date.is_none_or(|on| *d <= on)) {
            *held.entry(p.amount.commodity).or_insert(Decimal::ZERO) += p.amount.quantity;
        }
        held.retain(|_, q: &mut Decimal| !q.is_zero());
        held
    }

    /// The accounts sales are booked to: the configured income, and every
    /// account an invoice was booked to.
    pub fn sales_accounts(&self) -> BTreeSet<Account> {
        let mut v = BTreeSet::from([self.config.invoice.income.clone()]);
        for e in &self.entries {
            if let Kind::Debt(Debt::Issued { content, .. }) = &e.kind {
                v.insert(self.now(&content.accounts.income));
            }
        }
        v
    }

    /// The places of entry `id`'s postings of VAT, as it is booked: those of
    /// what it reverses, or takes back as a credit; else those to a VAT
    /// account the configuration names, or its account in a commodity.
    pub(crate) fn vat_places(&self, id: EntryId) -> BTreeSet<usize> {
        let vat = self.vat_accounts();
        match self.entries[id - 1].kind {
            Kind::Reversal { of, .. } => self.entries[of - 1].vat.clone(),
            // What takes it off its debt, what it goes to, then the VAT.
            Kind::Payment { credit: true, .. } => (2..self.postings(id).len()).collect(),
            _ => self.postings(id).iter().enumerate().filter(|(_, p)| vat.iter().any(|v| v.as_str() == self.base_of(&p.account))).map(|(n, _)| n).collect(),
        }
    }

    /// Entry `id`'s postings of VAT.
    pub fn vat_of(&self, id: EntryId) -> Vec<Posting> {
        self.entries[id - 1].vat.iter().filter_map(|&n| self.postings(id).get(n).cloned()).collect()
    }

    /// The VAT accounts the configuration names.
    pub fn vat_accounts(&self) -> Vec<&Account> {
        self.config.vat.input.iter().chain(&self.config.vat.output).collect()
    }

    /// The invoice template of an agreement's version, the account it names
    /// by its name now; empty for none.
    pub fn template(&self, v: &Version) -> BTreeMap<String, String> {
        let mut t = v.template.clone().unwrap_or_default();
        if let Some(a) = t.get_mut("income") {
            *a = self.now(a);
        }
        t
    }

    /// The accounts bills and invoices booked VAT to, by their names now,
    /// whichever the configuration names since.
    pub fn vat_booked(&self) -> BTreeSet<Account> {
        let ids = (1..=self.entries.len()).filter(|&id| !self.entries[id - 1].vat.is_empty() && self.entries[id - 1].kind.debt().is_some());
        ids.flat_map(|id| self.vat_of(id)).map(|p| self.base_of(&p.account).to_string()).collect()
    }

    /// Whether money moves through `a`: `money`, asked of one account.
    pub fn moves_money(&self, a: &str) -> bool {
        self.money()(a)
    }

    /// Whether money moves through an account, so that a payment may come
    /// from it or go into it (N4): an asset, and not where debts or input
    /// VAT are, or were before the configuration named another account for
    /// them, those accounts' own in a commodity (I-A3) included.
    pub fn money(&self) -> impl Fn(&str) -> bool + '_ {
        let mut not = self.vat_booked();
        not.extend(self.vat_accounts().into_iter().cloned());
        not.extend((1..=self.entries.len()).filter_map(|id| self.debt(id)).map(|d| self.base_of(&d.account).to_string()));
        move |a| self.is_money(a, &not)
    }

    fn is_money(&self, a: &str, not: &BTreeSet<Account>) -> bool {
        // The receivable, and those for a commodity under it,
        // `Assets:Receivable:USD`, or beside it, `Assets:ReceivableUSD`.
        let receivable = a.strip_prefix(self.config.invoice.receivable.as_str()).is_some_and(|c| c.is_empty() || check::commodity_ok(c.strip_prefix(':').unwrap_or(c)));
        class(a) == "Assets" && !receivable && !not.contains(self.base_of(a))
    }

    /// The classes of account debt `d` may be written off to (N4): what a
    /// customer never pays is an expense; what a supplier forgives is income,
    /// or takes back the expense it was booked to.
    pub fn written_off_to(&self, d: EntryId) -> Option<&'static [&'static str]> {
        self.written_off_as(d, false)
    }

    /// `written_off_to`, of a write-off that is a credit, `credit`, or not:
    /// a credit on an invoice reduces its price, so takes income down, or
    /// goes to an expense as any write-off of it does.
    pub fn written_off_as(&self, d: EntryId, credit: bool) -> Option<&'static [&'static str]> {
        Some(match self.entry(d)?.kind.debt()?.side() == Side::ToPay || credit {
            true => &["Income", "Expenses"],
            false => &["Expenses"],
        })
    }

    /// What a payment of debt `d` takes unless said: what is open, to its
    /// commodity's places at least.
    pub fn to_pay(&self, d: EntryId) -> Decimal {
        let open = self.open(d, &self.standing());
        self.debt(d).map_or(open, |debt| padded(open, self.places(&debt.owed.commodity)))
    }

    /// Where a debt in `commodity` is paid from, or into, by default: the
    /// first payment option's account that holds it, or is named after it,
    /// or has one under it that is; else the first option's, in
    /// `commodity`: one named after another commodity gives the account it
    /// is under, which takes `commodity` as any posting to it does (N12).
    pub fn paid_from_in(&self, commodity: &str) -> Account {
        let balances = self.balances();
        let at: Vec<Account> = self.config.payment.values().map(|o| ops::suffixed(self, &o.account, commodity)).collect();
        // One that holds it first, then one declared for it: not one a
        // payment would declare, while another option holds it.
        at.iter()
            .find(|a| balances.keys().any(|(b, c)| b == *a && c == commodity))
            .or_else(|| at.iter().find(|a| a.ends_with(&format!(":{commodity}")) && self.accounts.contains(*a)))
            .cloned()
            .unwrap_or_else(|| {
                let first = self.paid_from();
                match first.rsplit_once(':') {
                    Some((under, c)) if c != commodity && self.commodities.contains_key(c) && self.accounts.contains(under) => under.to_string(),
                    _ => first,
                }
            })
    }

    /// Where a payment comes from unless said: the first payment option's
    /// account, or the bank.
    pub fn paid_from(&self) -> Account {
        // The bank, where no option names one, as it was moved, if it was.
        self.config.payment.values().next().map_or_else(|| self.now("Assets:Bank"), |o| o.account.clone())
    }

    /// Whether payment `p` writes off what it takes off its debt, in part or
    /// whole: it posts to income or an expense, the exchange accounts aside,
    /// where a payment books the difference its cost makes. abo's one test,
    /// for a debt's status and whoever says how each payment settled it.
    pub fn writes_off(&self, p: EntryId) -> bool {
        self.postings(p).iter().any(|x| matches!(class(&x.account), "Income" | "Expenses") && !ops::exchange(self, &x.account))
    }

    /// Whether entry `p` is a credit: what its debt owes is less, and nothing
    /// is lost.
    pub fn credits(&self, p: EntryId) -> bool {
        matches!(self.entry(p).map(|e| &e.kind), Some(Kind::Payment { credit: true, .. }))
    }

    /// Whether day `d` is in a closed period (N2).
    pub fn closed(&self, d: Date) -> bool {
        self.config.company.closed_through.is_some_and(|c| d <= c)
    }

    /// Whether debt `d` has something open past its due date.
    pub fn overdue(&self, d: EntryId, standing: &[bool], today: Date) -> bool {
        !self.open(d, standing).is_zero() && self.entry(d).and_then(|e| e.kind.debt()?.due()).is_some_and(|due| due < today)
    }

    /// Whether `to` is an account entry `d` posted to, or the one that was
    /// since moved to: what a write-off against an expense takes back (N4).
    pub fn takes_back(&self, d: EntryId, to: &str) -> bool {
        let is = |a: &str| a == to || self.base_of(a) == to;
        self.postings(d).iter().any(|p| is(&p.account))
    }

    /// The accounts debt `d` may be written off to (N4).
    pub fn write_off_accounts(&self, d: EntryId) -> Vec<&Account> {
        let classes = self.written_off_to(d).unwrap_or_default();
        let bill = self.is_to_pay(d);
        (self.accounts.iter())
            // Its accounts in commodities are its own (I-A3): it is named.
            .filter(|a| classes.contains(&class(a)) && self.postable(a) && self.base_of(a) == a.as_str())
            .filter(|a| !bill || class(a) != "Expenses" || self.takes_back(d, a))
            .collect()
    }

    /// Debt `d`'s status: none but for a bill or an invoice.
    pub fn status(&self, d: EntryId, standing: &[bool]) -> Option<Status> {
        let owed = self.debt(d)?.owed.quantity;
        let open = self.open(d, standing);
        Some(match () {
            _ if !standing[d] => Status::Cancelled,
            // A credit takes down what was owed: what it leaves is paid in
            // full, or lost.
            _ if open.is_zero() => {
                let by = self.payments(d, standing);
                match () {
                    _ if by.iter().any(|&p| self.writes_off(p) && !self.credits(p)) => Status::WrittenOff,
                    _ if !by.is_empty() && by.iter().all(|&p| self.credits(p)) => Status::Credited,
                    _ => Status::Settled,
                }
            }
            _ if open < owed => Status::PartPaid,
            _ => Status::Open,
        })
    }

    /// `standing[id]`: no standing reversal or credit note names it. Each
    /// reverser has a greater id (I-E3), so from the last down each is known
    /// before what it reverses.
    pub fn standing(&self) -> Vec<bool> {
        self.standing_on(Date::MAX)
    }

    /// The same of the books at the end of `day`: of the entries dated then
    /// or before. A later one stands not yet.
    pub fn standing_on(&self, day: Date) -> Vec<bool> {
        let mut s = vec![true; self.entries.len() + 1];
        for id in (1..=self.entries.len()).rev() {
            if self.entries[id - 1].date > day {
                s[id] = false;
                continue;
            }
            if let Some(of) = self.entries[id - 1].kind.reverses().filter(|of| *of < id) {
                if s[id] {
                    s[of] = false;
                }
            }
        }
        s
    }

    /// Whether entry `id` is a debt the company owes: a bill.
    pub fn is_to_pay(&self, id: EntryId) -> bool {
        self.entry(id).is_some_and(|e| e.kind.owed(Side::ToPay))
    }

    pub fn debt(&self, d: EntryId) -> Option<Owed> {
        match &self.entry(d)?.kind {
            Kind::Debt(Debt::Received(Received { side: Side::ToPay, postings: ps, .. })) => match &ps.iter().filter(|p| class(&p.account) == "Liabilities" && p.amount.quantity < Decimal::ZERO).collect::<Vec<_>>()[..] {
                [p] => Some(Owed {
                    account: self.now(&p.account),
                    owed: Amount { quantity: -p.amount.quantity, commodity: p.amount.commodity.clone() },
                    sign: -Decimal::ONE,
                }),
                _ => None,
            },
            Kind::Debt(Debt::Issued { content, made, .. }) => Some(Owed {
                account: self.now(&content.accounts.receivable),
                owed: Amount { quantity: made.total, commodity: content.commodity.clone() },
                sign: Decimal::ONE,
            }),
            // Its one debit: what the customer owes (I-I5).
            Kind::Debt(Debt::Received(Received { side: Side::ToCollect, postings: ps, .. })) => match &ps.iter().filter(|p| p.amount.quantity > Decimal::ZERO).collect::<Vec<_>>()[..] {
                [p] => Some(Owed { account: self.now(&p.account), owed: p.amount.clone(), sign: Decimal::ONE }),
                _ => None,
            },
            _ => None,
        }
    }

    /// Bill postings `ps` read as a bill paid when it came, in part or in
    /// full: one money account credited, debited nowhere; any other asset
    /// debited is what was bought, a machine say; a liability debited other
    /// than the payable is what the bill clears, contributions withheld
    /// say; every other credit to an expense (a discount, say), to an asset
    /// that is not money (a sum owed back, set off against it) or to one
    /// liability, debited nowhere.
    /// They are a bill crediting that liability with what the money account
    /// paid too, and a payment from the money account. The liability, when
    /// none is credited, is `payable`. Not such postings: `Ok(None)`. Such
    /// postings that cannot be read so, paid from two money accounts say:
    /// why not, and how to book them instead.
    pub fn paid_at_once(&self, typed: &[Posting]) -> Result<Option<PaidAtOnce>, String> {
        // Each account read as where it goes, its commodity's under it, where
        // that is; the bill and its payment are given them as typed, and go
        // there as any entry does.
        let ps: Vec<Posting> = typed.iter().map(|p| Posting { account: ops::suffixed(self, &self.now(&p.account), &p.amount.commodity), ..p.clone() }).collect();
        let as_typed = |p: &Posting| ps.iter().position(|q| std::ptr::eq(q, p)).map_or_else(|| p.clone(), |i| typed[i].clone());
        let ps = &ps[..];
        let credit = |p: &Posting| p.amount.quantity < Decimal::ZERO;
        // Of accounts declared only: one mistyped is left to I-A1.
        let moves = self.money();
        // An asset debited is bought: only one credited has paid.
        let money = |p: &Posting| credit(p) && moves(&p.account) && self.postable(&p.account);
        let liability = |p: &Posting| class(&p.account) == "Liabilities";
        // What is owed: a liability credited. One debited is cleared.
        let owed_by = |p: &Posting| liability(p) && credit(p);
        // The payable, or its account in a commodity: no other liability is
        // read as what a bill paid when it came is owed on.
        let payable = self.payable();
        let owed_on = |a: &str| payable.as_deref().is_some_and(|p| p == a || self.base_of(a) == p);
        // What paid is debited too, the payable debited (an old bill
        // paid), or a credit to income or equity: not a bill paid when it
        // came. An exchange gain or loss is the payment's (N16), said below.
        let exchange = |p: &Posting| ops::exchange(self, &p.account);
        let other = |p: &Posting| !matches!(class(&p.account), "Expenses" | "Assets" | "Liabilities");
        if ps.iter().any(|p| (!credit(p) && (owed_on(&p.account) || ps.iter().any(|q| money(q) && q.account == p.account))) || (credit(p) && other(p) && !exchange(p))) {
            return Ok(None);
        }
        let mut froms: Vec<&str> = ps.iter().filter(|p| money(p)).map(|p| p.account.as_str()).collect();
        froms.sort();
        froms.dedup();
        // Paid from several, each its own payment: in the commodity owed,
        // at no cost, with no exchange posting.
        let several = froms.len() > 1
            && !ps.iter().any(exchange)
            && ps.iter().filter(|p| money(p) || owed_by(p)).all(|p| p.cost.is_none() && p.amount.commodity == ps[0].amount.commodity);
        let from = match froms[..] {
            [] => return Ok(None),
            [a] => a.to_string(),
            [a, ..] if several => a.to_string(),
            _ => {
                return Err(format!(
                    "this bill is paid from {}, and a bill paid when it came from more than one account is paid from each in what it owes, at no cost: book the bill crediting what is owed, {}, with its total, then pay each part from its account",
                    explain::and(&froms.iter().map(|a| a.to_string()).collect::<Vec<_>>()),
                    payable.clone().or_else(|| self.payable_usual()).unwrap_or_else(|| "a liability declared for it".into())
                ))
            }
        };
        let mut owing: Vec<&str> = ps.iter().filter(|p| owed_by(p)).map(|p| p.account.as_str()).collect();
        owing.sort();
        owing.dedup();
        let owes = match owing[..] {
            [] => match payable.clone() {
                Some(p) => p,
                // No payable set, nor one to fall back on: set one, a
                // liability declared already where there is one.
                None => {
                    return Err(match self.payable_usual() {
                        Some(a) => format!("a bill paid when it came is owed on the payable, then paid from the money account, and no payable is set: {a}, say, or the liability it is owed on"),
                        None => {
                            let a = self.payable_to_declare();
                            format!("a bill paid when it came is owed on the payable, then paid from the money account, and no liability is declared to be it: {a}, say")
                        }
                    });
                }
            },
            [a] if owed_on(a) => a.to_string(),
            _ => return Ok(None),
        };
        // With an exchange gain or loss: paid from one posting in the
        // company's currency, for the rest, all in one other commodity at a
        // cost in the company's. The bill owes that commodity at what the
        // rest cost; the payment of it at what was paid books the
        // difference, the exchange posting, as a payment does (N16).
        if ps.iter().any(exchange) {
            let home = &self.config.company.currency;
            let paid: Vec<&Posting> = ps.iter().filter(|p| money(p)).collect();
            let rest: Vec<&Posting> = ps.iter().filter(|p| !money(p) && !exchange(p)).collect();
            let shaped = matches!(&paid[..], [p] if p.cost.is_none() && p.amount.commodity == *home)
                && rest.first().is_some_and(|f| f.amount.commodity != *home && rest.iter().all(|p| !liability(p) && p.amount.commodity == f.amount.commodity && p.cost.as_ref().is_some_and(|k| k.commodity == *home)));
            if !shaped {
                return Ok(None);
            }
            let owed = Amount { quantity: -rest.iter().map(|p| p.amount.quantity).sum::<Decimal>(), commodity: rest[0].amount.commodity.clone() };
            let cost = Amount { quantity: -rest.iter().filter_map(|p| p.cost.as_ref()).map(|k| k.quantity).sum::<Decimal>(), commodity: home.clone() };
            let mut postings: Vec<Posting> = rest.iter().map(|p| as_typed(p)).collect();
            postings.push(Posting { account: owes, amount: owed.clone(), cost: Some(cost) });
            let from = as_typed(paid[0]).account;
            return Ok(Some(PaidAtOnce { postings, from, amount: -owed.quantity, cost: Some(Amount { quantity: -paid[0].amount.quantity, commodity: home.clone() }), also: vec![] }));
        }
        // What the money account paid, in what is owed: its amounts; or,
        // paid in another commodity, the cost of its one posting.
        let paid: Vec<&Posting> = ps.iter().filter(|p| money(p)).collect();
        let (amount, cost) = match &paid[..] {
            [p] => match &p.cost {
                Some(c) => (c.clone(), Some(Amount { quantity: -p.amount.quantity, commodity: p.amount.commodity.clone() })),
                None => (p.amount.clone(), None),
            },
            _ if paid.iter().all(|p| p.cost.is_none() && p.amount.commodity == paid[0].amount.commodity) => {
                (Amount { quantity: paid.iter().map(|p| p.amount.quantity).sum(), commodity: paid[0].amount.commodity.clone() }, None)
            }
            _ if paid.iter().all(|p| p.amount.commodity == paid[0].amount.commodity) => {
                return Err(format!("{from} is credited in more than one posting, at a cost: book the bill crediting what is owed with its total, then pay each part from {from}"))
            }
            _ => return Err(format!("{from} is credited in more than one commodity: book the bill crediting what is owed with its total, then pay each part from {from}")),
        };
        let owed: Vec<&Posting> = ps.iter().filter(|p| owed_by(p)).collect();
        if owed.iter().any(|p| p.cost.is_some() || p.amount.commodity != amount.commodity) {
            return Err(format!("this bill is owed on {owes} in another commodity than {from} paid: book the bill crediting {owes} with all it owes, then pay it from {from}"));
        }
        let total = Amount { quantity: amount.quantity + owed.iter().map(|p| p.amount.quantity).sum::<Decimal>(), commodity: amount.commodity.clone() };
        let mut postings: Vec<Posting> = ps.iter().filter(|p| !money(p) && !owed_by(p)).map(as_typed).collect();
        postings.push(Posting { account: owes, amount: total, cost: None });
        // Each account's payment, as it was typed: the first's is `from`'s.
        let mut payments: Vec<(Account, Decimal)> = froms
            .iter()
            .map(|a| {
                let mine: Vec<&Posting> = ps.iter().filter(|p| money(p) && p.account == *a).collect();
                (as_typed(mine[0]).account, -mine.iter().map(|p| p.amount.quantity).sum::<Decimal>())
            })
            .collect();
        if payments.len() == 1 {
            let (from, _) = payments.remove(0);
            return Ok(Some(PaidAtOnce { postings, from, amount: -amount.quantity, cost, also: vec![] }));
        }
        let (from, first) = payments.remove(0);
        Ok(Some(PaidAtOnce { postings, from, amount: first, cost: None, also: payments }))
    }

    /// Whether `a` may be set as the payable: a liability declared, no VAT
    /// account, and no plain entry that stands posts to it or under it
    /// (I-C3, I-P3).
    pub fn payable_free(&self, a: &str) -> bool {
        let standing = self.standing();
        class(a) == "Liabilities"
            && self.postable(a)

            && !self.vat_accounts().iter().any(|v| v.as_str() == a)
            && !(1..=self.entries.len()).any(|id| standing[id] && matches!(self.entries[id - 1].kind, Kind::Plain(..)) && self.postings(id).iter().any(|p| self.base_of(&p.account) == a))
    }

    /// `Liabilities:Payable`, or the account it was moved to, where that may
    /// be set as the payable: no other liability, whose role its name does
    /// not say.
    pub fn payable_usual(&self) -> Option<Account> {
        let usual = "Liabilities:Payable";
        Some(self.now(usual)).filter(|a| self.payable_free(a))
    }

    /// A liability to declare and set as the payable, where none declared
    /// may be: `Liabilities:Payable`, or another name where that is taken.
    pub fn payable_to_declare(&self) -> &'static str {
        ["Liabilities:Payable", "Liabilities:Bills", "Liabilities:Suppliers"].into_iter().find(|a| !self.accounts.contains(*a)).unwrap_or("Liabilities:Creditors")
    }

    /// Where a bill paid when it came is owed: `bill.payable`; in books
    /// from before the key, the first liability named a payable (MODEL.md
    /// §7.5). Never what earlier bills did, so the same postings book alike.
    pub fn payable(&self) -> Option<Account> {
        // Named without its commodity: the bill's own supplies it.
        let owes = |a: &str| self.postable(a) || self.owes_per_commodity(a);
        self.config.bill.payable.clone().or_else(|| self.accounts.iter().find(|a| class(a) == "Liabilities" && a.to_lowercase().contains("payable") && self.base_of(a) == a.as_str() && owes(a)).cloned())
    }

    /// What payment `id` takes off its debt: its one posting to the debt's
    /// account, in the debt's commodity.
    pub fn takes_off(&self, id: EntryId, debt: &Owed) -> Option<Decimal> {
        match &self.postings(id).iter().filter(|p| p.account == debt.account).collect::<Vec<_>>()[..] {
            [p] if p.amount.commodity == debt.owed.commodity => Some(-p.amount.quantity * debt.sign),
            _ => None,
        }
    }

    pub fn paid(&self, d: EntryId, standing: &[bool]) -> Decimal {
        let Some(debt) = self.debt(d) else { return Decimal::ZERO };
        self.payments(d, standing).into_iter().filter_map(|id| self.takes_off(id, &debt)).sum()
    }

    /// The standing payments and write-offs of debt `d`, by id.
    pub fn payments(&self, d: EntryId, standing: &[bool]) -> Vec<EntryId> {
        (1..=self.entries.len()).filter(|&id| standing[id] && matches!(self.entries[id - 1].kind, Kind::Payment { of, .. } if of == d)).collect()
    }

    /// The standing entry that reverses `id`, if one does.
    pub fn reversed_by(&self, id: EntryId, standing: &[bool]) -> Option<EntryId> {
        (id + 1..=self.entries.len()).find(|&r| standing[r] && self.entries[r - 1].kind.reverses() == Some(id))
    }

    /// The document entry `id` has, by its hash, if one names it.
    pub fn document_of(&self, id: EntryId) -> Option<(&Hash, &Document)> {
        self.documents.iter().find(|(_, d)| d.entry() == Some(id))
    }

    pub fn open(&self, d: EntryId, standing: &[bool]) -> Decimal {
        match self.debt(d) {
            Some(debt) if standing[d] => debt.owed.quantity - self.paid(d, standing),
            _ => Decimal::ZERO,
        }
    }

    /// Every posting, with where it is.
    pub fn all_postings(&self) -> Vec<(PostingRef, Date, Posting)> {
        (1..=self.entries.len())
            .flat_map(|id| {
                let date = self.entries[id - 1].date;
                self.postings(id).into_iter().enumerate().map(move |(n, p)| (PostingRef { entry: id, n }, date, p))
            })
            .collect()
    }

    /// Every account's balance in every commodity, nought left out.
    pub fn balances(&self) -> BTreeMap<(Account, Commodity), Decimal> {
        let mut b = BTreeMap::new();
        for (_, _, p) in self.all_postings() {
            *b.entry((p.account, p.amount.commodity)).or_insert(Decimal::ZERO) += p.amount.quantity;
        }
        b.retain(|_, q| !q.is_zero());
        b
    }

    /// The postings cleared by this statement and the earlier ones of its
    /// account in its commodity: of `Assets:Bank` and `Assets:Bank:CHF` alike.
    pub fn cleared_through(&self, key: &(Account, Commodity, Date)) -> BTreeSet<PostingRef> {
        self.statements.iter().filter(|(k, _)| k.1 == key.1 && k.2 <= key.2 && self.same(&k.0, &key.0)).flat_map(|(_, s)| s.clears.iter().copied()).collect()
    }

    /// Whether accounts `a` and `b` are one in a commodity: the same, or
    /// one the other's account in it, `Assets:Bank` and `Assets:Bank:CHF` in
    /// CHF; what a statement of either is of (§2.6).
    pub fn same(&self, a: &str, b: &str) -> bool {
        self.base_of(&self.now(a)) == self.base_of(&self.now(b))
    }

    /// Every posting to the statement's account, in its commodity, dated on
    /// or before it, is cleared by it or an earlier one.
    pub fn whole(&self, key: &(Account, Commodity, Date)) -> bool {
        let cleared = self.cleared_through(key);
        self.all_postings()
            .iter()
            .filter(|(_, d, p)| self.same(&p.account, &key.0) && p.amount.commodity == key.1 && *d <= key.2)
            .all(|(r, ..)| cleared.contains(r))
    }

    /// Every account a posting goes to because the configuration says so.
    pub(crate) fn config_accounts_mut(&mut self) -> Vec<&mut Account> {
        let c = &mut self.config;
        let mut v = vec![&mut c.invoice.receivable, &mut c.invoice.income];
        v.extend(c.bill.payable.as_mut());
        v.extend(c.vat.input.as_mut().into_iter().chain(c.vat.output.as_mut()));
        v.extend(c.payment.values_mut().map(|o| &mut o.account));
        v
    }

    pub fn config_accounts(&self) -> Vec<Account> {
        let c = &self.config;
        let mut v = vec![c.invoice.receivable.clone(), c.invoice.income.clone()];
        v.extend(c.bill.payable.clone());
        v.extend(c.vat.input.iter().chain(&c.vat.output).cloned());
        v.extend(c.payment.values().map(|o| o.account.clone()));
        v
    }
}
