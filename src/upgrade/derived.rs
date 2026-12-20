//! What exchanges cost and gained, as an abo before the log worked it out
//! anew for each report, from every entry and price (MODEL.md §9). Kept for
//! `abo upgrade` alone, which says what differs from the worths it settles.

use crate::model::*;
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};

/// What exchanges came to, by `Books::exchanged`.
pub struct Exchanged {
    /// Gained, realised in the period asked.
    pub gain: Decimal,
    /// What is held, in each commodity not the company's, on each side
    /// (Books::side): lots of how much, and what they cost.
    pub lots: BTreeMap<(Commodity, usize), std::collections::VecDeque<(Decimal, Decimal)>>,
    /// Income, expenses and equity booked with no price by their day: in
    /// the company's currency, what was given for them cost.
    pub costed: BTreeMap<PostingRef, Decimal>,
    /// Of `lots`, those taken in with no cost known, nor anything given for
    /// them: left in their own commodity, as hledger leaves them.
    // ponytail: by commodity and side, not by lot; a lot's own mark if one
    // known and one not are held together.
    pub unvalued: BTreeSet<(Commodity, usize)>,
}

impl Books {
    /// These books, as that abo kept them, with the worth of each posting
    /// settled by today's rules (§2.3), in the order of their ids, by their
    /// prices and cost method; and the entries with an amount no price by
    /// its day says the worth of.
    pub(super) fn converted(&self) -> (Books, Vec<EntryId>) {
        let mut n = self.clone();
        n.holdings = Default::default();
        let mut unknown = vec![];
        for id in 1..=n.entries.len() {
            let Some(e) = n.entry(id) else { continue };
            // A reversal takes back what its entry is worth now; the
            // accounts of a credit note are where that abo booked it.
            if let Kind::Reversal { of, paper: None | Some(Paper::Received(_)), .. } = e.kind {
                let ps = n.postings(of).iter().map(Posting::negated).collect();
                if let Some(own) = std::sync::Arc::make_mut(&mut n.entries[id - 1]).kind.postings_mut() {
                    *own = ps;
                }
            }
            if n.settle_kept(id) {
                unknown.push(id);
            }
        }
        (n, unknown)
    }

    /// What differs between these books' figures, as that abo worked them
    /// out, and those of `n`, converted: each said, and whether it is of a
    /// period closed. Of each year, or the part of one closed: the income
    /// and expenses of each account, exchange gains and losses as one; at
    /// its end, what is held or owed of each commodity, at what it cost.
    pub(super) fn differs(&self, n: &Books) -> Vec<(bool, String)> {
        type Figures = BTreeMap<String, Decimal>;
        let home = &self.config.company.currency;
        let days: Vec<Date> = self.entries.iter().filter(|e| !matches!(e.kind, Kind::Gone)).map(|e| e.date).collect();
        let (Some(first), Some(last)) = (days.iter().min(), days.iter().max()) else { return vec![] };
        let mut ends: BTreeSet<Date> = (first.year()..=last.year()).map(|y| jiff::civil::date(y, 12, 31)).collect();
        ends.extend(self.config.company.closed_through.filter(|c| *c >= *first));
        const EXCHANGE: &str = "Exchange gains and losses";
        let flows = |a: &str| !["Assets", "Liabilities"].contains(&class(a));
        let mut out = vec![];
        let mut from: Option<Date> = None;
        for end in ends {
            let within = |d: &Date| *d <= end && from.is_none_or(|f| *d >= f);
            let (mut was, mut is) = (Figures::new(), Figures::new());
            let costed = self.exchanged(None, Some(end));
            for (r, d, p) in self.all_postings().into_iter().filter(|(_, d, p)| within(d) && flows(&p.account)) {
                let w = costed.costed.get(&r).copied().or_else(|| self.worth(&p, d)).unwrap_or_default();
                let of = if exchange(self, &p.account) { EXCHANGE.to_string() } else { p.account };
                *was.entry(of).or_default() += w;
            }
            *was.entry(EXCHANGE.into()).or_default() -= self.realised(from, Some(end));
            for (_, _, p) in n.all_postings().into_iter().filter(|(_, d, p)| within(d) && flows(&p.account)) {
                let of = if exchange(n, &p.account) { EXCHANGE.to_string() } else { p.account.clone() };
                *is.entry(of).or_default() += p.worth();
            }
            let at = |c: &str| format!("{c} held and owed, at cost");
            for ((c, _), l) in &costed.lots {
                *was.entry(at(c)).or_default() += l.iter().map(|x| x.1).sum::<Decimal>();
            }
            for (_, _, p) in n.all_postings().into_iter().filter(|(_, d, p)| *d <= end && !flows(&p.account) && p.amount.commodity != *home) {
                *is.entry(at(&p.amount.commodity)).or_default() += p.worth();
            }
            let period = match from {
                Some(f) if f.year() == end.year() && f.day_of_year() > 1 => format!("{f} to {end}"),
                _ if end.month() == 12 && end.day() == 31 => end.year().to_string(),
                _ => format!("{} through {end}", end.year()),
            };
            let places = self.places(home);
            let said = |q: Decimal| format!("{} {home}", padded(round(q, places), places));
            for k in was.keys().chain(is.keys()).collect::<BTreeSet<_>>() {
                let (a, b) = (was.get(k).copied().unwrap_or_default(), is.get(k).copied().unwrap_or_default());
                if round(a, places) != round(b, places) {
                    let closed = self.config.company.closed_through.is_some_and(|c| end <= c);
                    // Income as people read it, above nought.
                    let sign = if class(k) == "Income" || k == EXCHANGE { -Decimal::ONE } else { Decimal::ONE };
                    out.push((closed, format!("{period}: {k}: {}, was {}", said(b * sign), said(a * sign))));
                }
            }
            from = end.tomorrow().ok();
        }
        out
    }

