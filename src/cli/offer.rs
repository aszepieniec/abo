//! What abo offers after a refusal (MODEL.md §5.7): commands with no blank,
//! the last of them the one refused, as given or with values replaced, each
//! taken by the books the one before it leaves. A rule names candidates,
//! from the values that break it; each is tried, and only what is taken is
//! shown.

use crate::model::{self, Books, Op, Subject, Violation};
use crate::{command, input};

/// The commands to run in turn, as words without `abo`.
pub type Offer = Vec<Vec<String>>;

/// The ways out of a refusal, which carries them: the command refused,
/// written out in full, and what to run instead, or first.
#[derive(Clone, Debug, Default)]
pub struct Ways {
    pub typed: Vec<String>,
    pub offers: Vec<Way>,
}

/// One offer, and what its last command is refused for still, where it is:
/// rules the refusal it is offered for did not name.
#[derive(Clone, Debug, Default)]
pub struct Way {
    /// Each command, with the operations it makes: none where it makes none
    /// of the model's, a corporate document's say.
    pub steps: Vec<(Vec<String>, Vec<Op>)>,
    pub still: Vec<Violation>,
}

/// What is wanted that only a person knows, as data: the command line and a
/// page each say it in words of their own, and neither may leave one out.
#[derive(Clone, Debug, PartialEq)]
pub enum Wanted {
    /// Whether a bill is another, just like one booked already.
    Another,
    /// How many places a commodity not declared has.
    Places(String),
    Price(String),
    PriceBy(String, model::Date),
    /// Whom an invoice is to.
    Customer,
    /// Which of an agreement's parties an invoice under it is to.
    Party(Vec<String>),
    /// Why no VAT is charged; or the rate, where it was only defaulted.
    WhyNoVat { or_rate: bool },
    /// Which postings a statement shows.
    Shown,
    /// Another name than one under an account in use; or the payment option
    /// that names it moved first.
    BesideIt { option: bool },
    /// The entries that post to an account.
    Entries(String),
    /// A document that is filed.
    Document,
    /// Which bill or invoice is meant.
    Debt,
    /// An account debts are on is posted to by a debt or its payment.
    AsADebt,
    /// What a bill credits.
    Owed,
    /// Paid without a cost, in the debt's own commodity.
    NoCost,
    /// The opposite booked as an entry of its own.
    Opposite,
    /// The supplier's number a standing bill has.
    OtherNumber(model::EntryId),
    /// An entry a statement shows: booked on by entries of its own; and
    /// whether it is a payment.
    Correct { paid: bool },
}

/// How many trials a refusal is worth, and how many offers are read.
/// ponytail: a search cut short offers less, never what is not taken.
const TRIES: usize = 40;
const SHOWN: usize = 3;

/// Whether a command takes out of the books what they hold.
fn takes_out(c: &[String]) -> bool {
    let is = |i: usize, w: &[&str]| c.get(i).is_some_and(|x| w.contains(&x.as_str()));
    is(0, &["unrecord", "revert", "unfile", "uncomment", "undo"]) || is(1, &["remove", "rm"])
}

