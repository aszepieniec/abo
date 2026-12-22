//! MODEL.md §11, as properties. A plan is a list of steps drawn without
//! looking at the books; each is read against the state it meets — an index
//! picks among what is there — so that proptest shrinks a plan by dropping
//! and simplifying steps, and what is left still means something. Values are
//! mostly what a person would enter, and now and then anything `arbitrary`
//! makes of a decimal, a date or a string.
// Only the tests use some of this; another crate's, by testkit, use the rest.
#![cfg_attr(not(test), allow(dead_code, unused_imports))]

use super::check::BOUND;
use super::*;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::strategy::ValueTree;
use proptest_arbitrary_interop::arb;
use std::process::Command;
use test_strategy::{proptest, Arbitrary};

pub fn day(s: &str) -> Date {
    s.parse().unwrap()
}

pub const BANK: &str = "Assets:Bank";
pub const RECEIVABLE: &str = "Assets:Receivable";
pub const INPUT: &str = "Assets:VAT:Input";
pub const OUTPUT: &str = "Liabilities:VAT:Output";
pub const PAYABLE: &str = "Liabilities:Payable";
pub const PLAIN: [&str; 5] = ["Assets:Bank", "Expenses:Hosting", "Expenses:Other", "Equity:Opening", "Income:Sales"];

pub fn fresh() -> Books {
    let config: Config = toml::from_str(&format!(
        r#"
        [company]
        name = "Test LLC"
        currency = "EUR"
        [vat]
        method = "effective"
        input = "{INPUT}"
        output = "{OUTPUT}"
        [invoice]
        receivable = "{RECEIVABLE}"
        income = "Income:Sales"
        terms_days = 30
        vat_rate = "8.1"
        [payment.bank]
        kind = "bank"
        iban = "CH93 0076 2011 6238 5295 7"
        account = "{BANK}"
        "#
    ))
    .unwrap();
    let mut m = Books::new(config);
    for a in [BANK, RECEIVABLE, INPUT, OUTPUT, PAYABLE, "Expenses:Hosting", "Expenses:Other", "Equity:Opening", "Income:Sales"] {
        m.accounts.insert(a.into());
    }
    m.commodities.extend([("EUR".into(), 2), ("USD".into(), 2), ("BTC".into(), 8)]);
    m.prices.insert(("USD".into(), day("2025-12-01")), eur(Decimal::new(90, 2)));
    assert_eq!(check(&m), vec![]);
    m
}

pub fn eur(q: Decimal) -> Amount {
    Amount { quantity: q, commodity: "EUR".into() }
}

pub fn pick<T: Clone>(i: &Index, v: &[T]) -> Option<T> {
    (!v.is_empty()).then(|| v[i.index(v.len())].clone())
}

/// 0.01 to 999.99, or any decimal at all.
pub fn money() -> impl Strategy<Value = Decimal> {
    prop_oneof![19 => (1i64..100_000).prop_map(|c| Decimal::new(c, 2)), 1 => arb::<Decimal>()]
}

/// A few words, or any string at all.
pub fn text() -> impl Strategy<Value = String> {
    prop_oneof![9 => "[A-Z][a-z]{0,10}( [a-z]{1,8}){0,3}", 1 => arb::<String>()]
}

/// Now and then two share the first eight digits, which a path holds.
pub fn hash() -> impl Strategy<Value = String> {
    prop_oneof![3 => "[0-9a-f]{64}", 1 => "0000000[01][0-9a-f]{56}"]
}

