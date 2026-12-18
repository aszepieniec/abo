//! What abo offers after a refusal (MODEL.md §5.7): commands with no blank,
//! the last of them the one refused, as typed or with values replaced, each
//! taken by the books the one before it leaves. A rule names candidates,
//! from the values that break it; each is tried, and only what is taken is
//! shown.

use crate::model::{self, Books, Op, Subject, Violation};
use crate::{command, input};

/// The commands to run in turn, as words without `abo`.
pub(crate) type Offer = Vec<Vec<String>>;

/// How many trials a refusal is worth, and how many offers are read.
/// ponytail: a search cut short offers less, never what is not taken.
const TRIES: usize = 40;
const SHOWN: usize = 3;

/// The offers for `typed`, refused for `v` on books `m`. `taken` tries
/// commands in turn on those books, and says what refuses the last of them:
/// none where it is taken, None where one before it is refused, or another
/// thing is amiss.
pub(crate) fn offers(m: &Books, typed: &[String], v: &[Violation], mut taken: impl FnMut(&[Vec<String>]) -> Option<Vec<Violation>>) -> Vec<Offer> {
    let mut left = TRIES;
    let mut found: Vec<Offer> = vec![];
    let mut seen = std::collections::BTreeSet::from([vec![typed.to_vec()]]);
    // Each offer begun, with what refuses it still: first those fewest
    // steps from the command as typed.
    let mut todo = std::collections::VecDeque::from([(vec![typed.to_vec()], v.to_vec())]);
    while let Some((offer, v)) = todo.pop_front() {
        // Whole: commands that do it between them, of which none is spare.
        for (next, whole) in v.iter().flat_map(|x| candidates(m, &offer, x).into_iter().map(move |c| (c, matches!(x.of, Subject::Do(_))))) {
            if left == 0 || found.len() >= SHOWN {
                return found;
            }
            if !seen.insert(next.clone()) {
                continue;
            }
            left -= 1;
            match taken(&next) {
                Some(v) if v.is_empty() => {
                    let least = if whole { next } else { least(next, &mut taken) };
                    if !found.contains(&least) {
                        found.push(least);
                    }
                }
                Some(v) if !whole => todo.push_back((next, v)),
                Some(_) => {}
                None => {}
            }
        }
    }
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
        let words = swapped(last, of, to);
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
        ("N12" | "N15", Subject::Instead(of, to)) => instead(of, to).into_iter().collect(),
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
        // Under one number of the supplier's it is that bill: no flag
        // makes it another.
        ("N8", Subject::None) if !last.is_empty() => {
            let mut words = last.clone();
            let end = words.iter().position(|w| w == "--").unwrap_or(words.len());
            words.insert(end, "--again".into());
            vec![with(words)]
        },
        ("I-B2", _) => m.payable().or_else(|| m.payable_usual()).map(|a| with([&last[..], &[a]].concat())).into_iter().collect(),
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

/// The words typed, each `of` that stands in them as a name by itself
/// replaced: not within another name, nor in what is said in words.
fn swapped(words: &[String], of: &str, to: &str) -> Vec<String> {
    const SAID: [&str; 6] = ["--desc", "--note", "--text", "--vat-reason", "--reference", "--item"];
    let part = |c: char| c.is_alphanumeric() || ":-_".contains(c);
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let flag = |w: &str| SAID.contains(&w);
            if i > 0 && flag(&words[i - 1]) || w.split_once('=').is_some_and(|(f, _)| flag(f)) {
                return w.clone();
            }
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
        })
        .collect()
}

/// `offer` as it is read, where `typed` is what was refused.
pub(crate) fn said(offer: &Offer, typed: &[String]) -> String {
    let shown: Vec<String> = offer.iter().map(|c| format!("`{}`", command::shell(&c.iter().map(String::as_str).collect::<Vec<_>>()))).collect();
    match shown.split_last() {
        Some((_, first)) if offer.last().is_some_and(|l| l == typed) => format!("{} first, then this again", first.join(", then ")),
        _ => shown.join(", then "),
    }
}

/// What is wanted that only a person knows, and the help that says how it
/// is given.
pub(crate) fn wanted(v: &[Violation]) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for x in v {
        let said = match (x.code, &x.of) {
            ("I-A1", Subject::Commodity(c)) if input::sign_code(c).is_none() && c.to_uppercase() == *c => format!("to declare {c}, how many places it has: `abo commodity add --help`"),
            ("I-E4", Subject::Commodity(_)) => "its price, or that of what it is priced in: `abo price add --help`".into(),
            ("I-I1", Subject::Field("reason")) => "why no VAT is charged, as --vat-reason: `abo invoice --help`".into(),
            ("I-I1", Subject::Field("default rate")) => "why no VAT is charged, as --vat-reason, or the rate, as --vat-rate: `abo invoice --help`".into(),
            ("I-S3", _) => "which postings the statement shows, by the first column of `abo reconcile`, and what it shows and the books lack, a fee say, booked first: `abo record --help`".into(),
            ("I-A2", Subject::Account(_) | Subject::Field("payment option")) => "another name: an account in use takes no accounts under it, so declare the new one beside it".into(),
            _ => continue,
        };
        if !all.contains(&said) {
            all.push(said);
        }
    }
    all
}

/// The lines below a refusal: what was offered, and what is wanted.
pub(crate) fn after(m: &Books, typed: &[String], v: &[Violation], taken: impl FnMut(&[Vec<String>]) -> Option<Vec<Violation>>) -> Option<String> {
    let found = offers(m, typed, v, taken);
    let mut out = vec![];
    if !found.is_empty() {
        out.push(format!("Try:\n  {}", found.iter().map(|o| said(o, typed)).collect::<Vec<_>>().join("\n  ")));
    }
    let wanted = wanted(v);
    if !wanted.is_empty() {
        out.push(format!("Wanted:\n  {}", wanted.join("\n  ")));
    }
    if found.is_empty() && !model::check(m).is_empty() {
        out.push("The books hold a problem already, which abo mends first: `abo check` says how".into());
    }
    (!out.is_empty()).then(|| out.join("\n"))
}
