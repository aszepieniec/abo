//! What each posting of an entry is worth in the company's currency, settled
//! once, on the books before the entry (MODEL.md §2.3). Nothing booked,
//! set or declared later is an argument here, so nothing later changes it.

use super::{check::BOUND, class, ops, round, Account, Amount, Books, Commodity, CostMethod, Date, EntryId, Kind, Posting};
use rust_decimal::Decimal;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Part of what is held, or owed: both numbers of one sign.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lot {
    pub day: Date,
    #[serde(serialize_with = "super::short")]
    pub quantity: Decimal,
    #[serde(serialize_with = "super::short")]
    pub worth: Decimal,
}

/// A lot by what put it there: the entry, its posting, and which of that
/// posting's lots.
pub type LotId = (EntryId, usize, usize);

/// An asset's or a liability's account in one commodity; or one debt's on it.
pub type Key = (Account, Commodity, Option<EntryId>);

/// How a holding is not as it should be at the end of a day (I-E5).
pub(super) enum Amiss {
    /// It holds this much, on the other side of nought.
    Below(Decimal),
    /// A lot an entry of the day took is not there for it.
    Taken,
    /// Nothing is held, and it is worth something.
    Nought,
}

/// The lots each holding has, the earliest day first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holdings(BTreeMap<Key, Vec<(LotId, Lot)>>);

/// Some of a posting's quantity, with its worth where that is known: as its
/// cost was typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub day: Date,
    pub quantity: Decimal,
    pub worth: Option<Decimal>,
}

/// A posting as given. `holding` is none for income, expenses and equity,
/// and for the company's currency, whose worth is its quantity.
#[derive(Clone, Debug)]
pub struct Given {
    pub account: Account,
    pub commodity: Commodity,
    pub holding: Option<Key>,
    pub parts: Vec<Part>,
}

/// A posting's worth; the lots it took, as much of each as it took, or, of a
/// reversal, gave back, which is below what it took; and those that are new.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settled {
    #[serde(serialize_with = "super::short")]
    pub worth: Decimal,
    pub took: Vec<(LotId, Lot)>,
    pub put: Vec<Lot>,
}

/// What an entry is settled on besides what is held.
pub struct On<'a> {
    pub id: EntryId,
    pub day: Date,
    pub method: CostMethod,
    pub home: &'a str,
    /// The places of the company's currency.
    pub places: u32,
}

/// What lies between nought and `a`, at most `b` of it, whatever b's sign.
fn upto(a: Decimal, b: Decimal) -> Decimal {
    if a.is_sign_negative() { -a.abs().min(b.abs()) } else { a.abs().min(b.abs()) }
}

/// `a` times `k`, no further from nought than the bound, which refuses it
/// there (I-K3): a price may be as large as what it is multiplied with.
fn product(a: Decimal, k: Decimal) -> Decimal {
    let bound = Decimal::from(BOUND);
    let past = if a.is_sign_negative() == k.is_sign_negative() { bound } else { -bound };
    a.checked_mul(k).map_or(past, |w| w.clamp(-bound, bound))
}

impl Lot {
    /// `q` of it taken out, with its share of the worth: all of that where
    /// nothing is left.
    fn part(&mut self, q: Decimal, places: u32) -> Lot {
        let worth = if q == self.quantity { self.worth } else { upto(self.worth, round(self.worth * q / self.quantity, places)) };
        self.quantity -= q;
        self.worth -= worth;
        Lot { day: self.day, quantity: q, worth }
    }
}

/// `want`, of the lots' sign, taken out of `lots`: what was taken, and what
/// of `want` is left once they are used up.
fn take(lots: &mut Vec<(LotId, Lot)>, want: Decimal, on: &On) -> (Vec<(LotId, Lot)>, Decimal) {
    let (mut took, mut left) = (vec![], want);
    let mut some = |l: &mut (LotId, Lot), q: Decimal| {
        let q = upto(upto(left, q), l.1.quantity);
        if !q.is_zero() {
            left -= q;
            took.push((l.0, l.1.part(q, on.places)));
        }
    };
    let all: Decimal = lots.iter().map(|l| l.1.quantity).sum();
    if on.method == CostMethod::Average && want.abs() < all.abs() {
        for l in lots.iter_mut() {
            some(l, round(want * l.1.quantity / all, 8));
        }
        // What the rounding of the shares left.
        for l in lots.iter_mut().rev() {
            some(l, want);
        }
    }
    for l in lots.iter_mut() {
        some(l, want);
    }
    lots.retain(|l| !l.1.quantity.is_zero());
    (took, left)
}

/// `t` of lot `of` taken from `lots`; where it is not there, it stands as held
/// on the other side.
fn less(lots: &mut Vec<(LotId, Lot)>, of: LotId, t: &Lot) {
    match lots.iter_mut().find(|(i, _)| *i == of) {
        Some((_, l)) => {
            l.quantity -= t.quantity;
            l.worth -= t.worth;
        }
        None => lots.push((of, Lot { day: t.day, quantity: -t.quantity, worth: -t.worth })),
    }
}

impl Holdings {
    /// What posting `n` of an entry settled before put in this holding.
    fn put(&mut self, key: Key, id: EntryId, n: usize, s: &Settled) {
        let lots = self.0.entry(key).or_default();
        lots.extend(s.put.iter().enumerate().map(|(i, l)| ((id, n, i), *l)));
        lots.sort_by_key(|(id, l)| (l.day, *id));
    }