/// When a step is dated: a few days back, longer back, or any date at all.
#[derive(Arbitrary, Debug, Clone)]
pub enum When {
    #[weight(17)]
    Ago(#[strategy(0i64..4)] i64),
    #[weight(2)]
    Long(#[strategy(4i64..90)] i64),
    Any(#[strategy(arb::<Date>())] Date),
}

impl When {
    fn at(&self, today: Date) -> Date {
        match self {
            When::Ago(n) | When::Long(n) => today.checked_sub(jiff::Span::new().days(*n)).unwrap_or(today),
            When::Any(d) => *d,
        }
    }
}

/// An external invoice's printed number: one that claims a number of its
/// year, as `2026-003`, or any other text.
#[derive(Arbitrary, Debug, Clone)]
pub enum Printed {
    #[weight(4)]
    Claim(#[strategy(1usize..12)] usize),
    Text(#[strategy(prop_oneof![2 => "INV-[0-9]{1,3}", 1 => text()])] String),
}

#[derive(Arbitrary, Debug, Clone)]
pub enum Part {
    #[weight(6)]
    Open,
    #[weight(3)]
    Half,
    Over,
    Any(#[strategy(arb::<Decimal>())] Decimal),
}

#[derive(Arbitrary, Debug, Clone)]
pub enum Rate {
    #[weight(2)]
    Configured,
    Reduced,
    Exempt { reason: bool },
    Any(#[strategy(arb::<Decimal>())] Decimal),
}

#[derive(Arbitrary, Debug, Clone)]
pub struct LineDraw {
    #[strategy(text())]
    description: String,
    #[strategy(prop_oneof![9 => (1i64..6).prop_map(Decimal::from), 1 => arb::<Decimal>()])]
    quantity: Decimal,
    #[strategy(money())]
    unit_price: Decimal,
}

#[derive(Arbitrary, Debug, Clone)]
pub enum Key {
    #[weight(3)]
    ClosedThrough(When),
    VatRate,
    Name(#[strategy(text())] String),
    Iban(#[strategy(prop_oneof![Just("CH93 0076 2011 6238 5295 7".to_string()), text()])] String),
    Flat,
    Effective,
    Unset(#[strategy(prop_oneof![Just("company.closed_through".to_string()), Just("payment.bank.label".to_string()), arb::<String>()])] String),
    Any(#[strategy(arb::<String>())] String, #[strategy(arb::<String>())] String),
}

#[derive(Arbitrary, Debug, Clone)]
pub enum Draw {
    #[weight(5)]
    Post { from: Index, to: Index, #[strategy(money())] q: Decimal, #[strategy(text())] description: String, when: When },
    #[weight(2)]
    File {
        #[strategy(hash())]
        sha256: String,
        #[strategy(prop_oneof![4 => Just("acme-ag".to_string()), 4 => "[a-z0-9-]{1,12}", 1 => arb::<String>()])]
        name: String,
        bill: Option<Index>,
        /// Now and then an agreement's version's, in place of a bill's.
        #[strategy(proptest::option::weighted(0.2, any::<Index>()))]
        version: Option<Index>,
        when: When,
    },
    Unfile(Index),
    #[weight(4)]
    Bill {
        #[strategy(money())]
        net: Decimal,
        #[strategy(proptest::bool::weighted(0.2))]
        usd: bool,
        #[strategy(proptest::bool::weighted(0.05))]
        to_output: bool,
        document: Option<Index>,
        #[strategy(text())]
        description: String,
        when: When,
        /// The supplier's number, now and then, of any text: I-B3 refuses
        /// what is not one line without a comma.
        #[strategy(proptest::option::weighted(0.3, prop_oneof![4 => "[A-Z0-9-]{1,8}", 1 => text()]))]
        number: Option<String>,
        /// Days from its date to when it is due, now and then before it.
        #[strategy(proptest::option::weighted(0.3, -3i64..60))]
        due_in: Option<i64>,
        /// Who sent it, now and then.
        #[strategy(proptest::option::weighted(0.3, any::<Index>()))]
        partner: Option<Index>,
    },
    #[weight(4)]
    Invoice {
        #[strategy(vec(any::<LineDraw>(), 0..3))]
        lines: Vec<LineDraw>,
        rate: Rate,
        #[strategy(proptest::bool::weighted(0.2))]
        usd: bool,
        #[strategy(prop_oneof![9 => Just("Customer One\nStreet 1".to_string()), 1 => arb::<String>()])]
        customer: String,
        #[strategy(hash())]
        pdf: String,
        when: When,
        /// Issued to a partner, now and then, the customer copied from them.
        #[strategy(proptest::option::weighted(0.3, any::<Index>()))]
        to: Option<Index>,
    },
    Credit { invoice: Index, #[strategy(hash())] pdf: String, when: When },
    /// An invoice written elsewhere: owed on the receivable, now and then
    /// in USD, with its PDF now and then.
    #[weight(3)]
    External {
        #[strategy(money())]
        net: Decimal,
        #[strategy(proptest::bool::weighted(0.2))]
        usd: bool,
        number: Printed,
        #[strategy(text())]
        description: String,
        #[strategy(proptest::option::weighted(0.3, -3i64..60))]
        due_in: Option<i64>,
        #[strategy(proptest::option::weighted(0.3, any::<Index>()))]
        partner: Option<Index>,
        #[strategy(proptest::option::weighted(0.5, hash()))]
        pdf: Option<String>,
        when: When,
    },
    #[weight(4)]
    Pay { debt: Index, part: Part, #[strategy(proptest::bool::weighted(0.1))] from_receivable: bool, when: When },
    WriteOff { debt: Index, to: Index, part: Part, when: When },
    #[weight(2)]
    Revert {
        entry: Index,
        when: When,
        /// A credit note's number, now and then: of an external invoice's,
        /// the number it prints; of anything else, refused (I-I6).
        #[strategy(proptest::option::weighted(0.2, prop_oneof![Just(None), (1usize..12).prop_map(Some)]))]
        number: Option<Option<usize>>,
    },
    #[weight(2)]
    Record { clears: u64, #[strategy(proptest::bool::weighted(0.1))] off: bool },
    Unrecord,
    Config(Key),
    /// The company's details, those given.
    Company {
        #[strategy(proptest::option::of(text()))]
        name: Option<String>,
        #[strategy(proptest::option::of(prop_oneof![Just("1 Main St\n8000 Zurich".to_string()), Just(String::new()), text()]))]
        address: Option<String>,
        #[strategy(proptest::option::of(text()))]
        country: Option<String>,
    },
    /// An option of each kind, well formed or not.
    OptionAdd {
        #[strategy(prop_oneof![4 => "[a-z][a-z0-9-]{0,8}", 1 => Just("Bad Id".to_string())])]
        id: String,
        #[strategy(0u8..3)]
        kind: u8,
        #[strategy(proptest::bool::weighted(0.8))]
        well_formed: bool,
    },
    /// An option changed: renamed, of another kind, or a field given.
    OptionEdit {
        which: Index,
        #[strategy(proptest::option::of("[a-z][a-z0-9-]{0,8}"))]
        rename: Option<String>,
        #[strategy(proptest::option::of(0u8..3))]
        kind: Option<u8>,
        #[strategy(proptest::option::of(text()))]
        label: Option<String>,
    },
    OptionRemove(Index),
    AccountAdd(
        #[strategy(prop_oneof![Just("Assets:Bank:Sub".to_string()), Just("Foo:Bar".to_string()), "(Assets|Expenses|Income)(:[A-Z][a-z]{1,6}){1,2}", arb::<String>()])]
        String,
    ),
    AccountRemove(Index),
    AccountMove {
        which: Index,
        #[strategy("(Assets|Liabilities|Expenses|Income)(:[A-Z][a-z]{1,6}){1,2}")]
        to: String,
        when: When,
    },
    CommodityAdd(#[strategy(prop_oneof!["[A-Z]{3,4}", "[A-Za-z]{1,4}", arb::<String>()])] String, #[strategy(0u32..20)] u32),
    CommodityRemove(Index),
    PriceAdd { #[strategy(money())] q: Decimal, when: When },
    PriceRemove(Index),
    #[weight(4)]
    PartnerAdd {
        #[strategy(prop_oneof![4 => Just("acme".to_string()), 4 => Just("jan".to_string()), 2 => "[a-z0-9-]{1,8}", 1 => arb::<String>()])]
        id: String,
        #[strategy(prop_oneof![9 => Just("Acme GmbH\nHauptstrasse 1".to_string()), 1 => arb::<String>()])]
        lines: String,
        #[strategy(proptest::option::weighted(0.4, prop_oneof![Just("DE123456789".to_string()), Just("CHE-123.456.789".to_string()), text()]))]
        tax_id: Option<String>,
        #[strategy(proptest::bool::weighted(0.3))]
        employee: bool,
        #[strategy(proptest::bool::weighted(0.2))]
        shareholder: bool,
    },
    PartnerEdit {
        which: Index,
        #[strategy(proptest::option::of(text()))]
        name: Option<String>,
        #[strategy(proptest::option::of(text()))]
        address: Option<String>,
        #[strategy(proptest::option::of(prop_oneof![Just("DE123456789".to_string()), Just(String::new())]))]
        tax_id: Option<String>,
        employee: Option<bool>,
        shareholder: Option<bool>,
    },
    PartnerRemove(Index),
    #[weight(3)]
    AgreementAdd {
        #[strategy(prop_oneof![4 => Just("hosting".to_string()), 4 => Just("salary".to_string()), 1 => "[a-z0-9-]{1,8}", 1 => arb::<String>()])]
        id: String,
        #[strategy(prop_oneof![7 => vec(any::<Index>(), 1..2), 2 => vec(any::<Index>(), 2..3), 1 => vec(any::<Index>(), 0..1)])]
        parties: Vec<Index>,
        version: VersionDraw,
    },
    #[weight(2)]
    Amend { which: Index, version: VersionDraw },
    AgreementEnd { which: Index, by: Option<Index>, on: When },
    AgreementRemove(Index),
    /// An invoice under an agreement: to one of its parties, or now and
    /// then to a partner who is not.
    #[weight(6)]
    Under {
        which: Index,
        party: Index,
        #[strategy(proptest::bool::weighted(0.1))]
        stranger: bool,
        #[strategy(hash())]
        pdf: String,
        when: When,
    },
    /// On an entry, now and then not a bill or an invoice, saying nothing,
    /// or with a colon, which the journal writes otherwise.
    #[weight(2)]
    Comment {
        entry: Index,
        #[strategy(prop_oneof![8 => text(), 1 => Just("Asked\n\nthe accountant: id: 7, partner: acme".to_string()), 1 => Just(" ".to_string())])]
        text: String,
    },
    Uncomment(Index),
    #[weight(2)]
    Undo,
}

#[derive(Arbitrary, Debug, Clone)]
pub struct VersionDraw {
    /// Days from today it takes effect: before, or after.
    #[strategy(-120i64..60)]
    from: i64,
    /// Days from that it ends, now and then before it.
    #[strategy(proptest::option::weighted(0.2, -5i64..400))]
    until: Option<i64>,
    #[strategy(proptest::option::weighted(0.5, any::<TemplateDraw>()))]
    template: Option<TemplateDraw>,
}

#[derive(Arbitrary, Debug, Clone)]
pub struct TemplateDraw {
    #[strategy(prop_oneof![4 => Just("1|110|Hosting".to_string()), 1 => arb::<String>()])]
    items: String,
    /// Now and then a field the invoice form has not.
    #[strategy(proptest::bool::weighted(0.1))]
    wrong_field: bool,
}

impl VersionDraw {
    /// The version on `today`.
    fn version(&self, today: Date) -> Version {
        let days = |d: Date, n: i64| jiff::Span::new().try_days(n).ok().and_then(|s| d.checked_add(s).ok()).unwrap_or(d);
        let from = days(today, self.from);
        let template = self.template.as_ref().map(|t| BTreeMap::from([((if t.wrong_field { "postings" } else { "items" }).to_string(), t.items.clone())]));
        Version { from, until: self.until.map(|u| days(from, u)), template }
    }
}

#[derive(Arbitrary, Debug, Clone)]
pub struct Step {
    /// Days since the step before.
    #[strategy(0i64..4)]
    pub advance: i64,
    pub draw: Draw,
}

pub fn plan() -> impl Strategy<Value = Vec<Step>> {
    vec(any::<Step>(), 1..60)
}

/// The operation a draw is in this state; none for undo. The test's own
/// arithmetic is checked, so that only the model can panic.
fn pay_kind(k: u8) -> PayKind {
    [PayKind::Bank, PayKind::Cash, PayKind::Crypto][k as usize % 3]
}

pub fn op(d: &Draw, m: &Books, today: Date) -> Option<Op> {
    let standing = m.standing();
    let ids: Vec<EntryId> = (1..=m.entries.len() + 1).collect();
    let debts: Vec<EntryId> = (1..=m.entries.len()).filter(|&e| m.debt(e).is_some()).collect();
    let kind = |k: fn(&Kind) -> bool| -> Vec<EntryId> { (1..=m.entries.len()).filter(|&e| k(&m.entries[e - 1].kind)).collect() };
    let usd = |u: bool| if u { "USD" } else { "EUR" };
    let set = |key: &str, value: String| Op::ConfigSet { key: key.into(), value, after_today: key == "company.closed_through" };
    let partners: Vec<Id> = m.partners.keys().cloned().collect();
    let agreements: Vec<Id> = m.agreements.keys().cloned().collect();
    Some(match d.clone() {
        Draw::Post { from, to, q, description, when } => {
            let (a, b) = (pick(&from, &PLAIN).unwrap(), pick(&to, &[&PLAIN[..], &[RECEIVABLE]].concat()).unwrap());
            Op::Post { date: when.at(today), description, postings: vec![Posting::new(a, q, "EUR"), Posting::new(b, -q, "EUR")], link: Default::default(), document: None }
        }
        Draw::File { sha256, name, bill, version, when } => {
            let versions: Vec<Of> = m.agreements.iter().flat_map(|(id, a)| (1..=a.versions.len() + 1).map(|n| Of::Version(id.clone(), n))).collect();
            let of = match version.and_then(|i| pick(&i, &versions)) {
                Some(v) => Some(v),
                None => bill.and_then(|i| pick(&i, &kind(|k| matches!(k, Kind::Debt(Debt::Received(Received { side: Side::ToPay, .. })) | Kind::Plain(..))))).map(Of::Entry),
            };
            Op::File { sha256, date: when.at(today), name, ext: "pdf".into(), of }
        }
        Draw::Unfile(i) => Op::Unfile { sha256: pick(&i, &m.documents.keys().cloned().collect::<Vec<_>>()).unwrap_or_default() },
        Draw::Bill { net, usd: u, to_output, document, description, when, number, due_in, partner } => {
            let c = usd(u);
            let vat = net.checked_mul(Decimal::new(81, 3)).map(|v| round(v, 2)).unwrap_or_default();
            let total = net.checked_add(vat).unwrap_or(net);
            // Expenses in the company's currency (I-E4); owed in USD, at a
            // cost of one EUR a dollar.
            let mut owed = Posting::new(PAYABLE, -total, c);
            if u {
                owed.cost = Some(Amount { quantity: -total, commodity: "EUR".into() });
            }
            let postings = vec![Posting::new("Expenses:Hosting", net, "EUR"), Posting::new(if to_output { OUTPUT } else { INPUT }, vat, "EUR"), owed];
            let loose: Vec<Hash> = m.documents.iter().filter(|(_, x)| x.version().is_none() && x.entry().is_none_or(|b| !standing[b])).map(|(h, _)| h.clone()).collect();
            let date = when.at(today);
            let due = due_in.and_then(|d| jiff::Span::new().try_days(d).ok()).and_then(|s| date.checked_add(s).ok());
            let more = BillMore { number: number.unwrap_or_default(), due, partner: partner.map(|i| pick(&i, &partners).unwrap_or_else(|| "zz-none".into())) };
            Op::Bill { date, description, postings, document: document.and_then(|i| pick(&i, &loose)), again: false, more }
        }
        Draw::Invoice { lines, rate, usd: u, customer, pdf, when, to } => {
            let (rate, reason) = match rate {
                Rate::Configured => (None, String::new()),
                Rate::Reduced => (Some(Decimal::new(26, 1)), String::new()),
                Rate::Exempt { reason } => (Some(Decimal::ZERO), if reason { "Export".into() } else { String::new() }),
                Rate::Any(r) => (Some(r), String::new()),
            };
            let lines = lines.into_iter().map(|l| Line { description: l.description, quantity: l.quantity, unit_price: l.unit_price }).collect();
            let to = to.map(|i| pick(&i, &partners).unwrap_or_else(|| "zz-none".into()));
            let customer = if to.is_some() { String::new() } else { customer };
            Op::Invoice { date: when.at(today), customer, commodity: usd(u).into(), lines, rate, reason, reference: String::new(), note: String::new(), pdf, more: InvoiceMore { to, ..Default::default() } }
        }
        Draw::Credit { invoice, pdf, when } => {
            let invoice = pick(&invoice, &kind(|k| matches!(k, Kind::Debt(Debt::Issued { .. })))).unwrap_or(1);
            Op::Credit { invoice, date: when.at(today), note: "Wrong".into(), pdf }
        }
        Draw::Pay { debt, part, from_receivable, when } => {
            let open: Vec<EntryId> = debts.iter().copied().filter(|&x| m.open(x, &standing) > Decimal::ZERO).collect();
            let debt = pick(&debt, if open.is_empty() { &ids } else { &open }).unwrap();
            let left = m.open(debt, &standing);
            let amount = match part {
                Part::Open => left,
                Part::Half => round(left / Decimal::TWO, 2),
                Part::Over => left.checked_add(Decimal::ONE).unwrap_or(left),
                Part::Any(q) => q,
            };
            let cost = m
                .debt(debt)
                .filter(|d| d.owed.commodity == "USD")
                .map(|_| eur(amount.checked_mul(Decimal::new(9, 1)).map(|q| round(q, 2)).unwrap_or_default().max(Decimal::new(1, 2))));
            Op::Pay { debt, date: when.at(today), amount, from: if from_receivable { RECEIVABLE } else { BANK }.into(), cost }
        }
        Draw::WriteOff { debt, to, part, when } => {
            let to = pick(&to, &["Expenses:Other", "Income:Sales", INPUT, OUTPUT]).unwrap();
            let debt = pick(&debt, &debts).unwrap_or(1);
            let left = m.open(debt, &standing);
            let amount = match part {
                Part::Open => None,
                Part::Half => Some(round(left / Decimal::TWO, 2)),
                Part::Over => Some(left.checked_add(Decimal::ONE).unwrap_or(left)),
                Part::Any(q) => Some(q),
            };
            Op::WriteOff { debt, date: when.at(today), to: to.into(), amount, credit: false, document: None }
        }
        Draw::Revert { entry, when, number } => {
            let date = when.at(today);
            let number = number.map(|n| n.map_or_else(|| "CN-1".to_string(), |n| format!("{:04}-{n:03}", date.year())));
            Op::Revert { entry: pick(&entry, &ids).unwrap(), date, number, document: None }
        }
        Draw::External { net, usd: u, number, description, due_in, partner, pdf, when } => {
            let date = when.at(today);
            let vat = net.checked_mul(Decimal::new(81, 3)).map(|v| round(v, 2)).unwrap_or_default();
            let total = net.checked_add(vat).unwrap_or(net);
            // Income and VAT in the company's currency (I-E4); owed in USD
            // at a cost of one EUR a dollar.
            let mut owed = Posting::new(RECEIVABLE, total, usd(u));
            if u {
                owed.cost = Some(Amount { quantity: total, commodity: "EUR".into() });
            }
            let mut postings = vec![owed, Posting::new("Income:Sales", -net, "EUR")];
            if !vat.is_zero() {
                postings.push(Posting::new(OUTPUT, -vat, "EUR"));
            }
            let number = match number {
                Printed::Claim(n) => format!("{:04}-{n:03}", date.year()),
                Printed::Text(t) => t,
            };
            let more = ExternalMore { number, due: due_in.and_then(|d| date.checked_add(jiff::Span::new().days(d)).ok()), partner: partner.and_then(|i| pick(&i, &partners)), agreement: None };
            Op::External { date, description, postings, more, document: pdf.map(|h| (h, "pdf".into())) }
        }
        Draw::Record { clears: bits, off } => {
            let key = (m.now(BANK), "EUR".to_string(), today);
            let cleared: BTreeSet<PostingRef> = m.statements.values().flat_map(|s| s.clears.iter().copied()).collect();
            let mut balance = m.statements.iter().rfind(|(k, _)| k.0 == key.0 && k.1 == key.1).map_or(Decimal::ZERO, |(_, s)| s.balance);
            let mut clears = BTreeSet::new();
            let open = m.all_postings().into_iter().filter(|(p, d, x)| x.account == key.0 && x.amount.commodity == "EUR" && *d <= today && !cleared.contains(p));
            for (k, (p, _, posting)) in open.enumerate() {
                if bits >> (k % 64) & 1 == 1 {
                    clears.insert(p);
                    balance = balance.checked_add(posting.amount.quantity).unwrap_or(balance);
                }
            }
            if off {
                balance = balance.checked_add(Decimal::new(1, 2)).unwrap_or(balance);
            }
            Op::Record { account: key.0, commodity: key.1, date: key.2, balance, clears }
        }
        Draw::Unrecord => Op::Unrecord { account: BANK.into(), commodity: "EUR".into() },
        Draw::Company { name, address, country } => Op::Company { name, address, country, tax_id: None },
        Draw::OptionAdd { id, kind, well_formed } => {
            let mut option = PayOption::new(pay_kind(kind));
            match option.kind {
                PayKind::Bank => option.iban = if well_formed { "CH93 0076 2011 6238 5295 7" } else { "CH00 1234" }.into(),
                PayKind::Cash => option.details = if well_formed { "At the till, Mondays" } else { "" }.into(),
                PayKind::Crypto => {
                    option.network = "Bitcoin".into();
                    option.address = if well_formed { "bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq" } else { "" }.into();
                }
            }
            Op::OptionAdd { id, option }
        }
        Draw::OptionEdit { which, rename, kind, label } => {
            let ids: Vec<String> = m.config.payment.keys().cloned().collect();
            let id = pick(&which, &ids).unwrap_or_else(|| "zz-none".into());
            Op::OptionEdit { id, new_id: rename, change: OptionChange { kind: kind.map(pay_kind), label, ..Default::default() } }
        }
        Draw::OptionRemove(which) => {
            let ids: Vec<String> = m.config.payment.keys().cloned().collect();
            Op::OptionRemove { id: pick(&which, &ids).unwrap_or_else(|| "zz-none".into()) }
        }
        Draw::Config(k) => match k {
            Key::ClosedThrough(w) => set("company.closed_through", w.at(today).to_string()),
            Key::VatRate => set("invoice.vat_rate", "7.7".into()),
            Key::Name(s) => set("company.name", s),
            Key::Iban(s) => set("payment.bank.iban", s),
            Key::Flat => set("vat", format!(r#"{{ method = "flat", rate = "6.5", account = "{OUTPUT}" }}"#)),
            Key::Effective => set("vat", format!(r#"{{ method = "effective", input = "{INPUT}", output = "{OUTPUT}" }}"#)),
            Key::Unset(key) => Op::ConfigUnset { key },
            Key::Any(key, value) => Op::ConfigSet { after_today: key == "company.closed_through", key, value },
        },
        Draw::AccountAdd(a) => Op::AccountAdd(a),
        Draw::AccountRemove(i) => Op::AccountRemove(pick(&i, &m.accounts.iter().cloned().collect::<Vec<_>>()).unwrap_or_default()),
        Draw::AccountMove { which, to, when } => Op::AccountMove { from: pick(&which, &m.accounts.iter().cloned().collect::<Vec<_>>()).unwrap_or_default(), to, date: when.at(today) },
        Draw::CommodityAdd(c, p) => Op::CommodityAdd(c, p),
        Draw::CommodityRemove(i) => Op::CommodityRemove(pick(&i, &m.commodities.keys().cloned().collect::<Vec<_>>()).unwrap_or_default()),
        Draw::PriceAdd { q, when } => Op::PriceAdd { of: "USD".into(), date: when.at(today), price: eur(q) },
        Draw::PriceRemove(i) => {
            let (of, date) = pick(&i, &m.prices.keys().cloned().collect::<Vec<_>>()).unwrap_or(("USD".into(), today));
            Op::PriceRemove { of, date }
        }
        Draw::PartnerAdd { id, lines, tax_id, employee, shareholder } => Op::PartnerAdd { id, partner: Partner { lines, tax_id: tax_id.unwrap_or_default(), employee, shareholder } },
        Draw::PartnerEdit { which, name, address, tax_id, employee, shareholder } => Op::PartnerEdit { id: pick(&which, &partners).unwrap_or_else(|| "zz-none".into()), name, address, tax_id, employee, shareholder },
        Draw::PartnerRemove(i) => Op::PartnerRemove { id: pick(&i, &partners).unwrap_or_else(|| "zz-none".into()) },
        Draw::AgreementAdd { id, parties, version } => {
            let parties: Vec<Id> = parties.iter().map(|i| pick(i, &partners).unwrap_or_else(|| "acme".into())).collect();
            Op::AgreementAdd { id, parties, version: version.version(today) }
        }
        Draw::Amend { which, version } => {
            let id = pick(&which, &agreements).unwrap_or_else(|| "zz-none".into());
            Op::Amend { id, version: version.version(today) }
        }
        Draw::AgreementEnd { which, by, on } => {
            let id = pick(&which, &agreements).unwrap_or_else(|| "zz-none".into());
            let on = on.at(today);
            let status = match by.and_then(|i| pick(&i, &agreements)) {
                Some(by) => AgreementStatus::Subsumed { by, on },
                None => AgreementStatus::Terminated { on },
            };
            Op::AgreementEnd { id, status }
        }
        Draw::AgreementRemove(i) => Op::AgreementRemove { id: pick(&i, &agreements).unwrap_or_else(|| "zz-none".into()) },
        Draw::Under { which, party, stranger, pdf, when } => {
            let id = pick(&which, &agreements)?;
            let parties = &m.agreements[&id].parties;
            let to = if stranger { pick(&party, &partners).unwrap_or_else(|| "zz-none".into()) } else { pick(&party, parties).unwrap_or_else(|| "zz-none".into()) };
            let lines = vec![Line { description: "Hosting".into(), quantity: Decimal::ONE, unit_price: Decimal::new(110, 0) }];
            let more = InvoiceMore { to: Some(to), agreement: Some(id), ..Default::default() };
            Op::Invoice { date: when.at(today), customer: String::new(), commodity: "EUR".into(), lines, rate: None, reason: String::new(), reference: String::new(), note: String::new(), pdf, more }
        }
        Draw::Comment { entry, text } => Op::Comment { of: pick(&entry, &ids).unwrap(), text },
        Draw::Uncomment(i) => Op::Uncomment { id: pick(&i, &m.comments.keys().copied().collect::<Vec<_>>()).unwrap_or(1) },
        Draw::Undo => return None,
    })
}

type Outcome = Result<Books, Vec<Violation>>;

/// Runs the plan from fresh books, and hands `each` every step: the state
/// before, the operation (none for undo), what came of it, and the day.
fn run(plan: &[Step], mut each: impl FnMut(&Books, Option<&Op>, &Outcome, Date) -> Result<(), TestCaseError>) -> Result<(), TestCaseError> {
    let mut states = vec![fresh()];
    let mut today = day("2025-12-01");
    for s in plan {
        today = today.checked_add(jiff::Span::new().days(s.advance)).unwrap();
        let m = states.last().unwrap();
        match op(&s.draw, m, today) {
            // Undo, as the model has it: refused for an invoice issued.
            None if states.len() > 1 => {
                let after = states.pop().unwrap();
                match undo(&after, states.last().unwrap()) {
                    Ok(n) => {
                        *states.last_mut().unwrap() = n.clone();
                        each(&after, None, &Ok(n), today)?;
                    }
                    Err(_) => states.push(after),
                }
            }
            None => {}
            Some(o) => {
                let outcome = apply(m, &o, today);
                each(m, Some(&o), &outcome, today)?;
                if let Ok(n) = outcome {
                    states.push(n);
                }
            }
        }
    }
    Ok(())
}

/// Every step taken: the state before, the operation (none for undo), and
/// the state after.
fn walk(plan: &[Step], mut each: impl FnMut(&Books, Option<&Op>, &Books) -> Result<(), TestCaseError>) -> Result<(), TestCaseError> {
    run(plan, |m, op, outcome, _| match outcome {
        Ok(n) => each(m, op, n),
        Err(_) => Ok(()),
    })
}

/// The state a plan ends in, and its last day.
fn end(plan: &[Step]) -> (Books, Date) {
    let (mut last, mut day_) = (fresh(), day("2025-12-01"));
    run(plan, |_, _, outcome, today| {
        if let Ok(n) = outcome {
            last = n.clone();
        }
        day_ = today;
        Ok(())
    })
    .unwrap();
    (last, day_)
}

fn last(plan: &[Step]) -> Books {
    end(plan).0
}

/// G-F1: what a change came to, put onto the books before it, gives the books
/// after it; and the object the books are written as reads back as them.
#[proptest]
fn a_result_gives_the_books_after(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, _, n| {
        // Each comment holds who wrote it, as a line's gives it.
        let mut n = n.clone();
        for c in n.comments.values_mut() {
            c.by = Some(Writer { name: "Anna Nowak".into(), email: "anna@example.com".into(), user: Some("anna".into()), time: 1764590400, tz: "-0130".into() });
        }
        let (was, is) = (object::obj(m), object::obj(&n));
        for (a, b) in [(&was, &is), (&is, &was), (&serde_json::json!({}), &is)] {
            // As a line of the log holds it.
            let d: serde_json::Value = serde_json::from_str(&object::diff(a, b).to_string()).unwrap();
            let mut x = a.clone();
            object::patch(&mut x, &d);
            prop_assert_eq!(&x, b);
        }
        prop_assert_eq!(object::books(&is), Ok(n));
        Ok(())
    })?;
}

/// T2: hledger reads the files, assertions included, and its balances are
/// the model's.
#[proptest(cases = 48)]
fn hledger_agrees(#[strategy(plan())] plan: Vec<Step>) {
    hledger(&last(&plan), None).map_err(TestCaseError::fail)?;
}

/// G-H5: what reverts an entry is worth, in the company's currency, what the
/// entry was booked at, whatever the price has come to since: taken back,
/// the two leave nothing on a report. A price changes before each day.
#[proptest]
fn a_reversal_is_worth_what_it_takes_back(#[strategy(plan())] plan: Vec<Step>, #[strategy(1i64..500)] up: i64, #[strategy(1usize..4)] deep: usize, average: bool) {
    let mut m = last(&plan);
    // A plain entry in dollars, which plans draw none of, and reversals of
    // it, each of the one before, a day apart after all there is.
    let mut day = m.entries.iter().map(|e| e.date).max().unwrap_or(day("2026-01-01"));
    if day > Date::constant(9990, 1, 1) {
        return Ok(());
    }
    m.config.company.cost_method = if average { CostMethod::Average } else { CostMethod::Fifo };
    m.accounts.extend(["Expenses:Other".to_string(), "Assets:Dollars".to_string()]);
    // Accounts of their own, whatever the plan renamed.
    m.renamed.retain(|r| r.from != "Expenses:Other" && r.from != "Assets:Dollars");
    m.hold();
    m.commodities.insert("USD".into(), 2);
    let usd = |a: &str, q: i64| Posting::new(a, Decimal::new(q, 2), "USD");
    let bought = |q: i64, eur: i64| vec![Posting { cost: Some(Amount { quantity: Decimal::new(eur, 2), commodity: "EUR".into() }), ..usd("Assets:Dollars", q) }, Posting::new("Equity:Opening", Decimal::new(-eur, 2), "EUR")];
    let post = |date: Date, postings: Vec<Posting>| Op::Post { date, description: "X".into(), postings, link: Link::default(), document: None };
    m.prices.clear();
    let mut book = |op: Op| apply_in_place(&mut m, &op).map(|()| m.clone()).map_err(TestCaseError::fail);
    book(post(day, bought(10000, 8000)))?;
    let held = book(post(day, bought(3333, 3001)))?;
    day = day.tomorrow().unwrap();
    book(Op::PriceAdd { of: "USD".into(), date: day, price: Amount { quantity: Decimal::new(50 + up, 2), commodity: "EUR".into() } })?;
    let mut n = book(post(day, vec![usd("Expenses:Other", 5001), usd("Assets:Dollars", -5001)]))?;
    let spent = n.entries.len();
    for i in 0..deep {
        day = day.tomorrow().unwrap();
        book(Op::PriceAdd { of: "USD".into(), date: day, price: Amount { quantity: Decimal::new(50 + up * (i as i64 + 2), 2), commodity: "EUR".into() } })?;
        let of = n.entries.len();
        n = book(Op::Revert { entry: of, date: day, number: None, document: None })?;
        let (was, is) = (n.postings(of), n.postings(of + 1));
        prop_assert_eq!(was.iter().map(Posting::negated).collect::<Vec<_>>(), is);
    }
    // Taken back, every account is worth what it was.
    let worths = |m: &Books| {
        let mut w: BTreeMap<Account, Decimal> = BTreeMap::new();
        m.all_postings().into_iter().for_each(|(.., p)| *w.entry(p.account.clone()).or_default() += p.worth());
        w.retain(|_, q| !q.is_zero());
        w
    };
    prop_assert_eq!(worths(&n) == worths(&held), deep % 2 == 1, "{:?}", n.postings(spent));
}

/// G-H2, G-H5: what one of a commodity is worth, on a day, is what hledger
/// says by `-X`, whatever prices there are between, declared or the other
/// way round: an entry is booked at what a report shows it at.
#[proptest(cases = 48)]
fn prices_are_worked_out_as_hledger_does(#[strategy(proptest::collection::vec((0usize..6, 1usize..6, 1i8..28, 1i64..5000), 0..14))] drawn: Vec<(usize, usize, i8, i64)>) {
    const ALL: [&str; 6] = ["EUR", "AAA", "BTC", "CHF", "USD", "ZZZ"];
    let mut m = fresh();
    for (of, by, d, q) in drawn {
        let to = ALL[(of + by) % ALL.len()];
        m.prices.insert((ALL[of].into(), Date::constant(2026, 1, d)), Amount { quantity: Decimal::new(q, 2), commodity: to.into() });
    }
    let mut text: String = m.prices.iter().map(|((c, d), p)| format!("P {d} {c} {} {}\n", p.quantity, p.commodity)).collect();
    // Beside the six, an account for each, holding enough that hledger's
    // digits tell.
    for c in &ALL[1..] {
        text += &format!("2026-01-28 x\n    a:{c}    1000.00000000 {c}\n    b:{c}\n");
    }
    let path = std::env::temp_dir().join(format!("abo-prices-{}.journal", std::process::id()));
    std::fs::write(&path, text).unwrap();
    for day in ["2026-01-10", "2026-01-28"] {
        let d: Date = day.parse().unwrap();
        // As of `d`: the prices by then alone, at the entry's own day.
        let o = Command::new("hledger").arg("-f").arg(&path).args(["bal", "^a:", "-N", "--flat", "-O", "csv", "--layout=bare", &format!("--value={day},EUR")]).output().unwrap();
        prop_assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let said = String::from_utf8(o.stdout).unwrap();
        for c in &ALL[1..] {
            let row = said.lines().find(|l| l.starts_with(&format!("\"a:{c}\""))).unwrap_or_default().replace('"', "");
            let cells: Vec<&str> = row.split(',').collect();
            let theirs = (cells.get(1) == Some(&"EUR")).then(|| cells[2].parse::<Decimal>().unwrap());
            let ours = m.rate(c, d).map(|r| r * Decimal::ONE_THOUSAND);
            let near = match (ours, theirs) {
                (Some(a), Some(b)) => (a - b).abs() <= (b.abs() * Decimal::new(1, 6)).max(Decimal::new(1, 2)),
                (a, b) => a.is_none() && b.is_none_or(|b| b.is_zero()),
            };
            prop_assert!(near, "{c} on {d}: {ours:?}, hledger {theirs:?}\n{:?}", m.prices);
        }
    }
    let _ = std::fs::remove_file(&path);
}

/// §2.3: an entry never changes once added — neither what it holds nor what
/// follows from it: its postings and its number.
#[proptest]
fn entries_never_change(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        if op.is_some() {
            prop_assert!(n.entries.len() >= m.entries.len());
            prop_assert_eq!(&n.entries[..m.entries.len()], &m.entries[..]);
            for id in 1..=m.entries.len() {
                let ps: Vec<_> = m.postings(id).into_iter().map(|p| Posting { account: n.now(&p.account), ..p }).collect();
                prop_assert_eq!(n.postings(id), ps, "the postings of {}", id);
                prop_assert_eq!(n.number(id), m.number(id), "the number of {}", id);
            }
        }
        Ok(())
    })?;
}

/// N2 and N6: what is on or before `closed_through` stays as it was — no
/// entry, statement or price there comes or goes, and so every balance there
/// is the same — and the date does not move back.
#[proptest]
fn closed_periods_stay_closed(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        let Some(c) = m.config.company.closed_through.filter(|_| op.is_some()) else { return Ok(()) };
        prop_assert!(n.config.company.closed_through >= Some(c));
        let through = |b: &Books| {
            let entries: Vec<&Entry> = b.entries.iter().filter(|e| e.date <= c).map(|e| &**e).collect();
            let statements: Vec<_> = b.statements.iter().filter(|(k, _)| k.2 <= c).collect();
            let prices: Vec<_> = b.prices.iter().filter(|(k, _)| k.1 <= c).collect();
            let mut balances: BTreeMap<(Account, Commodity), Decimal> = BTreeMap::new();
            for (_, _, p) in b.all_postings().into_iter().filter(|(_, d, _)| *d <= c) {
                // By its name then, as a report of the period has it.
                *balances.entry((b.name_on(&p.account, c), p.amount.commodity)).or_default() += p.amount.quantity;
            }
            // Not those a reverted entry left, which may be booked again later.
            let standing = m.standing();
            let kept = m.documents.iter().filter(|(_, d)| d.date <= c && d.entry().or(d.invoice()).is_some_and(|of| standing[of]));
            let documents: Vec<_> = kept.map(|(h, _)| (h, b.documents.get(h).map(|d| d.date))).collect();
            format!("{entries:?}{statements:?}{prices:?}{balances:?}{documents:?}")
        };
        prop_assert_eq!(through(m), through(n));
        Ok(())
    })?;
}

/// I-P3: on every account a debt is on, the balance is what the debts there
/// have open — so what Bills and Invoices show open and the books agree.
#[proptest]
fn open_debts_are_the_balances(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        let standing = n.standing();
        let mut open: BTreeMap<(Account, Commodity), Decimal> = BTreeMap::new();
        for d in 1..=n.entries.len() {
            // On the accounts a debt stands on: one whose debts are all
            // reverted takes plain entries again (I-P3).
            if let Some(debt) = n.debt(d).filter(|_| standing[d]) {
                *open.entry((debt.account, debt.owed.commodity)).or_default() += debt.sign * n.open(d, &standing);
            }
        }
        let balances = n.balances();
        for (key, q) in open {
            prop_assert_eq!(balances.get(&key).copied().unwrap_or_default(), q, "{} in {}", key.0, key.1);
        }
        Ok(())
    })?;
}

#[derive(Arbitrary, Debug, Clone)]
pub enum Edit {
    Insert(Index, #[strategy(arb::<char>())] char),
    Space(Index),
    Delete(Index),
    Case(Index),
    /// A number past the bound, that a `Decimal` still holds.
    Digits(Index),
    /// The whole file, as anything at all.
    Replace(#[strategy(arb::<String>())] String),
}

/// §8: an edit to canonical files is noticed — they are not `render(m)`,
/// which the store compares them with.
#[proptest]
fn edits_are_noticed(#[strategy(plan())] plan: Vec<Step>, file: Index, edit: Edit) {
    let m = last(&plan);
    let f = edited(&m, &file, &edit);
    prop_assert_ne!(&f, &render(&m), "an edit changes the files");
}

/// Refusing everything would pass the rest: of the steps 100 plans draw, at
/// least a third are taken.
#[test]
fn enough_is_taken() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let (mut taken, mut drawn) = (0, 0);
    for _ in 0..100 {
        let plan = vec(any::<Step>(), 60).new_tree(&mut runner).unwrap().current();
        drawn += plan.len();
        walk(&plan, |_, _, _| {
            taken += 1;
            Ok(())
        })
        .unwrap();
    }
    assert!(taken * 3 >= drawn, "only {taken} of {drawn} steps were taken");
}

/// Every account's balance in every commodity, of what is dated on or before
/// `through`, nought left out.
fn balances_through(m: &Books, through: Date) -> BTreeMap<(Account, Commodity), Decimal> {
    let mut b = BTreeMap::new();
    for (_, _, p) in m.all_postings().into_iter().filter(|(_, d, _)| *d <= through) {
        *b.entry((p.account, p.amount.commodity)).or_insert(Decimal::ZERO) += p.amount.quantity;
    }
    b.retain(|_, q: &mut Decimal| !q.is_zero());
    b
}

/// The rules MODEL.md defines: each `**I-..**` and `**N.**` it opens a rule
/// with, but those it says are now another.
fn rules() -> BTreeSet<String> {
    let doc = include_str!("../../MODEL.md");
    doc.split("- **")
        .skip(1)
        .filter_map(|r| r.split_once("**").filter(|(_, rest)| !rest.starts_with(" is now")).map(|(code, _)| code))
        .filter(|c| c.starts_with("I-") || c.starts_with('N') && c[1..].parse::<u8>().is_ok())
        .map(String::from)
        .collect()
}

/// T2 at any day, not only the last: hledger's balances through a date one of
/// the entries has are the model's.
#[proptest(cases = 32)]
fn hledger_agrees_through_any_date(#[strategy(plan())] plan: Vec<Step>, at: Index) {
    let m = last(&plan);
    let dates: Vec<Date> = m.entries.iter().map(|e| e.date).collect();
    let Some(d) = pick(&at, &dates) else { return Ok(()) };
    hledger(&m, Some(d)).map_err(TestCaseError::fail)?;
}

/// §5: each operation changes its own part of the state and nothing else, by
/// one: an entry, a document, a statement, a declaration, the configuration.
/// A bill may also link one document, to itself.
#[proptest]
fn each_operation_changes_only_its_part(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        let Some(op) = op else { return Ok(()) };
        let changed: Vec<&str> = [
            ("config", m.config != n.config),
            ("accounts", m.accounts != n.accounts),
            ("commodities", m.commodities != n.commodities),
            ("prices", m.prices != n.prices),
            ("entries", m.entries != n.entries),
            ("statements", m.statements != n.statements),
            ("documents", m.documents != n.documents),
            ("partners", m.partners != n.partners),
            ("agreements", m.agreements != n.agreements),
            ("comments", m.comments != n.comments),
            ("renamed", m.renamed != n.renamed),
        ]
        .into_iter()
        .filter(|(_, c)| *c)
        .map(|(k, _)| k)
        .collect();
        let grows = |a: usize, b: usize| b as i64 - a as i64;
        // The first price of what it exchanges, on its day (§2.2).
        if let (Some(e), false) = (n.entries.get(m.entries.len()), m.prices == n.prices) {
            let new: Vec<_> = n.prices.iter().filter(|(k, p)| m.prices.get(*k) != Some(p)).collect();
            prop_assert!(new.iter().all(|((c, d), _)| *d == e.date && m.rate(c, *d).is_none() && !m.prices.contains_key(&(c.clone(), *d))) && n.prices.len() == m.prices.len() + new.len(), "{:?} declared {:?}", op, new);
        }
        let (part, by): (&[&str], i64) = match op {
            // An account in a commodity the entry posts to is declared
            // with it, if it is not: `Assets:Bank:CHF` (N12).
            // A credit note written elsewhere, its PDF with it.
            Op::Post { .. } | Op::Credit { .. } | Op::Pay { .. } | Op::WriteOff { .. } | Op::Revert { .. } => {
                let new: Vec<_> = n.accounts.difference(&m.accounts).collect();
                prop_assert!(m.accounts.is_subset(&n.accounts) && new.iter().all(|a| (n.base_of(a) != a.as_str() || exchange(n, a)) && n.postings(n.entries.len()).iter().any(|p| &&p.account == a)), "{:?} declared {:?}", op, new);
                (&["entries", "documents", "accounts", "prices"], grows(m.entries.len(), n.entries.len()))
            }
            // A debt in another commodity declares the account it is owed
            // on, if it is not: of its own for that commodity (N12).
            Op::Invoice { .. } | Op::Bill { .. } | Op::External { .. } => {
                let new: Vec<_> = n.accounts.difference(&m.accounts).collect();
                prop_assert!(m.accounts.is_subset(&n.accounts) && new.iter().all(|a| n.debt(n.entries.len()).is_some_and(|d| &&d.account == a) || ((n.base_of(a) != a.as_str() || exchange(n, a)) && n.postings(n.entries.len()).iter().any(|p| &&p.account == a))), "{:?} declared {:?}", op, new);
                (&["entries", "documents", "accounts", "prices"], grows(m.entries.len(), n.entries.len()))
            }
            Op::File { .. } => (&["documents"], grows(m.documents.len(), n.documents.len())),
            Op::Unfile { .. } => (&["documents"], -grows(m.documents.len(), n.documents.len())),
            Op::Record { .. } => (&["statements", "accounts"], grows(m.statements.len(), n.statements.len())),
            Op::Unrecord { .. } => (&["statements"], -grows(m.statements.len(), n.statements.len())),
            Op::ConfigSet { .. } | Op::ConfigUnset { .. } | Op::Company { .. } | Op::OptionRemove { .. } => (&["config"], 1),
            // An option's account is declared along with it, if it is not.
            Op::OptionAdd { .. } | Op::OptionEdit { .. } => {
                let new: Vec<_> = n.accounts.difference(&m.accounts).collect();
                prop_assert!(m.accounts.is_subset(&n.accounts) && new.iter().all(|a| n.config.payment.values().any(|o| &&o.account == a)), "{:?} declared {:?}", op, new);
                (&["config", "accounts"], 1)
            }
            Op::AccountAdd(_) => (&["accounts"], grows(m.accounts.len(), n.accounts.len())),
            Op::AccountRemove(_) => (&["accounts"], -grows(m.accounts.len(), n.accounts.len())),
            // The names, and nothing booked.
            Op::AccountMove { .. } => (&["accounts", "config", "renamed"], 1),
            Op::CommodityAdd(..) => (&["commodities"], grows(m.commodities.len(), n.commodities.len())),
            Op::CommodityRemove(_) => (&["commodities"], -grows(m.commodities.len(), n.commodities.len())),
            Op::PriceAdd { .. } => (&["prices"], grows(m.prices.len(), n.prices.len())),
            Op::PriceRemove { .. } => (&["prices"], -grows(m.prices.len(), n.prices.len())),
            Op::PartnerAdd { .. } => (&["partners"], grows(m.partners.len(), n.partners.len())),
            Op::PartnerEdit { .. } => (&["partners"], 1),
            Op::PartnerRemove { .. } => (&["partners"], -grows(m.partners.len(), n.partners.len())),
            Op::AgreementAdd { .. } => (&["agreements"], grows(m.agreements.len(), n.agreements.len())),
            Op::Amend { id, .. } => (&["agreements"], grows(m.agreements[id].versions.len(), n.agreements[id].versions.len())),
            Op::AgreementEnd { .. } => (&["agreements"], 1),
            // With its own signed copies (G-T2).
            Op::AgreementRemove { .. } => (&["agreements", "documents"], -grows(m.agreements.len(), n.agreements.len())),
            Op::Comment { .. } => (&["comments"], grows(m.comments.len(), n.comments.len())),
            Op::Uncomment { .. } => (&["comments"], -grows(m.comments.len(), n.comments.len())),
        };
        prop_assert!(changed.iter().all(|c| part.contains(c)), "{:?} changed {:?}", op, changed);
        prop_assert_eq!(by, 1, "{:?} does not change its part by one", op);
        if let Op::Bill { .. } = op {
            let relinked: Vec<_> = m.documents.iter().filter(|(h, d)| n.documents.get(*h) != Some(d)).collect();
            prop_assert!(relinked.len() <= 1);
            for (h, d) in relinked {
                // Booked again, it keeps the bill it was the document of.
                let was = d.was.iter().copied().chain(d.entry()).collect();
                prop_assert_eq!(&n.documents[h], &Document { of: Some(Of::Entry(n.entries.len())), was, ..d.clone() });
            }
            prop_assert_eq!(m.documents.len(), n.documents.len());
        }
        Ok(())
    })?;
}

/// An entry moves the balances by its postings, and by nothing else.
#[proptest]
fn balances_move_by_the_new_entry(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        if op.is_none() {
            return Ok(());
        }
        if n.entries.len() == m.entries.len() {
            let called: BTreeMap<_, _> = m.balances().into_iter().map(|((a, c), q)| ((n.now(&a), c), q)).collect();
            prop_assert_eq!(called, n.balances());
            return Ok(());
        }
        let mut expected = m.balances();
        for p in n.postings(n.entries.len()) {
            *expected.entry((p.account, p.amount.commodity)).or_default() += p.amount.quantity;
        }
        expected.retain(|_, q| !q.is_zero());
        prop_assert_eq!(n.balances(), expected);
        Ok(())
    })?;
}

/// N1: nothing added is dated after the day it is added.
#[proptest]
fn nothing_is_dated_after_today(#[strategy(plan())] plan: Vec<Step>) {
    run(&plan, |m, op, outcome, today| {
        if let (Some(_), Ok(n)) = (op, outcome) {
            prop_assert!(n.entries[m.entries.len()..].iter().all(|e| e.date <= today));
            prop_assert!(n.statements.keys().filter(|k| !m.statements.contains_key(*k)).all(|k| k.2 <= today));
            prop_assert!(n.prices.keys().filter(|k| !m.prices.contains_key(*k)).all(|k| k.1 <= today));
            prop_assert!(n.documents.iter().filter(|(h, d)| m.documents.get(*h) != Some(*d)).all(|(_, d)| d.date <= today));
        }
        Ok(())
    })?;
}

/// G-P3: under the VAT method in force when an entry is added, input VAT is
/// posted to by bills, output VAT by invoices, a flat rate's account by
/// neither; each also by plain entries, which settle with the tax office, and
/// by reversals and credit notes, which undo what was booked under the method
/// of its day; and none by a payment or a write-off.
#[proptest]
fn vat_accounts_move_as_the_method_says(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        if op.is_none() || n.entries.len() == m.entries.len() {
            return Ok(());
        }
        let id = n.entries.len();
        let kind = &n.entries[id - 1].kind;
        let by_hand = matches!(kind, Kind::Plain(..) | Kind::Reversal { .. });
        let allowed = |a: &str| -> bool {
            match &m.config.vat {
                Vat::Effective { input, .. } if a == input => by_hand || matches!(kind, Kind::Debt(Debt::Received(Received { side: Side::ToPay, .. }))),
                Vat::Effective { output, .. } if a == output => by_hand || matches!(kind, Kind::Debt(Debt::Issued { .. }) | Kind::Debt(Debt::Received(Received { side: Side::ToCollect, .. }))),
                Vat::Flat { account, .. } if a == account => by_hand,
                _ => true,
            }
        };
        for p in n.postings(id) {
            prop_assert!(allowed(&p.account), "{:?} posts to {} under {:?}", op, p.account, m.config.vat);
        }
        Ok(())
    })?;
}

/// Every refusal names a rule MODEL.md defines, or `OP`: an operation that
/// does not apply to what it names.
#[proptest]
fn refusals_name_a_rule(#[strategy(plan())] plan: Vec<Step>) {
    let rules = rules();
    run(&plan, |_, _, outcome, _| {
        if let Err(v) = outcome {
            prop_assert!(!v.is_empty());
            for v in v {
                prop_assert!(v.code == "OP" || rules.contains(v.code), "{} is not a rule MODEL.md defines", v.code);
            }
        }
        Ok(())
    })?;
}

/// `commands` in turn on books `m`, as their logged words say: what refuses
/// the last of them, for `offers`.
fn applied(m: &Books, commands: &[Vec<String>], today: Date) -> Option<Vec<Violation>> {
    let (last, first) = commands.split_last()?;
    let mut n = m.clone();
    for c in first {
        for op in crate::command::ops(c, &n, None).ok()? {
            n = apply(&n, &op, today).ok()?;
        }
    }
    for op in crate::command::ops(last, &n, None).ok()? {
        match apply(&n, &op, today) {
            Ok(next) => n = next,
            Err(v) => return Some(v),
        }
    }
    Some(vec![])
}

/// Whether the books take the commands `text` offers, each on those before
/// it: tried in memory, on the state alone (`apply`). One with a blank
/// left, one that only reads, and one whose words leave a default to the
/// command itself are not tried: None where none is.
fn takes(m: &Books, text: &str, today: Date) -> Option<Result<(), String>> {
    let mut n = m.clone();
    let mut tried = false;
    // In backticks, as abo writes one it offers.
    for cmd in text.split('`').skip(1).step_by(2).filter(|c| c.starts_with("abo ")) {
        if cmd.contains('<') && cmd.contains('>') || cmd.contains("...") {
            continue;
        }
        let Some(argv) = crate::command::unshell(cmd).filter(|a| !a.iter().all(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '-'))) else { continue };
        // As given, else on today, the day a command takes where it is
        // given none.
        let mut dated = argv.clone();
        dated.insert(1, format!("--date={today}"));
        let Some(ops) = [&argv, &dated].into_iter().find_map(|a| crate::command::ops(a, &n, None).ok()) else { continue };
        for op in ops {
            tried = true;
            match apply(&n, &op, today) {
                Ok(next) => n = next,
                Err(v) => return Some(Err(format!("`{cmd}`: {}", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("; ")))),
            }
        }
    }
    tried.then_some(Ok(()))
}

/// Every command a refusal offers, under "Try:" or in its reasons, is one
/// the books take (G-O16), where a constant in a message is likeliest to be
/// wrong, which random histories seldom meet: the accounts
/// books open with moved, settings unset, a commodity priced to many places,
/// in every combination; and in each, commands that name what was there.
#[test]
fn an_offer_is_taken_whole_whatever_was_moved() {
    let today = day("2026-06-01");
    let said = |t: &str| crate::command::unshell(&format!("abo {t}")).unwrap();
    let changes: [&[&str]; 8] = [
        &["account move --date=2026-03-10 -- Liabilities:Payable Liabilities:Creditors"],
        &["config unset -- bill.payable"],
        &["account move --date=2026-03-10 -- Assets:Bank Assets:Current"],
        &["account move --date=2026-03-10 -- Expenses:General Expenses:Parts"],
        &["account move --date=2026-03-10 -- Assets:Receivable Assets:Debtors"],
        &["account move --date=2026-03-10 -- Income:Sales Income:Work"],
        &["commodity add -- BTC 8", "account add -- Assets:Wallet", "price add -- 2026-02-01 BTC 80000.12 EUR"],
        &["bill --date=2026-03-02 --desc=Old -- 'Expenses:General 5' Liabilities:Payable", "pay --date=2026-03-03 --amount=5 --from=Assets:Bank -- 1", "account add -- Expenses:ExchangeLosses"],
    ];
    let tries = [
        "bill --date=2026-04-01 --desc=A -- 'Expenses:General 8' Assets:Bank",
        "bill --date=2026-04-01 --desc=A -- 'Expenses:Parts 8' Assets:Current",
        "bill --date=2026-04-01 --desc=A -- 'Expenses:General 8' 'Assets:Bank -8'",
        "bill --date=2026-04-01 --desc=A -- 'Expenses:General 8' Liabilities:Payable",
        "bill --date=2026-04-01 --desc=A -- 'Expenses:Parts 8' Income:Work",
        "bill --date=2026-04-01 --desc=A -- 'Expenses:Parts 0.12345678 BTC @ 80000.12 EUR' 'Liabilities:Creditors -9876.56 EUR'",
        "bill --date=2026-04-01 --desc=A -- 'Expenses:General 0.12345678 BTC' Liabilities:Payable",
        "post --date=2026-04-01 --desc=A -- 'Assets:Wallet 0.12345678 BTC @ 80000.12 EUR' 'Assets:Bank -9876.56 EUR'",
        "post --date=2026-04-01 --desc=A -- 'Assets:Wallet 0.12345678 BTC @ 80000.12 EUR' 'Assets:Current -9876.56 EUR'",
        "post --date=2026-04-01 --desc=A -- 'Assets:Bank 5' Equity:Opening",
        "post --date=2026-04-01 --desc=A -- 'Liabilities:Payable 5' Assets:Bank",
        "post --date=2026-04-01 --desc=A -- 'Expenses:Genral 5 USD' Assets:Bank",
        "post --date=2026-04-01 --desc=A -- 'Assets:Wallet 1 BTC' 'Assets:Bank -5 USD'",
        "account move --date=2026-04-01 -- Expenses:General Expenses:New",
        "account add -- Liabilities:Payable",
        "account remove -- Expenses:General",
        "account remove -- Assets:Bank",
        "commodity remove -- BTC",
        "config set -- bill.payable Liabilities:Payable",
        "config set -- bill.payable Assets:Bank",
        "config set -- invoice.receivable Assets:Receivable",
        "config set -- invoice.income Income:Sales",
        "pay --date=2026-04-01 --amount=5 --from=Assets:Bank -- 1",
    ];
    let (mut tried, mut wrong) = (0, BTreeSet::new());
    for on in 0u32..1 << changes.len() {
        let mut m = crate::store::opening(fresh().config);
        // The bill first, which the moves after it are of.
        for c in changes.iter().enumerate().rev().filter(|(i, _)| on & (1 << i) != 0).flat_map(|(_, c)| c.iter()) {
            for op in crate::command::ops(&said(c), &m, None).unwrap() {
                if let Ok(n) = apply(&m, &op, today) {
                    m = n;
                }
            }
        }
        for t in tries {
            let Ok(ops) = crate::command::ops(&said(t), &m, None) else { continue };
            let Some(Err(v)) = ops.first().map(|op| apply(&m, op, today)) else { continue };
            for x in &v {
                if let Some(Err(why)) = takes(&m, &x.what, today) {
                    wrong.insert(format!("{t}\n  says: {}\n  refused: {why}", x.what));
                }
            }
            let typed = said(t)[..].to_vec();
            for (offer, still) in crate::cli::offer::offers(&m, &typed, &v, |o| applied(&m, o, today)) {
                tried += 1;
                assert!(!offer.iter().flatten().any(|w| w == "--again" && !typed.contains(w)), "{t}: {offer:?} says it for the person");
                // Refused still, for what was not said yet.
                assert!(still.iter().all(|x| v.iter().all(|y| x.code != y.code)), "{t}: {offer:?}: {still:?}");
                // Made one after another, the last of them that command.
                let mut n = m.clone();
                for c in &offer[..offer.len() - usize::from(!still.is_empty())] {
                    for op in crate::command::ops(c, &n, None).unwrap() {
                        n = apply(&n, &op, today).unwrap_or_else(|v| panic!("{t}\n  offers {offer:?}: {v:?}"));
                    }
                }
                assert_eq!(offer.last().unwrap()[0], typed[0], "{t}: {offer:?}");
            }
        }
    }
    assert!(wrong.is_empty(), "{} offers refused:\n{}", wrong.len(), wrong.into_iter().take(12).collect::<Vec<_>>().join("\n"));
    assert!(tried > 500, "{tried} offers");
}

/// Every text an operation was given, and every text the books hold that a
/// message may repeat: these may hold anything, a quote or a backslash too.
fn given_texts(m: &Books, op: &Op) -> Vec<String> {
    let mut v: Vec<String> = m.entries.iter().map(|e| e.description.clone()).collect();
    v.extend(m.accounts.iter().cloned());
    v.extend(m.commodities.keys().cloned());
    v.extend(m.documents.iter().map(|(h, d)| d.path(h)));
    v.extend(m.config.payment.iter().flat_map(|(id, o)| [id.clone(), o.iban.clone(), o.bic.clone(), o.account.clone()]));
    v.extend([m.config.company.name.clone(), m.config.invoice.receivable.clone(), m.config.invoice.income.clone()]);
    v.extend(m.partners.keys().cloned().chain(m.agreements.keys().cloned()));
    v.extend(m.agreements.values().flat_map(|a| a.parties.iter().cloned()));
    let postings = |ps: &[Posting]| ps.iter().flat_map(|p| [p.account.clone(), p.amount.commodity.clone()]).collect::<Vec<_>>();
    match op {
        Op::Post { description, postings: ps, .. } => v.extend([vec![description.clone()], postings(ps)].concat()),
        Op::File { sha256, name, ext, .. } => v.extend([sha256.clone(), name.clone(), ext.clone()]),
        Op::Unfile { sha256 } => v.push(sha256.clone()),
        Op::Bill { description, postings: ps, document, more, .. } => v.extend([vec![description.clone(), more.number.clone()], postings(ps), document.iter().cloned().collect()].concat()),
        Op::External { description, postings: ps, more, .. } => v.extend([vec![description.clone(), more.number.clone()], postings(ps)].concat()),
        Op::Invoice { customer, commodity, lines, reason, reference, note, pdf, more, .. } => {
            v.extend([customer.clone(), commodity.clone(), reason.clone(), reference.clone(), note.clone(), pdf.clone(), more.customer_tax_id.clone()]);
            v.extend(lines.iter().map(|l| l.description.clone()));
            v.extend(more.pay_to.iter().cloned());
        }
        Op::Credit { note, pdf, .. } => v.extend([note.clone(), pdf.clone()]),
        Op::Pay { from, cost, .. } => v.extend([from.clone()].into_iter().chain(cost.iter().map(|c| c.commodity.clone()))),
        Op::WriteOff { to, .. } => v.push(to.clone()),
        Op::Record { account, commodity, .. } | Op::Unrecord { account, commodity } => v.extend([account.clone(), commodity.clone()]),
        Op::ConfigSet { key, value, .. } => v.extend([key.clone(), value.clone()]),
        Op::ConfigUnset { key } => v.push(key.clone()),
        Op::Company { .. } | Op::OptionAdd { .. } | Op::OptionEdit { .. } | Op::OptionRemove { .. } | Op::Revert { .. } => {}
        Op::AccountAdd(a) | Op::AccountRemove(a) | Op::CommodityAdd(a, _) | Op::CommodityRemove(a) => v.push(a.clone()),
        Op::AccountMove { from, to, .. } => v.extend([from.clone(), to.clone()]),
        Op::PriceAdd { of, price, .. } => v.extend([of.clone(), price.commodity.clone()]),
        Op::PriceRemove { of, .. } => v.push(of.clone()),
        Op::PartnerAdd { id, partner } => v.extend([id.clone(), partner.lines.clone(), partner.tax_id.clone()]),
        Op::PartnerEdit { id, name, address, tax_id, .. } => v.extend([Some(id.clone()), name.clone(), address.clone(), tax_id.clone()].into_iter().flatten()),
        Op::PartnerRemove { id } | Op::AgreementRemove { id } => v.push(id.clone()),
        // A template's fields, and each line of them, are quoted as given.
        Op::Amend { id, version } => v.extend([id.clone()].into_iter().chain(template_texts(version))),
        Op::AgreementAdd { id, parties, version } => v.extend([vec![id.clone()], parties.clone(), template_texts(version)].concat()),
        Op::Comment { text, .. } => v.push(text.clone()),
        Op::Uncomment { .. } => {}
        Op::AgreementEnd { id, status } => v.extend([Some(id.clone()), match status {
            AgreementStatus::Subsumed { by, .. } => Some(by.clone()),
            _ => None,
        }].into_iter().flatten()),
    }
    let shown: Vec<String> = v.iter().map(|t| super::explain::shown(t)).collect();
    v.extend(shown);
    v.retain(|t| !t.is_empty());
    v.sort_by_key(|t| std::cmp::Reverse(t.len()));
    v
}

fn template_texts(v: &Version) -> Vec<String> {
    v.template.iter().flatten().flat_map(|(_, t)| t.lines().map(str::to_string).chain([t.clone()]).collect::<Vec<_>>()).collect()
}

/// The number written after `word` wherever it stands in `what`, and the
/// text it is written as: digits, and dashes between them.
fn numbers_after<'a>(what: &'a str, word: &str) -> Vec<&'a str> {
    what.match_indices(word)
        .filter(|(i, _)| !what[..*i].ends_with(|c: char| c.is_alphanumeric()))
        .map(|(i, _)| {
            let rest = &what[i + word.len()..];
            &rest[..rest.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(rest.len())]
        })
        .filter(|t| t.starts_with(|c: char| c.is_ascii_digit()))
        .collect()
}

/// G-O10: a refusal speaks of what the operation was given and of the books
/// before it. It names no entry that is not there yet — the entry refused is
/// not; an invoice or a credit note by its number, never by its id; and it
/// quotes nothing as Rust's debug format does, with quotes and backslashes,
/// but where the text given holds them.
#[proptest]
fn refusals_speak_of_the_books_before(#[strategy(plan())] plan: Vec<Step>) {
    run(&plan, |m, op, outcome, _| {
        let (Some(op), Err(v)) = (op, outcome) else { return Ok(()) };
        let given = given_texts(m, op);
        for x in v {
            let w = &x.what;
            for word in ["entry ", "entries ", "bill ", "payment "] {
                for t in numbers_after(w, word) {
                    let id: usize = t.parse().unwrap_or(0);
                    prop_assert!((1..=m.entries.len()).contains(&id), "{} names {}{}, and there are {} entries: {:?}", x, word, t, m.entries.len(), op);
                }
            }
            for word in ["invoice ", "credit note "] {
                for t in numbers_after(w, word) {
                    // abo's number, or the one an external invoice prints.
                    let numbered = t.len() == 9 && t.as_bytes()[4] == b'-' && !t[5..].contains('-');
                    let printed = (1..=m.entries.len()).any(|id| m.entries[id - 1].kind.printed().is_some_and(|p| p == t || w.contains(&format!("{word}{p}"))));
                    prop_assert!(numbered || printed, "{} names {}{} by its id: {:?}", x, word, t, op);
                }
            }
            // What was given, as given and as printed, its hidden characters `?`;
            // an account's name too as it should be written, each part begun
            // by a capital, spaces and `;` taken out (I-A0), as given and as
            // printed; a supplier's number as it should be written, without
            // its commas, spaces and hidden characters (I-B3). A dotted key
            // is quoted a segment at a time too, and a key or its value without
            // its backticks, which mark a command to type (`config_edit`).
            let capital = |t: &str| t.split(':').map(|s| { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(":");
            let given: Vec<String> = given.iter().flat_map(|t| t.split('.').chain([t.as_str()]).flat_map(|t| [t.to_string(), super::explain::shown(t), super::explain::shown(t).replace('`', ""), capital(t), super::explain::shown(&super::check::canonical_account(t)), t.chars().filter(|c| !super::hidden(*c) && !matches!(c, ',' | ' ')).collect()]).collect::<Vec<_>>()).filter(|t| !t.is_empty()).collect();
            // And the number an invoice of the books has printed on it.
            let given = given.into_iter().chain(m.entries.iter().filter_map(|e| e.kind.printed().map(|p| super::explain::shown(&p))));
            // The longest first: a shorter one inside it, `NzU6` in `NzU6"`,
            // would leave a part of it behind.
            let mut given: Vec<String> = given.collect();
            given.sort_by_key(|t| std::cmp::Reverse(t.len()));
            let mut rest = w.clone();
            for t in &given {
                rest = rest.replace(t.as_str(), "");
            }
            prop_assert!(!rest.contains('"') && !rest.contains('\\'), "{} quotes as Rust does: {:?}", x, op);
            prop_assert!(!w.ends_with('.') || given.iter().any(|t| w.ends_with(t.as_str())), "{} ends in a full stop", x);
        }
        Ok(())
    })?;
}

/// MODEL.md §3: every test a guarantee or a message names exists, and every
/// test is named by one.
#[test]
fn every_guarantee_is_tested() {
    let doc = crate::docs::MODEL;
    // abo-web's, `abo-web::name`, are checked in abo-web.
    let named: BTreeSet<&str> = doc
        .lines()
        .filter(|l| l.starts_with("| G-") || l.starts_with("| M-"))
        .flat_map(|l| l.rsplit('|').nth(1).unwrap().split('`').skip(1).step_by(2))
        .filter(|n| !n.contains("::"))
        .collect();
    let code = [include_str!("tests.rs"), include_str!("../cli_tests.rs"), include_str!("change.rs"), include_str!("worth.rs"), include_str!("../input.rs"), include_str!("../cli/offer.rs")].concat();
    let mut tests = BTreeSet::new();
    // Spelled apart, so as not to find themselves.
    let (proptest, test) = (["#[", "proptest"].concat(), ["#[", "test]"].concat());
    for (i, _) in code.match_indices(&proptest).chain(code.match_indices(&test)) {
        let after = &code[i..];
        let name = after[after.find("fn ").unwrap() + 3..].split('(').next().unwrap();
        tests.insert(name);
    }
    assert!(named.len() > 40, "{named:?}");
    assert_eq!(named.difference(&tests).collect::<Vec<_>>(), Vec::<&&str>::new(), "named in §3, and no such property");
    assert_eq!(tests.difference(&named).collect::<Vec<_>>(), Vec::<&&str>::new(), "a property no guarantee names");
}

/// Every rule MODEL.md defines is checked somewhere in the model.
#[test]
fn every_rule_is_checked() {
    let code = [include_str!("check.rs"), include_str!("ops.rs")].concat();
    let rules = rules();
    assert!(rules.len() > 20, "{rules:?}");
    for r in rules {
        assert!(code.contains(&format!("\"{r}\"")), "{r} is defined in MODEL.md and checked nowhere");
    }
}

/// §2.7: in each year, invoices and credit notes abo issued are numbered
/// in the order of their ids and of their dates: 1, 2, 3, … in a year no
/// external invoice or credit note claims a number of.
#[proptest]
fn invoice_numbers_run_without_gaps(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        let claimed: BTreeSet<i16> = (1..=n.entries.len()).filter_map(|id| n.claims(id)).map(|(y, _)| y).collect();
        let mut seen: BTreeMap<i16, (usize, Date)> = BTreeMap::new();
        for id in 1..=n.entries.len() {
            if let Some((y, k)) = n.number(id) {
                let (count, last) = seen.entry(y).or_insert((0, Date::MIN));
                if claimed.contains(&y) {
                    prop_assert!(k > *count);
                } else {
                    prop_assert_eq!(k, *count + 1);
                }
                prop_assert!(n.entries[id - 1].date >= *last);
                *count = k;
                *last = n.entries[id - 1].date;
            }
        }
        Ok(())
    })?;
}

/// §2.4: an invoice's entry debits the receivable with its total, credits
/// output VAT with its VAT when it books it apart, and income with the rest.
#[proptest]
fn invoices_post_what_they_say(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        for e in n.entries.iter() {
            let Kind::Debt(Debt::Issued { content: c, made, .. }) = &e.kind else { continue };
            let (net, vat, total) = (made.net, made.vat, made.total);
            prop_assert_eq!(net + vat, total);
            let p = n.places(&c.commodity);
            prop_assert_eq!(&made.amounts, &c.lines.iter().map(|l| round(l.quantity * l.unit_price, p)).collect::<Vec<_>>());
            prop_assert_eq!(net, made.amounts.iter().sum::<Decimal>());
            let rate = if let InvoiceVat::Charged { rate } = c.vat { rate } else { Decimal::ZERO };
            prop_assert_eq!(vat, round(net * rate / Decimal::ONE_HUNDRED, p));
            let ps = e.kind.postings();
            let to = |a: &str| -> Decimal { ps.iter().filter(|p| p.account == a).map(|p| p.amount.quantity).sum() };
            prop_assert_eq!(to(&c.accounts.receivable), total);
            // Income and VAT in the company's currency: at the home price.
            let (net, vat) = (made.home_net, made.home_vat);
            let (k, p) = c.home.as_ref().map_or((Decimal::ONE, p), |h| (h.price.quantity, n.places(&h.price.commodity)));
            prop_assert_eq!((net, vat), (round(made.net * k, p), round(made.vat * k, p)));
            match &c.accounts.output {
                Some(out) => {
                    prop_assert_eq!(to(out), -vat);
                    prop_assert_eq!(to(&c.accounts.income), -net);
                }
                None => prop_assert_eq!(to(&c.accounts.income), -(net + vat)),
            }
            // In another commodity, the receivable is in it at its cost in
            // the company's currency, and income and VAT are in that.
            let home = c.home.as_ref().map_or(&c.commodity, |h| &h.price.commodity);
            prop_assert!(ps[0].amount.commodity == c.commodity && ps[0].cost.as_ref().map(|x| x.quantity) == c.home.as_ref().map(|_| net + vat).filter(|q| !q.is_zero()));
            prop_assert!(ps[1..].iter().all(|p| p.amount.commodity == *home && p.cost.is_none()));
        }
        Ok(())
    })?;
}

/// §2.7: what a debt that stands has open is between nought and what it owes.
#[proptest]
fn open_lies_between_nought_and_owed(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        let standing = n.standing();
        for d in 1..=n.entries.len() {
            if let Some(debt) = n.debt(d) {
                let open = n.open(d, &standing);
                prop_assert!(open >= Decimal::ZERO && open <= debt.owed.quantity, "{} has {} open of {}", d, open, debt.owed.quantity);
                if !standing[d] {
                    prop_assert_eq!(open, Decimal::ZERO);
                }
            }
        }
        Ok(())
    })?;
}

/// §7.3: a statement that is whole states the account's balance on its date.
#[proptest]
fn whole_statements_are_the_balance(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        for (key, s) in &n.statements {
            if n.whole(key) {
                let b = balances_through(n, key.2).get(&(n.now(&key.0), key.1.clone())).copied().unwrap_or_default();
                prop_assert_eq!(b, s.balance, "the statement of {} on {}", key.0, key.2);
            }
        }
        Ok(())
    })?;
}

