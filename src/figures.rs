//! The figures a page shows that are no line of a report (MODEL.md §3.3,
//! G-W6): each worked out here, from the books or from a report's own
//! lines, so that abo-web adds up nothing.

use crate::model::{self, Books as Model, Date, Kind};
use crate::statement::{self, Bag, NET_INCOME as NET};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};

/// `bags` in one.
pub fn total<'a>(bags: impl IntoIterator<Item = &'a Bag>) -> Bag {
    let mut all = Bag::new();
    for (c, q) in bags.into_iter().flatten() {
        *all.entry(c.clone()).or_default() += q;
    }
    all
}

/// Money in a bag per commodity, from the model's balances.
pub fn bags(b: &Model) -> Vec<(String, Bag)> {
    let mut out: BTreeMap<String, Bag> = BTreeMap::new();
    // Every account posted to, at nought too once it has come back to it.
    // In its own commodity (N12): an account in CHF bought at a cost in
    // EUR, and spent from without one, holds CHF alone.
    for (_, _, p) in b.all_postings() {
        let a = p.amount.clone();
        *out.entry(p.account.clone()).or_default().entry(a.commodity).or_insert(Decimal::ZERO) += a.quantity;
    }
    for bag in out.values_mut() {
        let any = bag.values().any(|q| !q.is_zero());
        bag.retain(|_, q| !q.is_zero() || !any);
    }
    out.into_iter().collect()
}

/// The money accounts, as the model has them (N4): every asset, bar the
/// receivable and input VAT, each with its accounts in a commodity (N12).
/// An asset no payment goes through, equipment say, is among them: a
/// company that holds one chooses its cards.
pub fn money_accounts(b: &Model, accounts: &[(String, Bag)]) -> Vec<String> {
    accounts.iter().map(|(a, _)| a).filter(|a| b.moves_money(b.base_of(a))).cloned().collect()
}

/// What `a` holds, with every account under it, as its page adds them up:
/// none posted to, nought, in its commodity if it is an account in one.
pub fn held(b: &Model, accounts: &[(String, Bag)], a: &str) -> Bag {
    let mut all = Bag::new();
    for (_, bag) in accounts.iter().filter(|(x, _)| x == a || x.strip_prefix(a).is_some_and(|r| r.starts_with(':'))) {
        for (k, v) in bag {
            *all.entry(k.clone()).or_default() += v;
        }
    }
    // Nought in its commodity: its own, as an account in one, or the one
    // its accounts in a commodity are all in; else the company's.
    if all.is_empty() {
        let under: BTreeSet<&str> = b.accounts.iter().filter(|x| x.as_str() != a && b.base_of(x) == a).filter_map(|x| x.rsplit(':').next()).collect();
        let c = match (b.base_of(a) != a, under.len()) {
            (true, _) => a.rsplit(':').next().unwrap_or(a),
            (false, 1) => under.first().unwrap(),
            _ => &b.config.company.currency,
        };
        all.insert(c.to_string(), Decimal::ZERO);
    }
    all
}

/// What is open on the invoices issued (`bills` false) or the bills
/// received (true), and of it what is overdue, by commodity.
pub fn open_debts(b: &Model, bills: bool) -> (Bag, Bag) {
    let standing = b.standing();
    // Today not known: nothing said to be overdue.
    let today = crate::store::today().ok();
    let (mut open, mut overdue) = (Bag::new(), Bag::new());
    for id in 1..=b.entries.len() {
        let due = match &b.entries[id - 1].kind {
            Kind::Bill(_, more) if bills => more.due,
            Kind::Invoice { content, .. } if !bills => Some(content.due),
            _ => continue,
        };
        let (Some(debt), left) = (b.debt(id), b.open(id, &standing)) else { continue };
        if left.is_zero() {
            continue;
        }
        *open.entry(debt.owed.commodity.clone()).or_default() += left;
        if due.zip(today).is_some_and(|(d, t)| d < t) {
            *overdue.entry(debt.owed.commodity).or_default() += left;
        }
    }
    (open, overdue)
}