    /// What that abo worked out of each invoice at every reading, and its
    /// files do not say: the numbers, counted, the amounts, the version and
    /// the postings (§2.4). Its rules as they were, whatever this abo's are:
    /// they give what was printed.
    pub(super) fn derive_invoices(&mut self) {
        for id in 1..=self.entries.len() {
            let Some(e) = self.entry(id).cloned() else { continue };
            let under = |m: &Books, a: Option<&Id>, d: Date| m.agreements.get(a?)?.versions.iter().rposition(|v| v.from <= d).map(|i| i + 1);
            let year = e.date.year();
            let number = e.kind.numbered().then(|| {
                let taken: BTreeSet<usize> = (1..id).filter(|&x| self.entries[x - 1].date.year() == year).filter_map(|x| self.claims(x).or_else(|| self.number(x))).map(|(_, n)| n).collect();
                format!("{year:04}-{:04}", (1..).find(|n| !taken.contains(n)).unwrap_or_default())
            });
            let mut kind = e.kind;
            match &mut kind {
                Kind::Debt(Debt::Issued { content: c, made, .. }) => {
                    **made = self.came_to(c).unwrap_or(Made { net: Decimal::MAX, total: Decimal::MAX, ..Default::default() });
                    made.number = number.unwrap_or_default();
                    made.version = under(self, c.agreement.as_ref(), c.period.map_or(e.date, |p| p.from));
                }
                Kind::Debt(Debt::Received(r)) => r.version = under(self, r.agreement.as_ref(), e.date),
                Kind::Reversal { paper: Some(Paper::Issued { number: n, .. }), .. } => *n = number.unwrap_or_default(),
                _ => continue,
            }
            std::sync::Arc::make_mut(&mut self.entries[id - 1]).kind = kind;
        }
    }

    /// The amounts and postings of `c`; none where one does not fit.
    fn came_to(&self, c: &Content) -> Option<Made> {
        let p = self.places(&c.commodity);
        let amounts = c.lines.iter().map(|l| Some(round(l.quantity.checked_mul(l.unit_price)?, p))).collect::<Option<Vec<_>>>()?;
        let net = amounts.iter().try_fold(Decimal::ZERO, |n, q| n.checked_add(*q))?;
        let vat = match c.vat {
            InvoiceVat::Charged { rate } => round(net.checked_mul(rate)? / Decimal::ONE_HUNDRED, p),
            _ => Decimal::ZERO,
        };
        let total = net.checked_add(vat)?;
        let (mut home_net, mut home_vat, mut home) = (net, vat, &c.commodity);
        if let Some(h) = &c.home {
            home = &h.price.commodity;
            let p = self.places(home);
            (home_net, home_vat) = (round(net.checked_mul(h.price.quantity)?, p), round(vat.checked_mul(h.price.quantity)?, p));
        }
        let worth = home_net.checked_add(home_vat)?;
        let mut postings = vec![Posting::new(&c.accounts.receivable, total, &c.commodity)];
        postings[0].cost = (c.home.is_some() && !worth.is_zero()).then(|| Amount { quantity: worth, commodity: home.clone() });
        let apart = c.accounts.output.is_some();
        postings.push(Posting::new(&c.accounts.income, if apart { -home_net } else { -worth }, home));
        postings.extend(c.accounts.output.iter().filter(|_| !home_vat.is_zero()).map(|o| Posting::new(o, -home_vat, home)));
        Some(Made { amounts, net, vat, total, home_net, home_vat, postings, ..Default::default() })
    }

    /// The postings of a credit note and of a reversal, which that abo wrote
    /// and never read: worked out, so that one changed by hand is seen.
    pub(super) fn derive_postings(&mut self) {
        for id in 1..=self.entries.len() {
            let date = self.entries[id - 1].date;
            let ps: Vec<Posting> = match &self.entries[id - 1].kind {
                Kind::Reversal { of, paper: Some(Paper::Issued { .. }), .. } if *of < id => self.postings(*of).iter().map(Posting::negated).map(|p| Posting { account: self.credited_to(id, date, &p), ..p }).collect(),
                Kind::Reversal { of, .. } if *of < id => remade(self, id).unwrap_or_else(|| self.postings(*of).iter().map(Posting::negated).collect()),
                _ => continue,
            };
            if let Kind::Reversal { postings, .. } = &mut std::sync::Arc::make_mut(&mut self.entries[id - 1]).kind {
                *postings = ps;
            }
        }
    }

    /// `p`, booked on `d`, in the company's currency: as it is, in it; at
    /// what it cost, in it; or at the price of its commodity on its day, the
    /// latest by then. None with no price by then: a price set later is
    /// not one it was booked at (Books::exchanged then costs it).
    pub fn worth(&self, p: &Posting, d: Date) -> Option<Decimal> {
        let home = &self.config.company.currency;
        let near = |c: &str, q: Decimal| self.rate(c, d).and_then(|r| times(q, r));
        match &p.cost {
            _ if p.amount.commodity == *home => Some(p.amount.quantity),
            Some(k) => near(&k.commodity, k.quantity),
            None => near(&p.amount.commodity, p.amount.quantity),
        }
    }

    /// What exchanges gained, in the company's currency, realised by those
    /// dated `from` through `to`: of a commodity given out, what it fetched
    /// less what it cost, by `company.cost_method`; a loss below nought.
    /// What was realised through `to`, less what was through the day
    /// before `from`: so that periods add up to a year, a sale reverted
    /// later taken back in the period of its reversal.
    pub fn realised(&self, from: Option<Date>, to: Option<Date>) -> Decimal {
        let upto = |t: Option<Date>| self.exchanged(None, t).gain;
        match from.and_then(|f| f.yesterday().ok()) {
            Some(before) => upto(to) - upto(Some(before)),
            None => upto(to),
        }
    }