/// §2.5: a document filed for a bill keeps it while the bill stands.
#[proptest]
fn documents_keep_their_bill(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        if op.is_some() {
            let standing = m.standing();
            for (h, d) in m.documents.iter().filter(|(_, d)| d.entry().is_some_and(|b| standing[b])) {
                prop_assert_eq!(n.documents.get(h).and_then(|x| x.of.clone()), d.of.clone());
            }
        }
        Ok(())
    })?;
}

/// §2.5: no two documents have one path.
#[proptest]
fn document_paths_are_distinct(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        let paths: BTreeSet<String> = n.documents.iter().map(|(h, d)| d.path(h)).collect();
        prop_assert_eq!(paths.len(), n.documents.len());
        Ok(())
    })?;
}

/// I-B1, where it is hardest: of two documents of one issuer and day whose
/// hashes begin alike, as far as a path holds them, the second is refused.
#[proptest]
fn documents_alike_are_refused(#[strategy(plan())] plan: Vec<Step>, #[strategy("[0-9a-f]{8}")] start: String, #[strategy("[0-9a-f]{56}")] a: String) {
    // The second hash: the first, its last digit changed.
    let b = format!("{}{}", &a[..55], if a.ends_with('0') { '1' } else { '0' });
    let (m, today) = end(&plan);
    let file = |rest: &str| Op::File { sha256: format!("{start}{rest}"), date: today, name: "acme-ag".into(), ext: "pdf".into(), of: None };
    let Ok(n) = apply(&m, &file(&a), today) else { return Ok(()) };
    let second = apply(&n, &file(&b), today);
    prop_assert!(second.as_ref().is_err_and(|v| v.iter().any(|v| v.code == "I-B1")), "{:?}", second.map(|_| ()));
}