/// VAT owed, output less input, those in a commodity under each too; none
/// where VAT is not booked as charged and paid.
pub fn vat_due(b: &Model, accounts: &[(String, Bag)]) -> Option<Bag> {
    let model::Vat::Effective { input, output } = &b.config.vat else { return None };
    let held = total(accounts.iter().filter(|(a, _)| b.base_of(a) == input || b.base_of(a) == output).map(|(_, bag)| bag));
    Some(held.into_iter().map(|(c, q)| (c, -q)).collect())
}

/// What entry `id` debits, by commodity.
pub fn debits(b: &Model, id: usize) -> Bag {
    let mut all = Bag::new();
    for p in b.postings(id).into_iter().filter(|p| p.amount.quantity > Decimal::ZERO) {
        *all.entry(p.amount.commodity).or_default() += p.amount.quantity;
    }
    all
}

/// A posting to an account, or to one under it, and what the account holds
/// with it.
pub struct Posted {
    pub date: Date,
    pub entry: usize,
    pub change: Bag,
    pub balance: Bag,
}

/// An account's postings from `from` through `to`, the oldest first; what
/// they come to in each month, as `abo balance -M` gives it; and in all.
pub struct Register {
    pub rows: Vec<Posted>,
    pub months: BTreeMap<String, Bag>,
    pub in_all: Bag,
}

pub fn register(b: &Model, name: &str, from: Option<Date>, to: Option<Date>) -> Register {
    let under = format!("{name}:");
    let mut ps: Vec<_> = b.all_postings().into_iter().filter(|(_, _, p)| p.account == name || p.account.starts_with(&under)).collect();
    ps.sort_by_key(|(r, d, _)| (*d, r.entry, r.n));
    let (mut balance, mut rows, mut months) = (Bag::new(), vec![], BTreeMap::<String, Bag>::new());
    for (r, date, p) in ps {
        // In its own commodity, as the reports show an account.
        let change = Bag::from([(p.amount.commodity, p.amount.quantity)]);
        balance = total([&balance, &change]);
        if from.is_some_and(|f| date < f) || to.is_some_and(|t| date > t) {
            continue;
        }
        let month = months.entry(month(date)).or_default();
        *month = total([&*month, &change]);
        rows.push(Posted { date, entry: r.entry, change, balance: balance.clone() });
    }
    let in_all = total(months.values());
    // Every month of the period, nil ones too: within its bounds, or for
    // all time from the first month with something booked to the last.
    let first = from.map(month).or_else(|| months.keys().next().cloned());
    let last = to.map(month).or_else(|| months.keys().next_back().cloned());
    if let (Some(first), Some(last)) = (first, last) {
        let (mut y, mut m): (i32, u32) = (first[..4].parse().unwrap_or(0), first[5..7].parse().unwrap_or(1));
        while format!("{y:04}-{m:02}") <= last {
            months.entry(format!("{y:04}-{m:02}")).or_default();
            (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
        }
    }
    Register { rows, months, in_all }
}

fn month(d: Date) -> String {
    d.to_string()[..7].to_string()
}

/// What an account holds with every account under it, at the latest prices.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Worth {
    /// In the company's currency.
    pub home: Decimal,
    /// Whether a price made any of that.
    pub priced: bool,
    /// What no price in the company's currency converts, by commodity.
    pub rest: Bag,
}

/// Each account's worth, and each name's above one.
pub fn worths(b: &Model) -> BTreeMap<String, Worth> {
    let home = &b.config.company.currency;
    let mut sums = BTreeMap::<String, Worth>::new();
    for ((a, c), q) in b.balances() {
        // Prices are dated today or before (N1): the last is the latest.
        let price = b.rate(&c, Date::MAX);
        for p in up(&a) {
            let s = sums.entry(p).or_default();
            match price {
                _ if &c == home => s.home += q,
                Some(r) => {
                    s.home += q * r;
                    s.priced = true;
                }
                None => *s.rest.entry(c.clone()).or_default() += q,
            }
        }
    }
    sums
}

/// An account's name, and each name above it.
pub fn up(a: &str) -> Vec<String> {
    a.match_indices(':').map(|(i, _)| a[..i].to_string()).chain([a.to_string()]).collect()
}