/// The offers for `typed`, refused for `v` on books `m`, each with what its
/// last command is refused for still. `taken` tries commands in turn on those
/// books, and says what refuses the last of them: none where it is taken,
/// None where one before it is refused, or another thing is amiss. An offer
/// mends slips: it takes nothing out of the books for a rule `v` does not
/// name, and is shown with that rule instead (MODEL.md §5.7).
pub fn offers(m: &Books, typed: &[String], v: &[Violation], mut taken: impl FnMut(&[Vec<String>]) -> Option<Vec<Violation>>) -> Vec<(Offer, Vec<Violation>)> {
    let named = |x: &Violation| v.iter().any(|y| y.code == x.code);
    let mut left = TRIES;
    let mut found: Vec<(Offer, Vec<Violation>)> = vec![];
    let mut still: Vec<(Offer, Vec<Violation>)> = vec![];
    let mut seen = std::collections::BTreeSet::from([vec![typed.to_vec()]]);
    // Each offer begun, with what refuses it still: first those fewest
    // steps from the command as given.
    let mut todo = std::collections::VecDeque::from([(vec![typed.to_vec()], v.to_vec())]);
    'search: while let Some((offer, v)) = todo.pop_front() {
        let may = |x: &Violation, c: &Offer| named(x) || !c[offer.len() - 1..].iter().any(|c| takes_out(c));
        // Whole: commands that do it between them, of which none is spare.
        let all: Vec<(Offer, bool)> = v.iter().flat_map(|x| candidates(m, &offer, x).into_iter().filter(|c| may(x, c)).map(|c| (c, matches!(x.of, Subject::Do(_)))).collect::<Vec<_>>()).collect();
        if all.is_empty() && !v.iter().any(named) {
            still.push((offer.clone(), v.clone()));
        }
        for (next, whole) in all {
            if left == 0 || found.len() >= SHOWN {
                break 'search;
            }
            if !seen.insert(next.clone()) {
                continue;
            }
            left -= 1;
            match taken(&next) {
                Some(v) if v.is_empty() => {
                    let least = if whole { next } else { least(next, &mut taken) };
                    if !found.iter().any(|f| f.0 == least) {
                        found.push((least, vec![]));
                    }
                }
                Some(v) if !whole => todo.push_back((next, v)),
                Some(_) => {}
                None => {}
            }
        }
    }
    // Those refused still are shown beside those taken: none is left out
    // for one taken (MODEL.md §5.7).
    still.truncate(SHOWN);
    found.extend(still);
    found
}

/// `offer` without those of its first commands it is taken without.
fn least(mut offer: Offer, taken: &mut impl FnMut(&[Vec<String>]) -> Option<Vec<Violation>>) -> Offer {
    let mut i = 0;
    while i + 1 < offer.len() {
        let mut fewer = offer.clone();
        fewer.remove(i);
        match taken(&fewer) {
            Some(v) if v.is_empty() => offer = fewer,
            _ => i += 1,
        }
    }
    offer
}

/// What may get `offer` past `x`: a command before its last, or its last
/// with a value replaced, added or taken out.
fn candidates(m: &Books, offer: &Offer, x: &Violation) -> Vec<Offer> {
    let Some((last, before)) = offer.split_last() else { return vec![] };
    let first = |op: Op| -> Offer { [before, &[plain(command::argv(&op, m)), last.clone()]].concat() };
    let with = |words: Vec<String>| -> Offer { [before, &[words]].concat() };
    let instead = |of: &str, to: &str| -> Option<Offer> {
        let words = swapped(m, last, of, to);
        (words != *last).then(|| with(words))
    };
    match (x.code, &x.of) {
        (_, Subject::Do(commands)) => vec![[before, &commands[..]].concat()],
        (_, Subject::First(commands)) => vec![[before, &commands[..], &offer[offer.len() - 1..]].concat()],
        ("I-A1", Subject::Undeclared { account, meant, under, can }) => {
            let declare = [under.as_ref(), can.then_some(account)];
            meant.iter().filter_map(|to| instead(account, to)).chain(declare.into_iter().flatten().map(|a| first(Op::AccountAdd(a.clone())))).collect()
        }
        // A sign, as hledger reads it, is a commodity of its own.
        ("I-A1", Subject::Commodity(c)) => [input::sign_code(c).map(String::from), Some(c.to_uppercase())].into_iter().flatten().filter(|to| to != c).filter_map(|to| instead(c, &to)).collect(),
        ("I-A3" | "N12", Subject::Instead(of, to)) => instead(of, to).into_iter().collect(),
        // Its latest statement goes: that one, and each after it, in turn.
        ("N7", Subject::In(account, commodity)) | ("N9", Subject::Shown { account, commodity, .. }) => {
            vec![first(Op::Unrecord { account: account.clone(), commodity: commodity.clone() })]
        }
        // The VAT account meant: the one set now, else one declared of its
        // kind with VAT in its name.
        ("I-C3", Subject::Vat(v)) => {
            let fits = |a: &&String| model::class(a) == model::class(v) && *a != v;
            m.vat_accounts().into_iter().chain(m.accounts.iter().filter(|a| a.to_lowercase().contains("vat"))).filter(fits).filter_map(|to| instead(v, to)).collect()
        }
        ("I-E1" | "N16", Subject::Written(postings)) => {
            // An exchange posting where none is taken, left out.
            let mut words: Vec<String> = last.iter().filter(|w| x.code != "N16" || !model::exchange(m, account_of(w))).cloned().collect();
            let mut done = vec![false; words.len()];
            for p in postings {
                match (0..words.len()).find(|&i| !done.get(i).copied().unwrap_or(true) && words[i].contains('@') && account_of(&words[i]) == account_of(p)) {
                    Some(i) => {
                        words[i] = p.clone();
                        done[i] = true;
                    }
                    None => words.push(p.clone()),
                }
            }
            vec![with(words)]
        }
        (_, Subject::Owing) => m.payable().map(|a| with([&last[..], &[a]].concat())).into_iter().collect(),
        _ => vec![],
    }
}