/// I-R1 and `standing`: reverting an entry and then its reversal leaves every
/// earlier entry standing as it did, every debt as open, and the balances as
/// they were.
#[proptest]
fn reverting_twice_restores(#[strategy(plan())] plan: Vec<Step>, entry: Index) {
    let (m, today) = end(&plan);
    let Some(e) = pick(&entry, &(1..=m.entries.len()).collect::<Vec<_>>()) else { return Ok(()) };
    let Ok(once) = apply(&m, &Op::Revert { entry: e, date: today, number: None, document: None }, today) else { return Ok(()) };
    prop_assert!(!once.standing()[e]);
    let twice = apply(&once, &Op::Revert { entry: once.entries.len(), date: today, number: None, document: None }, today);
    let twice = twice.map_err(|v| TestCaseError::fail(format!("the reversal cannot be reverted: {v:?}")))?;
    let (before, after) = (m.standing(), twice.standing());
    for id in 1..=m.entries.len() {
        prop_assert_eq!(before[id], after[id], "{} standing", id);
        prop_assert_eq!(m.open(id, &before), twice.open(id, &after), "{} open", id);
    }
    prop_assert_eq!(m.balances(), twice.balances());
}

/// I-P2: paying a debt what it has open settles it; paying more is refused.
#[proptest]
fn paying_what_is_open_settles(#[strategy(plan())] plan: Vec<Step>, debt: Index) {
    let (m, today) = end(&plan);
    let standing = m.standing();
    let open: Vec<EntryId> = (1..=m.entries.len()).filter(|&d| m.open(d, &standing) > Decimal::ZERO).collect();
    let Some(d) = pick(&debt, &open) else { return Ok(()) };
    let (left, owed) = (m.open(d, &standing), m.debt(d).unwrap().owed);
    let cost = (owed.commodity != "EUR").then(|| eur(Decimal::new(1, 2)));
    let pay = |amount| Op::Pay { debt: d, date: today, amount, from: BANK.into(), cost: cost.clone() };
    let over = apply(&m, &pay(left + Decimal::new(1, m.places(&owed.commodity))), today);
    prop_assert!(over.as_ref().is_err_and(|v| v.iter().any(|v| v.code == "I-P2")), "{:?}", over.map(|_| ()));
    if let Ok(n) = apply(&m, &pay(left), today) {
        prop_assert_eq!(n.open(d, &n.standing()), Decimal::ZERO);
    }
}

/// `write_off` leaves nothing open, and is refused where nothing is.
#[proptest]
fn writing_off_settles(#[strategy(plan())] plan: Vec<Step>, debt: Index) {
    let (m, today) = end(&plan);
    let Some(d) = pick(&debt, &(1..=m.entries.len()).filter(|&d| m.debt(d).is_some()).collect::<Vec<_>>()) else { return Ok(()) };
    let outcome = apply(&m, &Op::WriteOff { debt: d, date: today, to: "Expenses:Other".into(), amount: None, credit: false, document: None }, today);
    match outcome {
        Ok(n) => prop_assert_eq!(n.open(d, &n.standing()), Decimal::ZERO),
        Err(_) if m.open(d, &m.standing()).is_zero() => {}
        Err(v) => prop_assert!(v.iter().all(|v| v.code != "OP"), "{:?}", v),
    }
}

/// A credit note cancels its invoice — it no longer stands, and nothing is
/// open — and takes the next number free in its year.
#[proptest]
fn crediting_cancels(#[strategy(plan())] plan: Vec<Step>, invoice: Index) {
    let (m, today) = end(&plan);
    let invoices: Vec<EntryId> = (1..=m.entries.len()).filter(|&i| m.entries[i - 1].kind.issued().is_some()).collect();
    let Some(i) = pick(&invoice, &invoices) else { return Ok(()) };
    let Ok(n) = apply(&m, &Op::Credit { invoice: i, date: today, note: "Wrong".into(), pdf: "0".repeat(64) }, today) else { return Ok(()) };
    let standing = n.standing();
    prop_assert!(!standing[i]);
    prop_assert_eq!(n.open(i, &standing), Decimal::ZERO);
    prop_assert_eq!(n.number_text(n.entries.len()), Some(m.next_number(today.year())));
}