    /// And what it took, of what the entry itself put there too; or gave back:
    /// a lot all gone is there again, as it was.
    fn took(&mut self, key: Key, s: &Settled) {
        let lots = self.0.entry(key.clone()).or_default();
        for (of, t) in &s.took {
            less(lots, *of, t);
        }
        lots.retain(|l| !l.1.quantity.is_zero());
        lots.sort_by_key(|(id, l)| (l.day, *id));
        if lots.is_empty() {
            self.0.remove(&key);
        }
    }

    /// What each posting of an entry is worth, and the amount of its
    /// exchange posting, nought where it has none; the lots taken and put
    /// here. Or the commodity whose price is wanted, and nothing changed.
    pub fn settle(&mut self, given: &[Given], on: &On, price: impl Fn(&str) -> Option<Decimal>) -> Result<(Vec<Settled>, Decimal), Commodity> {
        let mut held = BTreeMap::new();
        for k in given.iter().filter_map(|g| g.holding.as_ref()) {
            held.entry(k).or_insert_with(|| self.0.get(k).cloned().unwrap_or_default());
        }
        // Those each holding is added to and taken from by, the first before
        // the second; a holding's side is its account's. What a holding only
        // added to gets may be of them, so it comes after; what one only
        // taken from gives, before; within each, by account (MODEL.md §2.3).
        let sum = |n: usize| given[n].parts.iter().map(|p| p.quantity).sum::<Decimal>();
        let mut both: Vec<usize> = vec![];
        for k in held.keys() {
            let of: Vec<usize> = (0..given.len()).filter(|&n| given[n].holding.as_ref() == Some(*k) && !sum(n).is_zero()).collect();
            let (adds, takes): (Vec<usize>, Vec<usize>) = of.into_iter().partition(|&n| above(sum(n)) == side(k));
            if !adds.is_empty() && !takes.is_empty() {
                both.extend(adds.into_iter().chain(takes));
            }
        }
        let mut others: Vec<usize> = (0..given.len()).filter(|n| !both.contains(n)).collect();
        others.sort_by_key(|&n| (&given[n].account, n));
        let mut r = Settling { given, on, held, gave: BTreeMap::new(), priced: BTreeMap::new(), out: vec![Settled::default(); given.len()], rest: vec![vec![]; given.len()] };
        others.iter().for_each(|&n| r.take(n));
        for n in both {
            r.take(n);
            r.put(n, &price)?;
        }
        for n in others {
            r.put(n, &price)?;
        }
        let Settling { held, out, .. } = r;
        let held: Vec<_> = held.into_iter().map(|(k, l)| (k.clone(), l)).collect();
        for (k, l) in held {
            if l.is_empty() { self.0.remove(&k) } else { self.0.insert(k, l) };
        }
        let exchange = -out.iter().map(|s| s.worth).sum::<Decimal>();
        Ok((out, exchange))
    }
}

/// An entry as it is settled, posting by posting.
struct Settling<'a> {
    given: &'a [Given],
    on: &'a On<'a>,
    held: BTreeMap<&'a Key, Vec<(LotId, Lot)>>,
    /// What each holding gave up of each commodity, above nought and below.
    gave: BTreeMap<(&'a str, bool), Vec<(&'a Key, Lot)>>,
    /// Of each commodity, how much is at its price so far: what that comes
    /// to is rounded once, over all the entry's postings.
    priced: BTreeMap<&'a str, Decimal>,
    out: Vec<Settled>,
    /// What each posting did not find held: new.
    rest: Vec<Vec<Part>>,
}

impl Settling<'_> {
    /// What posting `n` takes out of its holding, where that is of the other
    /// sign.
    fn take(&mut self, n: usize) {
        let (g, on, s) = (&self.given[n], self.on, &mut self.out[n]);
        for p in &g.parts {
            if g.commodity == on.home {
                s.worth += p.quantity;
                continue;
            }
            let mut left = p.quantity;
            if let Some((k, lots)) = g.holding.as_ref().and_then(|k| Some((k, self.held.get_mut(k)?))) {
                if lots.first().is_some_and(|l| l.1.quantity.is_sign_negative() != left.is_sign_negative()) {
                    let (took, l) = take(lots, -left, on);
                    left = -l;
                    s.worth -= took.iter().map(|t| t.1.worth).sum::<Decimal>();
                    if p.worth.is_none() {
                        self.gave.entry((&g.commodity, above(p.quantity))).or_default().extend(took.iter().map(|t| (k, t.1)));
                    }
                    s.took.extend(took);
                }
            }
            if !left.is_zero() {
                let worth = p.worth.map(|w| if left == p.quantity { w } else { round(w * left / p.quantity, on.places) });
                self.rest[n].push(Part { day: p.day, quantity: left, worth });
            }
        }
    }

    /// What is new in posting `n`, worth what its cost says; what another
    /// holding gave up, never its own; or its price.
    fn put(&mut self, n: usize, price: &impl Fn(&str) -> Option<Decimal>) -> Result<(), Commodity> {
        let (g, on, s) = (&self.given[n], self.on, &mut self.out[n]);
        for mut p in std::mem::take(&mut self.rest[n]) {
            if let Some(worth) = p.worth {
                s.put.push(Lot { day: p.day, quantity: p.quantity, worth });
                continue;
            }
            if let Some((k, gave)) = g.holding.as_ref().and_then(|k| Some((k, self.gave.get_mut(&(g.commodity.as_str(), !above(p.quantity)))?))) {
                for (_, l) in gave.iter_mut().filter(|(of, _)| *of != k) {
                    let q = upto(p.quantity, l.quantity);
                    if !q.is_zero() {
                        p.quantity -= q;
                        s.put.push(l.part(q, on.places));
                    }
                }
            }
            if !p.quantity.is_zero() {
                let k = price(&g.commodity).ok_or_else(|| g.commodity.clone())?;
                let sum = self.priced.entry(&g.commodity).or_default();
                let before = round(product(*sum, k), on.places);
                *sum += p.quantity;
                s.put.push(Lot { day: on.day, quantity: p.quantity, worth: round(product(*sum, k), on.places) - before });
            }
        }
        s.worth += s.put.iter().map(|l| l.worth).sum::<Decimal>();
        if let Some(lots) = g.holding.as_ref().and_then(|k| self.held.get_mut(k)) {
            lots.extend(s.put.iter().enumerate().map(|(i, l)| ((on.id, n, i), *l)));
            lots.sort_by_key(|(id, l)| (l.day, *id));
        }
        Ok(())
    }
}

