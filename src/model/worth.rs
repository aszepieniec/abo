//! What each posting of an entry is worth in the company's currency, settled
//! once, on the books before the entry (FOUNDATION.md, 1). Nothing booked,
//! set or declared later is an argument here, so nothing later changes it.

use super::{round, Account, Commodity, CostMethod, Date, EntryId};
use rust_decimal::Decimal;
use std::collections::BTreeMap;

/// Part of what is held, or owed: both numbers of one sign.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lot {
    pub day: Date,
    pub quantity: Decimal,
    pub worth: Decimal,
}

/// A lot by what put it there: the entry, its posting, and which of that
/// posting's lots.
pub type LotId = (EntryId, usize, usize);

/// An asset's or a liability's account in one commodity; or one debt's on it.
pub type Key = (Account, Commodity, Option<EntryId>);

/// The lots each holding has, the earliest day first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holdings(BTreeMap<Key, Vec<(LotId, Lot)>>);

/// Some of a posting's quantity, with its worth where that is known: as its
/// cost was typed, or as a reversal has it.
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
    pub commodity: Commodity,
    pub holding: Option<Key>,
    pub parts: Vec<Part>,
}

/// A posting's worth; the lots it took, as much of each as it took; and
/// those that are new in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settled {
    pub worth: Decimal,
    pub took: Vec<(LotId, Lot)>,
    pub put: Vec<Lot>,
}

/// What an entry is settled on besides what is held.
pub struct On<'a> {
    pub id: EntryId,
    pub day: Date,
    /// The entry this one takes back, or takes back a part of.
    pub undoes: Option<EntryId>,
    pub method: CostMethod,
    pub home: &'a str,
    /// The places of the company's currency.
    pub places: u32,
}