    /// What exchanges gained, realised from `from` through `to`; and what
    /// the company holds through `to` in each other commodity, on its
    /// assets and, apart, on its liabilities (`true`): how much, and what
    /// that cost. Held and owed each keep their own costs, by
    /// `company.cost_method`: the earliest taken in given out first, or a
    /// part of all, at their average cost. What comes in or goes out costs
    /// what it is exchanged for: the company's currency given or fetched;
    /// another commodity, income or an expense, at its price that day; a
    /// debt in the commodity paid in it, what the debt was booked at. With
    /// no price by its day, what was given for it: a commodity spent, or
    /// exchanged for another, at its cost, realising nothing; a debt paid
    /// with it, at that cost, realising what the debt was booked at less;
    /// income, at none.
    pub fn exchanged(&self, from: Option<Date>, to: Option<Date>) -> Exchanged {
        // Lots of how much, what they cost, and the bill that took each in
        // (0 for none): what a credit takes back of that bill's VAT is given
        // out of it (N3).
        type Lots = std::collections::VecDeque<(Decimal, Decimal, EntryId)>;
        let home = &self.config.company.currency;
        let average = self.config.company.cost_method == CostMethod::Average;
        let places = self.places(home);
        // A part of a debt's own lot, at `share`: its amount times the
        // debt's cost over its amount, worked out to the places of the
        // company's currency, as its payment or write-off took it (I-K1).
        let part = |share: Option<(Decimal, Decimal)>, q: Decimal| share.and_then(|(o, k)| q.checked_mul(k).and_then(|x| x.checked_div(o)).or_else(|| q.checked_div(o)?.checked_mul(k))).map(|x| round(x, places));
        // `q` taken in, or given out below nought, at `k`: what that
        // realises. Of a debt's own lot, `share`, a part given back at its
        // share, the rest staying with what is owed; or, `own`, at `k`
        // itself, the cost share its posting took, as written.
        let event = |held: &mut Lots, mut q: Decimal, mut k: Decimal, share: Option<(Decimal, Decimal)>, own: bool| -> Decimal {
            let mut gain = Decimal::ZERO;
            while !q.is_zero() {
                let Some(lot) = held.front_mut().filter(|l| l.0.is_sign_positive() != q.is_sign_positive()) else {
                    match held.front_mut().filter(|_| average) {
                        Some(lot) => *lot = (lot.0 + q, lot.1 + k, lot.2),
                        None => held.push_back((q, k, 0)),
                    }
                    break;
                };
                // As much of the lot as this gives back, against what it was given for.
                let whole = q.abs() >= lot.0.abs();
                // A part no more than the lot's cost left: nought, once
                // the parts before took it all, as the payment took it.
                let some = |x: Decimal| if x.abs() > lot.1.abs() { lot.1 } else { x };
                let (lot_k, k_here) = match (whole, own) {
                    (true, _) => (lot.1, k * (-lot.0 / q)),
                    (false, true) => (some(-k), k),
                    (false, false) => (part(share, -q).map(some).unwrap_or(lot.1 * (-q / lot.0)), k),
                };
                gain -= lot_k + k_here;
                let back = if whole { -lot.0 } else { q };
                *lot = (lot.0 + back, lot.1 - lot_k, lot.2);
                q -= back;
                k -= k_here;
                if whole {
                    held.pop_front();
                }
            }
            gain
        };
        // What giving `q` back to `held` would be given for, realising nothing.
        let at_cost = |held: &Lots, q: Decimal, share: Option<(Decimal, Decimal)>| -> Option<Decimal> {
            let lot = held.front().filter(|l| l.0.is_sign_positive() != q.is_sign_positive())?;
            if q.abs() < lot.0.abs() {
                if let Some(k) = part(share, q) {
                    return Some(if k.abs() > lot.1.abs() { -lot.1 } else { k });
                }
            }
            let mut rest = q;
            let mut k = Decimal::ZERO;
            for l in held.iter().take(if average { 1 } else { held.len() }) {
                let part = if rest.abs() >= l.0.abs() { -l.0 } else { rest };
                k -= l.1 * (part / -l.0);
                rest -= part;
                if rest.is_zero() {
                    break;
                }
            }
            // Beyond what is held, at what the last was.
            Some(k + rest * (lot.1 / lot.0))
        };
        let sign = |d: Decimal| if d.is_sign_negative() { Decimal::NEGATIVE_ONE } else { Decimal::ONE };
        // Held (0), owed (1), and owing to the company (2 and on, one for each debt): a receivable's
        // lots apart from what it holds, so that a debt paid in the company's
        // currency is paid at what it was booked at, and realises nothing.
        // And what the company owes on a bill: each its own lots too (G-H6).
        let mut lots: BTreeMap<(Commodity, usize), Lots> = BTreeMap::new();
        let debts = self.debt_accounts();
        // Of a key's side, whether it is owed: liabilities, and each bill's.
        let owes = |k: usize| k == 1 || (k >= 3 && k % 2 == 1);
        let mut gain = Decimal::ZERO;
        let mut costed: BTreeMap<PostingRef, Decimal> = BTreeMap::new();
        let mut unvalued: BTreeSet<(Commodity, usize)> = BTreeSet::new();
        let gone = self.taken_back(to);
        // Of each debt, the cost share each interval a part stands took,
        // keyed by the entry that makes it stand (parts): what a part
        // paid in the debt's own commodity, at no cost, gives back to its
        // lot, whatever parts before it were reverted since.
        let mut parts: BTreeMap<EntryId, BTreeMap<EntryId, Decimal>> = BTreeMap::new();
        // Of each part, the entry that makes it stand by `to`: the latest
        // reversal making it stand again, taken back with the reversal it
        // reverts, so that the part stands on as that reversal made it; the
        // part itself where there is none. A report dated while the part
        // first stood so takes the share it took then, and one dated after
        // it was made again the share it took again.
        let mut maker: BTreeMap<EntryId, EntryId> = BTreeMap::new();
        for &r in &gone {
            if let Some(a) = remakes(self, r) {
                let m = maker.entry(a).or_insert(r);
                *m = (*m).max(r);
            }
        }
        let mut share = |debt: EntryId, id: EntryId| -> Option<Decimal> {
            let of = parts.entry(debt).or_insert_with(|| self::parts(self, debt).filter(|(_, k, _)| k.commodity == *home).map(|(.., t)| t).unwrap_or_default());
            of.get(maker.get(&id).unwrap_or(&id)).copied()
        };
        let mut order: Vec<EntryId> = (1..=self.entries.len()).filter(|id| !gone.contains(id)).collect();
        order.sort_by_key(|&id| self.entries[id - 1].date);
        for id in order {
            let date = self.entries[id - 1].date;
            if to.is_some_and(|t| date > t) {
                break;
            }
            let counts = from.is_none_or(|f| date >= f);
            // Each debt owed to the company its own lots: the invoice's own,
            // or the one a payment or credit note names (G-H6).
            let debt = self.entries[id - 1].kind.names().unwrap_or(id);
            // Held (0), owed (1), owing on each debt (2 and on, even), owed
            // on each bill (3 and on, odd).
            let side_of = |side: usize| if side >= 2 { side + 2 * debt } else { side };
            // The debt's own commodity, its amount and what it was booked
            // at in the company's currency: the share of each part (I-K1).
            let owed = std::cell::OnceCell::new();
            // A payment's or write-off's part of its debt, in the debt's own
            // commodity at no cost: the commodity, and the share it took.
            let took: Option<(Commodity, Decimal)> = match (&self.entries[id - 1].kind, self.debt(debt)) {
                (Kind::Payment { .. }, Some(d)) if self.postings(id).iter().any(|p| p.account == d.account && p.cost.is_none()) => {
                    let t = share(debt, id);
                    t.map(|t| (d.owed.commodity, t))
                }
                _ => None,
            };
            let share_of = |c: &str, side: usize| -> Option<(Decimal, Decimal)> {
                let (oc, s) = owed.get_or_init(|| booked_whole(self, debt).filter(|(_, k)| k.commodity == *home).zip(self.debt(debt)).map(|((o, k), d)| (d.owed.commodity, (o, k.quantity)))).as_ref()?;
                (side >= 2 && oc == c).then_some(*s)
            };
            let spot = |c: &str, q: Decimal| self.rate(c, date).map(|r| r * q);
            // Each commodity's flow: onto assets, onto liabilities; and from
            // elsewhere, income, expenses, equity or an exchange, with what
            // that is worth, where it is known.
            let mut flows: BTreeMap<Commodity, ([Decimal; 4], Decimal, Option<Decimal>)> = BTreeMap::new();
            // Of each commodity onto each side, what its postings were booked
            // at in the company's currency, where each was at a cost there.
            let mut own: BTreeMap<Commodity, [Option<Decimal>; 4]> = BTreeMap::new();
            // `q` of `c` onto assets (0), liabilities (1) or a receivable (2);
            // or from elsewhere, worth `worth`.
            let mut flow = |c: &str, side: Option<usize>, q: Decimal, worth: Option<Decimal>| {
                let f = flows.entry(c.to_string()).or_insert(([Decimal::ZERO; 4], Decimal::ZERO, Some(Decimal::ZERO)));
                match side {
                    Some(i) => f.0[i] += q,
                    None => {
                        f.1 += q;
                        f.2 = f.2.zip(worth).map(|(a, b)| a + b);
                    }
                }
            };
            let ps = self.postings(id);
            // Income, expenses and equity with no price by their day: costed below.
            let mut unpriced: Vec<(PostingRef, Commodity, Decimal)> = vec![];
            let paying = matches!(self.entries[id - 1].kind, Kind::Payment { .. });
            for (n, p) in ps.iter().enumerate() {
                let (c, q) = (&p.amount.commodity, p.amount.quantity);
                // A payment's or write-off's posting at a cost in the company's
                // currency, on what is held or owed: given back to its own
                // lot at that cost, the share of what the debt booked there
                // that the payment worked out, or its reversal gave back,
                // as written; so a part of the debt, and what a credit takes
                // back of its VAT, realise nothing (I-K1, N3), whatever parts
                // before it were reverted (§5.2).
                if let Some(cost) = p.cost.as_ref().filter(|k| paying && c != home && k.commodity == *home && matches!(class(&p.account), "Assets" | "Liabilities")) {
                    let side = Self::side(&debts, &p.account);
                    let held = lots.entry((c.clone(), side_of(side))).or_default();
                    // Of what the debt took in, its own lot first: a bill's VAT
                    // in the commodity, which a credit takes back (N3).
                    let own = (!average && side < 2).then(|| held.iter().position(|l| l.2 == debt && l.0.is_sign_positive() != q.is_sign_positive())).flatten();
                    if let Some(i) = own {
                        let l = held.remove(i).expect("found");
                        held.push_front(l);
                    }
                    // The part at the share of the entry making it stand
                    // by `to` (parts): its own, or that of a reversal
                    // making it stand again, with what that booked besides
                    // on the exchange account (remade).
                    let k = match self.debt(debt).filter(|d| d.account == p.account && id != debt) {
                        Some(_) => share(debt, id).map_or(cost.quantity, |t| if cost.quantity.is_sign_negative() { -t } else { t }),
                        None => cost.quantity,
                    };
                    let g = event(held, q, k, None, true);
                    if let Some(i) = own.filter(|_| held.front().is_some_and(|l| l.2 == debt)) {
                        let l = held.pop_front().expect("found");
                        held.insert(i, l);
                    }
                    if counts {
                        gain += g;
                    }
                    continue;
                }
                if let Some(cost) = &p.cost {
                    // Exchanged: what went one way is worth what came the other.
                    let value = match (c == home, cost.commodity == *home) {
                        (true, _) => Some(q.abs()),
                        (_, true) => Some(cost.quantity.abs()),
                        _ => self.worth(&Posting { account: p.account.clone(), amount: cost.clone(), cost: None }, date).or_else(|| self.worth(&Posting { cost: None, ..p.clone() }, date)).map(|v| v.abs()),
                    };
                    // Income, an expense or equity at what it cost: what went
                    // to it and what came from it are one, and no flow.
                    let spent = !matches!(class(&p.account), "Assets" | "Liabilities");
                    if c != home && !spent {
                        flow(c, None, -q, value.map(|v| -v * sign(q)));
                    }
                    if cost.commodity != *home {
                        flow(&cost.commodity, None, cost.quantity, value.map(|v| v * sign(cost.quantity)));
                    }
                    if spent {
                        continue;
                    }
                }
                if c == home {
                    continue;
                }
                match class(&p.account) {
                    "Assets" | "Liabilities" => {
                        let side = Self::side(&debts, &p.account);
                        let o = &mut own.entry(c.clone()).or_insert([Some(Decimal::ZERO); 4])[side];
                        *o = o.zip(p.cost.as_ref().filter(|k| k.commodity == *home)).map(|(a, k)| a + k.quantity);
                        flow(c, Some(side), q, None)
                    }
                    _ => {
                        let w = self.worth(&Posting { cost: None, ..p.clone() }, date);
                        if w.is_none() {
                            unpriced.push((PostingRef { entry: id, n }, c.clone(), q));
                        }
                        flow(c, None, q, w)
                    }
                }
            }
            // What was given out with no worth known, at its cost: by commodity,
            // and what came in for it, to take that cost.
            let mut given: BTreeMap<Commodity, Decimal> = BTreeMap::new();
            let mut taken: Vec<(Commodity, usize, Decimal)> = vec![];
            let mut rests: Vec<(Commodity, [Decimal; 4], Option<Decimal>, [Option<Decimal>; 4])> = vec![];
            for (c, (mut f, _, worth)) in flows {
                let key = |side: usize| (c.clone(), side_of(side));
                let whole = f;
                // A debt in the commodity paid in it: at what the debt was
                // booked at; a liability, or a bill, paid from what is held,
                // or a bill from a liability, the bill's cost taken first.
                // Taken in and owed at once, as a bill's VAT in its commodity
                // with the bill, where the entry says what came from elsewhere
                // was worth: at that, below, as the entry booked it (G-H6).
                let booked_at = worth.is_some() && !f.iter().sum::<Decimal>().is_zero();
                for (x, y) in [(0, 1), (0, 3), (1, 3)] {
                    if f[x].is_zero() || f[y].is_zero() || f[x].is_sign_positive() == f[y].is_sign_positive() || booked_at && f[x].is_sign_positive() {
                        continue;
                    }
                    let q = sign(f[x]) * f[x].abs().min(f[y].abs());
                    let held = |side| lots.get(&key(side)).cloned().unwrap_or_default();
                    // A part of the debt on `y` at the share it took.
                    let part = took.as_ref().filter(|(oc, _)| y >= 2 && *oc == c).map(|(_, t)| sign(q) * t);
                    let k = part.or_else(|| at_cost(&held(y), -q, share_of(&c, y)).map(|k| -k)).or_else(|| at_cost(&held(x), q, share_of(&c, x))).or_else(|| spot(&c, q)).unwrap_or_default();
                    let g = event(lots.entry(key(y)).or_default(), -q, -k, share_of(&c, y), part.is_some()) + event(lots.entry(key(x)).or_default(), q, k, share_of(&c, x), false);
                    if counts {
                        gain += g;
                    }
                    f[x] -= q;
                    f[y] += q;
                }
                let [mut a, l, mut r, p] = f;
                // A receivable paid in its commodity: what comes in is held
                // at what the debt was booked at.
                if !a.is_zero() && !r.is_zero() && a.is_sign_positive() != r.is_sign_positive() {
                    let qr = sign(r) * r.abs().min(a.abs());
                    let held = |side| lots.get(&key(side)).cloned().unwrap_or_default();
                    let part = took.as_ref().filter(|(oc, _)| *oc == c).map(|(_, t)| sign(qr) * t);
                    let k = part.or_else(|| at_cost(&held(2), qr, share_of(&c, 2))).or_else(|| at_cost(&held(0), -qr, None).map(|k| -k)).or_else(|| spot(&c, qr)).unwrap_or_default();
                    let g = event(lots.entry(key(2)).or_default(), qr, k, share_of(&c, 2), part.is_some()) + event(lots.entry(key(0)).or_default(), -qr, -k, None, false);
                    if counts {
                        gain += g;
                    }
                    r -= qr;
                    a += qr;
                }
                // A side none of whose flow was netted above, its postings each
                // at a cost in the company's currency: at what they were booked at.
                let at = own.get(&c).map(|o| std::array::from_fn::<_, 4, _>(|i| o[i].filter(|_| [a, l, r, p][i] == whole[i] && !whole[i].is_zero()))).unwrap_or_default();
                rests.push((c, [a, l, r, p], worth, at));
            }
            // Something held given out with no worth known: what a debt in
            // another commodity is paid with, which its payment takes, at that
            // cost, as the debt's share of what was given.
            let paid_with_held = rests.iter().any(|(_, f, w, _)| w.is_none() && (f[0] < Decimal::ZERO || f[2] < Decimal::ZERO));
            let tags = !average && self.entries[id - 1].kind.owed(Side::ToPay);
            for (c, [a, l, r, p], worth, at) in rests {
                let key = |side: usize| (c.clone(), side_of(side));
                // The rest from elsewhere, at what that was worth; or, not
                // known, given out at its cost and taken in at none.
                let rest = a + l + r + p;
                if rest.is_zero() {
                    continue;
                }
                // Of what elsewhere was worth, what the sides booked at their
                // own cost leave to the others, by how much each takes.
                let (own_q, own_k) = [a, l, r, p].iter().zip(at).filter_map(|(q, k)| k.map(|k| (*q, k))).fold((Decimal::ZERO, Decimal::ZERO), |(x, y), (q, k)| (x + q, y + k));
                for (side, q) in [(0, a), (1, l), (2, r), (3, p)].into_iter().filter(|(_, q)| !q.is_zero()) {
                    let held = lots.entry(key(side)).or_default();
                    // Given out, from assets or towards a debt, at its cost; what
                    // comes in with no worth known takes what was given for it.
                    let out = if owes(side) { q.is_sign_positive() && !paid_with_held } else { q.is_sign_negative() };
                    let shared = |w: Decimal| at[side].or_else(|| (-w - own_k).checked_mul(q).and_then(|x| x.checked_div(rest - own_q))).or_else(|| Some(-w * (q / rest)));
                    let k = match worth.and_then(shared).or_else(|| at_cost(held, q, share_of(&c, side)).filter(|_| out)) {
                        Some(k) => k,
                        None => {
                            taken.push((c.clone(), side, q));
                            continue;
                        }
                    };
                    if worth.is_none() {
                        *given.entry(c.clone()).or_default() += k;
                    }
                    let g = event(held, q, k, share_of(&c, side), false);
                    if tags && side == 0 && q.is_sign_positive() {
                        if let Some(l) = held.back_mut().filter(|l| l.0.is_sign_positive()) {
                            l.2 = id;
                        }
                    }
                    if counts {
                        gain += g;
                    }
                }
            }
            // What came in for it, its cost shared out; none given, none.
            let cost: Decimal = -given.values().sum::<Decimal>();
            let share = Decimal::from(taken.len().max(1));
            for (c, side, q) in taken {
                let k = sign(q) * cost.abs() / share;
                // Income with no price and nothing given for it: left in its own
                // commodity, where the balance sheet shows it, for a price to be set.
                if !k.is_zero() {
                    *given.entry(c.clone()).or_default() += k;
                } else {
                    unvalued.insert((c.clone(), side));
                }
                let g = event(lots.entry((c.clone(), side_of(side))).or_default(), q, k, share_of(&c, side), false);
                if counts {
                    gain += g;
                }
            }
            // Spent with no price: at what it cost, each its share.
            for (c, cs) in unpriced.iter().fold(BTreeMap::<&Commodity, Vec<&(PostingRef, Commodity, Decimal)>>::new(), |mut m, u| {
                m.entry(&u.1).or_default().push(u);
                m
            }) {
                let (Some(k), all) = (given.get(c), cs.iter().map(|u| u.2).sum::<Decimal>()) else { continue };
                if !all.is_zero() {
                    for u in cs {
                        costed.insert(u.0, -k * (u.2 / all));
                    }
                }
            }
        }
        self.as_reverted(&gone, &mut costed);
        // Each debt's lots with the others' of its side: held, owed, owing
        // and owed on a bill each apart (G-H6).
        let mut held: BTreeMap<(Commodity, usize), std::collections::VecDeque<(Decimal, Decimal)>> = BTreeMap::new();
        for ((c, side), l) in lots {
            held.entry((c, if side >= 2 { 2 + side % 2 } else { side })).or_default().extend(l.into_iter().map(|(q, k, _)| (q, k)));
        }
        held.retain(|_, l| l.iter().any(|x| !x.0.is_zero()));
        unvalued.retain(|k| held.contains_key(k));
        Exchanged { gain, lots: held, costed, unvalued }
    }