/// Whether `q` is above nought.
fn above(q: Decimal) -> bool {
    q.is_sign_positive()
}

/// The side of nought a holding keeps to: above for an asset, below for a
/// liability (I-E5).
fn side(k: &Key) -> bool {
    class(&k.0) == "Assets"
}

impl Books {
    /// The debt entry `id` is, or is on: what it pays or credits, or what
    /// the entry it reverses is on.
    pub fn debt_of(&self, mut id: EntryId) -> Option<EntryId> {
        loop {
            match self.entry(id)?.kind {
                Kind::Debt(_) => return Some(id),
                Kind::Payment { of, .. } => return Some(of),
                Kind::Reversal { of, .. } if of < id => id = of,
                _ => return None,
            }
        }
    }

    /// The holding that posting `p` of entry `id` moves: of an asset or a
    /// liability in another commodity than the company's; of a debt, its own.
    fn holding(&self, id: EntryId, p: &Posting) -> Option<Key> {
        if p.amount.commodity == self.config.company.currency || !["Assets", "Liabilities"].contains(&class(&p.account)) {
            return None;
        }
        let on = |d: &EntryId| self.debt(*d).is_some_and(|x| x.account == p.account && x.owed.commodity == p.amount.commodity);
        Some((p.account.clone(), p.amount.commodity.clone(), self.debt_of(id).filter(on)))
    }

    /// Posting `n` of entry `id`, as it was settled: one whose lots are not
    /// kept (`Entry::lots`) put in one, all of it, on its day.
    fn settled(&self, id: EntryId, n: usize, p: &Posting) -> Settled {
        let Some(e) = self.entry(id) else { return Settled::default() };
        e.lots.get(&n).cloned().unwrap_or_else(|| {
            let worth = p.worth();
            let put = if p.amount.quantity.is_zero() { vec![] } else { vec![Lot { day: e.date, quantity: p.amount.quantity, worth }] };
            Settled { worth, took: vec![], put }
        })
    }

    /// What entry `id` took and put, by holding.
    fn moved(&self, id: EntryId) -> Vec<(Key, usize, Settled)> {
        self.postings(id).iter().enumerate().filter_map(|(n, p)| Some((self.holding(id, p)?, n, self.settled(id, n, p)))).collect()
    }

    /// What is held after the entries `ids`, taken in that order.
    fn held_after(&self, ids: impl Iterator<Item = EntryId>) -> Holdings {
        let mut held = Holdings::default();
        for id in ids {
            let moved = self.moved(id);
            moved.iter().for_each(|(k, n, s)| held.put(k.clone(), id, *n, s));
            moved.into_iter().for_each(|(k, _, s)| held.took(k, &s));
        }
        held
    }

    /// What is held, from what each entry took and put.
    pub(super) fn hold(&mut self) {
        self.holdings = self.held_after(1..=self.entries.len()).into();
    }

    /// Each holding that is not as it should be, on the first day it is not
    /// (I-E5). The entries are taken by day, and of one day as booked.
    pub(super) fn amiss(&self) -> Vec<(Key, Date, Amiss)> {
        let mut ids: Vec<EntryId> = (1..=self.entries.len()).filter(|&id| self.postings(id).iter().any(|p| self.holding(id, p).is_some())).collect();
        ids.sort_by_key(|&id| (self.entries[id - 1].date, id));
        let mut held: BTreeMap<Key, Vec<(LotId, Lot)>> = BTreeMap::new();
        let mut found: BTreeMap<Key, (Date, Amiss)> = BTreeMap::new();
        for (i, &id) in ids.iter().enumerate() {
            let day = self.entries[id - 1].date;
            let moved = self.moved(id);
            for (k, n, s) in &moved {
                held.entry(k.clone()).or_default().extend(s.put.iter().enumerate().map(|(j, l)| ((id, *n, j), *l)));
                // A lot of nought worth something.
                if s.put.iter().any(|l| l.quantity.is_zero()) {
                    found.entry(k.clone()).or_insert((day, Amiss::Nought));
                }
            }
            // What a lot not there, or not all there, gives is wanting: it
            // stands as held on the other side.
            for (k, _, s) in &moved {
                let lots = held.entry(k.clone()).or_default();
                for (of, t) in &s.took {
                    less(lots, *of, t);
                }
                lots.retain(|l| !l.1.quantity.is_zero());
            }
            // A lot of an earlier day not there, or not all there, for an
            // entry, all it gives and takes counted: wrong, whatever the day
            // nets after.
            for (k, _, s) in &moved {
                let short = s.took.iter().any(|(of, _)| self.entries[of.0 - 1].date < day && held[k].iter().any(|(i, l)| i == of && above(l.quantity) != side(k)));
                if short {
                    found.entry(k.clone()).or_insert((day, Amiss::Taken));
                }
            }
            if ids.get(i + 1).is_none_or(|&next| self.entries[next - 1].date != day) {
                for (k, lots) in &held {
                    let sum: Decimal = lots.iter().map(|x| x.1.quantity).sum();
                    let wrong = match () {
                        _ if !sum.is_zero() && above(sum) != side(k) => Amiss::Below(sum),
                        _ if lots.iter().any(|x| above(x.1.quantity) != side(k)) => Amiss::Taken,
                        _ => continue,
                    };
                    // Below nought by the day is said as such.
                    match found.get(k) {
                        Some((d, Amiss::Taken)) if *d == day => drop(found.insert(k.clone(), (day, wrong))),
                        _ => drop(found.entry(k.clone()).or_insert((day, wrong))),
                    }
                }
            }
        }
        found.into_iter().map(|(k, (d, w))| (k, d, w)).collect()
    }