/// A command as a person types it: `--` only before what looks like a flag.
pub(crate) fn plain(mut argv: Vec<String>) -> Vec<String> {
    if let Some(i) = argv.iter().position(|w| w == "--").filter(|&i| !argv[i + 1..].iter().any(|w| w.starts_with('-'))) {
        argv.remove(i);
    }
    argv
}

/// The account a posting typed as one word is to.
fn account_of(posting: &str) -> &str {
    posting.split([' ', '=']).next().unwrap_or_default()
}

/// `words`, as `command::argv` writes them, with `to` for each `of` that is
/// an account or a commodity by itself, where the command takes one. Which
/// words do is asked of what the command makes: with the word changed it
/// makes something else, and no text of it has changed (`Op::texts`).
fn swapped(m: &Books, words: &[String], of: &str, to: &str) -> Vec<String> {
    let made = |w: &[String]| {
        // The hash of a file it writes, which no name is in.
        let ops = command::ops(w, m, Some(&"0".repeat(64))).ok().filter(|o| !o.is_empty())?;
        Some((format!("{ops:?}"), ops.iter().flat_map(Op::texts).collect::<std::collections::BTreeSet<String>>()))
    };
    let mut words = words.to_vec();
    let Some(mut was) = made(&words) else { return words };
    for i in 0..words.len() {
        let mut next = words.clone();
        next[i] = replaced(&words[i], of, to);
        if next[i] == words[i] {
            continue;
        }
        if let Some(now) = made(&next).filter(|now| now.0 != was.0 && now.1 == was.1) {
            (words, was) = (next, now);
        }
    }
    words
}

/// `w` with `to` for each `of` in it that is no part of a longer name.
fn replaced(w: &str, of: &str, to: &str) -> String {
    let part = |c: char| c.is_alphanumeric() || ":-_".contains(c);
    let (mut out, mut at) = (String::new(), 0);
    while let Some(i) = w[at..].find(of).map(|i| at + i) {
        let end = i + of.len();
        // A commodity may stand against its number: `5usd`, `€5`.
        let before = w[..i].chars().next_back().is_some_and(|c| part(c) && !(c.is_ascii_digit() && !of.contains(':')));
        let after = w[end..].chars().next().is_some_and(|c| part(c) && !(c.is_ascii_digit() && !of.chars().next_back().is_some_and(char::is_alphanumeric)));
        out += &w[at..i];
        out += if before || after { of } else { to };
        at = end;
    }
    out + &w[at..]
}