    /// Into `costed`, what income, expenses and equity in another commodity
    /// are worth on the entries `gone`, reverted and reversals: what the
    /// entry reverted was booked at, on its day, whatever the price on the
    /// reversal's; as neither realises anything, what they leave is nought.
    fn as_reverted(&self, gone: &BTreeSet<EntryId>, costed: &mut BTreeMap<PostingRef, Decimal>) {
        // The entry a reversal, or a reversal of one, goes back to.
        let base = |mut id: EntryId| {
            while let Some(Kind::Reversal { of, paper: None | Some(Paper::Received(_)), .. }) = self.entry(id).map(|e| &e.kind) {
                if *of >= id {
                    break;
                }
                id = *of;
            }
            id
        };
        let mut first: BTreeMap<EntryId, Date> = BTreeMap::new();
        for &id in gone.iter().filter(|&&id| base(id) != id) {
            let d = self.entries[id - 1].date;
            first.entry(base(id)).and_modify(|f| *f = (*f).min(d)).or_insert(d);
        }
        if first.is_empty() {
            return;
        }
        let home = &self.config.company.currency;
        for (r, _, p) in self.all_postings() {
            if !gone.contains(&r.entry) || ["Assets", "Liabilities"].contains(&class(&p.account)) || p.amount.commodity == *home {
                continue;
            }
            let of = base(r.entry);
            let Some(day) = first.get(&of).and_then(|d| d.yesterday().ok()) else { continue };
            let k = match self.worth(&p, self.entries[of - 1].date) {
                // Its own day's price, as without this.
                Some(_) if of == r.entry => continue,
                Some(k) => Some(k),
                // No price by that day: at what was given for it cost, as it
                // was while the entry stood.
                // ponytail: the lots run again for each such posting; keep them by day if books hold many
                None => {
                    let was = PostingRef { entry: of, n: r.n };
                    let q = self.all_postings().into_iter().find(|(x, ..)| *x == was).map(|(.., p)| p.amount.quantity);
                    self.exchanged(None, Some(day)).costed.get(&was).map(|k| if q == Some(p.amount.quantity) { *k } else { -*k })
                }
            };
            if let Some(k) = k {
                costed.insert(r, k);
            }
        }
    }