/// A section's lines with its accounts as a tree: each account under the
/// section's own, at its depth (1 for one straight under it), and before
/// those under it a line for every account above them, its total theirs.
/// A line no account of the section's names stays at depth 0, after. An
/// account is shown as its line is, in its own commodity and the company's;
/// one above others, their sum in the company's.
pub fn tree(b: &model::Books, section: &statement::Section) -> Vec<(usize, bool, statement::Line)> {
    let root = format!("{}:", section.title);
    let (named, other): (Vec<&statement::Line>, Vec<&statement::Line>) = section.lines.iter().partition(|l| !section.title.is_empty() && l.label.starts_with(&root));
    let mut sums: BTreeMap<String, Bag> = BTreeMap::new();
    let own: BTreeMap<String, statement::Line> = named.iter().map(|l| (l.label.clone(), (*l).clone())).collect();
    for l in &named {
        let mut at = section.title.clone();
        for part in l.label[root.len()..].split(':') {
            at = format!("{at}:{part}");
            let bag = sums.entry(at.clone()).or_default();
            for a in if l.home.is_empty() { &l.amounts } else { &l.home } {
                *bag.entry(a.commodity.clone()).or_default() += a.quantity;
            }
        }
    }
    type Own = BTreeMap<String, statement::Line>;
    fn walk(b: &model::Books, sums: &BTreeMap<String, Bag>, own: &Own, at: &str, depth: usize, out: &mut Vec<(usize, bool, statement::Line)>) {
        let under = format!("{at}:");
        for (p, bag) in sums.range(under.clone()..).take_while(|(p, _)| p.starts_with(&under)).filter(|(p, _)| !p[under.len()..].contains(':')) {
            let branch = sums.range(format!("{p}:")..).next().is_some_and(|(q, _)| q.starts_with(&format!("{p}:")));
            let line = match own.get(p) {
                Some(l) if !branch => l.clone(),
                _ => statement::Line::new(p.clone(), statement::amounts(b, bag)),
            };
            out.push((depth, branch, line));
            // Its own balance too, beside its accounts in commodities: the
            // bank's EUR, say, above `Assets:Bank:CHF`.
            if let Some(l) = own.get(p).filter(|_| branch) {
                out.push((depth + 1, false, statement::Line { label: format!("{p}:itself"), ..l.clone() }));
            }
            walk(b, sums, own, p, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(b, &sums, &own, &section.title, 1, &mut out);
    // A balance sheet's net income, the income and expense accounts under it.
    let mut other = other;
    if let Some(i) = other.iter().position(|l| l.label == NET && !section.net.is_empty()) {
        let mut parts = BTreeMap::new();
        for l in &section.net {
            let mut at = NET.to_string();
            for part in l.label.split(':') {
                at = format!("{at}:{part}");
                let bag: &mut Bag = parts.entry(at.clone()).or_default();
                for a in &l.amounts {
                    *bag.entry(a.commodity.clone()).or_default() += a.quantity;
                }
            }
        }
        out.push((1, true, other.remove(i).clone()));
        // Income before expenses, as on a profit and loss.
        for class in ["Income", "Expenses"].iter().filter_map(|c| parts.keys().find(|k| k.eq_ignore_ascii_case(&format!("{NET}:{c}"))).cloned()) {
            out.push((2, true, statement::Line::new(class.clone(), statement::amounts(b, &parts[&class]))));
            // Each account's own line, for the one with accounts in commodities under it.
            let own: Own = section.net.iter().map(|l| (format!("{NET}:{}", l.label), statement::Line { label: format!("{NET}:{}", l.label), ..l.clone() })).collect();
            walk(b, &parts, &own, &class, 3, &mut out);
        }
        // What is in it besides, no account's: exchange gains realised.
        for (p, bag) in parts.iter().filter(|(p, _)| !p[NET.len() + 1..].contains(':') && !["Income", "Expenses"].iter().any(|c| p.eq_ignore_ascii_case(&format!("{NET}:{c}")))) {
            out.push((2, false, statement::Line::new(p[NET.len() + 1..].to_string(), statement::amounts(b, bag))));
        }
    }
    out.extend(other.into_iter().map(|l| (0, false, l.clone())));
    out
}
