//! A change (MODEL.md §5.6): an operation given once, on the books whoever
//! gave it had before them. Where it stands on the books as they are is one
//! function of both (`Change::on`); how those books are reached, and how a
//! commit gets to them, is not known here.

use super::{apply, undo, Books, Date, Op, Violation};
use std::collections::BTreeMap;

/// A change's id, drawn once: as a command is read, or a form shown.
pub type ChangeId = u128;

/// What a change does, every value of it written out.
#[derive(Clone, Debug)]
pub enum What {
    /// Operations, in turn, made as one.
    Ops(Vec<Op>),
    /// Take back the change of this id, while it is the last.
    Undo(ChangeId),
}

/// What an operation takes out or gives another value: each part of the
/// books by its name, with the value it had.
pub type Replaced = BTreeMap<String, String>;

#[derive(Clone, Debug)]
pub struct Change {
    pub id: ChangeId,
    pub what: What,
    /// What it replaces on the books it was given on: nothing, where it is
    /// not defined there.
    pub replaces: Replaced,
}

/// Books as they were left by a change, and how they came to be.
pub struct At<'a> {
    /// The ids the log holds, oldest first, each with what its line does.
    pub made: &'a [(ChangeId, What)],
    pub books: &'a Books,
    /// The books before the last change, which an undo of it gives back.
    pub before: Option<&'a Books>,
}

/// Where a change stands on some books.
#[derive(Clone, Debug)]
pub enum Stands {
    /// The log holds its id: it is made.
    Made,
    /// The log holds its id, of another operation.
    Other,
    /// It applies, and gives these books.
    Gives(Box<Books>),
    Refused(Vec<Violation>),
    /// It would replace other things than where it was given: each part that
    /// differs, as it was there and as it is.
    Differs(Vec<(String, Option<String>, Option<String>)>),
}

impl Change {
    /// The change `what`, given on the books `at`.
    pub fn given(id: ChangeId, what: What, at: &At, today: Date) -> Change {
        let what = match what {
            What::Ops(ops) => What::Ops(lean(ops, at.books, today)),
            w => w,
        };
        let replaces = what.gives(at, today).map(|n| replaced(at.books, &n)).unwrap_or_default();
        Change { id, what, replaces }
    }

    pub fn on(&self, at: &At, today: Date) -> Stands {
        if let Some((_, made)) = at.made.iter().find(|(id, _)| *id == self.id) {
            // ponytail: compared as written out for Rust; by the log's
            // command once the log holds ids.
            return if format!("{made:?}") == format!("{:?}", self.what) { Stands::Made } else { Stands::Other };
        }
        let n = match self.what.gives(at, today) {
            Ok(n) => n,
            Err(v) => return Stands::Refused(v),
        };
        let now = replaced(at.books, &n);
        if now == self.replaces {
            return Stands::Gives(Box::new(n));
        }
        let names: std::collections::BTreeSet<&String> = now.keys().chain(self.replaces.keys()).collect();
        Stands::Differs(names.into_iter().filter(|k| now.get(*k) != self.replaces.get(*k)).map(|k| (k.clone(), self.replaces.get(k).cloned(), now.get(k).cloned())).collect())
    }
}

/// `ops` without the fields they give the value it has in `m`: a page sends
/// each field it shows, and changes those that were typed over. One that
/// changes none is left as it is, and changes nothing. Of several made as
/// one, the later are given on books not there yet: they are left too.
pub fn lean(mut ops: Vec<Op>, m: &Books, today: Date) -> Vec<Op> {
    let [op] = &mut ops[..] else { return ops };
    // Given alone, it gives the books back: it is the value they have.
    let held = |alone: Op| apply(m, &alone, today).is_ok_and(|n| n == *m);
    macro_rules! lean {
        ($from:expr, $alone:expr; $($field:ident)*) => {{
            let was = $from.clone();
            $( if was.$field.is_some() && held($alone(Fields { $field: was.$field.clone(), ..Default::default() })) { $from.$field = None; } )*
        }};
    }
    match op.clone() {
        Op::Company { name, address, country, tax_id } => {
            #[derive(Clone, Default)]
            struct Fields {
                name: Option<String>,
                address: Option<String>,
                country: Option<String>,
                tax_id: Option<String>,
            }
            let of = |f: Fields| Op::Company { name: f.name, address: f.address, country: f.country, tax_id: f.tax_id };
            let mut f = Fields { name, address, country, tax_id };
            lean!(f, of; name address country tax_id);
            if f.name.is_some() || f.address.is_some() || f.country.is_some() || f.tax_id.is_some() {
                *op = of(f);
            }
        }
        Op::PartnerEdit { id, lines, tax_id, employee, shareholder } => {
            #[derive(Clone, Default)]
            struct Fields {
                lines: Option<String>,
                tax_id: Option<String>,
                employee: Option<bool>,
                shareholder: Option<bool>,
            }
            let of = |f: Fields| Op::PartnerEdit { id: id.clone(), lines: f.lines, tax_id: f.tax_id, employee: f.employee, shareholder: f.shareholder };
            let mut f = Fields { lines, tax_id, employee, shareholder };
            lean!(f, of; lines tax_id employee shareholder);
            if f.lines.is_some() || f.tax_id.is_some() || f.employee.is_some() || f.shareholder.is_some() {
                *op = of(f);
            }
        }
        Op::OptionEdit { id, new_id, change } => {
            use super::OptionChange as Fields;
            let of = |change: Fields| Op::OptionEdit { id: id.clone(), new_id: None, change };
            let mut f = change;
            lean!(f, of; kind label holder iban bic bank network address details account);
            if new_id.is_some() || f != Fields::default() {
                *op = Op::OptionEdit { id: id.clone(), new_id, change: f };
            }
        }
        _ => {}
    }
    ops
}