    /// Of an asset or a liability, which lots it holds (Books::exchanged),
    /// `debts` being Books::debt_accounts: held (0), owed (1), owing to the
    /// company on a debt (2), owed on a bill (3).
    pub fn side(debts: &BTreeSet<Account>, a: &str) -> usize {
        usize::from(class(a) == "Liabilities") + 2 * usize::from(debts.contains(a))
    }

    /// Entries reverted, with what reverts them, by `to`: to exchanges, as
    /// though neither were, a mistake taken back. The latest first, so that
    /// what reverts a reversal brings back what that reverted.
    pub fn taken_back(&self, to: Option<Date>) -> BTreeSet<EntryId> {
        let mut gone: BTreeSet<EntryId> = BTreeSet::new();
        for id in (1..=self.entries.len()).rev() {
            let e = &self.entries[id - 1];
            if let Kind::Reversal { of, paper: None | Some(Paper::Received(_)), .. } = e.kind {
                if !gone.contains(&id) && to.is_none_or(|t| e.date <= t) {
                    gone.extend([id, of]);
                }
            }
        }
        gone
    }

    /// Where credit note `id`, dated `date`, books `p`, its invoice's
    /// posting negated (§2.4, N12): to its account in its commodity,
    /// `Liabilities:VAT:Output:EUR`, where the account it names holds
    /// another commodity on that day or a later one, by the entries before
    /// the credit note; to the account itself otherwise. Of the entries
    /// before it alone, and of no declaration, so that what it booked does
    /// not change after. An earlier credit note counts as its invoice's
    /// postings negated: it posts income and VAT in the company's currency
    /// alone (I-E4), as this one does, and where it books that is no other
    /// commodity.
    fn credited_to(&self, id: EntryId, date: Date, p: &Posting) -> Account {
        let (a, c) = (&p.account, &p.amount.commodity);
        if a.ends_with(&format!(":{c}")) || !self.is_commodity(c) {
            return a.clone();
        }
        let mut on: Vec<(Date, Posting)> = vec![];
        for j in 1..id {
            let Some(e) = self.entry(j) else { continue };
            let ps = match &e.kind {
                Kind::Reversal { of, paper: Some(Paper::Issued { .. }), .. } if *of < j => self.postings(*of).iter().map(Posting::negated).collect(),
                _ => self.postings(j),
            };
            on.extend(ps.into_iter().filter(|q| q.account == *a).map(|q| (e.date, q)));
        }
        let other = |upto: Date| {
            let mut held: BTreeMap<&str, Decimal> = BTreeMap::new();
            for (_, q) in on.iter().filter(|(d, _)| *d <= upto) {
                *held.entry(q.amount.commodity.as_str()).or_default() += q.amount.quantity;
            }
            held.iter().any(|(k, q)| *k != c && !q.is_zero())
        };
        match other(date) || on.iter().filter(|(d, _)| *d > date).any(|(d, _)| other(*d)) {
            true => format!("{a}:{c}"),
            false => a.clone(),
        }
    }
}