#[derive(Arbitrary, Debug, Clone)]
enum Inverse {
    Account(#[strategy("Expenses:[A-Z][a-z]{1,8}")] String),
    Commodity(#[strategy("[A-Z]{3,5}")] String, #[strategy(0u32..19)] u32),
    Price(#[strategy(0i64..400)] i64, #[strategy(money())] Decimal),
    File(#[strategy(hash())] String),
    Record(u64),
    Label(#[strategy(text())] String),
}

/// §5: what one operation adds, its opposite takes away again, and the
/// books are as they were: add and remove, file and unfile, record and
/// unrecord, set and unset.
#[proptest]
fn inverses_restore(#[strategy(plan())] plan: Vec<Step>, inverse: Inverse) {
    let (mut m, today) = end(&plan);
    let (there, back) = match inverse {
        Inverse::Account(a) => (Op::AccountAdd(a.clone()), Op::AccountRemove(a)),
        Inverse::Commodity(c, p) => (Op::CommodityAdd(c.clone(), p), Op::CommodityRemove(c)),
        Inverse::Price(ago, q) => {
            let date = today.checked_sub(jiff::Span::new().days(ago)).unwrap();
            (Op::PriceAdd { of: "USD".into(), date, price: eur(q) }, Op::PriceRemove { of: "USD".into(), date })
        }
        Inverse::File(h) => (Op::File { sha256: h.clone(), date: today, name: "acme-ag".into(), ext: "pdf".into(), of: None }, Op::Unfile { sha256: h }),
        Inverse::Record(bits) => (op(&Draw::Record { clears: bits, off: false }, &m, today).unwrap(), Op::Unrecord { account: BANK.into(), commodity: "EUR".into() }),
        Inverse::Label(l) => {
            // From no label, which is what unset gives back.
            if m.config.payment.get("bank").is_some_and(|o| !o.label.is_empty()) {
                m = apply(&m, &Op::ConfigUnset { key: "payment.bank.label".into() }, today).unwrap();
            }
            (Op::ConfigSet { key: "payment.bank.label".into(), value: l, after_today: false }, Op::ConfigUnset { key: "payment.bank.label".into() })
        }
    };
    let Ok(n) = apply(&m, &there, today) else { return Ok(()) };
    prop_assert_eq!(apply(&n, &back, today), Ok(m));
}

/// `git config`: setting a key to a value twice is setting it once.
#[proptest]
fn setting_twice_is_setting_once(#[strategy(plan())] plan: Vec<Step>, key: Key) {
    let (m, today) = end(&plan);
    let Some(set @ Op::ConfigSet { .. }) = op(&Draw::Config(key), &m, today) else { return Ok(()) };
    let Ok(n) = apply(&m, &set, today) else { return Ok(()) };
    prop_assert_eq!(apply(&n, &set, today), Ok(n));
}

/// Commercial rounding: to the nearest, half away from nought, the same
/// either side of it, and to no more places than asked.
#[proptest]
fn rounding_is_half_away_from_nought(#[strategy(arb::<Decimal>())] x: Decimal, #[strategy(0u32..19)] places: u32) {
    let r = round(x, places);
    prop_assert_eq!(round(-x, places), -r);
    prop_assert!(r.normalize().scale() <= places);
    let half = Decimal::new(5, places + 1);
    if let Some(gap) = x.checked_sub(r) {
        prop_assert!(gap.abs() <= half, "{} to {} places is {}", x, places, r);
        if gap.abs() == half {
            prop_assert!(r.abs() > x.abs(), "{} to {} places is {}: half goes away from nought", x, places, r);
        }
    }
}

/// RFC 4180: hledger's CSV quotes fields, doubles a quote inside one, and
/// keeps a newline inside one.
fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            ('"', _) => quoted = !quoted,
            (',', false) => row.push(std::mem::take(&mut cell)),
            ('\n', false) => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            (c, _) => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// hledger over the rendered files: what each of `runs` printed, or what it
/// said when it failed.
fn hledger_runs(m: &Books, runs: &[&[&str]]) -> Result<Vec<String>, String> {
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("abo-model-{}-r{n}", std::process::id()));
    for (name, text) in render(m) {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let main = dir.join("journal/main.journal");
    let outs: Vec<_> = runs.iter().map(|args| Command::new("hledger").arg("--no-conf").arg("-f").arg(&main).args(*args).output().unwrap()).collect();
    std::fs::remove_dir_all(&dir).unwrap();
    outs.into_iter()
        .map(|o| if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&o.stderr).into_owned()) })
        .collect()
}

/// `account,commodity,balance` rows, nought left out.
fn balance_rows(text: &str) -> Result<BTreeMap<(Account, Commodity), Decimal>, String> {
    let mut b = BTreeMap::new();
    for row in csv(text).into_iter().skip(1) {
        if let [a, c, q] = &row[..] {
            b.insert((a.clone(), c.clone()), Decimal::from_str_exact(q).map_err(|_| format!("hledger said {row:?}"))?);
        }
    }
    b.retain(|_, q: &mut Decimal| !q.is_zero());
    Ok(b)
}

/// The tags `render` writes for an entry, as hledger should read them.
fn tags(m: &Books, id: EntryId) -> BTreeSet<(String, String)> {
    let number = m.number_text(id).unwrap_or_default();
    let mut t = vec![("id", id.to_string())];
    let partner = m.partner_of(id).cloned();
    match &m.entries[id - 1].kind {
        Kind::Plain(_, link) => { t.extend(link.agreement.clone().map(|a| ("agreement", a))); t.extend(link.partner.clone().map(|p| ("partner", p))); }
        Kind::Debt(Debt::Received(more @ Received { side: Side::ToPay, .. })) => {
            t.push(("bill", String::new()));
            if !more.number.is_empty() {
                t.push(("number", more.number.clone()));
            }
            if let Some(d) = more.due {
                t.push(("due", d.to_string()));
            }
            t.extend(more.partner.clone().map(|p| ("partner", p)));
        }
        Kind::Debt(Debt::Issued { content, .. }) => {
            t.push(("invoice", number));
            t.extend(content.agreement.clone().map(|a| ("agreement", a)));
            t.extend(partner.map(|p| ("partner", p)));
        }
        Kind::Reversal { of, paper: Some(Paper::Issued { .. }), .. } => t.extend([("invoice", number), ("credits", of.to_string())]),
        Kind::Payment { of, .. } => t.push(("pays", of.to_string())),
        Kind::Reversal { of, paper, .. } => {
            t.push(("reverses", of.to_string()));
            if let Some(Paper::Received(n)) = paper {
                t.push(("number", n.clone()));
            }
        }
        Kind::Debt(Debt::Received(more @ Received { side: Side::ToCollect, .. })) => {
            t.push(("external-invoice", more.number.clone()));
            t.extend(more.due.map(|d| ("due", d.to_string())));
            t.extend(more.agreement.clone().map(|a| ("agreement", a)));
            t.extend(more.partner.clone().map(|p| ("partner", p)));
        }
        Kind::Gone => {}
    }
    for (cid, c) in m.comments.iter().filter(|(_, c)| c.of == id) {
        // Its writer is the log's, written in no journal (§2.10).
        let _ = c;
        t.push(("comment", cid.to_string()));
    }
    t.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// §1, hledger compatibility: hledger reads every entry as written — its
/// date, description, tags, and each posting's account and amount, and at
/// cost, its cost.
#[proptest(cases = 32)]
fn hledger_reads_entries_as_written(#[strategy(plan())] plan: Vec<Step>) {
    let m = last(&plan);
    let outs = hledger_runs(&m, &[&["print", "-O", "json"], &["print", "-O", "csv"], &["print", "-B", "-O", "csv"]]).map_err(TestCaseError::fail)?;
    let json: Vec<serde_json::Value> = serde_json::from_str(&outs[0]).unwrap();
    let mut seen = BTreeSet::new();
    let mut index_of = BTreeMap::new();
    for t in &json {
        let tags: BTreeSet<(String, String)> = t["ttags"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_str().unwrap().to_string())).collect();
        let Some((_, id)) = tags.iter().find(|(k, _)| k == "id") else {
            prop_assert!(tags.iter().any(|(k, _)| k == "statement"), "an entry without an id that is not a statement: {:?}", t);
            continue;
        };
        let id: EntryId = id.parse().unwrap();
        let e = &m.entries[id - 1];
        prop_assert_eq!(t["tdate"].as_str().unwrap(), e.date.to_string());
        prop_assert_eq!(t["tdescription"].as_str().unwrap(), e.description.as_str());
        prop_assert_eq!(&tags, &self::tags(&m, id));
        seen.insert(id);
        index_of.insert(t["tindex"].to_string(), id);
    }
    // Every entry, and no gap.
    prop_assert_eq!(seen.len(), (1..=m.entries.len()).filter(|&id| m.entry(id).is_some()).count());
    for (out, at_cost) in [(&outs[1], false), (&outs[2], true)] {
        let mut postings: BTreeMap<EntryId, Vec<(String, Decimal, String)>> = BTreeMap::new();
        for row in csv(out).into_iter().skip(1) {
            let Some(&id) = index_of.get(&row[0]) else { continue };
            postings.entry(id).or_default().push((row[7].clone(), Decimal::from_str_exact(&row[8]).unwrap(), row[9].clone()));
        }
        for (id, theirs) in postings {
            let ours: Vec<(String, Decimal, String)> = m
                .postings(id)
                .into_iter()
                .map(|p| {
                    let a = if at_cost { p.cost.unwrap_or(p.amount) } else { p.amount };
                    (p.account, a.quantity, a.commodity)
                })
                .collect();
            prop_assert_eq!(theirs, ours, "entry {}, at cost: {}", id, at_cost);
        }
    }
}

/// hledger reads the declarations as the model holds them: the accounts, the
/// commodities, the prices.
#[proptest(cases = 32)]
fn hledger_reads_declarations(#[strategy(plan())] plan: Vec<Step>) {
    let m = last(&plan);
    let outs = hledger_runs(&m, &[&["accounts", "--declared"], &["commodities"], &["prices"]]).map_err(TestCaseError::fail)?;
    prop_assert_eq!(outs[0].lines().map(String::from).collect::<BTreeSet<_>>(), m.accounts.clone());
    prop_assert_eq!(outs[1].lines().map(String::from).collect::<BTreeSet<_>>(), m.commodities.keys().cloned().collect::<BTreeSet<_>>());
    let mut prices = BTreeMap::new();
    for line in outs[2].lines() {
        let w: Vec<&str> = line.split(' ').collect();
        prices.insert((w[2].to_string(), day(w[1])), Amount { quantity: Decimal::from_str_exact(w[3]).unwrap(), commodity: w[4].into() });
    }
    prop_assert_eq!(prices, m.prices.clone());
}

/// §2.2: a parent's balance is its children's, as hledger rolls accounts up.
#[proptest(cases = 32)]
fn hledger_rolls_parents_up(#[strategy(plan())] plan: Vec<Step>) {
    let m = last(&plan);
    let outs = hledger_runs(&m, &[&["bal", "-N", "-O", "csv", "--layout=bare", "--depth", "1"], &["bal", "-N", "-O", "csv", "--layout=bare", "--depth", "2"]]).map_err(TestCaseError::fail)?;
    for (out, depth) in [(&outs[0], 1), (&outs[1], 2)] {
        let mut ours: BTreeMap<(Account, Commodity), Decimal> = BTreeMap::new();
        for ((a, c), q) in m.balances() {
            *ours.entry((a.split(':').take(depth).collect::<Vec<_>>().join(":"), c)).or_default() += q;
        }
        ours.retain(|_, q| !q.is_zero());
        prop_assert_eq!(balance_rows(out).map_err(TestCaseError::fail)?, ours, "depth {}", depth);
    }
}

/// §2.3: at cost, every entry balances, so the balances of all accounts sum
/// to nought in every commodity — as hledger values them too.
#[proptest(cases = 32)]
fn at_cost_everything_sums_to_nought(#[strategy(plan())] plan: Vec<Step>) {
    let m = last(&plan);
    let out = hledger_runs(&m, &[&["bal", "-N", "-B", "-O", "csv", "--layout=bare"]]).map_err(TestCaseError::fail)?;
    let mut sums: BTreeMap<Commodity, Decimal> = BTreeMap::new();
    for ((_, c), q) in balance_rows(&out[0]).map_err(TestCaseError::fail)? {
        *sums.entry(c).or_default() += q;
    }
    prop_assert!(sums.values().all(|q| q.is_zero()), "{:?}", sums);
}

#[derive(Arbitrary, Debug, Clone)]
enum Tamper {
    /// A whole statement's balance, one unit off.
    Statement(Index),
    /// An entry's first posting, one unit off.
    Unbalance(Index),
    /// A declaration taken from an account that is posted to.
    Undeclare(Index),
}

/// §7.3: hledger's reading is a second computation, independent of `check`:
/// what breaks a whole statement, the balance of an entry, or a declaration,
/// hledger refuses on its own.
#[proptest(cases = 48)]
fn hledger_catches_what_check_catches(#[strategy(plan())] plan: Vec<Step>, tamper: Tamper) {
    let mut m = last(&plan);
    let unit = |m: &Books, c: &str| Decimal::new(1, m.places(c));
    match tamper {
        Tamper::Statement(i) => {
            let whole: Vec<_> = m.statements.keys().filter(|k| m.whole(k)).cloned().collect();
            let Some(k) = pick(&i, &whole) else { return Ok(()) };
            let u = unit(&m, &k.1);
            m.statements.get_mut(&k).unwrap().balance += u;
            // Whole is what it clears, not what it says: the assertion is still written.
            prop_assert!(m.whole(&k));
        }
        Tamper::Unbalance(i) => {
            let own: Vec<EntryId> = (1..=m.entries.len())
                .filter(|&id| matches!(&m.entries[id - 1].kind, Kind::Plain(ps, _) | Kind::Debt(Debt::Received(Received { side: Side::ToPay, postings: ps, .. })) | Kind::Payment { postings: ps, .. } if ps[0].cost.is_none()))
                .collect();
            let Some(id) = pick(&i, &own) else { return Ok(()) };
            let u = {
                let (Kind::Plain(ps, _) | Kind::Debt(Debt::Received(Received { side: Side::ToPay, postings: ps, .. })) | Kind::Payment { postings: ps, .. }) = &m.entries[id - 1].kind else { unreachable!() };
                unit(&m, &ps[0].amount.commodity)
            };
            let (Kind::Plain(ps, _) | Kind::Debt(Debt::Received(Received { side: Side::ToPay, postings: ps, .. })) | Kind::Payment { postings: ps, .. }) = &mut std::sync::Arc::make_mut(&mut m.entries[id - 1]).kind else { unreachable!() };
            ps[0].amount.quantity += u;
        }
        Tamper::Undeclare(i) => {
            let posted: Vec<Account> = m.all_postings().into_iter().map(|(_, _, p)| p.account).collect::<BTreeSet<_>>().into_iter().collect();
            let Some(a) = pick(&i, &posted) else { return Ok(()) };
            m.accounts.remove(&a);
        }
    }
    prop_assert!(!check(&m).is_empty(), "check passes what was tampered");
    prop_assert!(hledger_runs(&m, &[&["check", "accounts", "commodities", "balanced"]]).is_err(), "hledger reads what was tampered");
}

/// Accounts a removal must leave declared: every one posted to, stated,
/// or named by the configuration.
fn in_use(m: &Books) -> BTreeSet<Account> {
    let mut a: BTreeSet<Account> = m.all_postings().into_iter().map(|(_, _, p)| p.account).collect();
    a.extend(m.statements.keys().map(|k| m.now(&k.0)));
    a.extend(m.config_accounts());
    a
}

/// §5.1, I-A1: an account can be removed exactly when nothing uses it and
/// no account is under it.
#[proptest]
fn an_account_is_removable_iff_unused(#[strategy(plan())] plan: Vec<Step>, account: Index) {
    let (m, today) = end(&plan);
    let a = pick(&account, &m.accounts.iter().cloned().collect::<Vec<_>>()).unwrap();
    let removed = apply(&m, &Op::AccountRemove(a.clone()), today);
    let under = m.accounts.iter().any(|b| b.strip_prefix(a.as_str()).is_some_and(|r| r.starts_with(':')));
    prop_assert_eq!(removed.is_ok(), !in_use(&m).contains(&a) && !under, "{}: {:?}", a, removed.map(|_| ()));
}

/// §5.1, I-A1: a commodity can be removed exactly when nothing is in it.
#[proptest]
fn a_commodity_is_removable_iff_unused(#[strategy(plan())] plan: Vec<Step>, commodity: Index) {
    let (m, today) = end(&plan);
    let c = pick(&commodity, &m.commodities.keys().cloned().collect::<Vec<_>>()).unwrap();
    let mut used: BTreeSet<Commodity> = BTreeSet::from([m.config.company.currency.clone()]);
    for (_, _, p) in m.all_postings() {
        used.insert(p.amount.commodity);
        used.extend(p.cost.map(|c| c.commodity));
    }
    used.extend(m.statements.keys().map(|k| k.1.clone()));
    for ((of, _), p) in &m.prices {
        used.extend([of.clone(), p.commodity.clone()]);
    }
    for e in &m.entries {
        if let Kind::Debt(Debt::Issued { content, .. }) = &e.kind {
            used.insert(content.commodity.clone());
            if let Some(h) = &content.home {
                used.insert(h.price.commodity.clone());
            }
        }
    }
    let removed = apply(&m, &Op::CommodityRemove(c.clone()), today);
    prop_assert_eq!(removed.is_ok(), !used.contains(&c), "{}: {:?}", c, removed.map(|_| ()));
}

/// I-A2: an account is not declared under one that is posted to.
#[proptest]
fn declaring_under_a_posted_account_is_refused(#[strategy(plan())] plan: Vec<Step>, account: Index) {
    let (m, today) = end(&plan);
    let a = pick(&account, &in_use(&m).into_iter().collect::<Vec<_>>()).unwrap();
    let under = apply(&m, &Op::AccountAdd(format!("{a}:Sub")), today);
    if super::exchange(&m, &a) {
        prop_assert!(under.is_err());
        return Ok(());
    }
    // Under an account in a commodity, which takes none: said by I-A3;
    // under one moved to, which takes the postings moved: by I-A4.
    prop_assert!(under.as_ref().is_err_and(|v| v.iter().any(|v| ["I-A2", "I-A3", "I-A4"].contains(&v.code))), "{}: {:?}", a, under.map(|_| ()));
}

/// N2 and N6: once a period is closed, an entry or a statement dated in it is
/// refused, and so is closing less.
#[proptest]
fn closed_dates_are_refused(#[strategy(plan())] plan: Vec<Step>, #[strategy(1i64..30)] ago: i64) {
    let (m, today) = end(&plan);
    let at = today.checked_sub(jiff::Span::new().days(ago)).unwrap();
    let Ok(m) = apply(&m, &Op::ConfigSet { key: "company.closed_through".into(), value: at.to_string(), after_today: true }, today) else { return Ok(()) };
    let c = m.config.company.closed_through.unwrap();
    let names = |r: &Outcome, code: &str| r.as_ref().is_err_and(|v| v.iter().any(|v| v.code == code));
    let post = Op::Post { date: c, description: "Late".into(), postings: vec![Posting::new(BANK, Decimal::ONE, "EUR"), Posting::new("Equity:Opening", -Decimal::ONE, "EUR")], link: Default::default(), document: None };
    prop_assert!(names(&apply(&m, &post, today), "N2"));
    let record = Op::Record { account: "Expenses:Other".into(), commodity: "EUR".into(), date: c, balance: Decimal::ZERO, clears: BTreeSet::new() };
    prop_assert!(names(&apply(&m, &record, today), "N2"));
    let earlier = c.yesterday().unwrap().to_string();
    let back = apply(&m, &Op::ConfigSet { key: "company.closed_through".into(), value: earlier, after_today: true }, today);
    prop_assert!(names(&back, "N6"));
    let open = apply(&m, &Op::ConfigUnset { key: "company.closed_through".into() }, today);
    prop_assert!(names(&open, "N6"));
}

/// I-R3: a debt with a payment standing is not reverted or credited; once
/// its payments are reverted, it is.
#[proptest]
fn payments_are_reverted_first(#[strategy(plan())] plan: Vec<Step>, debt: Index) {
    let (m, last_day) = end(&plan);
    // The day after the plan and after any period it closed.
    let today = last_day.max(m.config.company.closed_through.unwrap_or(last_day)).tomorrow().unwrap();
    let standing = m.standing();
    let pays = |d: EntryId| -> Vec<EntryId> { (1..=m.entries.len()).filter(|&p| standing[p] && matches!(m.entries[p - 1].kind, Kind::Payment { of, .. } if of == d)).collect() };
    let paid: Vec<EntryId> = (1..=m.entries.len()).filter(|&d| standing[d] && m.debt(d).is_some() && !pays(d).is_empty()).collect();
    let Some(d) = pick(&debt, &paid) else { return Ok(()) };
    let cancel = match m.entries[d - 1].kind {
        Kind::Debt(Debt::Issued { .. }) => Op::Credit { invoice: d, date: today, note: "Wrong".into(), pdf: "0".repeat(64) },
        _ => Op::Revert { entry: d, date: today, number: None, document: None },
    };
    let early = apply(&m, &cancel, today);
    prop_assert!(early.as_ref().is_err_and(|v| v.iter().any(|v| v.code == "I-R3" || v.code == "I-P1")), "{:?}", early.map(|_| ()));
    let mut n = m.clone();
    for p in pays(d) {
        n = match apply(&n, &Op::Revert { entry: p, date: today, number: None, document: None }, today) {
            Ok(n) => n,
            // What it took off the debt put back where a debt in another
            // commodity is open now: that waits (N12).
            Err(v) if v.iter().all(|v| v.code == "N12" || v.code == "I-A3") => return Ok(()),
            Err(v) => return Err(TestCaseError::fail(format!("reverting payment {p}: {v:?}"))),
        };
    }
    let late = apply(&n, &cancel, today);
    prop_assert!(late.is_ok(), "{:?}", late.map(|_| ()));
}

/// I-R1: an invoice is credited, not reverted, and a credit note stands.
#[proptest]
fn invoices_are_credited_not_reverted(#[strategy(plan())] plan: Vec<Step>, entry: Index) {
    let (m, today) = end(&plan);
    let numbered: Vec<EntryId> = (1..=m.entries.len()).filter(|&i| m.entries[i - 1].kind.numbered()).collect();
    let Some(i) = pick(&entry, &numbered) else { return Ok(()) };
    let r = apply(&m, &Op::Revert { entry: i, date: today, number: None, document: None }, today);
    prop_assert!(r.as_ref().is_err_and(|v| v.iter().any(|v| v.code == "I-R1")), "{:?}", r.map(|_| ()));
}

/// §2.5, booked again: a bill booked wrongly with its document, reverted, and
/// booked again, keeps the document; and a document that names a bill is
/// neither taken out nor filed twice.
#[proptest]
fn a_document_follows_its_bill(#[strategy(plan())] plan: Vec<Step>, #[strategy("[0-9a-f]{64}")] h: String) {
    let (mut m, last_day) = end(&plan);
    // The day after the plan and after any period it closed.
    let today = last_day.max(m.config.company.closed_through.unwrap_or(last_day)).tomorrow().unwrap();
    for a in [PAYABLE, "Expenses:Hosting"] {
        if !m.accounts.contains(&m.now(a)) {
            m = apply(&m, &Op::AccountAdd(a.into()), today).unwrap();
        }
    }
    // A hash not filed: the one drawn, its first digit turned until it is not.
    let mut h = h;
    while m.documents.contains_key(&h) {
        let d = u8::from_str_radix(&h[..1], 16).unwrap();
        h = format!("{:x}{}", (d + 1) % 16, &h[1..]);
    }
    let bill = |doc: &str| Op::Bill {
        date: today,
        description: "Acme AG, hosting".into(),
        postings: vec![Posting::new("Expenses:Hosting", Decimal::new(1000, 2), "EUR"), Posting::new(PAYABLE, Decimal::new(-1000, 2), "EUR")],
        document: Some(doc.into()),
        again: false,
        more: BillMore::default(),
    };
    let fail = |what: &'static str| move |v: Vec<Violation>| TestCaseError::fail(format!("{what}: {v:?}"));
    let file = Op::File { sha256: h.clone(), date: today, name: "acme-ag".into(), ext: "pdf".into(), of: None };
    let n = apply(&m, &file, today).map_err(fail("filing"))?;
    // A bill in euros waits while one in another commodity is open (N12);
    let n = match apply(&n, &bill(&h), today) {
        Err(v) if v.iter().all(|v| ["N12", "I-A3"].contains(&v.code)) => return Ok(()),
        r => r.map_err(fail("booking"))?,
    };
    let first = n.entries.len();
    prop_assert_eq!(n.documents[&h].entry(), Some(first));
    let unfiled = apply(&n, &Op::Unfile { sha256: h.clone() }, today);
    prop_assert!(unfiled.is_err());
    let twice = apply(&n, &file, today);
    prop_assert!(twice.is_err());
    let n = apply(&n, &Op::Revert { entry: first, date: today, number: None, document: None }, today).map_err(fail("reverting"))?;
    let n = apply(&n, &bill(&h), today).map_err(fail("booking again"))?;
    prop_assert_eq!(n.documents[&h].entry(), Some(n.entries.len()));
}

/// N4: a payment moves money through a money account — an asset, not the
/// receivable, not input VAT, nor one a bill or an invoice booked either to
/// under another configuration — and is refused naming N4 exactly when it
/// does not.
#[proptest]
fn payments_move_through_money_accounts(#[strategy(plan())] plan: Vec<Step>, debt: Index, from: Index) {
    let (m, last_day) = end(&plan);
    let today = last_day.max(m.config.company.closed_through.unwrap_or(last_day)).tomorrow().unwrap();
    let standing = m.standing();
    let open: Vec<EntryId> = (1..=m.entries.len()).filter(|&d| m.open(d, &standing) > Decimal::ZERO).collect();
    let Some(d) = pick(&debt, &open) else { return Ok(()) };
    let from = pick(&from, &[BANK, RECEIVABLE, INPUT, OUTPUT, PAYABLE, "Expenses:Other", "Equity:Opening"]).unwrap();
    let owed = m.debt(d).unwrap().owed;
    let cost = (owed.commodity != "EUR").then(|| eur(Decimal::new(1, 2)));
    let pay = Op::Pay { debt: d, date: today, amount: m.open(d, &standing), from: from.into(), cost };
    let now = m.now(from);
    let input = matches!(&m.config.vat, Vat::Effective { input, .. } if *input == now);
    // What a bill or an invoice booked there: what is owed, or its VAT, as it
    // was VAT when booked: under a flat rate, no posting to INPUT is.
    let booked = (1..=m.entries.len()).any(|id| m.debt(id).is_some_and(|d| m.base_of(&d.account) == now || m.vat_of(id).iter().any(|p| m.base_of(&p.account) == now)));
    let money = class(from) == "Assets" && now != m.config.invoice.receivable && !input && !booked;
    let refused = apply(&m, &pay, today).is_err_and(|v| v.iter().any(|v| v.code == "N4"));
    prop_assert_eq!(refused, !money, "paying {} from {}", d, from);
}

/// A debt paid in two parts is settled, as paid in one.
#[proptest]
fn paying_in_parts_settles(#[strategy(plan())] plan: Vec<Step>, debt: Index, #[strategy(1u32..100)] percent: u32) {
    let (m, today) = end(&plan);
    let standing = m.standing();
    // Debts with two units open or more, so that there are two parts.
    let unit = |d: EntryId| Decimal::new(1, m.places(&m.debt(d).unwrap().owed.commodity));
    let open: Vec<EntryId> = (1..=m.entries.len()).filter(|&d| m.debt(d).is_some() && m.open(d, &standing) >= unit(d) * Decimal::TWO).collect();
    let Some(d) = pick(&debt, &open) else { return Ok(()) };
    let owed = m.debt(d).unwrap().owed;
    let left = m.open(d, &standing);
    let first = round(left * Decimal::from(percent) / Decimal::ONE_HUNDRED, m.places(&owed.commodity)).clamp(unit(d), left - unit(d));
    let cost = (owed.commodity != "EUR").then(|| eur(Decimal::new(1, 2)));
    let pay = |n: &Books, amount| apply(n, &Op::Pay { debt: d, date: today, amount, from: BANK.into(), cost: cost.clone() }, today);
    let Ok(n) = pay(&m, first) else { return Ok(()) };
    let n = pay(&n, left - first).map_err(|v| TestCaseError::fail(format!("the rest: {v:?}")))?;
    prop_assert_eq!(n.open(d, &n.standing()), Decimal::ZERO);
}

/// §5: an invoice is issued as the configuration and the declarations stand
/// on its day — accounts, terms, VAT as the method says, the configured rate
/// at home and none in another commodity unless one is given, and in another
/// commodity, the latest price.
#[proptest]
fn issuing_follows_the_configuration(#[strategy(plan())] plan: Vec<Step>, usd: bool) {
    let (m, today) = end(&plan);
    let commodity = if usd { "USD" } else { "EUR" };
    let issue = Op::Invoice {
        date: today,
        customer: "Customer One".into(),
        commodity: commodity.into(),
        lines: vec![Line { description: "Work".into(), quantity: Decimal::ONE, unit_price: Decimal::new(10000, 2) }],
        rate: None,
        reason: "Export".into(),
        reference: String::new(),
        note: String::new(),
        pdf: "0".repeat(64),
        more: Default::default(),
    };
    let Ok(n) = apply(&m, &issue, today) else { return Ok(()) };
    let Kind::Debt(Debt::Issued { content: c, .. }) = &n.entries.last().unwrap().kind else { unreachable!() };
    let cfg = &m.config;
    prop_assert_eq!(&c.accounts.receivable, &super::ops::owed_on(&m, &cfg.invoice.receivable, &c.commodity));
    prop_assert_eq!(&c.accounts.income, &cfg.invoice.income);
    prop_assert_eq!(c.due, today.checked_add(jiff::Span::new().days(cfg.invoice.terms_days)).unwrap());
    match (&cfg.vat, &c.vat) {
        (Vat::None, InvoiceVat::NotRegistered) => {}
        (Vat::None, v) => prop_assert!(false, "not registered, and the invoice says {:?}", v),
        // The configured rate, whatever the commodity: only tax numbers say
        // a customer is abroad.
        (_, InvoiceVat::Exempt { .. }) => prop_assert!(cfg.invoice.vat_rate.is_zero() || m.untaxed("").is_some()),
        (method, InvoiceVat::Charged { rate }) => {
            prop_assert!(m.untaxed("").is_none());
            prop_assert_eq!(*rate, cfg.invoice.vat_rate);
            let apart = matches!(method, Vat::Effective { .. });
            prop_assert_eq!(c.accounts.output.is_some(), apart);
        }
        (_, v) => prop_assert!(false, "registered, and the invoice says {:?}", v),
    }
    let latest = m.prices.range((commodity.to_string(), Date::MIN)..=(commodity.to_string(), today)).rev().find(|(_, p)| p.commodity == cfg.company.currency).map(|((_, d), p)| Price { date: *d, price: p.clone() });
    prop_assert_eq!(&c.home, &if commodity == cfg.company.currency { None } else { latest });
}

/// §5.2: a key set reads back as set, an account by the name it has now.
#[proptest]
fn a_key_set_reads_back(#[strategy(plan())] plan: Vec<Step>, key: Key) {
    let (m, today) = end(&plan);
    let Some(Op::ConfigSet { key, value, .. }) = op(&Draw::Config(key), &m, today) else { return Ok(()) };
    let Ok(n) = apply(&m, &Op::ConfigSet { key: key.clone(), value: value.clone(), after_today: key == "company.closed_through" }, today) else { return Ok(()) };
    let mut at = toml::Value::try_from(&n.config).unwrap();
    for part in key.split('.') {
        at = at.get(part).cloned().ok_or_else(|| TestCaseError::fail(format!("{key} is not there")))?;
    }
    match &at {
        toml::Value::String(s) => prop_assert!(*s == value || *s == n.now(&value), "{} set, and {} read", value, s),
        toml::Value::Integer(i) => prop_assert_eq!(i.to_string(), value),
        // A table, read as the table it was given as; text that begins with
        // `{` is text, read back above.
        _ => {
            let mut given = toml::from_str::<toml::Table>(&format!("v = {value}")).unwrap()["v"].clone();
            for (_, v) in given.as_table_mut().unwrap() {
                if let toml::Value::String(s) = v {
                    *s = n.now(s);
                }
            }
            prop_assert_eq!(&at, &given);
        }
    }
}

/// §5.2: a key that names nothing is refused, and nothing changes.
#[proptest]
fn unknown_keys_are_refused(#[strategy(plan())] plan: Vec<Step>, #[strategy("(company|vat|invoice|report)?\\.?zz[a-z]{1,6}")] key: String, #[strategy(text())] value: String) {
    let (m, today) = end(&plan);
    let key = key.trim_start_matches('.').to_string();
    let r = apply(&m, &Op::ConfigSet { key, value, after_today: false }, today);
    prop_assert!(r.is_err(), "{:?}", r.map(|n| n.config));
}

/// §7.3: a statement that clears every posting not yet cleared, at the
/// balance they sum to, is whole, and so asserted for hledger to check.
#[proptest]
fn clearing_everything_makes_a_statement_whole(#[strategy(plan())] plan: Vec<Step>) {
    let (m, today) = end(&plan);
    let Some(record) = op(&Draw::Record { clears: u64::MAX, off: false }, &m, today) else { return Ok(()) };
    let Ok(n) = apply(&m, &record, today) else { return Ok(()) };
    let bank = n.now(BANK);
    let key = (bank.clone(), "EUR".to_string(), today);
    prop_assert!(n.whole(&key));
    let year = &render(&n)[&format!("journal/{:04}.journal", today.year())];
    let header = format!("{today} Statement of {bank}");
    prop_assert!(year.contains(&header) && year.contains(" = "));
}

/// The latest statement taken out and recorded again gives the books as they
/// were.
#[proptest]
fn unrecording_and_recording_again_restores(#[strategy(plan())] plan: Vec<Step>) {
    let (m, today) = end(&plan);
    let Some((key, s)) = m.statements.iter().rfind(|(k, _)| k.0 == m.now(BANK) && k.1 == "EUR") else { return Ok(()) };
    let Ok(n) = apply(&m, &Op::Unrecord { account: BANK.into(), commodity: "EUR".into() }, today) else { return Ok(()) };
    let again = Op::Record { account: key.0.clone(), commodity: key.1.clone(), date: key.2, balance: s.balance, clears: s.clears.clone() };
    prop_assert_eq!(apply(&n, &again, today), Ok(m.clone()));
}

#[derive(Arbitrary, Debug, Clone)]
struct PostDraw {
    from: Index,
    to: Index,
    #[strategy(money())]
    q: Decimal,
    when: When,
}

/// Balances do not depend on the order entries are booked in.
#[proptest]
fn the_order_of_entries_does_not_change_balances(#[strategy(plan())] plan: Vec<Step>, a: PostDraw, b: PostDraw) {
    let (m, today) = end(&plan);
    let post = |p: PostDraw| op(&Draw::Post { from: p.from, to: p.to, q: p.q, description: "Moved".into(), when: p.when }, &m, today).unwrap();
    let (a, b) = (post(a), post(b));
    let both = |x: &Op, y: &Op| apply(&m, x, today).ok().and_then(|n| apply(&n, y, today).ok());
    let (ab, ba) = (both(&a, &b), both(&b, &a));
    prop_assert_eq!(ab.is_some(), ba.is_some());
    if let (Some(ab), Some(ba)) = (ab, ba) {
        prop_assert_eq!(ab.balances(), ba.balances());
    }
}

/// Every account in the state, renamed by `f`: the declarations, every
/// posting a person wrote, what invoices post to, statements, the
/// configuration.
fn rename(m: &Books, f: &dyn Fn(&str) -> String) -> Books {
    let mut n = m.clone();
    n.accounts = m.accounts.iter().map(|a| f(a)).collect();
    for e in &mut n.entries {
        match &mut std::sync::Arc::make_mut(e).kind {
            Kind::Debt(Debt::Issued { content, made, .. }) => {
                made.postings.iter_mut().for_each(|p| p.account = f(&p.account));
                let a = &mut content.accounts;
                a.receivable = f(&a.receivable);
                a.income = f(&a.income);
                a.output = a.output.as_deref().map(f);
            }
            k => k.postings_mut().into_iter().flatten().for_each(|p| p.account = f(&p.account)),
        }
    }
    n.hold();
    n.statements = m.statements.iter().map(|((a, c, d), s)| ((f(a), c.clone(), *d), s.clone())).collect();
    let c = &mut n.config;
    c.invoice.receivable = f(&c.invoice.receivable);
    c.invoice.income = f(&c.invoice.income);
    match &mut c.vat {
        Vat::None => {}
        Vat::Flat { account, .. } => *account = f(account),
        Vat::Effective { input, output } => {
            *input = f(input);
            *output = f(output);
        }
    }
    c.payment.values_mut().for_each(|o| o.account = f(&o.account));
    c.bill.payable = c.bill.payable.as_deref().map(f);
    n.renamed = m.renamed.iter().map(|r| Renamed { on: r.on, from: f(&r.from), to: f(&r.to) }).collect();
    n.hold();
    n
}

fn rename_op(op: &Op, f: &dyn Fn(&str) -> String) -> Op {
    let ps = |ps: &[Posting]| ps.iter().map(|p| Posting { account: f(&p.account), ..p.clone() }).collect();
    match op.clone() {
        Op::Post { date, description, postings, link, document } => Op::Post { date, description, postings: ps(&postings), link, document },
        Op::Bill { date, description, postings, document, again, more } => Op::Bill { date, description, postings: ps(&postings), document, again, more },
        Op::External { date, description, postings, more, document } => Op::External { date, description, postings: ps(&postings), more, document },
        Op::Pay { debt, date, amount, from, cost } => Op::Pay { debt, date, amount, from: f(&from), cost },
        Op::WriteOff { debt, date, to, amount, credit, document } => Op::WriteOff { debt, date, to: f(&to), amount, credit, document },
        Op::Record { account, commodity, date, balance, clears } => Op::Record { account: f(&account), commodity, date, balance, clears },
        Op::Unrecord { account, commodity } => Op::Unrecord { account: f(&account), commodity },
        Op::AccountAdd(a) => Op::AccountAdd(f(&a)),
        Op::AccountRemove(a) => Op::AccountRemove(f(&a)),
        Op::AccountMove { from, to, date } => Op::AccountMove { from: f(&from), to: f(&to), date },
        Op::OptionAdd { id, option } => Op::OptionAdd { id, option: PayOption { account: f(&option.account), ..option } },
        Op::OptionEdit { id, new_id, change } => Op::OptionEdit { id, new_id, change: OptionChange { account: change.account.as_deref().map(f), ..change } },
        other => other,
    }
}

fn codes(r: &Outcome) -> Result<(), BTreeSet<&'static str>> {
    r.as_ref().map(|_| ()).map_err(|v| v.iter().map(|v| v.code).collect())
}

/// §2.2: what role an account plays is read from the configuration, never
/// from its name. Renamed throughout — each segment but the class to a name
/// of its own — the books break the same rules, balance the same, and take
/// or refuse each operation alike, by the same rules.
#[proptest]
fn names_mean_nothing(
    #[strategy(plan())] plan: Vec<Step>,
    // A setting may name accounts in its value: those are left to the
    // properties of the configuration. An option of another kind takes that
    // kind's own account, by its name (WORKFLOWS A4): a name that means
    // something, by design.
    #[strategy(any::<Draw>().prop_map(|d| if let Draw::Config(_) | Draw::OptionEdit { kind: Some(_), .. } = d { Draw::Unrecord } else { d }))] next: Draw,
) {
    let (m, today) = end(&plan);
    let mut segments: BTreeSet<String> = BTreeSet::new();
    let mut all: Vec<String> = m.accounts.iter().cloned().collect();
    all.extend(rename_collect(&m));
    for a in &all {
        segments.extend(a.split(':').skip(1).map(String::from));
    }
    // The stem of a debt's own account for a commodity is named too, though
    // it be declared no longer: an operation may name it.
    let stems: Vec<String> = segments.iter().filter_map(|s| m.commodities.keys().find_map(|c| s.strip_suffix(c.as_str()).filter(|x| !x.is_empty()).map(String::from))).collect();
    segments.extend(stems);
    let names: BTreeMap<String, String> = segments.into_iter().enumerate().map(|(i, s)| (s, format!("S{i}"))).collect();
    // A debt's own account for a commodity is named after it, under the one
    // it is owed on (N12), or, in books that owed on that one itself, beside
    // it: renamed as that one is, the commodity kept.
    let segment = |s: &str| -> String {
        // Where abo books exchange differences itself, by name.
        if m.commodities.contains_key(s) || s == m.config.company.currency || s.starts_with("Exchange") {
            return s.to_string();
        }
        m.commodities.keys().find_map(|c| Some(format!("{}{c}", names.get(s.strip_suffix(c.as_str())?)?))).or_else(|| names.get(s).cloned()).unwrap_or_else(|| format!("U{s}"))
    };
    let f = |a: &str| -> String {
        let mut parts = a.split(':');
        let class = parts.next().unwrap_or("").to_string();
        std::iter::once(class).chain(parts.map(segment)).collect::<Vec<_>>().join(":")
    };
    let r = rename(&m, &f);
    prop_assert_eq!(check(&r).len(), 0);
    let balances: BTreeMap<_, _> = m.balances().into_iter().map(|((a, c), q)| ((f(&a), c), q)).collect();
    prop_assert_eq!(r.balances(), balances);
    let Some(op) = op(&next, &m, today) else { return Ok(()) };
    let (ours, theirs) = (apply(&m, &op, today), apply(&r, &rename_op(&op, &f), today));
    prop_assert_eq!(codes(&ours), codes(&theirs), "{:?}", op);
    if let (Ok(n), Ok(nr)) = (ours, theirs) {
        prop_assert_eq!(rename(&n, &f), nr);
    }
}

/// §2.7 and I-I7: within each year no number is given twice, by abo or
/// claimed by an external invoice or its credit note; abo's own each take
/// the lowest number above nought no earlier entry took; and booking an
/// external invoice that claims a number taken is refused.
#[proptest]
fn external_invoices_claim_numbers(#[strategy(plan())] plan: Vec<Step>) {
    run(&plan, |m, op, outcome, _| {
        if let (Some(Op::External { date, more, .. }), true) = (op, m.config.invoice.receivable == RECEIVABLE) {
            let fold = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
            let standing = m.standing();
            let taken = claimed(&more.number, date.year()).is_some_and(|k| (1..=m.entries.len()).any(|id| (m.number(id) == Some(k)) || (m.claims(id) == Some(k) && (standing[id] || matches!(m.entries[id - 1].kind, Kind::Reversal { .. })))));
            let twice = (1..=m.entries.len()).any(|id| standing[id] && matches!(&m.entries[id - 1].kind, Kind::Debt(Debt::Received(x @ Received { side: Side::ToCollect, .. })) if fold(&x.number) == fold(&more.number)));
            if taken || twice {
                prop_assert!(outcome.as_ref().is_err_and(|v| v.iter().any(|v| matches!(v.code, "I-I7" | "I-I6" | "I-K3" | "I-D1"))), "{:?} claims a number taken: {:?}", more.number, outcome.as_ref().err());
            }
        }
        let Ok(n) = outcome else { return Ok(()) };
        let standing = n.standing();
        let mut seen: BTreeMap<(i16, usize), EntryId> = BTreeMap::new();
        for id in 1..=n.entries.len() {
            let e = &n.entries[id - 1];
            let (claim, abo) = (n.claims(id), n.number(id));
            if let Some((y, k)) = abo {
                // The lowest free, by the letter of §2.7.
                let earlier: BTreeSet<usize> = (1..id).filter(|&x| n.entries[x - 1].date.year() == y).filter_map(|x| n.claims(x).or(n.number(x))).map(|(_, k)| k).collect();
                prop_assert_eq!(Some(k), (1..).find(|k| !earlier.contains(k)), "entry {}", id);
            }
            let counts = abo.is_some() || (claim.is_some() && (standing[id] || matches!(e.kind, Kind::Reversal { .. })));
            if let Some(k) = claim.or(abo).filter(|_| counts) {
                prop_assert!(seen.insert(k, id).is_none(), "number {:?} given twice, the second to entry {}", k, id);
            }
        }
        Ok(())
    })?;
}

/// Every account the state names, declared or not.
fn rename_collect(m: &Books) -> Vec<String> {
    let mut v: Vec<String> = m.all_postings().into_iter().map(|(_, _, p)| p.account).collect();
    v.extend(m.statements.keys().map(|k| k.0.clone()));
    v.extend(m.config_accounts());
    v
}

/// §2.7 by its letter: `standing(e)` is that no standing reversal or credit
/// note names `e`, and `paid(d)` the sum, over standing payments of `d`, of
/// what each takes off `account(d)` — computed here from those words alone,
/// by recursion, and compared with the model's.
#[proptest]
fn standing_and_paid_by_their_definitions(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        fn standing(n: &Books, e: EntryId, memo: &mut BTreeMap<EntryId, bool>) -> bool {
            if let Some(s) = memo.get(&e) {
                return *s;
            }
            let reversers: Vec<EntryId> = (1..=n.entries.len()).filter(|&r| n.entries[r - 1].kind.reverses() == Some(e)).collect();
            let s = !reversers.into_iter().any(|r| standing(n, r, memo));
            memo.insert(e, s);
            s
        }
        let mut memo = BTreeMap::new();
        let model = n.standing();
        for (e, &s) in model.iter().enumerate().skip(1) {
            prop_assert_eq!(standing(n, e, &mut memo), s, "standing({})", e);
        }
        for d in 1..=n.entries.len() {
            let Some(debt) = n.debt(d) else { continue };
            let paid: Decimal = (1..=n.entries.len())
                .filter(|&p| memo[&p] && matches!(n.entries[p - 1].kind, Kind::Payment { of, .. } if of == d))
                .flat_map(|p| n.postings(p))
                .filter(|p| p.account == debt.account && p.amount.commodity == debt.owed.commodity)
                .map(|p| -p.amount.quantity * debt.sign)
                .sum();
            prop_assert_eq!(paid, n.paid(d, &model), "paid({})", d);
        }
        Ok(())
    })?;
}