/// What lies between nought and `a`, at most `b` of it, whatever b's sign.
fn upto(a: Decimal, b: Decimal) -> Decimal {
    if a.is_sign_negative() { -a.abs().min(b.abs()) } else { a.abs().min(b.abs()) }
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
        left
    };
    // Those the entry taken back put in go first.
    let mut after = want;
    for l in lots.iter_mut().filter(|l| on.undoes == Some(l.0 .0)) {
        after = some(l, want);
    }
    let all: Decimal = lots.iter().map(|l| l.1.quantity).sum();
    if on.method == CostMethod::Average && after.abs() < all.abs() {
        for l in lots.iter_mut() {
            some(l, round(after * l.1.quantity / all, 8));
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

impl Holdings {
    /// What each posting of an entry is worth, and the amount of its
    /// exchange posting, nought where it has none; the lots taken and put
    /// here. Or the commodity whose price is wanted, and nothing changed.
    pub fn settle(&mut self, given: &[Given], on: &On, price: impl Fn(&str) -> Option<Decimal>) -> Result<(Vec<Settled>, Decimal), Commodity> {
        let mut held = BTreeMap::new();
        for k in given.iter().filter_map(|g| g.holding.as_ref()) {
            held.entry(k).or_insert_with(|| self.0.get(k).cloned().unwrap_or_default());
        }
        // What each commodity's holdings gave up, above nought and below.
        let mut gave: BTreeMap<(&str, bool), Vec<Lot>> = BTreeMap::new();
        let (mut out, mut new) = (vec![], vec![]);
        for g in given {
            let (mut s, mut rest) = (Settled::default(), vec![]);
            for p in &g.parts {
                if g.commodity == on.home {
                    s.worth += p.quantity;
                    continue;
                }
                let mut left = p.quantity;
                if let Some(lots) = g.holding.as_ref().and_then(|k| held.get_mut(k)) {
                    if lots.first().is_some_and(|l| l.1.quantity.is_sign_negative() != left.is_sign_negative()) {
                        let (took, l) = take(lots, -left, on);
                        left = -l;
                        s.worth -= took.iter().map(|t| t.1.worth).sum::<Decimal>();
                        if p.worth.is_none() {
                            gave.entry((&g.commodity, left_of(p.quantity))).or_default().extend(took.iter().map(|t| t.1));
                        }
                        s.took.extend(took);
                    }
                }
                if !left.is_zero() {
                    let worth = p.worth.map(|w| if left == p.quantity { w } else { round(w * left / p.quantity, on.places) });
                    rest.push(Part { day: p.day, quantity: left, worth });
                }
            }
            out.push(s);
            new.push(rest);
        }
        // Of each commodity, how much is at its price so far: what that
        // comes to is rounded once, over all the entry's postings.
        let mut priced: BTreeMap<&str, Decimal> = BTreeMap::new();
        for ((g, s), rest) in given.iter().zip(&mut out).zip(new) {
            for mut p in rest {
                if let Some(worth) = p.worth {
                    s.put.push(Lot { day: p.day, quantity: p.quantity, worth });
                    continue;
                }
                let over = g.holding.as_ref().and_then(|_| gave.get_mut(&(g.commodity.as_str(), !left_of(p.quantity))));
                for l in over.into_iter().flatten() {
                    let q = upto(p.quantity, l.quantity);
                    if !q.is_zero() {
                        p.quantity -= q;
                        s.put.push(l.part(q, on.places));
                    }
                }
                if !p.quantity.is_zero() {
                    let k = price(&g.commodity).ok_or_else(|| g.commodity.clone())?;
                    let sum = priced.entry(&g.commodity).or_default();
                    let before = round(*sum * k, on.places);
                    *sum += p.quantity;
                    s.put.push(Lot { day: on.day, quantity: p.quantity, worth: round(*sum * k, on.places) - before });
                }
            }
            s.worth += s.put.iter().map(|l| l.worth).sum::<Decimal>();
        }
        for (n, (g, s)) in given.iter().zip(&out).enumerate() {
            if let Some(lots) = g.holding.as_ref().and_then(|k| held.get_mut(k)) {
                lots.extend(s.put.iter().enumerate().map(|(i, l)| ((on.id, n, i), *l)));
                lots.sort_by_key(|(id, l)| (l.day, *id));
            }
        }
        let held: Vec<_> = held.into_iter().map(|(k, l)| (k.clone(), l)).collect();
        for (k, l) in held {
            if l.is_empty() { self.0.remove(&k) } else { self.0.insert(k, l) };
        }
        let exchange = -out.iter().map(|s| s.worth).sum::<Decimal>();
        Ok((out, exchange))
    }
}

/// Whether `q` is above nought.
fn left_of(q: Decimal) -> bool {
    q.is_sign_positive()
}

/// The parts of the opposite of a posting of `quantity`, settled as `was`:
/// what it put in taken out, and the lots it took given back as they were.
pub fn opposite(was: &Settled) -> Vec<Part> {
    let put = was.put.iter().map(|l| Part { day: l.day, quantity: -l.quantity, worth: Some(-l.worth) });
    let took = was.took.iter().map(|(_, l)| Part { day: l.day, quantity: l.quantity, worth: Some(l.worth) });
    put.chain(took).collect()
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
        fn book(&mut self, day: Date, postings: Vec<(String, &str, Vec<Part>)>, home: Vec<(String, Decimal)>, undoes: Option<EntryId>, debt: Option<(EntryId, String)>) {
            let id = self.entries.len();
            let given: Vec<(String, Given)> = postings
                .into_iter()
                .map(|(a, c, parts)| {
                    let holds = a.starts_with("Assets") || a.starts_with("Liabilities");
                    let of = debt.as_ref().filter(|d| d.1 == a).map(|d| d.0);
                    let holding = holds.then(|| (a.clone(), c.to_string(), of));
                    (a, Given { commodity: c.into(), holding, parts })
                })
                .collect();
            let mut all: Vec<Given> = given.iter().map(|g| g.1.clone()).collect();
            all.extend(home.iter().map(|(_, q)| Given { commodity: HOME.into(), holding: None, parts: vec![Part { day, quantity: *q, worth: None }] }));
            let on = On { id, day, undoes, method: self.method, home: HOME, places: 2 };
            let (settled, exchange) = self.held.settle(&all, &on, |c| Some(price(c, day))).unwrap();
            assert!((settled.iter().map(|s| s.worth).sum::<Decimal>() + exchange).is_zero());
            self.entries.push(Booked { day, given, settled, exchange, home, debt, reverted: false });
        }

        fn revert(&mut self, i: EntryId, day: Date) {
            self.entries[i].reverted = true;
            let e = &self.entries[i];
            let ps = e.given.iter().zip(&e.settled).map(|((a, g), s)| (a.clone(), if g.commodity == "BTC" { "BTC" } else { "USD" }, opposite(s))).collect();
            let mut home: Vec<_> = e.home.iter().map(|(a, q)| (a.clone(), -*q)).collect();
            home.push((GAIN.into(), -e.exchange));
            let debt = e.debt.clone();
            self.book(day, ps, home, Some(i), debt);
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

    /// The steps booked, each claim of FOUNDATION.md checked as it is.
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
                0 => l.book(day, vec![(a(w), c, at(q, Some(cents(*v))))], vec![(a("Assets:Bank"), -cents(*v))], None, None),
                1 => l.book(day, vec![(a(w), c, at(-q, Some(-cents(*v))))], vec![(a("Assets:Bank"), cents(*v))], None, None),
                2 => l.book(day, vec![(a("Expenses:X"), c, at(q, None)), (a(w), c, at(-q, None))], vec![], None, None),
                3 => {
                    l.book(day, vec![(a(w), c, at(q, None)), (a(o), c, at(-q, None))], vec![], None, None);
                    // All of it held, and none of it owed where it goes: the lots go across as they are.
                    let e = &l.entries[n];
                    if e.settled[0].took.is_empty() && e.settled[1].put.is_empty() {
                        assert!(e.exchange.is_zero(), "a transfer realises something");
                        assert_eq!(e.settled[0].put, e.settled[1].took.iter().map(|t| t.1).collect::<Vec<_>>());
                    }
                }
                4 => l.book(day, vec![(a(w), c, at(q, None)), (a("Liabilities:Loan"), c, at(-q, None))], vec![], None, None),
                5 => {
                    let (x, y) = (round(q / Decimal::from(3), 2), round(q / Decimal::from(7), 2));
                    let lines = [q, x, y].into_iter().filter(|q| !q.is_zero()).enumerate().map(|(i, q)| (format!("Expenses:Line{i}"), c, at(q, None)));
                    let owed = (a("Liabilities:Payable"), c, at(-(q + x + y), None));
                    l.book(day, lines.chain([owed]).collect(), vec![], None, Some((n, a("Liabilities:Payable"))));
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
                    l.book(day, vec![(a("Liabilities:Payable"), c, at(x, None)), (a(w), c, at(-x, None))], vec![], None, Some((id, a("Liabilities:Payable"))));
                }
                7 => l.method = if *btc { CostMethod::Average } else { CostMethod::Fifo },
                _ => {
                    // A bill is not reverted while paid, nor a payment made
                    // again over what is open: abo refuses both.
                    let may: Vec<_> = (0..n).filter(|&i| !l.entries[i].reverted && l.entries[i].debt.is_none()).collect();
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

    /// FOUNDATION.md's example; and a price wanted changes nothing.
    #[test]
    fn a_coin_spent_is_worth_its_price_and_costs_its_lot() {
        let d = |m| Date::constant(2026, m, 1);
        let coin = Decimal::new(1, 2);
        let given = |a: &str, held: bool, day, quantity, worth: Option<i64>| Given {
            commodity: "BTC".into(),
            holding: held.then(|| (a.to_string(), "BTC".to_string(), None)),
            parts: vec![Part { day, quantity, worth: worth.map(Decimal::from) }],
        };
        let on = |id, day| On { id, day, undoes: None, method: CostMethod::Fifo, home: HOME, places: 2 };
        let mut h = Holdings::default();
        for (id, cost) in [(1, 800), (2, 1000)] {
            let bank = Given { commodity: HOME.into(), holding: None, parts: vec![Part { day: d(id), quantity: Decimal::from(-cost), worth: None }] };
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