/// Of a debt owing `o` booked at `c`, with `taken` of `c` taken by the
/// parts standing, what a part of `amount` takes: its share, the amount
/// times the cost over `o`, worked out to the places of the cost's
/// commodity and no more than is left; or, not `some`, being all that is
/// open, what is left (I-K1).
fn part(m: &Books, o: Decimal, c: &Amount, taken: Decimal, amount: Decimal, some: bool) -> Option<Decimal> {
    let k = c.quantity;
    // Divided first where the product would pass what a decimal holds.
    let share = amount.checked_mul(k).and_then(|x| x.checked_div(o)).or_else(|| amount.checked_div(o)?.checked_mul(k)).map(|x| round(x, m.places(&c.commodity)));
    let left = (k - taken).max(Decimal::ZERO);
    match some {
        true => Some(share?.min(left)),
        false => Some(left),
    }
}

/// What debt `debt` owes and was booked at (`booked_whole`), and the share
/// of that cost each interval a payment or write-off stands took, keyed by
/// the entry that makes it stand: the part itself, or a reversal that makes
/// it stand again. A part made takes its share then, as a magnitude: its
/// posting's own cost there, or, paid in the debt's own commodity at none,
/// what `booked` would have given it then, among the parts standing that
/// day. It keeps that share for every day it stands, whatever is made
/// after. A part reverted, and a reversal of it, so gives back what it
/// took, and the parts after it keep theirs. A part made again, its
/// reversal reverted, takes a share of its own from the reversal that makes
/// it stand again, as any new part does: the one it took first, no more
/// than is left of the cost, or what is left, being all that is open (§5.2,
/// I-K1). A report dated while the part first stood so takes the share it
/// took first.
pub fn parts(m: &Books, debt: EntryId) -> Option<(Decimal, Amount, BTreeMap<EntryId, Decimal>)> {
    parts_before(m, debt, m.entries.len() + 1).map(|(o, c, made, _)| (o, c, made))
}