/// The files of `m` with one edit made to one of them.
pub fn edited(m: &Books, file: &Index, edit: &Edit) -> Files {
    let mut f = render(m);
    let name = pick(file, &f.keys().cloned().collect::<Vec<_>>()).unwrap();
    let mut chars: Vec<char> = f[&name].chars().collect();
    let at = |i: &Index, n: usize| if n == 0 { 0 } else { i.index(n) };
    match edit {
        Edit::Insert(i, c) => chars.insert(at(i, chars.len() + 1), *c),
        Edit::Space(i) => chars.insert(at(i, chars.len() + 1), ' '),
        Edit::Digits(i) => {
            let k = at(i, chars.len() + 1);
            chars.splice(k..k, "9".repeat(27).chars());
        }
        // Each changes the file: a text like the one there is lengthened,
        // a deletion from nothing inserts, and a case is changed only
        // where there is one to change.
        Edit::Replace(text) if *text != f[&name] => chars = text.chars().collect(),
        Edit::Delete(i) if !chars.is_empty() => drop(chars.remove(at(i, chars.len()))),
        Edit::Case(i) if chars.iter().any(char::is_ascii_alphabetic) => {
            let letters: Vec<usize> = (0..chars.len()).filter(|&k| chars[k].is_ascii_alphabetic()).collect();
            let k = letters[at(i, letters.len())];
            chars[k] = if chars[k].is_ascii_lowercase() { chars[k].to_ascii_uppercase() } else { chars[k].to_ascii_lowercase() };
        }
        _ => chars.push('x'),
    }
    f.insert(name, chars.into_iter().collect());
    f
}

/// I-K1, I-K3 at their edges: in a commodity of any places from 0 to 8, the
/// greatest amount the bound allows, and the least, and a cost at the bound,
/// are taken, read back, and read by hledger as the model has them; one unit
/// more is refused.
#[proptest(cases = 64)]
fn extremes_survive_hledger(#[strategy(0u32..9)] places: u32, negative: bool, #[strategy(1i64..1000)] small: i64) {
    let today = day("2026-06-30");
    let mut m = apply(&fresh(), &Op::CommodityAdd("ZZZ".into(), places), today).unwrap();
    m.accounts.insert("Expenses:General".into());
    // Equity in ZZZ is worth its price (N14).
    m.prices.insert(("ZZZ".into(), day("2026-01-01")), eur(Decimal::new(5, 1)));
    let unit = Decimal::new(1, places);
    let top = Decimal::from(BOUND) - unit;
    for q in [top, unit, Decimal::new(small, places)] {
        let q = if negative { -q } else { q };
        let post = Op::Post { date: today, description: "Edge".into(), postings: vec![Posting::new("Equity:Opening", q, "ZZZ"), Posting::new("Expenses:General", -q, "ZZZ")], link: Default::default(), document: None };
        m = apply(&m, &post, today).map_err(|v| TestCaseError::fail(format!("{q}: {v:?}")))?;
    }
    let mut exchange = Posting::new("Equity:Opening", top, "ZZZ");
    exchange.cost = Some(eur(Decimal::from(BOUND) - Decimal::new(1, 2)));
    // Not through the expense, which holds ZZZ now (N12).
    let back = Posting { account: "Expenses:Other".into(), amount: eur(-(Decimal::from(BOUND) - Decimal::new(1, 2))), cost: None };
    m = apply(&m, &Op::Post { date: today, description: "Exchange".into(), postings: vec![exchange, back], link: Default::default(), document: None }, today).map_err(|v| TestCaseError::fail(format!("{v:?}")))?;
    let over = Op::Post { date: today, description: "Over".into(), postings: vec![Posting::new("Equity:Opening", top + unit, "ZZZ"), Posting::new("Expenses:General", -(top + unit), "ZZZ")], link: Default::default(), document: None };
    prop_assert!(apply(&m, &over, today).is_err_and(|v| v.iter().any(|v| v.code == "I-K3")));
    prop_assert_eq!(object::books(&object::obj(&m)), Ok(m.clone()));
    hledger(&m, None).map_err(TestCaseError::fail)?;
    let outs = hledger_runs(&m, &[&["print", "-O", "csv"]]).map_err(TestCaseError::fail)?;
    let amounts: Vec<Decimal> = csv(&outs[0]).into_iter().skip(1).map(|r| Decimal::from_str_exact(&r[8]).unwrap()).collect();
    let ours: Vec<Decimal> = (1..=m.entries.len()).flat_map(|id| m.postings(id)).map(|p| p.amount.quantity).collect();
    prop_assert_eq!(amounts, ours);
}

/// I-E0 and §2.2, which are a reading of hledger's syntax: any description
/// and any account segment the rules allow, hledger reads exactly as
/// written; and any text the configuration and an invoice may hold comes back
/// from the log unchanged.
#[proptest(cases = 96)]
fn any_text_the_rules_allow_survives(
    // Valid by construction: no hidden character, no `;`, begun by no status
    // or code mark, no space at either end; a segment holds no `:`, and no
    // space but single U+0020s between other characters, and may hold `;`.
    #[strategy("[A-Za-z0-9\u{a1}-\u{ac}\u{ae}-\u{17f}\u{1f600}-\u{1f64f}]([ -:<-~\u{a0}-\u{ac}\u{ae}-\u{17f}\u{391}-\u{3a1}\u{3a3}-\u{3c9}\u{2000}-\u{200a}\u{2010}-\u{2027}\u{2030}-\u{205e}\u{3000}-\u{303f}\u{1f600}-\u{1f64f}]{0,22}[!-:<-~\u{a1}-\u{ac}\u{ae}-\u{17f}])?")]
    description: String,
    // A capital or a digit, then letters, digits and dashes (§2.2).
    #[strategy("[A-Z0-9\u{c0}-\u{d6}\u{391}-\u{3a1}][A-Za-z0-9\u{c0}-\u{d6}\u{e0}-\u{f6}\u{100}-\u{17f}\u{391}-\u{3a1}\u{3b1}-\u{3c9}-]{0,15}")]
    segment: String,
    #[strategy("[ -~\u{a0}-\u{ac}\u{ae}-\u{17f}\u{2010}-\u{2027}\n]{1,40}")] lines: String,
) {
    prop_assert!(check::description_ok(&description), "the strategy drew {:?}", description);
    prop_assert!(check::segment_ok(&segment), "the strategy drew {:?}", segment);
    let today = day("2026-06-30");
    let account = format!("Expenses:{segment}");
    let mut m = fresh();
    m.accounts.insert(account.clone());
    let post = Op::Post { date: today, description: description.clone(), postings: vec![Posting::new(&account, Decimal::ONE, "EUR"), Posting::new("Assets:Bank", -Decimal::ONE, "EUR")], link: Default::default(), document: None };
    let mut m = apply(&m, &post, today).map_err(|v| TestCaseError::fail(format!("{v:?}")))?;
    if check::lines_ok(&lines) {
        m = apply(&m, &Op::ConfigSet { key: "company.address".into(), value: lines.clone(), after_today: false }, today).map_err(|v| TestCaseError::fail(format!("{v:?}")))?;
        let invoice = Op::Invoice {
            date: today,
            customer: lines.clone(),
            commodity: "EUR".into(),
            lines: vec![Line { description: description.clone(), quantity: Decimal::ONE, unit_price: Decimal::ONE }],
            rate: None,
            reason: String::new(),
            reference: description.clone(),
            note: lines.clone(),
            pdf: "0".repeat(64),
            more: Default::default(),
        };
        match apply(&m, &invoice, today) {
            Ok(n) => m = n,
            // A customer is named on the first line.
            Err(v) if lines.lines().next().is_none_or(|l| l.trim().is_empty()) => prop_assert!(v.iter().any(|v| v.code == "I-I1"), "{:?}", v),
            Err(v) => prop_assert!(false, "{:?}", v),
        }
    }
    prop_assert_eq!(object::books(&object::obj(&m)), Ok(m.clone()));
    let outs = hledger_runs(&m, &[&["print", "-O", "json"], &["accounts", "--declared"]]).map_err(TestCaseError::fail)?;
    let json: Vec<serde_json::Value> = serde_json::from_str(&outs[0]).unwrap();
    prop_assert_eq!(json[0]["tdescription"].as_str().unwrap(), description.as_str());
    prop_assert_eq!(json[0]["tpostings"][0]["paccount"].as_str().unwrap(), account.as_str());
    prop_assert!(outs[1].lines().any(|l| l == account), "hledger declares {:?}, not {}", outs[1], account);
}

/// hledger reads the files, assertions included, and its balances — through
/// `through`, when given — are the model's.
fn hledger(m: &Books, through: Option<Date>) -> Result<(), String> {
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("abo-model-{}-{n}", std::process::id()));
    for (name, text) in render(m) {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let main = dir.join("journal/main.journal");
    let out = |args: &[&str]| Command::new("hledger").arg("-f").arg(&main).args(args).output().unwrap();
    let checked = out(&["check", "accounts", "commodities", "balanced", "ordereddates"]);
    let end = through.map(|d| d.tomorrow().unwrap().to_string());
    let bal = out(&[&["bal", "-N", "-O", "csv", "--layout=bare"][..], &end.as_deref().map(|e| vec!["-e", e]).unwrap_or_default()[..]].concat());
    std::fs::remove_dir_all(&dir).unwrap();
    if !checked.status.success() {
        return Err(format!("hledger check: {}", String::from_utf8_lossy(&checked.stderr)));
    }
    let mut theirs = BTreeMap::new();
    for row in String::from_utf8_lossy(&bal.stdout).lines().skip(1) {
        let cells: Vec<&str> = row.split(',').map(|c| c.trim_matches('"')).collect();
        if let [a, c, q] = cells[..] {
            theirs.insert((a.to_string(), c.to_string()), Decimal::from_str_exact(q).map_err(|_| format!("hledger said {row}"))?);
        }
    }
    theirs.retain(|_, q| !q.is_zero());
    let ours = balances_through(m, through.unwrap_or(Date::MAX));
    if theirs != ours {
        return Err(format!("hledger's balances {theirs:?}\nare not the model's {ours:?}"));
    }
    Ok(())
}


/// Where a character stands in a description or an account segment.
const PLACES: [&str; 3] = ["start", "middle", "end"];

fn placed(place: &str, c: char, tag: usize) -> String {
    match place {
        "start" => format!("{c}x{tag}"),
        "middle" => format!("{tag}x{c}x"),
        _ => format!("{tag}x{c}"),
    }
}

/// For each (character, place, field) asked, whether hledger reads back the
/// description or the account segment the character stands in as written.
/// Each is an entry of its own, and a chunk hledger refuses is halved until
/// the one entry that does it is found, so that one refused takes no other
/// with it.
fn ask_hledger(asked: &[(char, &'static str, &'static str)], first: usize, out: &mut Vec<(char, &'static str, &'static str, bool)>) {
    let dir = std::env::temp_dir().join(format!("abo-chars-{}-{first}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("j.journal");
    let mut j = String::new();
    for (i, (c, place, field)) in asked.iter().enumerate() {
        let text = placed(place, *c, first + i);
        j += &match *field {
            "DESCRIPTION" => format!("2026-01-01 {text}\n    Expenses:A  1\n    Assets:B  -1\n\n"),
            _ => format!("2026-01-01 A\n    Expenses:{text}  1\n    Assets:B  -1\n\n"),
        };
    }
    std::fs::write(&path, j).unwrap();
    let run = |cmd: &str| Command::new("hledger").arg("--no-conf").arg("-f").arg(&path).arg(cmd).output().unwrap();
    let (descriptions, accounts) = (run("descriptions"), run("accounts"));
    std::fs::remove_dir_all(&dir).unwrap();
    if !descriptions.status.success() || !accounts.status.success() {
        if asked.len() == 1 {
            out.push((asked[0].0, asked[0].1, asked[0].2, false));
        } else {
            let half = asked.len() / 2;
            ask_hledger(&asked[..half], first, out);
            ask_hledger(&asked[half..], first + half, out);
        }
        return;
    }
    let lines = |o: &std::process::Output| String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect::<BTreeSet<_>>();
    let (d, a) = (lines(&descriptions), lines(&accounts));
    for (i, (c, place, field)) in asked.iter().enumerate() {
        let text = placed(place, *c, first + i);
        let read = if *field == "DESCRIPTION" { d.contains(&text) } else { a.contains(&format!("Expenses:{text}")) };
        out.push((*c, place, field, read));
    }
}

/// Runs of characters, as Rust range patterns.
fn runs(cs: &BTreeSet<char>) -> String {
    let mut out: Vec<String> = vec![];
    let mut it = cs.iter().copied().peekable();
    while let Some(start) = it.next() {
        let mut end = start;
        while it.peek().is_some_and(|n| *n as u32 == end as u32 + 1) {
            end = it.next().unwrap();
        }
        out.push(if start == end { format!("'\\u{{{:x}}}'", start as u32) } else { format!("'\\u{{{:x}}}'..='\\u{{{:x}}}'", start as u32, end as u32) });
    }
    out.join(" | ")
}

/// I-E0 and §2.2 from hledger itself: every character `hidden` lets through,
/// at the start, in the middle and at the end of a description and of an
/// account segment, asked of hledger; those it does not read back as written
/// are `check::hledger_changes`. Slow: run with `--ignored` after an
/// hledger upgrade, and when it fails, make that function what it prints.
#[test]
#[ignore]
fn hledger_reads_these_characters() {
    let chars: Vec<char> = (' '..=char::MAX).filter(|c| !super::hidden(*c)).collect();
    let asked: Vec<(char, &'static str, &'static str)> =
        chars.iter().flat_map(|c| PLACES.into_iter().flat_map(move |p| ["DESCRIPTION", "SEGMENT"].map(|f| (*c, p, f)))).collect();
    let mut out = vec![];
    for (k, chunk) in asked.chunks(20_000).enumerate() {
        ask_hledger(chunk, k * 20_000, &mut out);
    }
    let mut bad: BTreeMap<String, BTreeSet<char>> = BTreeMap::new();
    let mut wrong = vec![];
    for (c, place, field, read) in out {
        if !read {
            bad.entry(format!("{field}_{}", place.to_uppercase())).or_default().insert(c);
        }
        if read == check::hledger_changes(field, place, c) {
            wrong.push(format!("{field} {place} {:?}: hledger {}", c, if read { "reads it" } else { "changes it" }));
        }
    }
    if !wrong.is_empty() {
        for (k, v) in &bad {
            println!("{k}: {}", runs(v));
        }
        panic!("hledger_changes is not what hledger does, at {} places, such as {:?}; hledger does the above", wrong.len(), &wrong[..wrong.len().min(10)]);
    }
}

/// I-E4: an invoice's income and VAT are in the company's currency, so VAT
/// is reckoned in one; what is owed in another is there at its cost.
#[proptest]
fn an_invoice_is_booked_in_the_company_currency(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |_, _, n| {
        let home = &n.config.company.currency;
        for id in (1..=n.entries.len()).filter(|&id| n.entries[id - 1].kind.numbered()) {
            for p in n.postings(id).iter().filter(|p| class(&p.account) != "Assets") {
                prop_assert_eq!(&p.amount.commodity, home, "{:?}", p);
            }
        }
        Ok(())
    })?;
}

/// N7: what a statement shows stays shown. Nothing is added to its account,
/// in its commodity, on or before its date; so a whole statement stays whole.
#[proptest]
fn statements_stay_whole(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        if op.is_none() {
            return Ok(());
        }
        for key in m.statements.keys().filter(|k| n.statements.contains_key(*k)) {
            if m.whole(key) {
                prop_assert!(n.whole(key), "{:?} was whole, and is not after {:?}", key, op);
            }
        }
        Ok(())
    })?;
}

/// N8: a bill owing what a standing bill owes, on its account, dated within
/// a week of it either side, is refused, unless said to be another; said
/// so, N8 is not why it is refused. Further apart, it is not N8's.
#[proptest]
fn bills_alike_are_refused_unless_another(#[strategy(plan())] plan: Vec<Step>, bill: Index, #[strategy(0i64..30)] apart: i64) {
    let (m, today) = end(&plan);
    let standing = m.standing();
    let bills: Vec<EntryId> = (1..=m.entries.len()).filter(|&b| standing[b] && m.entries[b - 1].kind.owed(Side::ToPay)).collect();
    let Some(b) = pick(&bill, &bills) else { return Ok(()) };
    let e = &m.entries[b - 1];
    let Kind::Debt(Debt::Received(Received { side: Side::ToPay, postings, .. })) = &e.kind else { unreachable!() };
    // Split otherwise among expenses, it owes the same: the same bill.
    let mut postings = postings.clone();
    postings.reverse();
    if let Some(p) = postings.iter_mut().find(|p| p.account == "Expenses:Hosting") {
        p.account = "Expenses:Other".into();
    }
    let date = e.date.checked_sub(jiff::Span::new().days(apart)).unwrap();
    let owes = m.debt(b);
    let alike = bills.iter().any(|&o| m.debt(o) == owes && (m.entries[o - 1].date - date).get_days().abs() <= BILL_WEEK);
    let twice = |again| Op::Bill { date, description: "Again".into(), postings: postings.clone(), document: None, again, more: BillMore::default() };
    let once = apply(&m, &twice(false), today);
    let n8 = |r: &Outcome| r.as_ref().is_err_and(|v| v.iter().any(|v| v.code == "N8"));
    prop_assert_eq!(n8(&once), alike, "{:?}", once.map(|_| ()));
    prop_assert!(!n8(&apply(&m, &twice(true), today)));
    // Under the bill's own number of the supplier's, the same whatever its date.
    if let Kind::Debt(Debt::Received(more @ Received { side: Side::ToPay, .. })) = &e.kind {
        if !super::bill_number_key(&more.number).is_empty() {
            let numbered = Op::Bill { date, description: "Again".into(), postings: postings.clone(), document: None, again: false, more: BillMore { number: more.number.clone(), due: None, partner: None } };
            prop_assert!(n8(&apply(&m, &numbered, today)), "the same number {:?} and debt were not refused", more.number);
            // Said to be another, all the same: a supplier numbers each bill
            // once; copied otherwise in case and marks, it is the same number.
            let copied: String = more.number.chars().filter(|c| *c != '-').flat_map(char::to_uppercase).collect();
            let another = Op::Bill { date, description: "Again".into(), postings: postings.clone(), document: None, again: true, more: BillMore { number: copied, due: None, partner: None } };
            prop_assert!(n8(&apply(&m, &another, today)), "the same number {:?}, said to be another, was taken", more.number);
        }
    }
}

/// §2.3 and §5.3: an id once given names that entry, or a gap, ever after:
/// no step, undo among them, gives an id twice; an entry undone leaves a gap.
#[proptest]
fn ids_are_never_given_twice(#[strategy(plan())] plan: Vec<Step>) {
    let mut given: BTreeMap<EntryId, Entry> = BTreeMap::new();
    run(&plan, |m, op, outcome, _| {
        let Ok(n) = outcome else { return Ok(()) };
        prop_assert!(n.entries.len() >= m.entries.len(), "{:?} took ids back", op);
        for id in 1..=n.entries.len() {
            match (n.entry(id), given.get(&id)) {
                (Some(e), Some(was)) => prop_assert_eq!(e, was, "id {} given twice", id),
                (Some(e), None) => drop(given.insert(id, e.clone())),
                (None, _) => {}
            }
        }
        Ok(())
    })?;
}

/// §5.3: undo does not take back an invoice or a credit note issued.
#[proptest]
fn issued_invoices_are_not_undone(#[strategy(plan())] plan: Vec<Step>) {
    run(&plan, |m, op, outcome, _| {
        let Ok(n) = outcome else { return Ok(()) };
        if op.is_some() && (m.entries.len() + 1..=n.entries.len()).any(|id| n.entry(id).is_some_and(|e| e.kind.numbered())) {
            prop_assert!(undo(n, m).is_err());
        }
        Ok(())
    })?;
}

/// G-O22: any standing entry but an invoice abo issued and a credit note can be
/// taken back on a day that is open, once the later ones that rest on it are,
/// the latest first; what is left is the books as though none of those had
/// been booked.
#[proptest]
fn any_entry_can_be_taken_back(#[strategy(plan())] plan: Vec<Step>, entry: Index) {
    let (m, last) = end(&plan);
    let today = last.max(m.config.company.closed_through.unwrap_or(last)).tomorrow().unwrap();
    let standing = m.standing();
    let ids: Vec<EntryId> = (1..=m.entries.len()).filter(|&id| standing[id] && m.entries[id - 1].kind.issued().is_none() && m.entries[id - 1].kind.credits().is_none() && !matches!(m.entries[id - 1].kind, Kind::Gone)).collect();
    let Some(id) = pick(&entry, &ids) else { return Ok(()) };
    let all: Vec<EntryId> = super::resting_on(&m, id).into_iter().chain([id]).collect();
    // What stands on paper with a customer stays (I-R1).
    if all.iter().any(|&e| m.entries[e - 1].kind.issued().is_some() || m.entries[e - 1].kind.credits().is_some()) {
        return Ok(());
    }
    let mut n = m.clone();
    for &entry in &all {
        n = match apply(&n, &Op::Revert { entry, date: today, number: None, document: None }, today) {
            Ok(n) => n,
            // An entry made to stand again, where too little is left of a
            // holding or a debt for it: refused for that, and only that (§5.9).
            Err(v) if v.iter().all(|x| x.code == "I-P2" || x.code == "I-E5") && n.entry(entry).is_some_and(|e| e.kind.reverses().is_some()) => return Ok(()),
            Err(v) => return Err(TestCaseError::fail(format!("{entry} of {all:?}: {v:?}"))),
        };
    }
    let mut left: BTreeMap<(Account, Commodity), Decimal> = BTreeMap::new();
    let mut add = |b: &Books, ids: &mut dyn Iterator<Item = EntryId>, sign: Decimal| {
        for p in ids.flat_map(|id| b.postings(id)) {
            *left.entry((p.account.clone(), p.amount.commodity.clone())).or_default() += sign * p.amount.quantity;
        }
    };
    add(&n, &mut (1..=n.entries.len()), Decimal::ONE);
    add(&m, &mut (1..=m.entries.len()).filter(|id| !all.contains(id)), -Decimal::ONE);
    left.retain(|(a, _), q| !q.is_zero() && !super::exchange(&n, a));
    prop_assert!(left.is_empty(), "{:?}", left);
}

/// Whether `text` holds a date jiff reads that is not written yyyy-mm-dd:
/// one outside the years 1 to 9999, which an interface refuses unread.
pub fn has_unwritable_date(text: &str) -> bool {
    // A form's body encodes the sign of a year past 9999.
    let text = text.replace("%2B", "+");
    text.split(|c: char| c == '=' || c == '&' || c.is_whitespace() || c == '"')
        .any(|w| w.parse::<jiff::civil::Date>().is_ok() && super::ymd(w).is_none())
}

/// What names partner `p`: a bill, an invoice issued to them, an agreement
/// they are a party to.
fn names_partner(m: &Books, p: &str) -> bool {
    let entry = |id| match m.entry(id).map(|e| &e.kind) {
        Some(Kind::Debt(Debt::Received(more @ Received { side: Side::ToPay, .. }))) => more.partner.as_deref() == Some(p),
        Some(Kind::Debt(Debt::Issued { content, .. })) => content.to.as_deref() == Some(p),
        Some(Kind::Debt(Debt::Received(more @ Received { side: Side::ToCollect, .. }))) => more.partner.as_deref() == Some(p),
        _ => false,
    };
    (1..=m.entries.len()).any(entry) || m.agreements.values().any(|a| a.parties.iter().any(|x| x == p))
}

/// What names agreement `a`: an invoice issued under it, a document of one
/// of its versions, an agreement it subsumes.
fn names_agreement(m: &Books, a: &str) -> bool {
    let entry = |id| m.under(id).is_some_and(|x| x == a);
    (1..=m.entries.len()).any(entry)
        || m.agreements.values().any(|x| matches!(&x.status, AgreementStatus::Subsumed { by, .. } if by == a))
}