    /// Whether `ps` balance as typed (N17): for each commodity, the amounts
    /// without a cost and the costs of the others come to nought, each cost
    /// in another commodity than its amount, and of its sign.
    pub(super) fn balances_typed(ps: &[Posting]) -> bool {
        let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
        let right = ps.iter().all(|p| {
            let a = p.cost.as_ref().unwrap_or(&p.amount);
            let within = p.amount.quantity.abs() < Decimal::from(BOUND) && a.quantity.abs() < Decimal::from(BOUND);
            if within {
                *sums.entry(&a.commodity).or_default() += a.quantity;
            }
            let signed = |k: &Amount| k.commodity != p.amount.commodity && !k.quantity.is_zero() && !p.amount.quantity.is_zero() && k.quantity.is_sign_negative() == p.amount.quantity.is_sign_negative();
            within && p.cost.as_ref().is_none_or(signed)
        });
        right && ps.len() > 1 && sums.values().all(Decimal::is_zero)
    }

    /// Entry `id`, the last, which reverses `of`: each posting the opposite of
    /// what that one's was settled as (MODEL.md §2.3).
    fn settle_back(&mut self, id: EntryId, of: EntryId) {
        let was = self.postings(of);
        let mut ps = self.postings(id);
        let mut lots = BTreeMap::new();
        for (n, (p, w)) in ps.iter_mut().zip(&was).enumerate() {
            p.cost = w.cost.as_ref().map(|k| Amount { quantity: -k.quantity, commodity: k.commodity.clone() });
            if let Some(key) = self.holding(id, p) {
                let mut s = opposite(of, n, &self.settled(of, n, w));
                // Of a lot that parts were taken of since, no more than the
                // worth that is left, and all of it with the last of it.
                for (lot, t) in s.took.iter_mut().filter(|(_, t)| above(t.quantity) == side(&key)) {
                    let Some((_, l)) = self.holdings.0.get(&key).and_then(|lots| lots.iter().find(|(i, _)| i == lot)) else { continue };
                    if t.quantity.abs() <= l.quantity.abs() {
                        let worth = if t.quantity == l.quantity { l.worth } else { upto(t.worth, l.worth) };
                        s.worth += t.worth - worth;
                        t.worth = worth;
                    }
                }
                if let Some(k) = &mut p.cost {
                    k.quantity = s.worth;
                }
                Arc::make_mut(&mut self.holdings).took(key, &s);
                lots.insert(n, s);
            }
        }
        let home = self.config.company.currency.clone();
        let short = -ps.iter().map(Posting::worth).sum::<Decimal>();
        if !short.is_zero() {
            self.exchanged(&mut ps, short, &home, self.entries[id - 1].date);
        }
        let e = Arc::make_mut(&mut self.entries[id - 1]);
        e.lots = lots;
        if let Some(own) = e.kind.postings_mut() {
            *own = ps;
        }
    }

    /// The exchange posting of an entry, added to its others.
    fn exchanged(&mut self, ps: &mut Vec<Posting>, exchange: Decimal, home: &str, day: Date) {
        let to = ops::suffixed_on(self, if exchange > Decimal::ZERO { ops::EXCHANGE_LOSSES } else { ops::EXCHANGE_GAINS }, home, Some(day));
        self.accounts.insert(to.clone());
        ps.push(Posting::new(&to, exchange, home));
    }