/// `offer` as it is read, where `typed` is what was refused.
pub(crate) fn said(offer: &Offer, typed: &[String], dir: Option<&std::path::Path>) -> String {
    let at = dir.map(|d| format!("--dir={}", d.display()));
    let shown: Vec<String> = offer.iter().map(|c| format!("`{}`", command::shell(&at.iter().chain(c).map(String::as_str).collect::<Vec<_>>()))).collect();
    match shown.split_last() {
        Some((_, first)) if offer.last().is_some_and(|l| l == typed) => format!("{} first, then this again", first.join(", then ")),
        _ => shown.join(", then "),
    }
}

/// What is wanted to get past `v`.
pub fn wanted(v: &[Violation]) -> Vec<Wanted> {
    let mut all: Vec<Wanted> = vec![];
    for x in v {
        let w = match (x.code, &x.of) {
            ("I-A1", Subject::Commodity(c)) if input::sign_code(c).is_none() && c.to_uppercase() == *c => Wanted::Places(c.clone()),
            ("OP", Subject::InUse(a)) => Wanted::Entries(a.clone()),
            ("I-E4", Subject::Commodity(c)) => Wanted::Price(c.clone()),
            ("N14", Subject::PriceBy(c, d)) => Wanted::PriceBy(c.clone(), *d),
            ("I-I1", Subject::Field("customer")) => Wanted::Customer,
            ("I-I1", Subject::Party(of)) => Wanted::Party(of.clone()),
            ("I-I1", Subject::Field("reason")) => Wanted::WhyNoVat { or_rate: false },
            ("I-I1", Subject::Field("default rate")) => Wanted::WhyNoVat { or_rate: true },
            ("I-S3", _) => Wanted::Shown,
            ("I-A2", Subject::Account(_)) => Wanted::BesideIt { option: false },
            ("I-A2", Subject::Field("payment option")) => Wanted::BesideIt { option: true },
            ("OP", Subject::Unfiled) => Wanted::Document,
            ("OP", Subject::NoDebt) => Wanted::Debt,
            ("I-P3", _) => Wanted::AsADebt,
            (_, Subject::Owing) | ("I-B2", _) => Wanted::Owed,
            ("N12", Subject::Field("cost")) => Wanted::NoCost,
            ("N12", Subject::Account(_)) => Wanted::Opposite,
            // Under one number of the supplier's it is that bill: no flag
            // makes it another.
            ("N8", Subject::None) => Wanted::Another,
            ("N8", Subject::Entry(id)) => Wanted::OtherNumber(*id),
            ("N9", Subject::Shown { paid, .. }) => Wanted::Correct { paid: *paid },
            _ => continue,
        };
        if !all.contains(&w) {
            all.push(w);
        }
    }
    all
}