/// `parts`, of the entries before `end`; and, besides, the share each part
/// holds after them, keyed by the part: that of the latest entry to make it
/// stand.
fn parts_before(m: &Books, debt: EntryId, end: EntryId) -> Option<(Decimal, Amount, BTreeMap<EntryId, Decimal>, BTreeMap<EntryId, Decimal>)> {
    let d = m.debt(debt)?;
    let (o, c) = booked_whole(m, debt)?;
    // The books as they stood before `p`: what stood, and was open.
    let before = |p: EntryId| {
        let mut then = vec![false; m.entries.len() + 1];
        then[..p].fill(true);
        for id in (1..p).rev() {
            if let Some(of) = m.entries[id - 1].kind.reverses().filter(|of| *of < id) {
                if then[id] {
                    then[of] = false;
                }
            }
        }
        then
    };
    let own = |p: EntryId| m.postings(p).into_iter().find(|x| x.account == d.account);
    // Of each part, the share it holds now.
    let mut took = BTreeMap::new();
    // Of each entry that makes a part stand, the share it took.
    let mut made: BTreeMap<EntryId, Decimal> = BTreeMap::new();
    for p in debt + 1..end.min(m.entries.len() + 1) {
        if matches!(m.entries[p - 1].kind, Kind::Payment { of, .. } if of == debt) {
            let Some(x) = own(p) else { continue };
            let t = match x.cost.filter(|k| k.commodity == c.commodity) {
                Some(k) => k.quantity.abs(),
                None => {
                    let then = before(p);
                    let taken: Decimal = took.iter().filter(|(q, _)| then[**q]).map(|(_, t)| *t).sum();
                    let q = x.amount.quantity.abs();
                    part(m, o, &c, taken, q, q < m.open(debt, &then))?
                }
            };
            took.insert(p, t);
            made.insert(p, t);
        } else if let Some(a) = remakes(m, p).filter(|a| made.contains_key(a)) {
            let Some(x) = own(a) else { continue };
            let then = before(p);
            let taken: Decimal = took.iter().filter(|(q, _)| then[**q] && **q != a).map(|(_, t)| *t).sum();
            let left = (c.quantity - taken).max(Decimal::ZERO);
            let t = match x.amount.quantity.abs() < m.open(debt, &then) {
                true => made[&a].min(left),
                false => left,
            };
            took.insert(a, t);
            made.insert(p, t);
        }
    }
    Some((o, c, made, took))
}