    /// Entry `id`, the last, as typed: each posting's worth settled, and its
    /// exchange posting added, or, `rest`, added to that posting. Left as
    /// typed where it does not balance so (N17) or a price is wanted (N14),
    /// which refuse it.
    pub(super) fn settle(&mut self, id: EntryId, rest: Option<usize>) {
        let Some(e) = self.entry(id) else { return };
        let (day, home) = (e.date, self.config.company.currency.clone());
        let back = e.kind.reverses().filter(|of| *of < id);
        if let Some(of) = back {
            return self.settle_back(id, of);
        }
        let on = On { id, day, method: self.config.company.cost_method, home: &home, places: self.places(&home) };
        let mut ps = self.postings(id);
        if rest.is_none() && !Books::balances_typed(&ps) {
            return;
        }
        // Of each commodity on one side of a cost typed, how much, and what
        // the other side says it is worth.
        type Sums = BTreeMap<Commodity, (Decimal, Decimal)>;
        let add = |to: &mut Sums, a: &Amount, w: Decimal| {
            let s = to.entry(a.commodity.clone()).or_default();
            *s = (s.0 + a.quantity.abs(), s.1 + w.abs());
        };
        let typed: Vec<(Amount, Amount)> = ps.iter().filter_map(|p| Some((p.amount.clone(), p.cost.clone()?))).collect();
        // The first price (§2.2): of one exchanged against the company's
        // currency, what one cost.
        let mut first = Sums::new();
        for (a, k) in &typed {
            match () {
                _ if k.commodity == home => add(&mut first, a, k.quantity),
                _ if a.commodity == home => add(&mut first, k, a.quantity),
                _ => {}
            }
        }
        for (c, (q, w)) in first {
            let one = round(w / q, 8);
            if self.commodities.contains_key(&c) && self.rate(&c, day).is_none() && !self.prices.contains_key(&(c.clone(), day)) && one > Decimal::ZERO && one < Decimal::from(BOUND) {
                self.prices.insert((c, day), Amount { quantity: one, commodity: home.clone() });
            }
        }
        // What was exchanged is worth one thing, whichever side its cost was
        // typed on: what is in the company's currency of the two; else the
        // cost at its price, else the amount at its own.
        let at_price = |a: &Amount| if a.commodity == home { Some(a.quantity) } else { self.rate(&a.commodity, day).map(|k| round(product(a.quantity, k), on.places)) };
        let value = |a: &Amount, k: &Amount| Some(a.quantity).filter(|_| a.commodity == home).or_else(|| at_price(k)).or_else(|| at_price(a));
        let mut other = Sums::new();
        for (a, k) in typed.iter().filter(|(_, k)| k.commodity != home) {
            if let Some(w) = value(a, k) {
                add(&mut other, k, w);
            }
        }
        let given: Vec<Given> = ps
            .iter()
            .map(|p| {
                let parts = vec![Part { day, quantity: p.amount.quantity, worth: p.cost.as_ref().and_then(|k| value(&p.amount, k)) }];
                Given { account: p.account.clone(), commodity: p.amount.commodity.clone(), holding: self.holding(id, p), parts }
            })
            .collect();
        // On what was held on its day: of an entry dated before another,
        // what the entries of its day and before put and took.
        let backdated = given.iter().any(|g| g.holding.is_some()) && self.entries[..id - 1].iter().any(|e| e.date > day);
        let mut then = if backdated { self.held_after((1..id).filter(|&i| self.entries[i - 1].date <= day)) } else { Holdings::default() };
        let mut held = std::mem::take(&mut self.holdings);
        let price = |c: &str| other.get(c).map(|(q, w)| w / q).or_else(|| self.rate(c, day));
        let settled = match given.iter().any(|g| g.holding.is_some()) {
            true if backdated => then.settle(&given, &on, price),
            true => Arc::make_mut(&mut held).settle(&given, &on, price),
            false => Holdings::default().settle(&given, &on, price),
        };
        if let (true, Ok((out, _))) = (backdated, &settled) {
            let h = Arc::make_mut(&mut held);
            // All it puts first, as `held_after`: a posting may take what a
            // later one of its entry puts.
            let of = || out.iter().enumerate().filter_map(|(n, s)| Some((given[n].holding.as_ref()?, n, s)));
            of().for_each(|(k, n, s)| h.put(k.clone(), id, n, s));
            of().for_each(|(k, _, s)| h.took(k.clone(), s));
        }
        self.holdings = held;
        let Ok((settled, exchange)) = settled else { return };
        let mut lots = BTreeMap::new();
        for (n, (p, s)) in ps.iter_mut().zip(settled).enumerate() {
            let foreign = p.amount.commodity != home && !p.amount.quantity.is_zero();
            p.cost = foreign.then(|| Amount { quantity: s.worth, commodity: home.clone() });
            let itself = s.took.is_empty() && matches!(s.put[..], [l] if l.day == day);
            if foreign && !itself && given[n].holding.is_some() {
                lots.insert(n, s);
            }
        }
        match rest {
            Some(n) => ps[n].amount.quantity += exchange,
            None if exchange.is_zero() => {}
            None => self.exchanged(&mut ps, exchange, &home, day),
        }
        let e = Arc::make_mut(&mut self.entries[id - 1]);
        e.lots = lots;
        if let Some(own) = e.kind.postings_mut() {
            *own = ps;
        }
    }
}