/// G-T1: a partner is removed exactly when nothing names them, and else
/// refused for that alone.
#[proptest]
fn a_partner_is_removable_iff_unnamed(#[strategy(plan())] plan: Vec<Step>, which: Index) {
    let (m, today) = end(&plan);
    let Some(id) = pick(&which, &m.partners.keys().cloned().collect::<Vec<_>>()) else { return Ok(()) };
    let named = names_partner(&m, &id);
    match apply(&m, &Op::PartnerRemove { id: id.clone() }, today) {
        Ok(n) => prop_assert!(!named && !n.partners.contains_key(&id), "{} was removed while named", id),
        Err(v) => prop_assert!(named && v.iter().all(|x| x.code == "I-T2"), "{} refused: {:?}", id, v),
    }
}

/// G-O17: an account's name before is that account: a post typed by it is
/// the post typed by the name now, and nothing is declared there.
#[proptest]
fn a_name_before_is_the_account(#[strategy(plan())] plan: Vec<Step>, which: Index) {
    let (m, today) = end(&plan);
    let Some((a, now)) = pick(&which, &m.names_before().into_iter().collect::<Vec<_>>()) else { return Ok(()) };
    let c = m.config.company.currency.clone();
    let post = |x: &str| Op::Post { date: today, description: "After the move".into(), postings: vec![Posting::new(x, Decimal::ONE, &c), Posting::new("Equity:Opening", -Decimal::ONE, &c)], link: Link::default(), document: None };
    prop_assert_eq!(apply(&m, &post(&a), today), apply(&m, &post(&now), today));
    prop_assert!(apply(&m, &Op::AccountAdd(a.clone()), today).is_err_and(|v| v.iter().any(|v| v.code == "I-A4")), "{} was declared again", a);
}

/// G-T1: an agreement is removed exactly when nothing names it.
#[proptest]
fn an_agreement_is_removable_iff_unnamed(#[strategy(plan())] plan: Vec<Step>, which: Index) {
    let (m, today) = end(&plan);
    let Some(id) = pick(&which, &m.agreements.keys().cloned().collect::<Vec<_>>()) else { return Ok(()) };
    let named = names_agreement(&m, &id);
    match apply(&m, &Op::AgreementRemove { id: id.clone() }, today) {
        Ok(n) => prop_assert!(!named && !n.agreements.contains_key(&id), "{} was removed while named", id),
        Err(v) => prop_assert!(named && v.iter().all(|x| x.code == "I-T2"), "{} refused: {:?}", id, v),
    }
}

/// G-T2: a version once added never changes and is not removed, nor is the
/// document of one, but by undo or with the agreement, removed while
/// nothing but its own signed copies names it.
#[proptest]
fn versions_are_kept(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        if op.is_none() || matches!(op, Some(Op::AgreementRemove { .. })) {
            return Ok(());
        }
        for (id, a) in &m.agreements {
            let now = n.agreements.get(id);
            prop_assert!(now.is_some_and(|x| x.versions.starts_with(&a.versions)), "{:?} changed the versions of {}", op, id);
        }
        for (h, d) in m.documents.iter().filter(|(_, d)| d.version().is_some()) {
            prop_assert_eq!(n.documents.get(h), Some(d), "{:?} changed an agreement's document", op);
        }
        Ok(())
    })?;
}

/// G-T2: an agreement terminated or subsumed stays so; none is subsumed,
/// through others, by itself.
#[proptest]
fn ended_agreements_stay_ended(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        if op.is_some() {
            for (id, a) in m.agreements.iter().filter(|(_, a)| a.status != AgreementStatus::Active) {
                if let Some(x) = n.agreements.get(id) {
                    prop_assert!(x.status != AgreementStatus::Active && x.versions.starts_with(&a.versions), "{:?} changed agreement {}, ended", op, id);
                }
            }
        }
        for id in n.agreements.keys() {
            let mut at = id;
            for _ in 0..=n.agreements.len() {
                match n.agreements.get(at).map(|x| &x.status) {
                    Some(AgreementStatus::Subsumed { by, .. }) => {
                        prop_assert!(by != id, "agreement {} is subsumed by itself", id);
                        at = by;
                    }
                    _ => break,
                }
            }
        }
        Ok(())
    })?;
    // Each one ended, asked to end again or to take a version: still ended,
    // its period and status information only (§2.9).
    let (m, today) = end(&plan);
    for (id, a) in m.agreements.iter().filter(|(_, a)| a.status != AgreementStatus::Active) {
        let on = a.ended_on().unwrap();
        let later = Version { from: on.tomorrow().unwrap_or(on), ..a.versions.last().unwrap().clone() };
        for op in [Op::AgreementEnd { id: id.clone(), status: AgreementStatus::Terminated { on } }, Op::Amend { id: id.clone(), version: later }] {
            if let Ok(n) = apply(&m, &op, today) {
                prop_assert!(n.agreements[id].status != AgreementStatus::Active, "{:?} made {} active", op, id);
            }
        }
    }
}

/// G-T3: an invoice under an agreement is to one of its parties, on any
/// day.
#[proptest]
fn invoices_under_an_agreement_are_to_its_parties(#[strategy(plan())] plan: Vec<Step>, which: Index, stranger: Index) {
    walk(&plan, |_, _, n| {
        let standing = n.standing();
        for (id, a) in &n.agreements {
            for e in n.invoices_under(id, &standing) {
                prop_assert!(n.partner_of(e).is_some_and(|p| a.parties.contains(p)), "{} under {} is to no party of it", e, id);
            }
        }
        Ok(())
    })?;
    // To one not a party: refused, by I-T4.
    let (m, today) = end(&plan);
    let Some(id) = pick(&which, &m.agreements.keys().cloned().collect::<Vec<_>>()) else { return Ok(()) };
    let a = &m.agreements[&id];
    let lines = vec![Line { description: "Hosting".into(), quantity: Decimal::ONE, unit_price: Decimal::new(110, 0) }];
    let invoice = |to: &str, date: Date| Op::Invoice { date, customer: String::new(), commodity: "EUR".into(), lines: lines.clone(), rate: None, reason: String::new(), reference: String::new(), note: String::new(), pdf: "0".repeat(64), more: InvoiceMore { to: Some(to.into()), agreement: Some(id.clone()), ..Default::default() } };
    let i_t4 = |r: &Outcome| r.as_ref().is_err_and(|v| v.iter().any(|x| x.code == "I-T4"));
    let others: Vec<Id> = m.partners.keys().filter(|p| !a.parties.contains(p)).cloned().collect();
    if let Some(p) = pick(&stranger, &others) {
        prop_assert!(i_t4(&apply(&m, &invoice(&p, today), today)), "an invoice under {} to {}, no party of it, was issued", id, p);
    }
}

/// G-T3: an invoice is under the version in force, on the day it is for, as
/// it is issued or booked, and stays under it, with all that was worked out
/// of it, whatever is changed after: a version that takes effect before it
/// is taken, and changes nothing of it.
#[proptest]
fn what_is_issued_keeps_its_version(#[strategy(plan())] plan: Vec<Step>) {
    let version = |m: &Books, e: EntryId| m.entry(e).and_then(|x| x.kind.debt()).and_then(|d| d.version());
    let in_force = |m: &Books, e: EntryId| m.under(e).and_then(|a| m.agreements[a].in_force(m.invoice_day(e)?));
    walk(&plan, |m, _, n| {
        for e in 1..=n.entries.len() {
            match m.entry(e).filter(|_| n.entry(e).is_some()) {
                Some(was) => prop_assert_eq!((version(m, e), was.kind.made(), was.kind.given()), (version(n, e), n.entries[e - 1].kind.made(), n.entries[e - 1].kind.given())),
                None => prop_assert_eq!(version(n, e), in_force(n, e)),
            }
        }
        Ok(())
    })?;
    // A version on the same terms, from the last invoice's date.
    let (m, today) = end(&plan);
    for (a, ag) in &m.agreements {
        let Some((date, e)) = m.invoices_under(a, &m.standing()).into_iter().filter_map(|e| Some((m.invoice_day(e)?, e))).max() else { continue };
        let same = Version { from: date, ..ag.versions.last().unwrap().clone() };
        match apply(&m, &Op::Amend { id: a.clone(), version: same }, today) {
            Ok(n) => prop_assert_eq!(&n.entries[e - 1], &m.entries[e - 1]),
            Err(v) => prop_assert!(v.iter().all(|x| x.code == "I-T3"), "a version from {} was not added to {}: {:?}", date, a, v),
        }
    }
}

/// G-T4: what a partner owes and is owed, in each commodity, is what their
/// entries move on the accounts debts are on: the bills', the invoices'.
#[proptest]
fn partners_owe_what_their_debts_have_open(#[strategy(plan())] plan: Vec<Step>) {
    let m = last(&plan);
    let side = |bills: bool| -> BTreeSet<Account> {
        (1..=m.entries.len()).filter(|&d| m.entries[d - 1].kind.owed(Side::ToPay) == bills).filter_map(|d| m.debt(d)).map(|d| d.account).collect()
    };
    let (payable, receivable) = (side(true), side(false));
    for p in m.partners.keys() {
        let (mut to, mut by): (BTreeMap<Commodity, Decimal>, BTreeMap<Commodity, Decimal>) = Default::default();
        for id in (1..=m.entries.len()).filter(|&id| m.partner_of(id) == Some(p)) {
            for x in m.postings(id) {
                if payable.contains(&x.account) {
                    *to.entry(x.amount.commodity.clone()).or_default() -= x.amount.quantity;
                }
                if receivable.contains(&x.account) {
                    *by.entry(x.amount.commodity.clone()).or_default() += x.amount.quantity;
                }
            }
        }
        to.retain(|_, q| !q.is_zero());
        by.retain(|_, q| !q.is_zero());
        prop_assert_eq!(m.owed(p), (to, by), "partner {}", p);
    }
}

/// A bill written as paid when it came is read as a bill and its payment,
/// which settles it; what is not such a bill is not; one paid from two
/// accounts is refused, saying so.
#[test]
fn a_bill_paid_when_it_came() {
    let mut m = fresh();
    m.accounts.insert("Assets:Cash".into());
    let p = |a: &str, q: i64| Posting { account: a.into(), amount: eur(Decimal::new(q, 2)), cost: None };
    let (date, today) = (day("2026-01-05"), day("2026-02-01"));
    let r = m.paid_at_once(&[p("Expenses:Hosting", 4000), p(BANK, -4000)]).unwrap().unwrap();
    assert_eq!((r.from.as_str(), r.amount, r.postings.last()), (BANK, Decimal::new(4000, 2), Some(&p(PAYABLE, -4000))));
    // In part: the bill owes all, the payment takes off what was paid.
    let r = m.paid_at_once(&[p("Expenses:Hosting", 3000), p(PAYABLE, -1000), p(BANK, -1500), p(BANK, -500)]).unwrap().unwrap();
    assert_eq!((r.amount, r.postings.len(), r.postings.last()), (Decimal::new(2000, 2), 2, Some(&p(PAYABLE, -3000))));
    let bill = Op::Bill { date, description: "Hosting".into(), postings: r.postings.clone(), document: None, again: false, more: BillMore::default() };
    let n = apply(&m, &bill, today).unwrap();
    let id = n.entries.len();
    let n = apply(&n, &Op::Pay { debt: id, date, amount: r.amount, from: r.from, cost: r.cost }, today).unwrap();
    assert_eq!(n.open(id, &n.standing()), Decimal::new(1000, 2));
    // An asset debited is what was bought: a machine paid by card.
    let r = m.paid_at_once(&[p("Assets:Cash", 3000), p(BANK, -3000)]).unwrap().unwrap();
    assert_eq!((r.from.as_str(), &r.postings[..]), (BANK, &[p("Assets:Cash", 3000), p(PAYABLE, -3000)][..]));
    // Not such a bill: what paid it debited too, VAT the bill charges itself.
    assert_eq!(m.paid_at_once(&[p("Expenses:Hosting", 1000), p(BANK, 3000), p(BANK, -4000)]), Ok(None));
    assert_eq!(m.paid_at_once(&[p("Expenses:Hosting", 1000), p(INPUT, 81), p(OUTPUT, -81), p(BANK, -1000)]), Ok(None));
    // Such a bill, paid from two accounts: why not, and what to do.
    let split = [p("Expenses:Hosting", 1000), p("Assets:Cash", -300), p(BANK, -700)];
    assert!(m.paid_at_once(&split).is_err_and(|e| e.contains("Assets:Bank and Assets:Cash")));
    let bill = Op::Bill { date, description: "Pens".into(), postings: split.to_vec(), document: None, again: false, more: BillMore::default() };
    let v = apply(&m, &bill, today).unwrap_err();
    assert!(v.iter().any(|v| v.code == "I-B2" && v.what.contains("Assets:Bank and Assets:Cash")), "{v:?}");
}

/// A debt takes no exchange posting (N16): a bill posting to an exchange
/// gain or loss account is refused. A bill paid when it came takes one: it
/// owes the foreign commodity at what its postings cost, and its payment
/// books the difference.
#[test]
fn a_debt_takes_no_exchange_posting() {
    let mut m = fresh();
    m.accounts.insert(super::EXCHANGE_LOSSES.into());
    let (date, today) = (day("2026-01-05"), day("2026-02-01"));
    let usd = |q: i64, cost: i64| Posting { account: "Expenses:Hosting".into(), amount: Amount { quantity: Decimal::new(q, 2), commodity: "USD".into() }, cost: Some(eur(Decimal::new(cost, 6))) };
    let p = |a: &str, q: i64, places: u32| Posting { account: a.into(), amount: eur(Decimal::new(q, places)), cost: None };
    let typed = vec![usd(123457, 1137409341), p(PAYABLE, -113741, 2), p(super::EXCHANGE_LOSSES, 659, 6)];
    let bill = |postings: Vec<Posting>| Op::Bill { date, description: "Hosting".into(), postings, document: None, again: false, more: BillMore::default() };
    let v = apply(&m, &bill(typed), today).unwrap_err();
    assert!(v.iter().any(|v| v.code == "N16" && v.what.contains("@@ 1137.41 EUR")), "{v:?}");
    let r = m.paid_at_once(&[usd(123457, 1137409341), p(BANK, -113741, 2), p(super::EXCHANGE_LOSSES, 659, 6)]).unwrap().unwrap();
    let n = apply(&m, &bill(r.postings.clone()), today).unwrap();
    let id = n.entries.len();
    let n = apply(&n, &Op::Pay { debt: id, date, amount: r.amount, from: r.from, cost: r.cost }, today).unwrap();
    assert!(n.postings(id + 1).iter().any(|q| q.account == super::EXCHANGE_LOSSES && q.amount == eur(Decimal::new(659, 6))), "{:?}", n.postings(id + 1));
    assert!(n.open(id, &n.standing()).is_zero());
}

/// An account not declared is said with the one likely meant; one with
/// accounts under it, as such, and nothing to declare.
#[test]
fn an_account_misnamed() {
    let m = fresh();
    let post = |a: &str| Op::Post { date: day("2026-01-05"), description: "x".into(), postings: vec![Posting { account: a.into(), amount: eur(Decimal::ONE), cost: None }, Posting { account: "Equity:Opening".into(), amount: eur(-Decimal::ONE), cost: None }], link: Link::default(), document: None };
    for (typed, said) in [("Assets:bank", "Assets:Bank is"), ("Bank", "Assets:Bank is"), ("Assets:Bnak", "Assets:Bank is"), ("Assets:Wallet", "is not declared")] {
        let v = apply(&m, &post(typed), day("2026-02-01")).unwrap_err();
        assert!(v.iter().any(|v| v.code == "I-A1" && v.what.contains(said)), "{typed}: {v:?}");
    }
    let v = apply(&m, &post("Assets:VAT"), day("2026-02-01")).unwrap_err();
    assert!(v.iter().any(|v| v.code == "I-A1" && v.what.contains("has accounts under it") && v.of == Subject::None), "{v:?}");
    // A part begun by a small letter: refused, written as it should be.
    // A space too, so that a posting's first space ends the name.
    for (typed, fixed) in [("Assets:bank", "Assets:Bank"), ("assets:Petty cash", "Assets:PettyCash"), ("Expenses:Travel:taxi", "Expenses:Travel:Taxi"), ("Expenses:2026 Travel", "Expenses:2026Travel"), ("Assets:Hi;there", "Assets:HiThere")] {
        let v = apply(&m, &Op::AccountAdd(typed.into()), day("2026-02-01")).unwrap_err();
        assert!(v.iter().any(|v| v.code == "I-A0" && v.what.ends_with(&format!("then letters, digits and dashes: {fixed}"))), "{typed}: {v:?}");
    }
    assert!(apply(&m, &Op::AccountAdd("Expenses:2026Travel".into()), day("2026-02-01")).is_ok());
    // In the books, read as written: one rule (I-A0).
    let mut old = m.clone();
    old.accounts.insert("Expenses:travel".into());
    assert!(check(&old).iter().any(|v| v.code == "I-A0"));
}

/// An account holds one commodity at a time (N12): another goes to its
/// account in that commodity, declared with the entry. A payment at a cost
/// in another commodity is refused through the bank that holds EUR and no
/// USD, and taken through one holding USD, or holding nothing.
#[test]
fn an_account_holds_one_commodity_at_a_time() {
    let mut m = fresh();
    let today = day("2026-02-01");
    let date = day("2026-01-05");
    let p = |a: &str, q: i64, c: &str| Posting::new(a, Decimal::new(q, 2), c);
    m = apply(&m, &Op::Post { date, description: "Capital".into(), postings: vec![p(BANK, 100000, "EUR"), p("Equity:Opening", -100000, "EUR")], link: Link::default(), document: None }, today).unwrap();
    let bill = Op::Bill { date, description: "Hosting".into(), postings: vec![p("Expenses:Hosting", 1940, "EUR"), p(PAYABLE, -1940, "EUR")], document: None, again: false, more: BillMore::default() };
    m = apply(&m, &bill, today).unwrap();
    let id = m.entries.len();
    let pay = |from: &str| Op::Pay { debt: id, date, amount: Decimal::new(1940, 2), from: from.into(), cost: Some(Amount { quantity: Decimal::new(2100, 2), commodity: "USD".into() }) };
    let v = apply(&m, &pay(BANK), today).unwrap_err();
    assert!(v.iter().any(|v| v.code == "N12" && v.what.starts_with("Assets:Bank holds 1 000.00 EUR, the debt's own commodity, and no USD, itself or in Assets:Bank:USD") && v.of == Subject::Field("cost")), "{v:?}");
    // Through an account for USD that holds it, taken.
    m.accounts.insert("Assets:Dollars".into());
    let mut buy = p("Assets:Dollars", 4200, "USD");
    buy.cost = Some(Amount { quantity: Decimal::new(3880, 2), commodity: "EUR".into() });
    m = apply(&m, &Op::Post { date, description: "Dollars".into(), postings: vec![buy, p("Equity:Opening", -3880, "EUR")], link: Link::default(), document: None }, today).unwrap();
    let n = apply(&m, &pay("Assets:Dollars"), today).unwrap();
    // Once it holds USD, EUR goes to its account in EUR, declared with it.
    let mixed = apply(&n, &Op::Post { date, description: "Mixed".into(), postings: vec![p("Assets:Dollars", 500, "EUR"), p("Equity:Opening", -500, "EUR")], link: Link::default(), document: None }, today).unwrap();
    assert_eq!(mixed.postings(mixed.entries.len())[0].account, "Assets:Dollars:EUR");
    assert!(mixed.accounts.contains("Assets:Dollars:EUR") && mixed.postable("Assets:Dollars"));
    // Written so, it is the same: and it takes no other commodity.
    let named = apply(&n, &Op::Post { date, description: "Named".into(), postings: vec![p("Assets:Dollars:EUR", 500, "EUR"), p("Equity:Opening", -500, "EUR")], link: Link::default(), document: None }, today).unwrap();
    assert_eq!(named.postings(named.entries.len())[0].account, "Assets:Dollars:EUR");
    let v = apply(&mixed, &Op::Post { date, description: "Wrong".into(), postings: vec![p("Assets:Dollars:EUR", 500, "USD"), p("Equity:Opening", -500, "USD")], link: Link::default(), document: None }, today).unwrap_err();
    assert!(v.iter().any(|v| v.code == "I-A3" && v.what.starts_with("Assets:Dollars:EUR is named after EUR")), "{v:?}");
    // Two commodities to one account empty before, in one entry: the second to its own.
    let mut fresh_two = m.clone();
    fresh_two.accounts.insert("Assets:Wise".into());
    let two = apply(&fresh_two, &Op::Post { date, description: "Both".into(), postings: vec![p("Assets:Wise", 100, "EUR"), p("Assets:Wise", 100, "USD"), p("Equity:Opening", -100, "EUR"), p("Equity:Opening", -100, "USD")], link: Link::default(), document: None }, today).unwrap();
    let accounts: Vec<String> = two.postings(two.entries.len()).into_iter().map(|p| p.account).collect();
    assert_eq!(accounts[..2], ["Assets:Wise", "Assets:Wise:USD"]);
    // The bank paying at a cost from its USD, once it holds some.
    let with_usd = apply(&m, &Op::Post { date, description: "Dollars in".into(), postings: vec![p(BANK, 5000, "USD"), p("Equity:Opening", -5000, "USD")], link: Link::default(), document: None }, today).unwrap();
    assert!(with_usd.accounts.contains("Assets:Bank:USD"));
    let paid = apply(&with_usd, &pay(BANK), today).unwrap();
    assert!(paid.postings(paid.entries.len()).iter().any(|p| p.account == "Assets:Bank:USD" && p.amount.quantity == Decimal::new(-2100, 2)));
    // Its statement in USD is of the bank in USD: recorded on the bank, of
    // it and of its account in USD alike.
    let st = apply(&with_usd, &Op::Record { account: BANK.into(), commodity: "USD".into(), date, balance: Decimal::new(5000, 2), clears: BTreeSet::from([PostingRef { entry: with_usd.entries.len(), n: 0 }]) }, today).unwrap();
    assert!(st.statements.keys().any(|k| k.0 == BANK && k.1 == "USD"), "{:?}", st.statements.keys());
    assert!(crate::model::render(&st).values().any(|t| t.contains("=* 50.00 USD")));
    // Another account under the bank is refused, as before (I-A2).
    let v = apply(&with_usd, &Op::AccountAdd("Assets:Bank:Savings".into()), today).unwrap_err();
    assert!(v.iter().any(|v| v.code == "I-A2"), "{v:?}");
    // A commodity named as an account holding another is not declared.
    let mut gbp = with_usd.clone();
    gbp.accounts.extend(["Assets:Cash".to_string(), "Assets:Cash:GBP".to_string()]);
    gbp = apply(&gbp, &Op::Post { date, description: "Cash".into(), postings: vec![p("Assets:Cash:GBP", 100, "EUR"), p("Equity:Opening", -100, "EUR")], link: Link::default(), document: None }, today).unwrap();
    assert!(apply(&gbp, &Op::CommodityAdd("GBP".into(), 2), today).is_err());
    assert!(apply(&m, &Op::Pay { debt: id, date, amount: Decimal::new(1940, 2), from: BANK.into(), cost: None }, today).is_ok());
    // Emptied, the bank takes USD, but holds none to pay with (I-E5).
    let emptied = apply(&m, &Op::Post { date, description: "Out".into(), postings: vec![p(BANK, -100000, "EUR"), p("Equity:Opening", 100000, "EUR")], link: Link::default(), document: None }, today).unwrap();
    assert!(apply(&emptied, &pay(BANK), today).is_err_and(|v| v.iter().any(|v| v.code == "I-E5")));
    // Not money alone: an expense booked in EUR takes no USD, one never
    // used takes it; and a bill in USD waits while one in EUR is open.
    let usd = |a: &str| Op::Post { date, description: "Software".into(), postings: vec![p(a, 2000, "USD"), p("Assets:Dollars", -2000, "USD")], link: Link::default(), document: None };
    let hosting = apply(&n, &usd("Expenses:Hosting"), today).unwrap();
    assert_eq!(hosting.postings(hosting.entries.len())[0].account, "Expenses:Hosting:USD");
    let mut n2 = n.clone();
    n2.accounts.insert("Expenses:Software".into());
    let n2 = apply(&n2, &usd("Expenses:Software"), today).unwrap();
    let second = Op::Bill { date, description: "Licence".into(), postings: vec![p("Expenses:Software", 500, "USD"), p(PAYABLE, -500, "USD")], document: None, again: false, more: BillMore::default() };
    // Owed in USD while a bill in EUR is open: on a payable of its own.
    m.accounts.insert("Expenses:Software".into());
    let both = apply(&m, &second, today).unwrap();
    assert!(both.postings(both.entries.len()).iter().any(|p| p.account == "Liabilities:Payable:USD"), "{:?}", both.entries.last());
    assert!(apply(&n2, &second, today).is_ok());
}