/// As the command line says it, with the help that says how it is given.
impl std::fmt::Display for Wanted {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Wanted::Another => write!(f, "whether it is another bill, just like that one: --again says it is, `abo bill --help`"),
            Wanted::Places(c) => write!(f, "to declare {c}, how many places it has: `abo commodity add --help`"),
            Wanted::Price(_) => write!(f, "its price, or that of what it is priced in: `abo price add --help`"),
            Wanted::PriceBy(c, d) => write!(f, "the price of {c} on {d}, or before: `abo price add --help`"),
            Wanted::Party(of) => write!(f, "which of the agreement's parties it is to: --partner {}", of.join(" or --partner ")),
            Wanted::Customer => write!(f, "whom it is to: --partner <id>, one `abo partner` lists, or --to <name>, once for each line of their name and address"),
            Wanted::WhyNoVat { or_rate: false } => write!(f, "why no VAT is charged, as --vat-reason: `abo invoice --help`"),
            Wanted::WhyNoVat { or_rate: true } => write!(f, "why no VAT is charged, as --vat-reason, or the rate, as --vat-rate: `abo invoice --help`"),
            Wanted::Shown => write!(f, "which postings the statement shows, by the first column of `abo reconcile`, and what it shows and the books lack, a fee say, booked first: `abo record --help`"),
            Wanted::BesideIt { .. } => write!(f, "another name: an account in use takes no accounts under it, so declare the new one beside it"),
            Wanted::Entries(a) => write!(f, "what is to become of the entries that post to it, which `{}` lists", command::shell(&["entries", a])),
            Wanted::Document => write!(f, "a document that is filed: `abo file --help` says how one is, and `abo bills` lists those that no bill books yet"),
            Wanted::Debt => write!(f, "the id of one that is there: `abo bills` and `abo invoices` list them"),
            Wanted::AsADebt => write!(f, "what it is, a debt or its payment: `abo bill --help`, `abo invoice --help`, `abo pay --help`"),
            Wanted::Owed => write!(f, "what is owed, credited to the account for it, or, paid already, the one money account it was paid from: `abo bill --help`"),
            Wanted::NoCost => write!(f, "what was paid in the debt's own commodity, without --cost; or the money that came in, booked first: `abo post --help`"),
            Wanted::Opposite => write!(f, "the opposite, booked as an entry of its own, to the account for its commodity: `abo post --help`"),
            Wanted::OtherNumber(id) => write!(f, "the number it prints, if it is another bill than {id}: `abo bill --help`"),
            Wanted::Correct { paid: true } => write!(f, "where what it paid belongs, if that was booked wrong: from there to the account it was booked to, as an entry of its own, `abo post --help`"),
            Wanted::Correct { paid: false } => write!(f, "the day it belongs to, if that is what is wrong: two entries through an account between, one on each day, `abo post --help`"),
        }
    }
}

/// What is said after a refusal for `v`: the offers of `ways`, each run in
/// the books at `dir`, where the person named it, and what is wanted.
pub(crate) fn after(m: &Books, ways: &Ways, v: &[Violation], dir: Option<&std::path::Path>) -> Option<String> {
    let mut out = vec![];
    if !ways.offers.is_empty() {
        let each = ways.offers.iter().map(|o| {
            let said = said(&o.steps.iter().map(|(c, _)| c.clone()).collect(), &ways.typed, dir);
            if o.still.is_empty() { said } else { format!("{said}, which is refused still:{}", o.still.iter().map(|v| format!("\n    {v}")).collect::<String>()) }
        });
        out.push(format!("Try:\n  {}", each.collect::<Vec<_>>().join("\n  ")));
    }
    let all: Vec<Violation> = v.iter().chain(ways.offers.iter().flat_map(|o| &o.still)).cloned().collect();
    let wanted = wanted(&all);
    if !wanted.is_empty() {
        out.push(format!("Wanted:\n  {}", wanted.iter().map(Wanted::to_string).collect::<Vec<_>>().join("\n  ")));
    }
    if ways.offers.is_empty() && !model::check(m).is_empty() {
        out.push("The books hold a problem already, which abo mends first: `abo check` says how".into());
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// A name is swapped where the command takes one, and in no text, whatever
/// flag or place it stands in.
#[test]
fn a_name_is_swapped_in_no_text() {
    let m = crate::store::opening(model::tests::fresh().config);
    let to = |words: &[&str], of: &str, to: &str| swapped(&m, &words.iter().map(|w| w.to_string()).collect::<Vec<_>>(), of, to).join(" ");
    assert_eq!(to(&["post", "--date=2026-01-02", "--desc=Sold USD", "--", "Assets:Bnk 5 USD", "Income:Sales -5 USD"], "USD", "EUR"), "post --date=2026-01-02 --desc=Sold USD -- Assets:Bnk 5 EUR Income:Sales -5 EUR");
    assert_eq!(to(&["config", "set", "--", "invoice.income", "Income:Sale"], "Income:Sale", "Income:Sales"), "config set -- invoice.income Income:Sales");
    assert_eq!(to(&["config", "set", "--", "company.name", "USD"], "USD", "EUR"), "config set -- company.name USD");
    assert_eq!(to(&["comment", "--", "1", "USD"], "USD", "EUR"), "comment -- 1 USD");
}