/// The opposite of what posting `n` of entry `id` was settled as: the lots it
/// put in taken out, and as much of each it took as it took given back to it.
pub fn opposite(id: EntryId, n: usize, was: &Settled) -> Settled {
    let mut took: Vec<(LotId, Lot)> = was.put.iter().enumerate().map(|(i, l)| ((id, n, i), *l)).collect();
    // One it took of its own is that much less to take out.
    was.took.iter().for_each(|(of, l)| less(&mut took, *of, l));
    took.retain(|(_, l)| !l.quantity.is_zero() || !l.worth.is_zero());
    Settled { worth: -was.worth, took, put: vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::fmt::Write as _;

    const HOME: &str = "EUR";
    const GAIN: &str = "Income:Exchange";

    struct Booked {
        day: Date,
        given: Vec<(String, Given)>,
        settled: Vec<Settled>,
        exchange: Decimal,
        /// The exchange posting of the entry reverted, opposite.
        home: Vec<(String, Decimal)>,
        debt: Option<(EntryId, String)>,
        reverted: bool,
    }

    #[derive(Default)]
    struct Ledger {
        held: Holdings,
        entries: Vec<Booked>,
        method: CostMethod,
    }

    fn cents(n: i64) -> Decimal {
        Decimal::new(n, 2)
    }

    /// A price that changes with the day.
    fn price(c: &str, d: Date) -> Decimal {
        let t = i64::from(d.day()) * 7 + i64::from(d.month()) * 31;
        if c == "BTC" { Decimal::new(6_123_450 + t * 9_973, 2) } else { Decimal::new(9_213 + t * 13, 4) }
    }

    impl Ledger {
        /// `(account, commodity, parts)`, with what is in the company's
        /// currency apart. An entry on a debt names it, or is it.
        fn book(&mut self, day: Date, postings: Vec<(String, &str, Vec<Part>)>, home: Vec<(String, Decimal)>, debt: Option<(EntryId, String)>) {
            let id = self.entries.len();
            let given: Vec<(String, Given)> = postings
                .into_iter()
                .map(|(a, c, parts)| {
                    let holds = a.starts_with("Assets") || a.starts_with("Liabilities");
                    let of = debt.as_ref().filter(|d| d.1 == a).map(|d| d.0);
                    let holding = holds.then(|| (a.clone(), c.to_string(), of));
                    (a.clone(), Given { account: a, commodity: c.into(), holding, parts })
                })
                .collect();
            let mut all: Vec<Given> = given.iter().map(|g| g.1.clone()).collect();
            all.extend(home.iter().map(|(a, q)| Given { account: a.clone(), commodity: HOME.into(), holding: None, parts: vec![Part { day, quantity: *q, worth: None }] }));
            let on = On { id, day, method: self.method, home: HOME, places: 2 };
            let (settled, exchange) = self.held.settle(&all, &on, |c| Some(price(c, day))).unwrap();
            assert!((settled.iter().map(|s| s.worth).sum::<Decimal>() + exchange).is_zero());
            self.entries.push(Booked { day, given, settled, exchange, home, debt, reverted: false });
        }

        /// Whether entry `i` can be taken back: what it put in is there still.
        fn may(&self, i: EntryId) -> bool {
            let mut held = self.held.clone();
            self.entries[i].given.iter().zip(&self.entries[i].settled).enumerate().filter_map(|(n, ((_, g), s))| Some((g.holding.clone()?, opposite(i, n, s)))).for_each(|(k, s)| held.took(k, &s));
            held.0.values().all(|lots| lots.iter().all(|l| above(l.1.quantity) == above(lots[0].1.quantity) && (l.1.worth.is_zero() || above(l.1.worth) == above(l.1.quantity))))
        }

        fn revert(&mut self, i: EntryId, day: Date) {
            self.entries[i].reverted = true;
            let e = &self.entries[i];
            let given: Vec<(String, Given)> = e.given.iter().map(|(a, g)| (a.clone(), Given { parts: g.parts.iter().map(|p| Part { day, quantity: -p.quantity, worth: None }).collect(), ..g.clone() })).collect();
            let mut settled: Vec<Settled> = e.settled.iter().enumerate().map(|(n, s)| opposite(i, n, s)).collect();
            settled.truncate(given.len());
            for ((_, g), s) in given.iter().zip(&settled) {
                g.holding.iter().for_each(|k| self.held.took(k.clone(), s));
            }
            let b = Booked { day, given, settled, exchange: -e.exchange, home: e.home.iter().map(|(a, q)| (a.clone(), -*q)).collect(), debt: e.debt.clone(), reverted: false };
            self.entries.push(b);
        }

        /// The quantity and worth of each account in each commodity.
        fn sums(&self) -> BTreeMap<(String, String), (Decimal, Decimal)> {
            let mut b: BTreeMap<(String, String), (Decimal, Decimal)> = BTreeMap::new();
            let mut add = |a: &str, c: &str, q: Decimal, w: Decimal| {
                let s = b.entry((a.into(), c.into())).or_default();
                *s = (s.0 + q, s.1 + w);
            };
            for e in &self.entries {
                for ((a, g), s) in e.given.iter().zip(&e.settled) {
                    add(a, &g.commodity, g.parts.iter().map(|p| p.quantity).sum(), s.worth);
                }
                e.home.iter().for_each(|(a, q)| add(a, HOME, *q, *q));
                add(GAIN, HOME, e.exchange, e.exchange);
            }
            b.retain(|_, s| !s.0.is_zero() || !s.1.is_zero());
            b
        }

        fn journal(&self) -> String {
            let mut t = String::from("commodity 1000.00 EUR\ncommodity 1000.00 USD\ncommodity 1000.00000000 BTC\n");
            let mut order: Vec<_> = self.entries.iter().collect();
            order.sort_by_key(|e| e.day);
            for e in order {
                writeln!(t, "\n{} x", e.day).unwrap();
                for ((a, g), s) in e.given.iter().zip(&e.settled) {
                    writeln!(t, "    {a}  {} {} @@ {} EUR", g.parts.iter().map(|p| p.quantity).sum::<Decimal>(), g.commodity, s.worth.abs()).unwrap();
                }
                for (a, q) in e.home.iter().chain([&(GAIN.to_string(), e.exchange)]) {
                    writeln!(t, "    {a}  {q} EUR").unwrap();
                }
            }
            t
        }
    }

    type Step = (u8, bool, bool, i64, i64, i16, prop::sample::Index);

    fn steps() -> impl Strategy<Value = Vec<Step>> {
        prop::collection::vec((0u8..10, any::<bool>(), any::<bool>(), 1i64..300_000, 0i64..90_000, 0i16..330, any::<prop::sample::Index>()), 1..40)
    }

    /// The steps booked, each claim of MODEL.md §2.3 checked as it is.
    fn run(steps: &[Step]) -> Ledger {
        let mut l = Ledger::default();
        let mut before = l.sums();
        for (what, btc, second, q, v, day, pick) in steps {
            let c = if *btc { "BTC" } else { "USD" };
            let q = Decimal::new(*q, if *btc { 6 } else { 2 });
            let day = Date::constant(2026, 1, 1).checked_add(jiff::Span::new().days(i64::from(*day))).unwrap();
            let at = |q: Decimal, worth: Option<Decimal>| vec![Part { day, quantity: q, worth }];
            let (w, o) = if *second { ("Assets:W2", "Assets:W1") } else { ("Assets:W1", "Assets:W2") };
            let a = |s: &str| s.to_string();
            let n = l.entries.len();
            let was: Vec<Vec<Settled>> = l.entries.iter().map(|e| e.settled.clone()).collect();
            let now = l.sums();
            match what {
                0 => l.book(day, vec![(a(w), c, at(q, Some(cents(*v))))], vec![(a("Assets:Bank"), -cents(*v))], None),
                1 => l.book(day, vec![(a(w), c, at(-q, Some(-cents(*v))))], vec![(a("Assets:Bank"), cents(*v))], None),
                2 => l.book(day, vec![(a("Expenses:X"), c, at(q, None)), (a(w), c, at(-q, None))], vec![], None),
                3 => {
                    l.book(day, vec![(a(w), c, at(q, None)), (a(o), c, at(-q, None))], vec![], None);
                    // All of it held, and none of it owed where it goes: the lots go across as they are.
                    let e = &l.entries[n];
                    if e.settled[0].took.is_empty() && e.settled[1].put.is_empty() {
                        assert!(e.exchange.is_zero(), "a transfer realises something");
                        assert_eq!(e.settled[0].put, e.settled[1].took.iter().map(|t| t.1).collect::<Vec<_>>());
                    }
                }
                4 => l.book(day, vec![(a(w), c, at(q, None)), (a("Liabilities:Loan"), c, at(-q, None))], vec![], None),
                5 => {
                    let (x, y) = (round(q / Decimal::from(3), 2), round(q / Decimal::from(7), 2));
                    let lines = [q, x, y].into_iter().filter(|q| !q.is_zero()).enumerate().map(|(i, q)| (format!("Expenses:Line{i}"), c, at(q, None)));
                    let owed = (a("Liabilities:Payable"), c, at(-(q + x + y), None));
                    l.book(day, lines.chain([owed]).collect(), vec![], Some((n, a("Liabilities:Payable"))));
                    assert!(l.entries[n].exchange.is_zero(), "a bill books an exchange difference");
                }
                6 => {
                    // What a bill has open, or a third of it.
                    let open: Vec<_> = l.held.0.iter().filter_map(|(k, lots)| Some((k.2?, k.1.clone(), -lots.iter().map(|l| l.1.quantity).sum::<Decimal>()))).collect();
                    let Some((id, c, o)) = (!open.is_empty()).then(|| open[pick.index(open.len())].clone()) else { continue };
                    let x = if *btc { o } else { round(o / Decimal::from(3), 2) };
                    if x.is_zero() {
                        continue;
                    }
                    let c = if c == "BTC" { "BTC" } else { "USD" };
                    l.book(day, vec![(a("Liabilities:Payable"), c, at(x, None)), (a(w), c, at(-x, None))], vec![], Some((id, a("Liabilities:Payable"))));
                }
                7 => l.method = if *btc { CostMethod::Average } else { CostMethod::Fifo },
                _ => {
                    // A bill is not reverted while paid, nor a payment made
                    // again over what is open: abo refuses both.
                    let may: Vec<_> = (0..n).filter(|&i| !l.entries[i].reverted && l.entries[i].debt.is_none() && l.may(i)).collect();
                    if may.is_empty() {
                        continue;
                    }
                    let i = if *btc { *may.last().unwrap() } else { may[pick.index(may.len())] };
                    l.revert(i, day);
                    if i + 1 == n {
                        assert_eq!(l.sums(), before, "an entry reverted at once leaves something");
                    }
                }
            }
            if l.entries.len() > n {
                before = now;
            }
            assert!(l.entries.iter().zip(&was).all(|(e, w)| e.settled == *w), "a booked figure moved");
            for (k, lots) in &l.held.0 {
                let up = lots[0].1.quantity.is_sign_positive();
                assert!(lots.iter().all(|(_, l)| !l.quantity.is_zero() && l.quantity.is_sign_positive() == up && (l.worth.is_zero() || l.worth.is_sign_positive() == up)), "{k:?}: {lots:?}");
            }
            // What the lots come to is what the postings come to: none held, none worth.
            let mut held: BTreeMap<(String, String), (Decimal, Decimal)> = BTreeMap::new();
            for ((a, c, _), lots) in &l.held.0 {
                let h = held.entry((a.clone(), c.clone())).or_default();
                *h = lots.iter().fold(*h, |h, (_, l)| (h.0 + l.quantity, h.1 + l.worth));
            }
            held.retain(|_, h| !h.0.is_zero() || !h.1.is_zero());
            let sums: BTreeMap<_, _> = l.sums().into_iter().filter(|((a, c), _)| c != HOME && !a.starts_with("Expenses")).collect();
            assert_eq!(held, sums);
        }
        l
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 1000, ..ProptestConfig::default() })]
        #[test]
        fn what_is_booked_is_worth_the_same_ever_after(s in steps()) {
            run(&s);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]
        #[test]
        fn hledger_sums_the_same_worths(s in steps()) {
            let l = run(&s);
            let path = std::env::temp_dir().join(format!("abo-worth-{}.journal", std::process::id()));
            std::fs::write(&path, l.journal()).unwrap();
            let o = std::process::Command::new("hledger").args(["--no-conf", "-f"]).arg(&path).args(["bal", "-B", "-N", "--flat", "-O", "csv", "--layout=bare"]).output().unwrap();
            std::fs::remove_file(&path).unwrap();
            prop_assert!(o.status.success(), "{}\n{}", String::from_utf8_lossy(&o.stderr), l.journal());
            let mut theirs = BTreeMap::new();
            for r in String::from_utf8(o.stdout).unwrap().replace('"', "").lines().skip(1) {
                let f: Vec<&str> = r.split(',').collect();
                theirs.insert(f[0].to_string(), f[2].parse::<Decimal>().unwrap());
            }
            let mut ours: BTreeMap<String, Decimal> = BTreeMap::new();
            l.sums().into_iter().for_each(|((a, _), s)| *ours.entry(a).or_default() += s.1);
            ours.retain(|_, w| !w.is_zero());
            theirs.retain(|_, w| !w.is_zero());
            prop_assert_eq!(ours, theirs);
        }
    }

    /// An entry that moves one holding both ways: what it adds goes in first,
    /// whichever is typed first, and what is taken is no more its own again
    /// (MODEL.md §2.3); reverted, it leaves nothing.
    #[test]
    fn a_holding_moved_both_ways_takes_after_it_adds() {
        let (d, at) = (|m| Date::constant(2026, m, 1), |day, q: i64| vec![Part { day, quantity: Decimal::from(q), worth: None }]);
        for turned in [false, true] {
            let both = |l: &mut Ledger, add: i64, less: i64| {
                let mut ps = vec![("Assets:W".to_string(), "USD", at(d(2), add)), ("Assets:W".to_string(), "USD", at(d(2), -less))];
                if turned {
                    ps.reverse();
                }
                ps.push(("Expenses:X".into(), "USD", at(d(2), less - add)));
                l.book(d(2), ps, vec![], None);
            };
            // Nothing held: what goes out is of what came in, and no gain.
            let mut l = Ledger::default();
            both(&mut l, 10, 1);
            assert!(l.entries[0].exchange.is_zero() && l.held.0.values().flatten().all(|x| x.1.quantity > Decimal::ZERO));
            assert_eq!(l.sums()[&("Assets:W".into(), "USD".into())].0, Decimal::from(9));
            l.revert(0, d(3));
            assert!(l.sums().is_empty(), "{:?}", l.sums());
            // 100 held at 50.00: the 40 that go out are of those, at 20.00.
            let mut l = Ledger::default();
            l.book(d(1), vec![("Assets:W".into(), "USD", vec![Part { day: d(1), quantity: Decimal::from(100), worth: Some(Decimal::from(50)) }])], vec![("Assets:Bank".into(), Decimal::from(-50))], None);
            both(&mut l, 100, 40);
            let k = price("USD", d(2));
            assert_eq!(l.entries[1].exchange, -(round(Decimal::from(40) * k, 2) - Decimal::from(20)), "{:?}", l.entries[1].settled);
        }
    }

    /// MODEL.md's example; and a price wanted changes nothing.
    #[test]
    fn a_coin_spent_is_worth_its_price_and_costs_its_lot() {
        let d = |m| Date::constant(2026, m, 1);
        let coin = Decimal::new(1, 2);
        let given = |a: &str, held: bool, day, quantity, worth: Option<i64>| Given {
            account: a.to_string(),
            commodity: "BTC".into(),
            holding: held.then(|| (a.to_string(), "BTC".to_string(), None)),
            parts: vec![Part { day, quantity, worth: worth.map(Decimal::from) }],
        };
        let on = |id, day| On { id, day, method: CostMethod::Fifo, home: HOME, places: 2 };
        let mut h = Holdings::default();
        for (id, cost) in [(1, 800), (2, 1000)] {
            let bank = Given { account: "Assets:Bank".into(), commodity: HOME.into(), holding: None, parts: vec![Part { day: d(id), quantity: Decimal::from(-cost), worth: None }] };
            h.settle(&[given("W", true, d(id), coin, Some(cost)), bank], &on(id as usize, d(id)), |_| None).unwrap();
        }
        let spend = [given("Servers", false, d(3), coin, None), given("W", true, d(3), -coin, None)];
        let was = h.clone();
        assert_eq!(h.settle(&spend, &on(3, d(3)), |_| None), Err("BTC".into()));
        assert_eq!(h, was);
        let (s, exchange) = h.settle(&spend, &on(3, d(3)), |_| Some(Decimal::from(100_000))).unwrap();
        assert_eq!((s[0].worth, s[1].worth, exchange), (Decimal::from(1000), Decimal::from(-800), Decimal::from(-200)));
    }
}
