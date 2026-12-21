//! What taking an entry back takes back with it (MODEL.md §5.9): later
//! entries that pay it, that used what it put into an account, or that stand
//! in its place.

use super::{apply, Books, Date, EntryId, Kind, Op, Violation};
use std::collections::BTreeSet;

/// What is refused: the entries, the last first and `of` last, the day, and why.
pub type Refused = (Vec<EntryId>, Date, Vec<Violation>);

/// The entries reverted for `of` to be, the last first and `of` last, and the
/// day they are reverted on: `date`, or the latest of theirs. Those only
/// without which it is refused. Refused whatever is reverted with it: of `of`
/// alone where that is for `of` itself, else of all that would go back with
/// it; refused for the day alone: of those, on it.
pub fn reverting(m: &Books, of: EntryId, date: Date, today: Date) -> Result<(Vec<EntryId>, Date), Refused> {
    let day = |ids: &BTreeSet<EntryId>| ids.iter().filter(|&&id| id != of).filter_map(|&id| Some(m.entry(id)?.date)).fold(date, Date::max);
    let tried_on = |ids: &BTreeSet<EntryId>, on: Date| {
        ids.iter().rev().try_fold(m.clone(), |n, &entry| apply(&n, &Op::Revert { entry, date: on, number: None, document: None }, today))
    };
    let tried = |ids: &BTreeSet<EntryId>| tried_on(ids, day(ids));
    let mut with = BTreeSet::from([of]);
    let Err(why) = tried(&with) else { return Ok((vec![of], date)) };
    let standing = m.standing();
    if !standing.get(of).is_some_and(|&s| s) || m.entry(of).is_none_or(|e| fixed(&e.kind)) {
        return Err((vec![of], date, why));
    }
    // One reversed since comes to nought with its reversal: neither is taken
    // back, which would make the one stand again.
    let undone = |k: &Kind| k.reverses().is_some_and(|x| x > of);
    // An id undo took back is a gap: nothing to revert.
    let gone = |k: &Kind| matches!(k, Kind::Gone);
    let later: Vec<EntryId> = (of + 1..=m.entries.len()).filter(|&id| standing[id] && !fixed(&m.entries[id - 1].kind) && !undone(&m.entries[id - 1].kind) && !gone(&m.entries[id - 1].kind)).collect();
    // Those that name one of them, or took of what one put in.
    for &id in &later {
        let e = &m.entries[id - 1];
        if e.kind.names().is_some_and(|n| with.contains(&n) && e.kind.reverses().is_none()) || e.lots.values().flat_map(|s| &s.took).any(|(l, _)| with.contains(&l.0)) {
            with.insert(id);
        }
    }
    // Else as many of the latest that move an account of theirs, or are on a
    // debt of theirs, as it takes: twice as many each time; then the latest
    // of all the others, likewise.
    let accounts: BTreeSet<_> = with.iter().flat_map(|&id| m.postings(id)).map(|p| p.account).collect();
    let (mut near, rest): (Vec<EntryId>, Vec<EntryId>) = later.into_iter().rev().filter(|id| !with.contains(id)).partition(|id| m.postings(*id).iter().any(|p| accounts.contains(&p.account)));
    near.extend(rest);
    let mut n = 0;
    while tried(&with).is_err() {
        if n == near.len() {
            let v = tried(&with).err().unwrap_or_default();
            // Nothing cures what refuses it alone: that is said, of it alone.
            if v.iter().all(|x| why.iter().any(|y| y.code == x.code)) {
                return Err((vec![of], date, why));
            }
            return Err((with.iter().rev().copied().collect(), day(&with), v));
        }
        let more = near.len().min((2 * n).max(1));
        with.extend(&near[n..more]);
        n = more;
    }
    // None that need not be: in halves, down to one at a time.
    // ponytail: each try books all of them again; narrow by account first if
    // books of many thousand entries make this slow.
    let mut size = with.len() / 2;
    while size > 0 {
        for some in with.iter().copied().filter(|&id| id != of).collect::<Vec<_>>().chunks(size) {
            let less: BTreeSet<EntryId> = with.iter().copied().filter(|id| !some.contains(id)).collect();
            if tried(&less).is_ok() {
                with = less;
            }
        }
        size /= 2;
    }
    let on = day(&with);
    // One that goes back only for its later day, which takes the rest past a
    // closed one say, is no part of it: it is the day that is refused.
    let core: BTreeSet<EntryId> = with.iter().copied().filter(|&id| id == of || tried_on(&with.iter().copied().filter(|&x| x != id).collect(), on).is_err()).collect();
    if core != with {
        if let Err(v) = tried(&core) {
            return Err((core.iter().rev().copied().collect(), day(&core), v));
        }
    }
    Ok((with.into_iter().rev().collect(), on))
}

/// An invoice abo issued, or a credit note: the customer has the paper, so
/// it is not reverted (I-R1).
fn fixed(k: &Kind) -> bool {
    k.issued().is_some() || k.credits().is_some()
}