impl What {
    fn gives(&self, at: &At, today: Date) -> Result<Books, Vec<Violation>> {
        match self {
            What::Ops(ops) => ops.iter().try_fold(at.books.clone(), |m, op| apply(&m, op, today)),
            What::Undo(id) => match (at.made.last(), at.before) {
                (Some((last, _)), Some(before)) if last == id => undo(at.books, before).map_err(|e| vec![Violation::new("OP", e)]),
                _ => Err(vec![Violation::new("OP", "the change it takes back is not the last".into())]),
            },
        }
    }
}

/// `R(op, m)`: the parts of `m` that are not in `n`, or have another value
/// there, each with its value in `m`. What `n` adds is none of them.
pub fn replaced(m: &Books, n: &Books) -> Replaced {
    let mut out = Replaced::new();
    for (i, e) in m.entries.iter().enumerate() {
        // Shared between a state and the next, unless replaced.
        if !n.entries.get(i).is_some_and(|x| std::sync::Arc::ptr_eq(x, e) || x == e) {
            out.insert(format!("entry {}", i + 1), format!("{e:?}"));
        }
    }
    let (was, is) = (parts(m), parts(n));
    out.extend(was.into_iter().filter(|(k, v)| is.get(k) != Some(v)));
    out
}

/// The parts of the books but their entries, by name. Every field of `Books`
/// is named: one added to it does not compile until it is here.
fn parts(m: &Books) -> BTreeMap<String, String> {
    let Books { config, accounts, commodities, prices, entries: _, statements, documents, partners, agreements, comments, moved } = m;
    let mut p = BTreeMap::new();
    let mut put = |k: String, v: String| {
        p.insert(k, v);
    };
    let json = serde_json::to_value(config).unwrap_or_default();
    let mut left = vec![("config".to_string(), &json)];
    while let Some((k, v)) = left.pop() {
        match v {
            serde_json::Value::Object(o) => left.extend(o.iter().map(|(f, v)| (format!("{k}.{f}"), v))),
            _ => put(k, v.to_string()),
        }
    }
    accounts.iter().for_each(|a| put(format!("account {a}"), String::new()));
    commodities.iter().for_each(|(c, n)| put(format!("commodity {c}"), n.to_string()));
    prices.iter().for_each(|((c, d), a)| put(format!("price {c} {d}"), format!("{a:?}")));
    statements.iter().for_each(|((a, c, d), s)| put(format!("statement {a} {c} {d}"), format!("{s:?}")));
    documents.iter().for_each(|(h, d)| put(format!("document {h}"), format!("{d:?}")));
    for (id, super::Partner { lines, tax_id, employee, shareholder }) in partners {
        put(format!("partner {id} lines"), lines.clone());
        put(format!("partner {id} tax_id"), tax_id.clone());
        put(format!("partner {id} employee"), employee.to_string());
        put(format!("partner {id} shareholder"), shareholder.to_string());
    }
    agreements.iter().for_each(|(id, a)| put(format!("agreement {id}"), format!("{a:?}")));
    comments.iter().for_each(|(id, c)| put(format!("comment {id}"), format!("{c:?}")));
    moved.iter().for_each(|(a, b)| put(format!("moved {a}"), b.clone()));
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{day, eur, fresh, op, Draw};
    use crate::model::{Link, Posting, PostingRef};
    use proptest::prelude::*;
    use rust_decimal::Decimal;
    use test_strategy::{proptest, Arbitrary};

    /// The home: each change it took, with the books it left.
    struct Home {
        made: Vec<(ChangeId, What)>,
        books: Vec<Books>,
    }

    impl Home {
        fn new(m: Books) -> Home {
            Home { made: vec![], books: vec![m] }
        }
        /// The books after the first `n` changes.
        fn at(&self, n: usize) -> At<'_> {
            At { made: &self.made[..n], books: &self.books[n], before: n.checked_sub(1).map(|b| &self.books[b]) }
        }
        fn tip(&self) -> usize {
            self.made.len()
        }
        /// A push: taken only onto the commit it was made on.
        fn takes(&mut self, c: &Commit) -> bool {
            let ok = c.on == self.tip();
            if ok {
                self.made.push((c.change.id, c.change.what.clone()));
                self.books.push(c.books.clone());
            }
            ok
        }
        fn holds(&self, id: ChangeId) -> usize {
            self.made.iter().filter(|(x, _)| *x == id).count()
        }
    }

    /// A change applied to the home's books after its first `on` changes.
    #[derive(Clone, Debug)]
    struct Commit {
        change: Change,
        on: usize,
        books: Books,
    }

    /// What becomes of one push.
    #[derive(Arbitrary, Clone, Copy, Debug)]
    enum Line {
        #[weight(4)]
        Heard,
        /// The home takes or refuses it, and its answer is lost.
        Unanswered,
        /// Not there yet: it may arrive later, or never.
        Late,
        /// The home refuses it for a reason of its own: a lock, a hook.
        Locked,
        /// Another's change reaches the home first.
        Raced,
    }

    #[derive(Arbitrary, Clone, Debug)]
    enum Event {
        #[weight(6)]
        Give { copy: prop::sample::Index, draw: Draw },
        #[weight(2)]
        Undo { copy: prop::sample::Index },
        /// A form sent before, sent again: to the copy that showed it, which
        /// alone makes it.
        #[weight(2)]
        Again { which: prop::sample::Index },
        /// The next command in a copy, with nothing of its own.
        #[weight(2)]
        Next { copy: prop::sample::Index },
        /// A push sent before arrives, for the first time or once more.
        #[weight(3)]
        Arrives { which: prop::sample::Index },
        #[weight(2)]
        Pull { copy: prop::sample::Index },
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Said {
        Made,
        Refused,
        Waits,
    }

    #[derive(Default)]
    struct Copy {
        head: usize,
        waits: Option<(Commit, bool)>,
    }

    /// §5.6, "Making it", on one copy: what is said, and the commit it waits
    /// as, with whether a push of it was not answered. `sent`: the pushes not
    /// answered, which may arrive yet; one answered is over.
    fn make(home: &mut Home, sent: &mut Vec<Commit>, change: Change, mut held: Option<(Commit, bool)>, lines: &mut dyn Iterator<Item = Line>, other: &mut dyn FnMut(&mut Home), today: Date) -> (Said, Option<(Commit, bool)>) {
        loop {
            let t = home.tip();
            let mut silent = held.as_ref().is_some_and(|(_, s)| *s);
            let commit = match held.take() {
                Some((c, _)) if c.on == t => c,
                _ => match change.on(&home.at(t), today) {
                    Stands::Made => return (Said::Made, None),
                    Stands::Gives(b) => Commit { change: change.clone(), on: t, books: *b },
                    _ => return (Said::Refused, None),
                },
            };
            match lines.next().unwrap_or(Line::Heard) {
                Line::Heard if home.takes(&commit) => return (Said::Made, None),
                Line::Heard => {}
                Line::Unanswered => {
                    home.takes(&commit);
                    sent.push(commit.clone());
                    return (Said::Waits, Some((commit, true)));
                }
                Line::Late => {
                    sent.push(commit.clone());
                    return (Said::Waits, Some((commit, true)));
                }
                Line::Locked if silent => return (Said::Waits, Some((commit, true))),
                Line::Locked => return (Said::Refused, None),
                Line::Raced => {
                    other(home);
                    silent |= home.takes(&commit);
                }
            }
            held = Some((commit, silent));
        }
    }

    /// Whatever is lost, late, refused or sent again: each change is in the
    /// home's log once or not at all, and what was said of it stays so, also
    /// once every push not answered has arrived, or arrived again.
    #[proptest(ProptestConfig::with_cases(400))]
    fn a_change_is_in_the_log_once_or_refused(#[strategy(proptest::collection::vec(any::<Event>(), 1..40))] events: Vec<Event>, #[strategy(proptest::collection::vec(any::<Line>(), 0..40))] lines: Vec<Line>) {
        let today = day("2026-06-01");
        let mut start = fresh();
        start.accounts.extend(["Expenses:General".to_string(), "Assets:Bank".to_string()]);
        let mut home = Home::new(start);
        let mut copies: Vec<Copy> = (0..3).map(|_| Copy::default()).collect();
        let (mut sent, mut given, mut said): (Vec<Commit>, Vec<(usize, Change)>, BTreeMap<ChangeId, Said>) = Default::default();
        let mut lines = lines.into_iter();
        let mut next: ChangeId = 0;
        let mut races: ChangeId = 1 << 64;
        for e in events {
            let (copy, change) = match &e {
                Event::Arrives { which } => {
                    if !sent.is_empty() {
                        home.takes(&sent[which.index(sent.len())].clone());
                    }
                    continue;
                }
                Event::Pull { copy } => {
                    copies[copy.index(3)].head = home.tip();
                    continue;
                }
                Event::Next { copy } => (copy.index(3), None),
                Event::Again { .. } if given.is_empty() => continue,
                Event::Again { which } => {
                    let (copy, c) = &given[which.index(given.len())];
                    (*copy, Some(c.clone()))
                }
                Event::Give { copy, draw } => {
                    let at = home.at(copies[copy.index(3)].head);
                    (copy.index(3), op(draw, at.books, today).map(|op| {
                        next += 1;
                        Change::given(next, What::Ops(vec![op]), &at, today)
                    }))
                }
                Event::Undo { copy } => {
                    let at = home.at(copies[copy.index(3)].head);
                    (copy.index(3), at.made.last().map(|(id, _)| {
                        next += 1;
                        Change::given(next, What::Undo(*id), &at, today)
                    }))
                }
            };
            let (which, copy) = (copy, &mut copies[copy]);
            let waiting = copy.waits.take();
            let first = waiting.map(|(c, silent)| (c.change.clone(), Some((c, silent))));
            for (change, held) in first.into_iter().chain(change.map(|c| (c, None))) {
                // One waits: no other is begun.
                if copy.waits.is_some() {
                    break;
                }
                if !given.iter().any(|(_, c)| c.id == change.id) {
                    given.push((which, change.clone()));
                }
                let mut other = |home: &mut Home| {
                    races += 1;
                    let post = What::Ops(vec![post("2026-01-02", 1)]);
                    let at = home.at(home.tip());
                    let c = Change::given(races, post, &at, today);
                    if let Stands::Gives(b) = c.on(&at, today) {
                        let on = home.tip();
                        home.takes(&Commit { change: c, on, books: *b });
                    }
                };
                let (id, (now, waits)) = (change.id, make(&mut home, &mut sent, change, held, &mut lines, &mut other, today));
                copy.waits = waits;
                copy.head = home.tip();
                // A form refused may be sent again, and be made then.
                said.insert(id, now);
                prop_assert_eq!(now == Said::Made, now != Said::Waits && home.holds(id) == 1, "{} said {:?}", id, now);
            }
        }
        // Every push not answered arrives.
        for c in &sent {
            home.takes(c);
        }
        for copy in &mut copies {
            if let Some((c, s)) = copy.waits.take() {
                let (id, (now, _)) = (c.change.id, make(&mut home, &mut sent, c.change.clone(), Some((c, s)), &mut std::iter::empty(), &mut |_| {}, today));
                prop_assert_ne!(now, Said::Waits);
                said.insert(id, now);
            }
        }
        for c in sent.clone() {
            home.takes(&c);
        }
        for (id, now) in &said {
            prop_assert!(home.holds(*id) <= 1, "{} is in the log {} times", id, home.holds(*id));
            match now {
                Said::Made => prop_assert_eq!(home.holds(*id), 1),
                Said::Refused => prop_assert_eq!(home.holds(*id), 0, "{} was refused, and is made", id),
                Said::Waits => {}
            }
        }
    }

    fn post(date: &str, q: i64) -> Op {
        let p = |a: &str, q: i64| Posting { account: a.into(), amount: eur(Decimal::from(q)), cost: None };
        Op::Post { date: day(date), description: "x".into(), postings: vec![p("Expenses:General", q), p("Assets:Bank", -q)], link: Link::default(), document: None }
    }

    /// `h` with `op` made on it, under an id of its own.
    fn then(h: &mut Home, op: Op) -> ChangeId {
        let (id, today) = (1000 + h.tip() as ChangeId, day("2026-06-01"));
        let c = Change::given(id, What::Ops(vec![op]), &h.at(h.tip()), today);
        match c.on(&h.at(h.tip()), today) {
            Stands::Gives(b) => {
                let on = h.tip();
                assert!(h.takes(&Commit { change: c, on, books: *b }));
            }
            s => panic!("{s:?}"),
        }
        id
    }

    /// Each row of MODEL.md §5.6's table: given on the books before a
    /// teammate's change, and looked at on those after it.
    #[test]
    fn a_change_given_before_anothers_stands_as_the_table_says() {
        let today = day("2026-06-01");
        let edit = |lines: Option<&str>, tax: Option<&str>| Op::PartnerEdit { id: "acme".into(), lines: lines.map(String::from), tax_id: tax.map(String::from), employee: None, shareholder: None };
        let start = || {
            let mut m = fresh();
            m.accounts.extend(["Expenses:General".to_string(), "Assets:Bank".to_string()]);
            let mut h = Home::new(m);
            then(&mut h, Op::PartnerAdd { id: "acme".into(), partner: crate::model::Partner { lines: "Acme\nOld Street".into(), tax_id: String::new(), employee: false, shareholder: false } });
            then(&mut h, post("2026-01-02", 10));
            h
        };
        let record = |d: &str, e: usize, b: i64| Op::Record { account: "Assets:Bank".into(), commodity: "EUR".into(), date: day(d), balance: Decimal::from(b), clears: [PostingRef { entry: e, n: 1 }].into() };
        let unrecord = || What::Ops(vec![Op::Unrecord { account: "Assets:Bank".into(), commodity: "EUR".into() }]);
        let stands = |h: &mut Home, mine: What, theirs: Op| {
            let c = Change::given(1, mine, &h.at(h.tip()), today);
            then(h, theirs);
            c.on(&h.at(h.tip()), today)
        };

        // Sent twice, and sent again as another.
        let mut h = start();
        let c = Change::given(1, What::Ops(vec![post("2026-01-03", 5)]), &h.at(2), today);
        let Stands::Gives(b) = c.on(&h.at(2), today) else { panic!() };
        assert!(h.takes(&Commit { change: c.clone(), on: 2, books: *b }));
        assert!(matches!(c.on(&h.at(3), today), Stands::Made));
        let other = Change { what: What::Ops(vec![post("2026-01-03", 6)]), ..c };
        assert!(matches!(other.on(&h.at(3), today), Stands::Other));

        // An undo takes back its own change or none.
        let mut h = start();
        let last = h.made.last().unwrap().0;
        assert!(matches!(Change::given(1, What::Undo(last), &h.at(2), today).on(&h.at(2), today), Stands::Gives(_)));
        assert!(matches!(stands(&mut h, What::Undo(last), post("2026-01-03", 5)), Stands::Refused(_)));

        // A statement taken out is the one that was there.
        let mut h = start();
        then(&mut h, post("2026-02-02", 7));
        then(&mut h, record("2026-01-31", 1, -10));
        let Stands::Differs(d) = stands(&mut h, unrecord(), record("2026-02-28", 2, -17)) else { panic!() };
        assert_eq!(d.len(), 2, "{d:?}");

        // Two fields of a partner are both kept; one field changed by both is not.
        let Stands::Gives(b) = stands(&mut start(), What::Ops(vec![edit(Some("Acme\nNew Street"), None)]), edit(None, Some("DE123456789"))) else { panic!() };
        assert_eq!((b.partners["acme"].lines.as_str(), b.partners["acme"].tax_id.as_str()), ("Acme\nNew Street", "DE123456789"));
        // A page sends each field it shows, typed over or not.
        let Stands::Gives(b) = stands(&mut start(), What::Ops(vec![edit(Some("Acme\nNew Street"), Some(""))]), edit(None, Some("DE123456789"))) else { panic!() };
        assert_eq!((b.partners["acme"].lines.as_str(), b.partners["acme"].tax_id.as_str()), ("Acme\nNew Street", "DE123456789"));
        let Stands::Differs(d) = stands(&mut start(), What::Ops(vec![edit(Some("Acme\nNew Street"), None)]), edit(Some("Acme\nThird Street"), None)) else { panic!() };
        assert_eq!(d[0].0, "partner acme lines");

        // What replaces nothing is made beside it, with the next id.
        let Stands::Gives(b) = stands(&mut start(), What::Ops(vec![post("2026-01-03", 5)]), post("2026-01-03", 6)) else { panic!() };
        assert_eq!(b.entries.len(), 3);
    }
}