/// §2.2, N12, I-A3, found by testing the accounts in commodities: `A:C`
/// written is `A` in `C`; an account emptied takes its commodity again
/// itself; one with another account under it reaches its declared `A:C`;
/// a commodity names nothing but an account's account in it; and an
/// account is taken out only with nothing under it.
#[test]
fn accounts_in_commodities_are_their_accounts_own() {
    let mut m = fresh();
    let today = day("2026-02-01");
    let date = day("2026-01-05");
    let p = |a: &str, q: i64, c: &str| Posting::new(a, Decimal::new(q, 2), c);
    let post = |m: &Books, ps: Vec<Posting>| apply(m, &Op::Post { date, description: "T".into(), postings: ps, link: Link::default(), document: None }, today);
    let last = |m: &Books| m.postings(m.entries.len()).into_iter().map(|p| p.account).collect::<Vec<_>>();
    m = post(&m, vec![p(BANK, 100000, "EUR"), p("Equity:Opening", -100000, "EUR")]).unwrap();
    // Written as the bank's account in EUR, while the bank holds EUR: the bank.
    let n = post(&m, vec![p("Assets:Bank:EUR", 100, "EUR"), p("Equity:Opening", -100, "EUR")]).unwrap();
    assert_eq!(last(&n)[0], BANK);
    assert!(!n.accounts.contains("Assets:Bank:EUR"));
    // USD beside it; emptied of EUR, the bank takes EUR again itself.
    let n = post(&m, vec![p(BANK, 500, "USD"), p("Equity:Opening", -500, "USD")]).unwrap();
    let n = post(&n, vec![p(BANK, -100000, "EUR"), p("Equity:Opening", 100000, "EUR")]).unwrap();
    let n = post(&n, vec![p(BANK, 100, "EUR"), p("Equity:Opening", -100, "EUR")]).unwrap();
    assert_eq!(last(&n)[0], BANK);
    // Dated back: where it would have gone on its day. The bank held EUR
    // until it was emptied on the 20th, and USD from the 21st.
    let on = |m: &Books, d: &str, ps: Vec<Posting>| apply(m, &Op::Post { date: day(d), description: "D".into(), postings: ps, link: Link::default(), document: None }, today);
    let h = on(&m, "2026-01-20", vec![p(BANK, -100000, "EUR"), p("Equity:Opening", 100000, "EUR")]).unwrap();
    let h = on(&h, "2026-01-21", vec![p(BANK, 500, "USD"), p("Equity:Opening", -500, "USD")]).unwrap();
    assert_eq!(last(&h)[0], BANK);
    // EUR dated before the emptying would be left beside the USD after it.
    let back = on(&h, "2026-01-10", vec![p(BANK, 200, "EUR"), p("Equity:Opening", -200, "EUR")]).unwrap();
    assert_eq!(last(&back)[0], "Assets:Bank:EUR");
    // Dated after the USD came in, with no other: to its account in EUR, as any day.
    let back = on(&h, "2026-01-25", vec![p(BANK, 200, "EUR"), p("Equity:Opening", -200, "EUR")]).unwrap();
    assert_eq!(last(&back)[0], "Assets:Bank:EUR");
    let back = on(&h, "2026-01-10", vec![p(BANK, 100, "USD"), p("Equity:Opening", -100, "USD")]).unwrap();
    assert_eq!(last(&back)[0], "Assets:Bank:USD");
    // Empty on its day, but holding EUR on a later one: its own in CHF, so
    // that it never holds two at once.
    let mut x = m.clone();
    x.accounts.insert("Assets:Box".into());
    let x = on(&x, "2026-01-10", vec![p("Assets:Box", 1000, "EUR"), p("Equity:Opening", -1000, "EUR")]).unwrap();
    let y = on(&x, "2026-01-05", vec![p("Assets:Box", 400, "USD"), p("Equity:Opening", -400, "USD")]).unwrap();
    assert_eq!(last(&y)[0], "Assets:Box:USD");
    // Holding EUR on its day, and USD after it was emptied: EUR dated back
    // would leave EUR beside the USD, so to its own in EUR.
    let z = on(&x, "2026-01-15", vec![p("Assets:Box", -1000, "EUR"), p("Equity:Opening", 1000, "EUR")]).unwrap();
    let z = on(&z, "2026-01-16", vec![p("Assets:Box", 300, "USD"), p("Equity:Opening", -300, "USD")]).unwrap();
    assert_eq!(last(&z)[0], "Assets:Box");
    let w = on(&z, "2026-01-12", vec![p("Assets:Box", 200, "EUR"), p("Equity:Opening", -200, "EUR")]).unwrap();
    assert_eq!(last(&w)[0], "Assets:Box:EUR");
    assert!(w.holdings("Assets:Box").iter().all(|(_, h)| h.len() <= 1), "{:?}", w.holdings("Assets:Box"));
    // A statement of the bank in EUR guards its account in EUR too: EUR
    // dated back before it, sent there by the USD after, is refused (N7).
    let s = on(&m, "2026-01-08", vec![p(BANK, 100, "EUR"), p("Equity:Opening", -100, "EUR")]).unwrap();
    let s = apply(&s, &Op::Record { account: BANK.into(), commodity: "EUR".into(), date: day("2026-01-09"), balance: Decimal::new(100100, 2), clears: s.all_postings().into_iter().filter(|(_, _, p)| p.account == BANK).map(|(r, _, _)| r).collect() }, today).unwrap();
    let s = on(&s, "2026-01-20", vec![p(BANK, -100100, "EUR"), p("Equity:Opening", 100100, "EUR")]).unwrap();
    let s = on(&s, "2026-01-21", vec![p(BANK, 500, "USD"), p("Equity:Opening", -500, "USD")]).unwrap();
    let v = on(&s, "2026-01-07", vec![p(BANK, 300, "EUR"), p("Equity:Opening", -300, "EUR")]).unwrap_err();
    assert!(v.iter().any(|v| v.code == "N7"), "{v:?}");
    // Not declared beside a bank holding EUR itself: EUR would be in two.
    assert!(apply(&m, &Op::AccountAdd("Assets:Bank:EUR".into()), today).is_err());
    // Posted to itself, with its account in USD under it: no other account
    // goes under it, for then it would not be posted to (I-A2).
    let u = apply(&n, &Op::AccountAdd("Assets:Bank:Sub".into()), today).unwrap_err();
    assert!(u.iter().any(|v| v.code == "I-A2"), "{u:?}");
    // Another account under it, and one in USD: USD reaches that one.
    let mut b = m.clone();
    b.accounts.extend(["Assets:Broker".to_string(), "Assets:Broker:Sub".to_string(), "Assets:Broker:USD".to_string()]);
    let n = post(&b, vec![p("Assets:Broker", 100, "USD"), p("Equity:Opening", -100, "USD")]).unwrap();
    assert_eq!(last(&n)[0], "Assets:Broker:USD");
    // A commodity in a name: its last part alone, under one declared.
    let i_a3 = |r: Result<Books, Vec<Violation>>| r.is_err_and(|v| v.iter().any(|v| v.code == "I-A3"));
    assert!(i_a3(apply(&m, &Op::AccountAdd("Assets:USD:Cold".into()), today)));
    assert!(i_a3(apply(&m, &Op::AccountAdd("Assets:Wise:USD".into()), today)));
    let w = apply(&m, &Op::AccountAdd("Assets:Wise".into()), today).unwrap();
    let w = apply(&w, &Op::AccountAdd("Assets:Wise:USD".into()), today).unwrap();
    assert!(i_a3(apply(&w, &Op::AccountAdd("Assets:Wise:USD:Sub".into()), today)));
    assert!(apply(&w, &Op::Record { account: "Assets:Wise:USD".into(), commodity: "EUR".into(), date, balance: Decimal::ZERO, clears: BTreeSet::new() }, today).is_err());
    // Not taken out with an account under it, used or not.
    assert!(apply(&w, &Op::AccountRemove("Assets:Wise".into()), today).is_err());
    let w = apply(&w, &Op::AccountRemove("Assets:Wise:USD".into()), today).unwrap();
    assert!(apply(&w, &Op::AccountRemove("Assets:Wise".into()), today).is_ok());
}

/// A commodity given back realises what it fetched less what it cost: the
/// earliest taken in first, or all of it at its average cost; an exchange
/// that only moves it, or settles what is owed at its cost, realises nothing.
/// What was booked stays, whatever is set or declared after (G-P1).
#[test]
fn exchanges_realise_by_the_cost_method() {
    let mut m = fresh();
    m.prices.clear();
    let today = day("2026-02-01");
    let d = |q: i64| Decimal::new(q, 0);
    let at = |a: &str, q: i64, c: &str, k: i64, of: &str| Posting { cost: Some(Amount { quantity: d(k), commodity: of.into() }), ..Posting::new(a, d(q), c) };
    let p = |a: &str, q: i64, c: &str| Posting::new(a, d(q), c);
    let post = |m: &Books, on: &str, ps: Vec<Posting>| apply(m, &Op::Post { date: day(on), description: "X".into(), postings: ps, link: Link::default(), document: None }, today);
    // What entries from `on` gained.
    let gained = |m: &Books, on: &str| -m.all_postings().iter().filter(|(_, d, p)| *d >= day(on) && exchange(m, &p.account)).map(|(.., p)| p.worth()).sum::<Decimal>();
    m = post(&m, "2026-01-01", vec![p(BANK, 1000, "EUR"), p("Equity:Opening", -1000, "EUR")]).unwrap();
    m = post(&m, "2026-01-02", vec![at(BANK, 100, "USD", 90, "EUR"), p(BANK, -90, "EUR")]).unwrap();
    // The first price, what one cost; not set again by the next.
    assert_eq!(m.prices.get(&("USD".into(), day("2026-01-02"))).map(|p| p.quantity), Some(Decimal::new(9, 1)));
    // Typed on the other side, it is the same.
    m = post(&m, "2026-01-03", vec![p(BANK, 100, "USD"), at(BANK, -100, "EUR", -100, "USD")]).unwrap();
    assert_eq!((m.prices.len(), gained(&m, "2026-01-01")), (1, Decimal::ZERO));
    let sell = |m: &Books| post(m, "2026-01-04", vec![at(BANK, -100, "USD", -105, "EUR"), p(BANK, 105, "EUR")]).unwrap();
    let mut average = m.clone();
    average.config.company.cost_method = CostMethod::Average;
    (m, average) = (sell(&m), sell(&average));
    assert_eq!((gained(&m, "2026-01-04"), gained(&average, "2026-01-04")), (d(15), d(10)));
    // The rest given back, partly: 50 USD at 0.95 against 60 EUR.
    let half = |m: &Books| post(m, "2026-01-05", vec![at(BANK, -50, "USD", -60, "EUR"), p(BANK, 60, "EUR")]).unwrap();
    assert_eq!(gained(&half(&average), "2026-01-05"), Decimal::new(125, 1));
    // The method set since moves nothing booked before it.
    average.config.company.cost_method = CostMethod::Fifo;
    assert_eq!(gained(&average, "2026-01-04"), d(10));
    m = half(&m);
    assert_eq!(gained(&m, "2026-01-05"), d(10));
    let price = |q: i64, c: &str, on: &str| Op::PriceAdd { of: c.into(), date: day(on), price: Amount { quantity: Decimal::new(q, 2), commodity: "EUR".into() } };
    m = apply(&m, &price(110, "USD", "2026-01-06"), today).unwrap();
    // Owed on a liability of its own: plain entries post to no payable (I-P3).
    m.accounts.insert("Liabilities:Loan".into());
    // 30 USD owed, booked at 31 EUR, while USD is held: nothing given out.
    m = post(&m, "2026-01-07", vec![p("Expenses:Other", 31, "EUR"), at("Liabilities:Loan", -30, "USD", -31, "EUR")]).unwrap();
    assert_eq!(gained(&m, "2026-01-06"), d(0));
    // Paid from the USD held, which cost 30: what the debt was booked at, less that.
    m = post(&m, "2026-01-08", vec![p("Liabilities:Loan", 30, "USD"), p(BANK, -30, "USD")]).unwrap();
    assert_eq!(gained(&m, "2026-01-08"), d(1));
    // 10 USD spent, at 1.10 that day, costing 10: 1 realised.
    m = post(&m, "2026-01-09", vec![p("Expenses:Other", 10, "USD"), p(BANK, -10, "USD")]).unwrap();
    assert_eq!(gained(&m, "2026-01-09"), d(1));
    // 10 USD for 1 BTC, at 1.10 that day: 11 fetched for what cost 10, and
    // the BTC sold at once for 15 against those 11.
    m = post(&m, "2026-01-10", vec![at(BANK, -10, "USD", -1, "BTC"), p(BANK, 1, "BTC")]).unwrap();
    assert_eq!(gained(&m, "2026-01-10"), d(1));
    m = post(&m, "2026-01-11", vec![at(BANK, -1, "BTC", -15, "EUR"), p(BANK, 15, "EUR")]).unwrap();
    assert_eq!(gained(&m, "2026-01-11"), d(4));
    // 1 BTC for 5 ETH, which has no price: the ETH at the BTC's.
    m = apply(&m, &price(2000, "BTC", "2026-01-12"), today).unwrap();
    m = post(&m, "2026-01-12", vec![at(BANK, 1, "BTC", 20, "EUR"), p(BANK, -20, "EUR")]).unwrap();
    m.commodities.insert("ETH".into(), 8);
    m = post(&m, "2026-01-13", vec![at(BANK, -1, "BTC", -5, "ETH"), p(BANK, 5, "ETH")]).unwrap();
    assert_eq!(gained(&m, "2026-01-12"), d(0));
    let eth = m.all_postings().into_iter().find(|(.., p)| p.amount.commodity == "ETH").unwrap().2;
    assert_eq!(eth.worth(), d(20));
    // Spent, its worth is wanted, and nothing says it (N14).
    let spend = |m: &Books| post(m, "2026-01-14", vec![p("Expenses:Other", 5, "ETH"), p(BANK, -5, "ETH")]);
    assert!(spend(&m).unwrap_err().iter().any(|v| v.code == "N14"));
    // Declared, it is taken out again and nothing booked moves.
    let n = apply(&m, &price(700, "ETH", "2026-01-14"), today).unwrap();
    let n = spend(&n).unwrap();
    assert_eq!(gained(&n, "2026-01-14"), d(15));
    let after = apply(&n, &Op::PriceRemove { of: "ETH".into(), date: day("2026-01-14") }, today).unwrap();
    assert_eq!(after.all_postings(), n.all_postings());
}

/// MODEL.md §7.5: the format of abo.toml, frozen. A change to what abo
/// writes for fresh books fails here, so that it is made on purpose: a key
/// added is written only when not its default, and this file stays as it is.
#[test]
fn abo_toml_keeps_its_format() {
    assert_eq!(render(&fresh())["abo.toml"], include_str!("format/abo.toml"));
}

/// G-O8: each operation, written as its command and read back with the
/// file its line names, makes the same change on the same books
/// (`command::ops` inverts `command::argv`).
#[proptest]
fn commands_read_back_as_written(#[strategy(plan())] plan: Vec<Step>) {
    walk(&plan, |m, op, n| {
        let Some(op) = op else { return Ok(()) };
        // An option's questions leave none of what they offer blank.
        let offered = match op {
            Op::OptionAdd { id, option } => Some(Op::OptionAdd { id: id.clone(), option: crate::cli_tests::offered(m, option.clone()) }),
            _ => None,
        };
        let mut filled = m.clone();
        let (op, n) = match &offered {
            Some(o) if apply_in_place(&mut filled, o).is_ok() => (o, &filled),
            Some(_) => return Ok(()),
            None => (op, n),
        };
        let argv = crate::command::argv(op, m);
        // A date outside the years 1 to 9999 no command or form takes.
        if has_unwritable_date(&argv.join(" ")) {
            return Ok(());
        }
        let ops = crate::command::ops(&argv, m, crate::log::file_of(&[op]).as_deref()).map_err(TestCaseError::fail)?;
        let mut again = m.clone();
        for o in &ops {
            apply_in_place(&mut again, o).map_err(|e| TestCaseError::fail(format!("{argv:?}: {e}")))?;
        }
        prop_assert_eq!(&again, n, "{:?}", argv);
        Ok(())
    })?;
}

// ---- the books by day, and an account through its moves ----

/// What a bookkeeper does to a few debts and accounts, the same ones again
/// and again, so that what one does meets what another did.
#[derive(Clone, Debug, Arbitrary)]
enum Act {
    Bill { usd: bool, #[strategy(1i64..4)] q: i64 },
    Invoice { usd: bool, #[strategy(1i64..4)] q: i64 },
    External { #[strategy(1i64..4)] q: i64 },
    #[weight(3)]
    Pay { debt: Index, half: bool },
    WriteOff { debt: Index, half: bool, credit: bool },
    #[weight(3)]
    Revert(Index),
    Credit(Index),
    Post { from: Index, to: Index, usd: bool, #[strategy(1i64..4)] q: i64 },
    Buy { #[strategy(1i64..4)] q: i64 },
    State,
    /// The account, and whether what comes after is dated before it.
    #[weight(2)]
    Move(Index),
}

/// The accounts an act names.
const ACTED: [&str; 7] = [BANK, "Expenses:Hosting", "Expenses:Other", "Income:Sales", INPUT, OUTPUT, "Equity:Opening"];

/// The operation of an act on `m`, on `date`: `named` is what an account of
/// `fresh` is called there, `ids` the entries acts made, in turn. None for a
/// move, or where it names nothing.
fn acted(a: &Act, m: &Books, date: Date, named: &dyn Fn(&str) -> Account, ids: &[EntryId]) -> Option<Op> {
    let c = |usd: bool| if usd { "USD" } else { "EUR" };
    let debts: Vec<EntryId> = ids.iter().copied().filter(|&i| m.debt(i).is_some()).collect();
    // A statement of all the bank holds: every posting not cleared yet.
    if let Act::State = a {
        let bank = named(BANK);
        let cleared: BTreeSet<PostingRef> = m.statements.values().flat_map(|s| s.clears.iter().copied()).collect();
        let ps: Vec<_> = m.all_postings().into_iter().filter(|(_, d, p)| m.same(&p.account, &bank) && p.amount.commodity == "EUR" && *d <= date).collect();
        let balance = ps.iter().map(|(.., p)| p.amount.quantity).sum();
        return Some(Op::Record { account: bank, commodity: "EUR".into(), date, balance, clears: ps.iter().map(|(r, ..)| *r).filter(|r| !cleared.contains(r)).collect() });
    }
    let post = |a: &str, q: i64, c: &str| Posting::new(&named(a), Decimal::from(q), c);
    let part = |debt: EntryId, half: bool| {
        let open = m.open(debt, &m.standing());
        if half { open / Decimal::TWO } else { open }
    };
    Some(match a {
        Act::Bill { usd, q } => Op::Bill { date, description: "Hosting".into(), postings: vec![post("Expenses:Hosting", 100 * q, c(*usd)), post(INPUT, 10 * q, c(*usd)), post(PAYABLE, -110 * q, c(*usd))], document: None, again: true, more: BillMore::default() },
        Act::Invoice { usd, q } => Op::Invoice { date, customer: "Acme".into(), commodity: c(*usd).into(), lines: vec![Line { description: "Work".into(), quantity: Decimal::from(*q), unit_price: Decimal::from(100) }], rate: Some(Decimal::TEN), reason: String::new(), reference: String::new(), note: String::new(), pdf: "ab".repeat(32), more: InvoiceMore::default() },
        Act::External { q } => Op::External { date, description: "Sold".into(), postings: vec![post(RECEIVABLE, 110 * q, "EUR"), post("Income:Sales", -100 * q, "EUR"), post(OUTPUT, -10 * q, "EUR")], more: ExternalMore { number: format!("X-{}", m.entries.len()), due: None, partner: None, agreement: None }, document: None },
        Act::Pay { debt, half } => {
            let debt = pick(debt, &debts)?;
            Op::Pay { debt, date, amount: part(debt, *half), from: named(BANK), cost: None }
        }
        Act::WriteOff { debt, half, credit } => {
            let debt = pick(debt, &debts)?;
            let to = if m.is_to_pay(debt) == *credit { "Expenses:Hosting" } else if *credit { "Income:Sales" } else if m.is_to_pay(debt) { "Income:Sales" } else { "Expenses:Other" };
            Op::WriteOff { debt, date, to: named(to), amount: Some(part(debt, *half)), credit: *credit, document: None }
        }
        Act::Revert(i) => Op::Revert { entry: pick(i, ids)?, date, number: None, document: None },
        Act::Credit(i) => Op::Credit { invoice: pick(i, &debts)?, date, note: "Wrong".into(), pdf: "cd".repeat(32) },
        Act::Post { from, to, usd, q } => {
            let (from, to) = (pick(from, &ACTED)?, pick(to, &ACTED)?);
            Op::Post { date, description: "Post".into(), postings: vec![post(to, 10 * q, c(*usd)), post(from, -10 * q, c(*usd))], link: Link::default(), document: None }
        }
        Act::Buy { q } => Op::Post { date, description: "Buy".into(), postings: vec![post(BANK, 100 * q, "USD"), Posting { cost: None, ..post("Equity:Opening", -100 * q, "USD") }], link: Link::default(), document: None },
        Act::Move(_) | Act::State => return None,
    })
}

/// The books at the end of `d`: the entries dated `d` or before, a gap for
/// each other.
fn on_day(m: &Books, d: Date) -> Books {
    let mut n = m.clone();
    n.documents.clear();
    n.statements.retain(|k, _| k.2 <= d);
    for e in n.entries.iter_mut().filter(|e| e.date > d) {
        *e = Entry::gone().into();
    }
    n.hold();
    n
}

/// G-H7: the books at the end of any day are books: whatever rule there is of
/// amounts holds of them, as it does of the books as they are.
#[proptest(cases = 256)]
fn the_books_of_every_day_are_books(#[strategy(proptest::collection::vec((any::<Act>(), 0i64..6), 2..12))] acts: Vec<(Act, i64)>) {
    let (mut m, today) = (fresh(), day("2026-12-31"));
    let mut ids = vec![];
    for (a, days) in &acts {
        let date = day("2026-03-01").checked_add(jiff::Span::new().days(*days)).unwrap();
        let Some(op) = acted(a, &m, date, &|a| a.to_string(), &ids) else { continue };
        let Ok(n) = apply(&m, &op, today) else { continue };
        ids.extend(m.entries.len() + 1..=n.entries.len());
        m = n;
        // What is held is kept change by change as it is worked out afresh.
        let mut afresh = m.clone();
        afresh.hold();
        prop_assert_eq!(&afresh.holdings, &m.holdings, "after {:?}", op);
        for d in m.entries.iter().map(|e| e.date).collect::<BTreeSet<_>>() {
            // Numbers are of the whole series (I-I2), not of a day.
            let broken: Vec<_> = check(&on_day(&m, d)).into_iter().filter(|v| !v.code.starts_with("I-I")).collect();
            prop_assert!(broken.is_empty(), "on {}, after {:?}: {:?}", d, op, broken);
        }
    }
}

/// G-O21: an account moved is the account it was: each change is taken, or
/// refused, as it is in books where the account kept its name, and leaves
/// every account, and what is open on every debt, at what it is there.
#[proptest(cases = 256)]
fn a_move_changes_nothing_but_the_name(#[strategy(proptest::collection::vec((any::<Act>(), 0i64..12, any::<Index>()), 2..14))] acts: Vec<(Act, i64, Index)>) {
    let (mut moved, mut kept, today) = (fresh(), fresh(), day("2026-12-31"));
    let (mut in_moved, mut in_kept): (Vec<EntryId>, Vec<EntryId>) = (vec![], vec![]);
    // What each account of `fresh` is called in `moved`, and whose each name is.
    let mut names: BTreeMap<Account, Account> = [&ACTED[..], &[RECEIVABLE, PAYABLE]].concat().into_iter().map(|a| (a.to_string(), a.to_string())).collect();
    let mut whose: BTreeMap<Account, Account> = names.clone();
    for (i, (a, days, called)) in acts.iter().enumerate() {
        // On any day, before a move too.
        let date = day("2026-03-01").checked_add(jiff::Span::new().days(*days)).unwrap();
        if let Act::Move(which) = a {
            let was = pick(which, &names.keys().cloned().collect::<Vec<_>>()).unwrap();
            let to = format!("{}:Moved{i}", class(&was));
            if let Ok(n) = apply(&moved, &Op::AccountMove { from: names[&was].clone(), to: to.clone(), date }, today) {
                moved = n;
                whose.insert(to.clone(), was.clone());
                names.insert(was, to);
            }
            continue;
        }
        // Typed by any name it has had.
        let typed = |a: &str| pick(called, &whose.iter().filter(|(_, w)| *w == a).map(|(n, _)| n.clone()).filter(|n| moved.now(n) == names[a]).collect::<Vec<_>>()).unwrap();
        let one = acted(a, &moved, date, &|a| typed(a), &in_moved);
        let two = acted(a, &kept, date, &|a| a.to_string(), &in_kept);
        let (Some(one), Some(two)) = (one, two) else { continue };
        match (apply(&moved, &one, today), apply(&kept, &two, today)) {
            (Ok(x), Ok(y)) => {
                in_moved.extend(moved.entries.len() + 1..=x.entries.len());
                in_kept.extend(kept.entries.len() + 1..=y.entries.len());
                (moved, kept) = (x, y);
            }
            (Err(x), Err(y)) => {
                let codes = |v: &[Violation]| v.iter().map(|v| v.code).collect::<BTreeSet<_>>();
                prop_assert_eq!(codes(&x), codes(&y), "{:?}", one);
                continue;
            }
            (x, y) => prop_assert!(false, "{:?}: moved {:?}, kept {:?}", one, x.err(), y.err()),
        }
        let sums = |m: &Books| {
            let mut s: BTreeMap<(Account, Commodity), (Decimal, Decimal)> = BTreeMap::new();
            for (.., p) in m.all_postings() {
                let base = m.base_of(&p.account).to_string();
                let of = whose.get(&base).cloned().unwrap_or(base);
                let e = s.entry((of, p.amount.commodity.clone())).or_default();
                *e = (e.0 + p.amount.quantity, e.1 + p.worth());
            }
            s.retain(|_, v| !v.0.is_zero() || !v.1.is_zero());
            s
        };
        prop_assert_eq!(sums(&moved), sums(&kept), "after {:?}", one);
        let open = |m: &Books, ids: &[EntryId]| ids.iter().map(|&i| m.open(i, &m.standing())).collect::<Vec<_>>();
        prop_assert_eq!(open(&moved, &in_moved), open(&kept, &in_kept), "after {:?}", one);
    }
}