/// The payment or write-off reversal `r` makes stand again: `r` reverts
/// its reversal, or the reversal of a reversal that does (§2.4).
pub fn remakes(m: &Books, r: EntryId) -> Option<EntryId> {
    let (mut id, mut n) = (r, 0);
    while let Some(Kind::Reversal { of, paper: None | Some(Paper::Received(_)), .. }) = m.entry(id).map(|e| &e.kind) {
        if *of >= id {
            return None;
        }
        (id, n) = (*of, n + 1);
    }
    (n >= 2 && n % 2 == 0 && matches!(m.entry(id)?.kind, Kind::Payment { .. })).then_some(id)
}

/// What reversal `r` books, where it makes a part of a debt stand again
/// that took its share at a cost: the part's postings, its posting to the
/// debt at the share it takes again (`parts`), what that changes on the
/// exchange account, a loss above nought and a gain below; the part's own,
/// where that share is the cost it was made at. None for any other
/// reversal, which books its entry's postings negated.
pub fn remade(m: &Books, r: EntryId) -> Option<Vec<Posting>> {
    let a = remakes(m, r)?;
    let Kind::Payment { of: debt, .. } = m.entry(a)?.kind else { return None };
    let d = m.debt(debt)?;
    let mut ps = m.postings(a);
    let i = ps.iter().position(|x| x.account == d.account)?;
    let cost = ps[i].cost.clone()?;
    let (_, c, made, _) = parts_before(m, debt, r + 1)?;
    if cost.commodity != c.commodity {
        return None;
    }
    let t = *made.get(&r)?;
    let at = if cost.quantity.is_sign_negative() { -t } else { t };
    let difference = cost.quantity - at;
    if difference.is_zero() {
        return Some(ps);
    }
    ps[i].cost = Some(Amount { quantity: at, ..cost });
    let on = |x: &Posting| exchange(m, &x.account) && x.amount.commodity == c.commodity && x.cost.is_none();
    let rest = ps.iter().filter(|x| on(x)).map(|x| x.amount.quantity).sum::<Decimal>() + difference;
    ps.retain(|x| !on(x));
    if !rest.is_zero() {
        ps.push(Posting::new(if rest > Decimal::ZERO { EXCHANGE_LOSSES } else { EXCHANGE_GAINS }, rest, &c.commodity));
    }
    Some(ps)
}

/// What debt `debt` owes, and what it was booked at, both above nought:
/// its own posting's cost; at no cost, its worth in the company's currency
/// at the price of its day, as abo values it (§5.2). abo books a debt
/// at that price (`at_price`); this is for one without: booked before it
/// did, with no price by its day, or at a price whose cost would pass 8
/// digits after the point, or with its other postings at costs in its
/// commodity. None in the company's currency at no cost.
pub fn booked_whole(m: &Books, debt: EntryId) -> Option<(Decimal, Amount)> {
    let d = m.debt(debt)?;
    let own = m.postings(debt).into_iter().find(|p| p.account == d.account)?;
    let home = &m.config.company.currency;
    let day = m.entries.get(debt - 1)?.date;
    let c = own.cost.clone().or_else(|| (own.amount.commodity != *home).then(|| m.worth(&Posting { cost: None, ..own.clone() }, day)).flatten().map(|w| Amount { quantity: w, commodity: home.clone() }))?;
    Some((own.amount.quantity.abs(), Amount { quantity: c.quantity.abs(), commodity: c.commodity }))
}
